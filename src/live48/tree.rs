//! Live48 tree lane (pass3): Horizon's own
//! `TreeFeature` placer, reached through the
//! configured-feature dispatcher.
//!
//! Caller chain on disk (grep-verified 2026-12-16,
//! no cargo in this lane): `worldgen.rs` `Gen::tree`
//! (decorate loop, spacing reserved only on `placed`)
//! -> `features::horizon_tree_stamp_cells`
//! -> `live48::tree::stamp_tree` here
//! -> `features::horizon_tree_feature_json` (preset
//! JSON per kind, repaired below) ->
//! `features::horizon_configured_feature_cells`
//! -> horizon-world's public configured-feature
//! dispatcher -> Horizon's `TreeFeature::place`.
//! The local worldgen trunk/foliage placer is deleted;
//! placement policy (attempts/density/spacing/slope/
//! soil/2x2 support, `tree_kinds`) stays worldgen's,
//! terrain reads are its heightfield snapshot
//! (exact top, stone below, air above, overlay real).
//! Mounted/called is NOT phone-verified: no live,
//! vanilla-identical or BDS-parity claim until compile
//! + supervisor + EXBY phone test + BDS diff.
//!
//! Pass3 fix — `rooted_dirt`: azalea below-trunk and
//! mega spruce/pine alter-ground presets emit Java
//! `rooted_dirt`; this file mapped it to
//! `minecraft:rooted_dirt`, which is not a Bedrock id
//! (registry has no such block), so worldgen's
//! runtime fallback stamped stone instead. Bedrock's
//! id is `minecraft:dirt_with_roots` (crafting.rs
//! Java->Bedrock table, inventory block list,
//! root_system.rs header). `bedrock_name` now maps
//! there; tests pin the rename and forbid stamping
//! the Java id. The features.rs header/doc still say
//! `minecraft:rooted_dirt` — that file is another
//! lane's; flagging, not editing it here.
//!
//! Pass4 verify: the rename held, but no test
//! positively stamped it — azalea's below-trunk rule
//! excludes grass/dirt, so the flat-grass fixture
//! never emits `rooted_dirt`, and the mega
//! alter-ground share was only checked negatively.
//! A podzol-top azalea fixture now forces the
//! provider and pins `minecraft:dirt_with_roots` at
//! the below-trunk cell; mega spruce across seeds
//! must stamp it too. Still not compile/phone
//! verified in this lane (no cargo).
//!
//! Pass5 caller hardening: kind must match
//! `TREE_KINDS` exactly (no trim/case folding, so a
//! caller typo is `None`, never a silently different
//! tree) and origin must leave arithmetic headroom;
//! both reject before any RNG draw, terrain read or
//! stamp. A placed outcome is fully prepared before
//! the stamp closure runs: duplicate positions keep
//! the last cell, property keys are deduplicated
//! after the Bedrock rename (last value wins, empty
//! key/value dropped), and a corrupt outcome (cell
//! implausibly far from origin, runaway cell/property
//! count) is an atomic `Err` — nothing stamped, so
//! worldgen reserves no spacing for it. `placed`
//! now also requires at least one stamped cell: a
//! Horizon success whose cells are all air/unknown
//! stamps nothing visible and must not block spacing
//! or report success to the caller.
//!
//! Pass6 fix — the 2 failing tests
//! (`every_kind_decodes_and_maps`,
//! `rooted_dirt_stamps_as_dirt_with_roots`, full-run
//! log 2026-12-15): both died at `spruce_big:
//! expected ',' or '}' at line 1 column 1080`. Root
//! cause is in the features.rs preset JSON, not the
//! placer: the mega spruce/pine `alter_ground`
//! decorator is missing its closing `}` (11 opens,
//! 10 closes), and the pale-oak
//! `horizon:pale_moss_patch` object is missing its
//! closing `}` at the end of the JSON (the next
//! failure `every_kind` would hit). This lane owns
//! only this file, so `stamp_tree` now takes the
//! preset JSON from `horizon_tree_feature_json`,
//! applies the two exact-segment repairs in
//! `repaired_tree_json`, and hands it to the same
//! configured-feature dispatcher
//! `horizon_tree_cells` used. Repairs are exact
//! match only: once the features lane fixes the
//! preset source they become no-ops, and any other
//! preset change surfaces as a decode `Err`, never
//! a silent rewrite. Flagging for that lane: add
//! the two `}` in features.rs, then this repair
//! (and its tests' malformed fixtures) can go.
//! Still no cargo in this lane: compile/test/phone
//! verification is the supervisor's gate.
//!
//!
//! Pass7 caller audit (grep, 2026-12-16, no cargo):
//! production decoration IS wired — worldgen decorate
//! loop -> `Gen::tree` (worldgen.rs:5755) ->
//! `features::horizon_tree_stamp_cells`
//! (features.rs:5036) -> `stamp_tree` here; spacing
//! reserved only on `placed`, `skipped_unknown` logged.
//! Gaps found, all outside this file: (1) sapling/
//! bonemeal growth is NOT wired — server.rs
//! `grow_tree_at` (25719; callers bonemeal 20356 and
//! `Effect::GrowTree` 25377) is still a hand-rolled
//! oak-shaped stamper for every species, and its
//! GrowTree arm remaps azalea -> oak_sapling and
//! propagule -> invented mangrove_sapling (20343),
//! losing azalea/mangrove identity. This file now
//! provides the missing entry (`stamp_sapling_tree` /
//! `sapling_tree_kind`, Horizon `TreeGrower` table
//! from crates/horizon-world/src/level/growth.rs
//! GROWERS) so the server lane's swap is: delete the
//! remap + stamper body, keep plugin events, supply
//! 2x2-square existence, near-flowers (flower within
//! dx/dz<=2, dy<=1), a short-name world reader and a
//! broadcast stamp closure; sapling removal/restore
//! stays the caller's (nothing stamps unless placed,
//! so a rejected grow leaves saplings untouched).
//! (2) `azalea` kind has no worldgen caller
//! (`tree_kinds` never lists it) — reachable only via
//! the sapling entry above once wired. (3) features.rs
//! `horizon_tree_cells`/`horizon_fallen_tree_cells`
//! still have zero external callers (fallen trees use
//! the adapted sampled placer in worldgen). (4)
//! worldgen's snapshot is radius 12, y-6..=y+32;
//! reads outside answer air, so root/canopy checks
//! beyond that box see air, not terrain (worldgen
//! lane). Preset gaps vs Horizon growers: jungle
//! sapling should be no-vine (preset has vine/cocoa
//! decorators), pale-oak bonemeal and cherry/fancy
//! bee variants have no preset — features lane.
//!
//! Pass8 caller-ready sapling entry: the server
//! lane's remaining blockers were mechanical, not
//! placement — its world reader answers owned
//! `minecraft:`-prefixed `String`s (this file's
//! `&'static str` reader cannot borrow them), and
//! 2x2-square / near-flowers detection plus
//! collect-then-broadcast (stamp closure needs
//! `&mut` server, reader needs `&` world) were left
//! to the caller. `collect_sapling_tree` now takes
//! the owned-name reader, caches each distinct read
//! once, canonicalises names via `java_short_name`
//! (Bedrock aliases reversed, unknown = stone, the
//! features.rs palette convention), detects the
//! square/flowers in Horizon `TreeGrower` order
//! (`sapling_growth_plan`, mega growers only), and
//! returns plan + stamp + collected Bedrock cells.
//! Server swap is then: delete the azalea/propagule
//! remap and the oak-shaped stamper body, call this,
//! on `placed` clear sapling cells not covered by a
//! stamped cell and broadcast the cells; on
//! `None`/`Err`/not-placed touch nothing. Still not
//! wired in server.rs (another lane) and not
//! compile/phone verified here (no cargo).
//!
//! Pass9 decorator-state fix: `bedrock_properties`
//! passed Java keys through (`facing`, `flower_amount`,
//! vine side booleans, propagule `stage`/`hanging=true`,
//! snow `layers`, pale-carpet sides), which
//! `registry::find_state` ignores or mismatches, so
//! production decoration stamped those cells at their
//! Bedrock default state (vine bits 0, cocoa/petals/
//! bee-nest facing default, propagule stage default).
//! Conversion now mirrors registry.rs
//! `horizon_block_state_to_bedrock` for every block the
//! presets emit. Sapling entries also mirror Horizon
//! `removeSapling`: placement reads the sapling cells
//! as air (fluid legacy block; waterlogged state is not
//! in the name reader, so a waterlogged propagule cell
//! reads air, not water — caller-visible limit), and
//! the caller must have verified the sapling is really
//! at `pos` before calling. Still zero production
//! callers for the sapling entry (server oak blob
//! stands); integrator patch in the lane report.
//!
//! Pass10 re-audit (grep, 2026-12-16, no cargo):
//! production chain unchanged and exact —
//! worldgen.rs `Gen::tree` :8348 ->
//! features.rs `horizon_tree_stamp_cells` :7665 ->
//! `stamp_tree` here :7672 (features call site);
//! sapling entry still has ZERO production callers:
//! server.rs `grow_tree_at` :29121 (callers :23286
//! bonemeal GrowTree, :28782 Effect::GrowTree) is
//! still the oak-shaped stamper with the azalea->
//! oak_sapling / propagule->mangrove_sapling remap,
//! so this file is NOT fully live. Integrator swap
//! (server lane, exact): in the GrowTree arm delete
//! the remap, pass `clicked` through; replace the
//! `grow_tree_at` body after the structure_grow
//! before-event with `collect_sapling_tree(sapling,
//! pos, &mut LegacyRandom::new(..seed..), |x,y,z|
//! Some(self.world.block_name(x,y,z,dim)))`, on
//! `Some(Ok((plan, stamp, cells)))` with
//! `stamp.placed` clear `plan.sapling_cells()` not
//! covered by a cell (air broadcast), broadcast each
//! cell via `set_block_broadcast` with
//! `registry().runtime_id(name, &props-as-StateValue)`,
//! `notify_block_changed`, fire the after-event;
//! `None`/`Err`/not-placed touch nothing (log Err).
//! Fix here: cherry near-flowers now draws — Horizon
//! GROWERS cherry flower_trees is cherry_bees_005
//! (growth.rs:239), so `WeightedList.getRandom`
//! consumes a draw; the empty flower list skipped
//! it and desynced the stream. No bee preset exists,
//! so the flower list is `[("cherry", 1)]`: same
//! kind, Horizon's draw count. Counterpart gap
//! noted, not invented: GROWERS also has `poplar`
//! (growth.rs:257, red/orange/yellow poplar) — no
//! Bedrock poplar block, no features preset, no
//! worldgen kind, so `poplar_sapling` stays unknown
//! here (test-pinned, draws nothing) until the
//! registry/preset lanes add it. Chorus duplicate
//! check: none in this file (no chorus code); the
//! chorus feature lives in features.rs
//! `horizon_chorus_cells_in` :6314 with dimensions.rs
//! `chorus_tree` :4727 as its live caller, while the
//! overworld wrapper `horizon_chorus_cells` :6332 is
//! callerless outside features tests — that wrapper
//! is the duplicate to delete/merge in its lane, not
//! a second chorus path here. Still no compile/
//! phone/BDS proof in this lane; not fully live.
//!
//! Pass11 sapling wiring (G6): the server lane swap
//! landed — `grow_tree_at` in server.rs now calls
//! `collect_sapling_tree` (plugin before/after events
//! kept, sapling cells cleared only on `placed`,
//! cells broadcast with strict Bedrock runtimes) and
//! the bonemeal GrowTree arm passes species identity
//! through (azalea/propagule remap and the oak-shaped
//! stamper body deleted). Sapling entry now has a
//! production caller; still no compile/phone/BDS
//! proof in this lane (no cargo) — TEST + supervisor
//! + EXBY phone test owed. Remaining named gaps:
//! jungle sapling vine/cocoa decorators vs Horizon
//! no-vine, pale-oak bonemeal / cherry+fancy bee
//! presets absent, fallen-tree wrapper callerless in
//! features.rs, worldgen snapshot radius 12 box.
//!
//! Pass12 state-range fix: `bedrock_properties`
//! converted out-of-range numeric decorator states
//! instead of dropping them (`flower_amount=5` ->
//! `growth=4`, snow `layers=9` -> `height=8`, any
//! propagule `stage` string passed through), past
//! the Bedrock state ranges registry.rs enforces
//! (flower_amount 1..=4, layers 1..=8, stage 0..=4)
//! and against this file's drop-never-guess rule.
//! Those three conversions now range-check (stage
//! also canonicalises); boundary values still stamp.
//!
//! Pass13 audit fix: (1) `java_short_name` read
//! palette `replaceable_by_trees` members
//! `cave_vines`/`cave_vines_plant` (and their Bedrock
//! berry aliases) plus palette log-tag members
//! `crimson_hyphae`/`warped_hyphae`/
//! `stripped_crimson_stem`/`stripped_warped_stem`/
//! `mushroom_stem` as stone, so a sapling-grown tree
//! could not overwrite cave vines and leaves beside
//! hyphae lost their decay prevention; they now
//! canonicalise to the dispatcher names features.rs
//! binds. (2) `bedrock_properties` stamped Java
//! pale-moss-carpet side `low` unchanged, but
//! Bedrock `pale_moss_carpet_side_*` spells it
//! `short`, so low sides fell back to the default
//! `none`; it now converts `low` -> `short`.
//! (3) It also passed invalid enum/boolean decorator
//! values through (`axis=w`, `hanging=yes`, carpet
//! side `medium`, cocoa `age=9`, creaking state
//! garbage, vine side non-boolean counted as false)
//! against the same drop-never-guess rule; those now
//! drop, valid boundary values still stamp.
//!
//! Stamp semantics: only a `placed == true` outcome is
//! stamped, final cell per position (last write wins),
//! so a rejected tree leaves no partial roots/decorators
//! floating in the overlay and `placed` alone drives
//! worldgen's spacing reservation, as the local
//! placer's bool did. Air writes are skipped (overlay
//! has no air-clearing stamp; Horizon only writes air
//! where a decorator cleared a replaceable cell).
//! Names come back Bedrock-ready (`minecraft:`-prefixed,
//! `flowering_azalea_leaves` -> `azalea_leaves_flowered`,
//! `rooted_dirt` -> `dirt_with_roots`) and properties
//! Bedrock-ready (`axis` -> `pillar_axis`, decorator
//! states converted per `bedrock_properties`; Java-only
//! leaf `distance`/`persistent`/`waterlogged` dropped —
//! Bedrock leaves stamp with default states, as the
//! local placer did; Horizon's leaf-distance update
//! still ran inside placement and shaped which leaves
//! exist). Unknown output names are counted in
//! `skipped_unknown`, never stamped as stone.

use crate::features::{
    horizon_configured_feature_cells,
    horizon_tree_feature_json, HorizonPlacedCell,
    LegacyRandom,
};
#[cfg(all(test, feature = "g6-tests"))]
use crate::features::LegacyRandomExt;
use std::collections::BTreeMap;

/// Runaway-outcome cap: the largest preset (mega
/// jungle/spruce canopy + decorators) stamps a few
/// thousand final cells; beyond this the outcome is
/// corrupt and rejected atomically, not stamped.
pub(crate) const MAX_TREE_CELLS: usize = 8192;
/// Horizontal reach a stamped cell may have from the
/// trunk base (canopy/root/alter-ground extents are
/// well inside this; worldgen's snapshot radius is
/// 12). Farther = corrupt outcome, atomic `Err`.
const MAX_REACH_XZ: i32 = 32;
/// Vertical reach below/above the trunk base
/// (mangrove roots / tallest mega trunk + canopy).
const MAX_REACH_DOWN: i32 = 16;
const MAX_REACH_UP: i32 = 64;
/// Properties per cell cap (legit cells carry <= 6).
const MAX_PROPERTIES: usize = 16;
/// Origin must leave this much i32 headroom so
/// Horizon/snapshot offset arithmetic cannot wrap.
const ORIGIN_LIMIT: i32 = i32::MAX - 64;

/// Every kind `features::horizon_tree_feature_json`
/// accepts (its preset table). Worldgen's
/// `tree_kinds` lists must stay a subset; the test
/// below pins that each of these at least decodes
/// through the dispatcher.
pub(crate) const TREE_KINDS: &[&str] = &[
    "oak", "oak_fancy", "oak_beehive", "oak_swamp",
    "birch", "birch_beehive", "birch_tall", "spruce",
    "pine", "spruce_big", "pine_big", "jungle",
    "jungle_big", "jungle_bush", "acacia", "dark_oak",
    "pale_oak", "cherry", "mangrove", "mangrove_tall",
    "azalea",
];

/// Result of one `stamp_tree` call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeStamp {
    /// Horizon placement success AND at least one
    /// cell actually stamped. Only then were cells
    /// stamped; drives spacing reservation.
    pub placed: bool,
    /// Cells handed to the stamp closure.
    pub stamped: usize,
    /// Final cells dropped because their short name has
    /// no Bedrock mapping in `bedrock_name` (a preset/
    /// palette addition this table has not caught up
    /// with). Must stay 0 for `TREE_KINDS`; tests pin
    /// the common kinds, wiring should log if nonzero.
    pub skipped_unknown: usize,
}

/// Bedrock `minecraft:` name for a Horizon tree output
/// short name, or `None` if unmapped. Covers every
/// block the 21 presets can emit: trunk/foliage
/// providers, below-trunk and alter-ground soils,
/// root placer, and decorators (beehive, cocoa, trunk/
/// leave vines, place-on-ground petals, pale moss,
/// attached propagules).
pub(crate) fn bedrock_name(short: &str) -> Option<&'static str> {
    Some(match short {
        "oak_log" => "minecraft:oak_log",
        "birch_log" => "minecraft:birch_log",
        "spruce_log" => "minecraft:spruce_log",
        "jungle_log" => "minecraft:jungle_log",
        "acacia_log" => "minecraft:acacia_log",
        "dark_oak_log" => "minecraft:dark_oak_log",
        "pale_oak_log" => "minecraft:pale_oak_log",
        "cherry_log" => "minecraft:cherry_log",
        "mangrove_log" => "minecraft:mangrove_log",
        "oak_leaves" => "minecraft:oak_leaves",
        "birch_leaves" => "minecraft:birch_leaves",
        "spruce_leaves" => "minecraft:spruce_leaves",
        "jungle_leaves" => "minecraft:jungle_leaves",
        "acacia_leaves" => "minecraft:acacia_leaves",
        "dark_oak_leaves" => "minecraft:dark_oak_leaves",
        "pale_oak_leaves" => "minecraft:pale_oak_leaves",
        "cherry_leaves" => "minecraft:cherry_leaves",
        "mangrove_leaves" => "minecraft:mangrove_leaves",
        "azalea_leaves" => "minecraft:azalea_leaves",
        // Java name; Bedrock registry spelling.
        "flowering_azalea_leaves" =>
            "minecraft:azalea_leaves_flowered",
        "dirt" => "minecraft:dirt",
        "grass_block" => "minecraft:grass_block",
        "podzol" => "minecraft:podzol",
        "coarse_dirt" => "minecraft:coarse_dirt",
        // Java name; Bedrock id (see header).
        "rooted_dirt" => "minecraft:dirt_with_roots",
        "mycelium" => "minecraft:mycelium",
        "moss_block" => "minecraft:moss_block",
        "mud" => "minecraft:mud",
        "mangrove_roots" => "minecraft:mangrove_roots",
        "muddy_mangrove_roots" =>
            "minecraft:muddy_mangrove_roots",
        "moss_carpet" => "minecraft:moss_carpet",
        "pale_moss_block" => "minecraft:pale_moss_block",
        "pale_moss_carpet" => "minecraft:pale_moss_carpet",
        "pale_hanging_moss" =>
            "minecraft:pale_hanging_moss",
        "creaking_heart" => "minecraft:creaking_heart",
        "bee_nest" => "minecraft:bee_nest",
        "cocoa" => "minecraft:cocoa",
        "vine" => "minecraft:vine",
        "pink_petals" => "minecraft:pink_petals",
        "mangrove_propagule" =>
            "minecraft:mangrove_propagule",
        "snow" | "snow_layer" => "minecraft:snow_layer",
        _ => return None,
    })
}

/// Static spellings for small integer state values.
const INT_STR: &[&str] = &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "10", "11", "12", "13", "14", "15",
];

fn int_str(value: i64) -> Option<&'static str> {
    usize::try_from(value).ok()
        .and_then(|i| INT_STR.get(i).copied())
}

fn opposite(facing: &str) -> &str {
    match facing {
        "north" => "south",
        "south" => "north",
        "east" => "west",
        "west" => "east",
        other => other,
    }
}

/// Bedrock-ready properties for one cell of Java short
/// name `short`, mirroring registry.rs
/// `horizon_block_state_to_bedrock` for the blocks the
/// presets emit (header, pass9): `axis` ->
/// `pillar_axis`; leaf `distance`/`persistent`/
/// `waterlogged` dropped (no Bedrock leaf state in
/// default-state stamping); vine side booleans ->
/// `vine_direction_bits` (north 1, east 2, south 4,
/// west 8); cocoa `facing` -> `direction` of the
/// opposite face (Java facing points at the trunk,
/// Bedrock direction is the log face); other `facing`
/// (bee nest, pink petals) -> the registry superset
/// (`minecraft:cardinal_direction`, `direction`,
/// `weirdo_direction`, `facing_direction`,
/// `minecraft:facing_direction`, `minecraft:block_face`
/// — `find_state` ignores keys the block lacks, so the
/// superset lands on whichever key it carries);
/// `flower_amount` -> `growth` - 1; propagule `stage`
/// -> `propagule_stage`, its `age` dropped; snow
/// `layers` -> `height` - 1 + `covered_bit` 0; pale
/// moss carpet sides -> `pale_moss_carpet_side_*`
/// (`bottom` has no Bedrock key in the registry map,
/// dropped, side `low` -> Bedrock `short`); boolean
/// `hanging`/`tip`/`natural` -> integer 0/1; cocoa
/// `age` range-checked, `creaking_heart_state`
/// enum-checked. Anything else passes through.
/// Duplicate keys after conversion keep the last
/// value (first key position); empty key/value and
/// unconvertible values are dropped, never guessed.
fn bedrock_properties(
    short: &str,
    properties: &[(&'static str, &'static str)],
) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> =
        Vec::new();
    let mut push = |out: &mut Vec<(&'static str,
                                   &'static str)>,
                    key: &'static str,
                    value: &'static str| {
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => out.push((key, value)),
        }
    };
    let mut vine_bits: i64 = 0;
    let mut vine_seen = false;
    for &(key, value) in properties {
        if key.is_empty() || value.is_empty() {
            continue;
        }
        match (short, key) {
            (_, "distance" | "persistent"
                | "waterlogged") => {}
            (_, "axis" | "pillar_axis") => {
                // Only x/y/z are Bedrock pillar states;
                // anything else drops, never guesses.
                if matches!(value, "x" | "y" | "z") {
                    push(&mut out, "pillar_axis", value);
                }
            }
            ("vine", "north" | "east" | "south"
                | "west" | "up") => {
                // Non-boolean sides are corrupt, not
                // false: ignore them entirely (no bit,
                // and no bits key if none were valid).
                if matches!(value, "true" | "false") {
                    vine_seen = true;
                    if value == "true" {
                        vine_bits |= match key {
                            "north" => 1,
                            "east" => 2,
                            "south" => 4,
                            "west" => 8,
                            _ => 0,
                        };
                    }
                }
            }
            ("cocoa", "age") => {
                // Java/Bedrock range 0..=2; canonicalise.
                if let Some(age) = value.parse::<i64>()
                    .ok().filter(|n| (0..=2).contains(n))
                    .and_then(int_str)
                {
                    push(&mut out, "age", age);
                }
            }
            ("cocoa", "facing") => {
                let direction = match opposite(value) {
                    "south" => Some("0"),
                    "west" => Some("1"),
                    "north" => Some("2"),
                    "east" => Some("3"),
                    _ => None,
                };
                if let Some(direction) = direction {
                    push(&mut out, "direction", direction);
                }
            }
            (_, "facing") => {
                let (direction, weirdo, face) =
                    match value {
                        "south" => ("0", "2", "3"),
                        "west" => ("1", "1", "4"),
                        "north" => ("2", "3", "2"),
                        "east" => ("3", "0", "5"),
                        "down" => ("", "", "0"),
                        "up" => ("", "", "1"),
                        _ => continue,
                    };
                if !direction.is_empty() {
                    push(&mut out,
                         "minecraft:cardinal_direction",
                         value);
                    push(&mut out, "direction", direction);
                    push(&mut out, "weirdo_direction",
                         weirdo);
                }
                push(&mut out, "facing_direction", face);
                push(&mut out, "minecraft:facing_direction",
                     value);
                push(&mut out, "minecraft:block_face",
                     value);
            }
            ("pink_petals", "flower_amount") => {
                // Java range 1..=4 (registry.rs);
                // beyond it growth would exceed the
                // Bedrock 0..=3 state — drop, not guess.
                if let Some(growth) = value.parse::<i64>()
                    .ok().filter(|n| (1..=4).contains(n))
                    .and_then(|n| int_str(n - 1))
                {
                    push(&mut out, "growth", growth);
                }
            }
            ("mangrove_propagule", "stage") => {
                // Java/Bedrock range 0..=4 (registry.rs);
                // canonicalise, drop anything else.
                if let Some(stage) = value.parse::<i64>()
                    .ok().filter(|n| (0..=4).contains(n))
                    .and_then(int_str)
                {
                    push(&mut out, "propagule_stage", stage);
                }
            }
            ("mangrove_propagule", "age") => {}
            ("snow" | "snow_layer", "layers") => {
                // Java range 1..=8 (registry.rs);
                // beyond it height would exceed the
                // Bedrock 0..=7 state — drop, not guess.
                if let Some(height) = value.parse::<i64>()
                    .ok().filter(|n| (1..=8).contains(n))
                    .and_then(|n| int_str(n - 1))
                {
                    push(&mut out, "height", height);
                    push(&mut out, "covered_bit", "0");
                    // Kept for worldgen's stamp path,
                    // whose block_pile conversion reads
                    // Java `layers` off the stamped cell
                    // and would reset height to 0 without
                    // it; `find_state` ignores it.
                    push(&mut out, "layers", value);
                }
            }
            ("pale_moss_carpet",
             "north" | "east" | "south" | "west") => {
                // Java side enum is none/low/tall, but
                // Bedrock `pale_moss_carpet_side_*`
                // spells the middle value `short`
                // (registry.rs horizon->bedrock map);
                // passing `low` through stamped the
                // default `none` side. Convert, and
                // drop anything outside the Java enum.
                let value = match value {
                    "none" => "none",
                    "low" => "short",
                    "tall" => "tall",
                    _ => continue,
                };
                let key = match key {
                    "north" =>
                        "pale_moss_carpet_side_north",
                    "east" =>
                        "pale_moss_carpet_side_east",
                    "south" =>
                        "pale_moss_carpet_side_south",
                    _ => "pale_moss_carpet_side_west",
                };
                push(&mut out, key, value);
            }
            ("pale_moss_carpet", "bottom") => {}
            ("creaking_heart", "creaking_heart_state") => {
                // Java/Bedrock enum (registry.rs);
                // any other value drops.
                if matches!(value, "uprooted" | "dormant"
                            | "awake") {
                    push(&mut out, key, value);
                }
            }
            (_, "hanging" | "tip" | "natural") => {
                match value {
                    "true" => push(&mut out, key, "1"),
                    "false" => push(&mut out, key, "0"),
                    _ => {}
                }
            }
            _ => push(&mut out, key, value),
        }
    }
    if vine_seen {
        if let Some(bits) = int_str(vine_bits) {
            push(&mut out, "vine_direction_bits", bits);
        }
    }
    out
}

/// One collected stamp cell: position, Bedrock
/// `minecraft:` name, Bedrock-ready properties.
pub type TreeCell = (
    (i32, i32, i32),
    &'static str,
    Vec<(&'static str, &'static str)>,
);

type PreparedCell = TreeCell;

/// Validate and map a Horizon outcome into stampable
/// cells WITHOUT stamping: rejected outcomes prepare
/// to nothing (their partial writes are ignored,
/// however corrupt), placed outcomes are deduplicated
/// last-write-wins in position order, air skipped,
/// unknown names counted, and any stamped cell out
/// of reach or runaway count is an atomic `Err`.
fn prepare_stamp(
    origin: (i32, i32, i32),
    placed: bool,
    cells: Vec<HorizonPlacedCell>,
) -> Result<(TreeStamp, Vec<PreparedCell>), String> {
    if !placed {
        return Ok((TreeStamp::default(), Vec::new()));
    }
    if cells.len() > MAX_TREE_CELLS {
        return Err(format!(
            "tree outcome has {} cells (max {MAX_TREE_CELLS})",
            cells.len()));
    }
    let mut by_pos: BTreeMap<
        (i32, i32, i32), HorizonPlacedCell> =
        BTreeMap::new();
    for cell in cells {
        by_pos.insert(cell.pos, cell);
    }
    let mut result = TreeStamp::default();
    let mut prepared = Vec::new();
    for cell in by_pos.into_values() {
        if cell.name == "air" {
            continue;
        }
        let Some(name) = bedrock_name(cell.name) else {
            result.skipped_unknown += 1;
            continue;
        };
        let (dx, dy, dz) = (
            cell.pos.0.checked_sub(origin.0),
            cell.pos.1.checked_sub(origin.1),
            cell.pos.2.checked_sub(origin.2),
        );
        let in_reach = matches!(dx,
                Some(d) if (-MAX_REACH_XZ..=MAX_REACH_XZ)
                    .contains(&d))
            && matches!(dz,
                Some(d) if (-MAX_REACH_XZ..=MAX_REACH_XZ)
                    .contains(&d))
            && matches!(dy,
                Some(d) if (-MAX_REACH_DOWN..=MAX_REACH_UP)
                    .contains(&d));
        if !in_reach {
            return Err(format!(
                "tree cell {:?} out of reach of origin {origin:?}", cell.pos));
        }
        if cell.properties.len() > MAX_PROPERTIES {
            return Err(format!(
                "tree cell {:?} has {} properties (max {MAX_PROPERTIES})",
                cell.pos, cell.properties.len()));
        }
        prepared.push((
            cell.pos, name,
            bedrock_properties(cell.name,
                               &cell.properties),
        ));
    }
    result.stamped = prepared.len();
    result.placed = !prepared.is_empty();
    Ok((result, prepared))
}

/// Exact malformed tail of the mega spruce/pine
/// `alter_ground` decorator in the features.rs
/// preset: entries `]`, then `}`, rule `}`, rules
/// `]`, provider `}`, then the decorators array
/// closes — the decorator object's own `}` is
/// missing (header, pass6).
const ALTER_GROUND_MALFORMED: &str =
    "\"weight\":1}]}}]}],\"ignore_vines\"";
/// Same tail with the decorator closed before the
/// decorators array.
const ALTER_GROUND_FIXED: &str =
    "\"weight\":1}]}}]}}],\"ignore_vines\"";
/// Exact malformed end of the pale-oak preset: the
/// `horizon:pale_moss_patch` object is never closed,
/// so the outer `}` closes it and the tree object
/// is left open.
const PALE_PATCH_MALFORMED_SUFFIX: &str =
    "\"placement\":[]}}}";
/// Same end with the patch object closed before the
/// tree object.
const PALE_PATCH_FIXED_SUFFIX: &str =
    "\"placement\":[]}}}}";

/// Preset JSON with the two known missing-`}`
/// defects repaired (header, pass6). Exact segment
/// match only, scoped to the kinds whose presets
/// carry them: already-fixed upstream JSON and
/// every other kind pass through byte-identical,
/// and a differently-shaped preset is left for the
/// dispatcher to reject, never guessed at.
fn repaired_tree_json(kind: &str, json: String) -> String {
    match kind {
        "spruce_big" | "pine_big" => json.replacen(
            ALTER_GROUND_MALFORMED, ALTER_GROUND_FIXED, 1),
        "pale_oak" => match json
            .strip_suffix(PALE_PATCH_MALFORMED_SUFFIX)
        {
            Some(head) => {
                format!("{head}{PALE_PATCH_FIXED_SUFFIX}")
            }
            None => json,
        },
        _ => json,
    }
}

/// Place one tree of `kind` at `origin` (trunk base,
/// ground + 1) with Horizon's `TreeFeature` via the
/// configured-feature dispatcher, stamping final cells
/// through `stamp(pos, bedrock_name, properties)`.
///
/// `block(x, y, z)` answers the current short block
/// name (`None` = air) for terrain + overlay, exactly
/// as the dispatcher requires: support, clipping
/// and decorator checks read it, so it must answer
/// terrain, not just an overlay. `None` return =
/// kind not exactly in `TREE_KINDS` (no RNG drawn,
/// no terrain read); `Err` = origin without i32
/// headroom (likewise untouched), Horizon's decode/
/// execution error, or a corrupt outcome rejected by
/// `prepare_stamp` — in every `Err` case nothing is
/// stamped, so the caller reserves no spacing.
pub fn stamp_tree(
    kind: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    mut stamp: impl FnMut(
        (i32, i32, i32),
        &'static str,
        &[(&'static str, &'static str)],
    ),
) -> Option<Result<TreeStamp, String>> {
    if !TREE_KINDS.contains(&kind) {
        return None;
    }
    if ![origin.0, origin.1, origin.2].iter().all(
        |c| (-ORIGIN_LIMIT..=ORIGIN_LIMIT).contains(c))
    {
        return Some(Err(format!(
            "tree origin {origin:?} lacks i32 headroom")));
    }
    // Preset JSON from features, exact-segment repair
    // for its two missing-`}` defects (header, pass6),
    // then the same dispatcher `horizon_tree_cells`
    // fed. `None` here = preset table drifted from
    // `TREE_KINDS`; surface it as unknown kind, with
    // no RNG drawn and nothing stamped.
    let json = repaired_tree_json(
        kind, horizon_tree_feature_json(kind)?);
    let outcome = match horizon_configured_feature_cells(
        &json, origin, rng, block) {
        Ok(outcome) => outcome,
        Err(err) => return Some(Err(err)),
    };
    // Fully prepare before stamping: a corrupt
    // outcome errors atomically, never half-stamped.
    let (result, prepared) = match prepare_stamp(
        origin, outcome.placed, outcome.final_cells()) {
        Ok(pair) => pair,
        Err(err) => return Some(Err(err)),
    };
    for (pos, name, props) in &prepared {
        stamp(*pos, name, props);
    }
    Some(Ok(result))
}


/// Sapling species choice is owned by horizon-world's
/// `level::growth` Bedrock boundary (Horizon `TreeGrower`
/// table + weighted draw order); this file only stamps
/// the chosen preset kind. `None` = unknown sapling
/// (no draw) or a lone dark/pale oak (mega drawn, no
/// growth).
pub(crate) fn sapling_tree_kind(
    sapling: &str,
    two_by_two: bool,
    near_flowers: bool,
    rng: &mut LegacyRandom,
) -> Option<&'static str> {
    horizon_world::level::bedrock_sapling_tree_kind(
        sapling, two_by_two, near_flowers, rng)
}


/// Grow one sapling through Horizon's `TreeFeature`:
/// `sapling_tree_kind` + `stamp_tree`. `origin` is
/// the sapling cell, or for a 2x2 square its minimum
/// corner (Horizon places at `pos + (dx, 0, dz)`,
/// dx/dz in {0, -1}). The caller owns sapling
/// removal (only on `placed`; a rejected grow stamps
/// nothing and the saplings stay), plugin events and
/// broadcasting stamped cells. `block` must answer
/// short names for the live world; the sapling cells
/// themselves are read as air, mirroring Horizon
/// `removeSapling` before placement (header, pass9),
/// so the caller must have verified the sapling (and
/// square) really is there. `None` = unknown sapling
/// or lone dark/pale oak, nothing drawn beyond
/// Horizon's mega draw / nothing stamped.
#[cfg(all(test, feature = "g6-tests"))]
pub fn stamp_sapling_tree(
    sapling: &str,
    two_by_two: bool,
    near_flowers: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    stamp: impl FnMut(
        (i32, i32, i32),
        &'static str,
        &[(&'static str, &'static str)],
    ),
) -> Option<Result<TreeStamp, String>> {
    let kind = sapling_tree_kind(
        sapling, two_by_two, near_flowers, rng)?;
    // Square removal only when a mega kind was drawn
    // (Horizon removes the square on the mega path,
    // the single sapling otherwise).
    let mega = two_by_two
        && horizon_world::level::bedrock_sapling_is_mega_kind(
            sapling, kind);
    let removed = |x: i32, y: i32, z: i32| {
        let in_square = mega
            && (origin.0..=origin.0 + 1).contains(&x)
            && (origin.2..=origin.2 + 1).contains(&z);
        if y == origin.1
            && ((x, z) == (origin.0, origin.2)
                || in_square)
        {
            None
        } else {
            block(x, y, z)
        }
    };
    stamp_tree(kind, origin, rng, removed, stamp)
}

/// Canonical short name the dispatcher reads for a
/// caller world block name (short or
/// `minecraft:`-prefixed, Bedrock or Java spelling):
/// `None` = air, Bedrock aliases reversed
/// (`dirt_with_roots` -> `rooted_dirt`,
/// `azalea_leaves_flowered` ->
/// `flowering_azalea_leaves`, `grass_path` ->
/// `dirt_path`, `deadbush` -> `dead_bush`, ...),
/// every name whose identity placement checks
/// (soils, logs/leaves, saplings, replaceable
/// plants, fluids, decorator targets) kept exact,
/// and anything else `Some("stone")` — a
/// conservative obstacle, the features.rs palette
/// convention, so an unlisted player block is
/// never overwritten by a growing tree. This is
/// what lets an owned-`String` world reader (the
/// server's `block_name`) feed the dispatcher's
/// `&'static str` reader without leaking.
pub(crate) fn java_short_name(name: &str) -> Option<&'static str> {
    let short = name.strip_prefix("minecraft:")
        .unwrap_or(name);
    Some(match short {
        "air" | "cave_air" | "void_air" => return None,
        "dirt_with_roots" => "rooted_dirt",
        "azalea_leaves_flowered" =>
            "flowering_azalea_leaves",
        "grass_path" => "dirt_path",
        "deadbush" => "dead_bush",
        "grass" | "tallgrass" => "short_grass",
        "snow" => "snow_layer",
        "flowing_water" => "water",
        "flowing_lava" => "lava",
        "waterlily" => "lily_pad",
        "reeds" => "sugar_cane",
        // Bedrock berry aliases (features.rs palette
        // conversion); the Java head/body pair is
        // replaceable_by_trees, stone would block it.
        "cave_vines_head_with_berries" => "cave_vines",
        "cave_vines_body_with_berries" =>
            "cave_vines_plant",
        // Soils / support / alter-ground targets.
        "dirt" => "dirt",
        "grass_block" => "grass_block",
        "podzol" => "podzol",
        "coarse_dirt" => "coarse_dirt",
        "rooted_dirt" => "rooted_dirt",
        "mycelium" => "mycelium",
        "moss_block" => "moss_block",
        "pale_moss_block" => "pale_moss_block",
        "mud" => "mud",
        "muddy_mangrove_roots" => "muddy_mangrove_roots",
        "mangrove_roots" => "mangrove_roots",
        "farmland" => "farmland",
        "dirt_path" => "dirt_path",
        "sand" => "sand",
        "red_sand" => "red_sand",
        "gravel" => "gravel",
        "clay" => "clay",
        "snow_block" => "snow_block",
        "powder_snow" => "powder_snow",
        "ice" => "ice",
        "packed_ice" => "packed_ice",
        "blue_ice" => "blue_ice",
        // Logs / wood (leaf-decay prevention, cocoa).
        "oak_log" => "oak_log",
        "birch_log" => "birch_log",
        "spruce_log" => "spruce_log",
        "jungle_log" => "jungle_log",
        "acacia_log" => "acacia_log",
        "dark_oak_log" => "dark_oak_log",
        "pale_oak_log" => "pale_oak_log",
        "cherry_log" => "cherry_log",
        "mangrove_log" => "mangrove_log",
        "oak_wood" => "oak_wood",
        "birch_wood" => "birch_wood",
        "spruce_wood" => "spruce_wood",
        "jungle_wood" => "jungle_wood",
        "acacia_wood" => "acacia_wood",
        "dark_oak_wood" => "dark_oak_wood",
        "pale_oak_wood" => "pale_oak_wood",
        "cherry_wood" => "cherry_wood",
        "mangrove_wood" => "mangrove_wood",
        "stripped_oak_log" => "stripped_oak_log",
        "stripped_birch_log" => "stripped_birch_log",
        "stripped_spruce_log" => "stripped_spruce_log",
        "stripped_jungle_log" => "stripped_jungle_log",
        "stripped_acacia_log" => "stripped_acacia_log",
        "stripped_dark_oak_log" => "stripped_dark_oak_log",
        "stripped_pale_oak_log" => "stripped_pale_oak_log",
        "stripped_cherry_log" => "stripped_cherry_log",
        "stripped_mangrove_log" => "stripped_mangrove_log",
        "crimson_stem" => "crimson_stem",
        "warped_stem" => "warped_stem",
        // Palette logs / prevents_nearby_leaf_decay
        // members (features.rs veg_tags).
        "crimson_hyphae" => "crimson_hyphae",
        "warped_hyphae" => "warped_hyphae",
        "stripped_crimson_stem" =>
            "stripped_crimson_stem",
        "stripped_warped_stem" => "stripped_warped_stem",
        "mushroom_stem" => "mushroom_stem",
        "bamboo_block" => "bamboo_block",
        // Leaves (replaceable, decay checks).
        "oak_leaves" => "oak_leaves",
        "birch_leaves" => "birch_leaves",
        "spruce_leaves" => "spruce_leaves",
        "jungle_leaves" => "jungle_leaves",
        "acacia_leaves" => "acacia_leaves",
        "dark_oak_leaves" => "dark_oak_leaves",
        "pale_oak_leaves" => "pale_oak_leaves",
        "cherry_leaves" => "cherry_leaves",
        "mangrove_leaves" => "mangrove_leaves",
        "azalea_leaves" => "azalea_leaves",
        "flowering_azalea_leaves" =>
            "flowering_azalea_leaves",
        // Saplings / propagule / azalea bushes.
        "oak_sapling" => "oak_sapling",
        "birch_sapling" => "birch_sapling",
        "spruce_sapling" => "spruce_sapling",
        "jungle_sapling" => "jungle_sapling",
        "acacia_sapling" => "acacia_sapling",
        "dark_oak_sapling" => "dark_oak_sapling",
        "pale_oak_sapling" => "pale_oak_sapling",
        "cherry_sapling" => "cherry_sapling",
        "mangrove_propagule" => "mangrove_propagule",
        "azalea" => "azalea",
        "flowering_azalea" => "flowering_azalea",
        "bamboo" => "bamboo",
        // Flowers (near-flowers + replaceable).
        "dandelion" => "dandelion",
        "poppy" => "poppy",
        "blue_orchid" => "blue_orchid",
        "allium" => "allium",
        "azure_bluet" => "azure_bluet",
        "red_tulip" => "red_tulip",
        "orange_tulip" => "orange_tulip",
        "white_tulip" => "white_tulip",
        "pink_tulip" => "pink_tulip",
        "oxeye_daisy" => "oxeye_daisy",
        "cornflower" => "cornflower",
        "lily_of_the_valley" => "lily_of_the_valley",
        "wither_rose" => "wither_rose",
        "torchflower" => "torchflower",
        "pitcher_plant" => "pitcher_plant",
        "eyeblossom" => "eyeblossom",
        "closed_eyeblossom" => "closed_eyeblossom",
        "open_eyeblossom" => "open_eyeblossom",
        "wildflowers" => "wildflowers",
        "firefly_bush" => "firefly_bush",
        "cactus_flower" => "cactus_flower",
        "sunflower" => "sunflower",
        "lilac" => "lilac",
        "rose_bush" => "rose_bush",
        "peony" => "peony",
        // Replaceable ground cover / plants / fluids.
        "short_grass" => "short_grass",
        "tall_grass" => "tall_grass",
        "fern" => "fern",
        "large_fern" => "large_fern",
        "dead_bush" => "dead_bush",
        "bush" => "bush",
        "short_dry_grass" => "short_dry_grass",
        "tall_dry_grass" => "tall_dry_grass",
        "vine" => "vine",
        "cave_vines" => "cave_vines",
        "cave_vines_plant" => "cave_vines_plant",
        "glow_lichen" => "glow_lichen",
        "hanging_roots" => "hanging_roots",
        "pale_hanging_moss" => "pale_hanging_moss",
        "moss_carpet" => "moss_carpet",
        "pale_moss_carpet" => "pale_moss_carpet",
        "pink_petals" => "pink_petals",
        "leaf_litter" => "leaf_litter",
        "snow_layer" => "snow_layer",
        "water" => "water",
        "lava" => "lava",
        "seagrass" => "seagrass",
        "tall_seagrass" => "tall_seagrass",
        "kelp" => "kelp",
        "kelp_plant" => "kelp_plant",
        "lily_pad" => "lily_pad",
        "sugar_cane" => "sugar_cane",
        "cactus" => "cactus",
        "sweet_berry_bush" => "sweet_berry_bush",
        "brown_mushroom" => "brown_mushroom",
        "red_mushroom" => "red_mushroom",
        "small_dripleaf" => "small_dripleaf",
        "big_dripleaf" => "big_dripleaf",
        "big_dripleaf_stem" => "big_dripleaf_stem",
        "spore_blossom" => "spore_blossom",
        "sculk_vein" => "sculk_vein",
        "resin_clump" => "resin_clump",
        // Decorator targets already in the world.
        "cocoa" => "cocoa",
        "bee_nest" => "bee_nest",
        "beehive" => "beehive",
        "creaking_heart" => "creaking_heart",
        _ => "stone",
    })
}

/// `minecraft:flowers` members placement cares
/// about (small + tall flowers, flowering azalea),
/// canonical short names as `java_short_name`
/// answers them. Drives Horizon's `hasFlowers`.
const FLOWER_NAMES: &[&str] = &[
    "dandelion", "poppy", "blue_orchid", "allium",
    "azure_bluet", "red_tulip", "orange_tulip",
    "white_tulip", "pink_tulip", "oxeye_daisy",
    "cornflower", "lily_of_the_valley", "wither_rose",
    "torchflower", "pitcher_plant", "eyeblossom",
    "closed_eyeblossom", "open_eyeblossom",
    "wildflowers", "firefly_bush", "cactus_flower",
    "sunflower", "lilac", "rose_bush", "peony",
    "flowering_azalea",
];

/// Where one sapling growth will place, detected
/// from the live world before any RNG draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaplingGrowth {
    /// The sapling cell the caller clicked/ticked.
    pub pos: (i32, i32, i32),
    /// Trunk-base origin to place at: the 2x2
    /// square's minimum corner for a mega grower,
    /// else `pos` (Horizon `pos + (dx, 0, dz)`).
    pub origin: (i32, i32, i32),
    /// The 2x2 same-sapling square (Horizon
    /// `findTwoByTwoSaplingPos` order), only for
    /// growers with a mega list — an oak square is
    /// not a mega square and stays untouched.
    pub two_by_two: Option<[(i32, i32, i32); 4]>,
    /// A flower within dx/dz <= 2, dy <= 1 of `pos`
    /// (Horizon `hasFlowers` box and scan order).
    pub near_flowers: bool,
}

impl SaplingGrowth {
    /// Sapling cells this growth consumes: the
    /// square, or just `pos`. On a placed outcome
    /// the caller clears any of these not covered
    /// by a stamped cell, then broadcasts cells.
    pub fn sapling_cells(&self) -> Vec<(i32, i32, i32)> {
        match self.two_by_two {
            Some(square) => square.to_vec(),
            None => vec![self.pos],
        }
    }
}

/// Detect a sapling's growth plan from a world
/// reader answering owned or borrowed block names
/// (`None` or an air name = air; names may be
/// `minecraft:`-prefixed, Bedrock or Java
/// spelling — canonicalised via `java_short_name`).
/// Square search is Horizon order (dx, then dz, in
/// {0, -1}), same-block only, mega growers only.
/// `None` = unknown sapling or `pos` without i32
/// headroom; in both cases nothing is read.
pub(crate) fn sapling_growth_plan<B: AsRef<str>>(
    sapling: &str,
    pos: (i32, i32, i32),
    block: impl Fn(i32, i32, i32) -> Option<B>,
) -> Option<SaplingGrowth> {
    if !horizon_world::level::bedrock_sapling_known(sapling) {
        return None;
    }
    let has_mega =
        horizon_world::level::bedrock_sapling_has_mega(sapling);
    if ![pos.0, pos.1, pos.2].iter().all(
        |c| (-ORIGIN_LIMIT..=ORIGIN_LIMIT).contains(c))
    {
        return None;
    }
    let short = sapling.strip_prefix("minecraft:")
        .unwrap_or(sapling);
    let at = |x: i32, y: i32, z: i32| {
        block(x, y, z)
            .and_then(|name| java_short_name(name.as_ref()))
    };
    let mut two_by_two = None;
    if has_mega {
        'square: for dx in [0, -1] {
            for dz in [0, -1] {
                let square = [
                    (pos.0 + dx, pos.1, pos.2 + dz),
                    (pos.0 + dx + 1, pos.1, pos.2 + dz),
                    (pos.0 + dx, pos.1, pos.2 + dz + 1),
                    (pos.0 + dx + 1, pos.1, pos.2 + dz + 1),
                ];
                if square.iter().all(|&(x, y, z)| {
                    at(x, y, z) == Some(short)
                }) {
                    two_by_two = Some(square);
                    break 'square;
                }
            }
        }
    }
    let mut near_flowers = false;
    'flowers: for dy in -1..=1 {
        for dz in -2..=2 {
            for dx in -2..=2 {
                if at(pos.0 + dx, pos.1 + dy, pos.2 + dz)
                    .is_some_and(|name| {
                        FLOWER_NAMES.contains(&name)
                    })
                {
                    near_flowers = true;
                    break 'flowers;
                }
            }
        }
    }
    let origin = two_by_two.map_or(pos, |square| square[0]);
    Some(SaplingGrowth {
        pos, origin, two_by_two, near_flowers,
    })
}

/// Grow one sapling end to end for a live-world
/// caller: plan detection + Horizon kind draw +
/// `TreeFeature` placement, cells collected (not
/// stamped) so the caller can broadcast them after
/// releasing its world borrow. `block` answers
/// owned names (the server's `block_name` shape:
/// `Some("minecraft:...")`, air included) or
/// `None` for air; each distinct cell is read at
/// most once. `None` = unknown sapling (nothing
/// read or drawn) or lone dark/pale oak (plan
/// read, Horizon's mega draw consumed, nothing
/// collected); `Some(Err)` = `pos` without i32
/// headroom (nothing read/drawn) or a decode/
/// corrupt-outcome error. On `placed == false`
/// the cell list is empty. The caller must have
/// verified the sapling really is at `pos` (placement
/// reads it as removed, header pass9). Either way the
/// caller touches no sapling unless `placed`, then
/// clears `plan.sapling_cells()` not covered by a
/// collected cell and broadcasts the cells.
pub fn collect_sapling_tree(
    sapling: &str,
    pos: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<String>,
) -> Option<Result<(SaplingGrowth, TreeStamp, Vec<TreeCell>), String>>
{
    if !horizon_world::level::bedrock_sapling_known(sapling) {
        return None;
    }
    if ![pos.0, pos.1, pos.2].iter().all(
        |c| (-ORIGIN_LIMIT..=ORIGIN_LIMIT).contains(c))
    {
        return Some(Err(format!(
            "sapling pos {pos:?} lacks i32 headroom")));
    }
    // One read per distinct cell, canonicalised to
    // the dispatcher's `&'static str` names.
    let cache = std::cell::RefCell::new(
        std::collections::HashMap::<
            (i32, i32, i32), Option<&'static str>>::new());
    let read = |x: i32, y: i32, z: i32| {
        if let Some(hit) = cache.borrow().get(&(x, y, z)) {
            return *hit;
        }
        let name = block(x, y, z)
            .and_then(|owned| java_short_name(&owned));
        cache.borrow_mut().insert((x, y, z), name);
        name
    };
    let plan = sapling_growth_plan(sapling, pos, &read)?;
    // Horizon `removeSapling` before placement
    // (header, pass9): placement reads the consumed
    // sapling cells as air, whatever the reader said.
    for cell in plan.sapling_cells() {
        cache.borrow_mut().insert(cell, None);
    }
    let kind = sapling_tree_kind(
        sapling, plan.two_by_two.is_some(),
        plan.near_flowers, rng)?;
    let mut cells: Vec<TreeCell> = Vec::new();
    let result = stamp_tree(
        kind, plan.origin, rng, &read,
        |cell_pos, name, props| {
            cells.push((cell_pos, name, props.to_vec()));
        })?;
    Some(result.map(|stamp| (plan, stamp, cells)))
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Flat grass ground at y=63, air above (the same
    /// fixture the features.rs tree test uses).
    fn ground(
        _x: i32, y: i32, _z: i32,
    ) -> Option<&'static str> {
        if y < 63 {
            Some("dirt")
        } else if y == 63 {
            Some("grass_block")
        } else {
            None
        }
    }

    type Stamped = Vec<(
        (i32, i32, i32),
        &'static str,
        Vec<(&'static str, &'static str)>,
    )>;

    fn run(
        kind: &str, seed: i64,
    ) -> (TreeStamp, Stamped) {
        let mut cells: Stamped = Vec::new();
        let out = stamp_tree(
            kind, (8, 64, 8),
            &mut LegacyRandom::new(seed), ground,
            |pos, name, props| {
                cells.push((pos, name, props.to_vec()));
            })
            .unwrap_or_else(|| panic!("kind {kind}"))
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        (out, cells)
    }

    #[test]
    fn oak_stamps_trunk_leaves_and_below_trunk() {
        let (out, cells) = run("oak", 42);
        assert!(out.placed, "{out:?}");
        assert_eq!(out.skipped_unknown, 0);
        assert_eq!(out.stamped, cells.len());
        let count = |name: &str| {
            cells.iter().filter(|c| c.1 == name).count()
        };
        assert!(count("minecraft:oak_log") >= 4, "{cells:?}");
        assert!(count("minecraft:oak_leaves") >= 20,
                "{cells:?}");
        // Trunk base at the origin, pillar_axis stamped,
        // no Java leaf properties survive.
        let base = cells.iter()
            .find(|c| c.0 == (8, 64, 8)).expect("trunk base");
        assert_eq!(base.1, "minecraft:oak_log");
        assert!(base.2.contains(&("pillar_axis", "y")),
                "{base:?}");
        assert!(cells.iter().all(|c| c.2.iter().all(
            |(k, _)| !matches!(*k, "axis" | "distance"
                              | "persistent"
                              | "waterlogged"))));
        // Below-trunk provider repainted the ground cell
        // (grass is excluded by its rule, so dirt stays
        // grass or becomes dirt — never a log/leaf).
        if let Some(below) =
            cells.iter().find(|c| c.0 == (8, 63, 8)) {
            assert!(matches!(below.1,
                "minecraft:dirt" | "minecraft:grass_block"),
                "{below:?}");
        }
        // One final cell per position.
        let mut seen = HashMap::new();
        for c in &cells {
            assert!(seen.insert(c.0, c.1).is_none(),
                    "dup {:?}", c.0);
        }
    }

    #[test]
    fn deterministic_per_stream() {
        let (a_out, a) = run("spruce", 7);
        let (b_out, b) = run("spruce", 7);
        assert_eq!(a_out, b_out);
        assert_eq!(a, b);
        assert!(a_out.placed);
    }

    #[test]
    fn every_kind_decodes_and_maps() {
        // Placement may legitimately reject on flat
        // grass (mangrove wants mud/water roots), decode
        // and name mapping may not: no Err, and any
        // stamped cell is fully mapped.
        for kind in TREE_KINDS {
            let (out, cells) = run(kind, 7);
            assert_eq!(out.skipped_unknown, 0,
                       "{kind}: {out:?}");
            assert_eq!(out.stamped, cells.len(), "{kind}");
            assert!(cells.iter().all(|c|
                c.1.starts_with("minecraft:")), "{kind}");
            // Java id is not a Bedrock block; stamping
            // it fell back to stone in worldgen.
            assert!(cells.iter().all(|c|
                c.1 != "minecraft:rooted_dirt"), "{kind}");
            if !out.placed {
                assert!(cells.is_empty(),
                        "{kind}: rejected tree stamped");
            }
        }
    }

    #[test]
    fn repaired_tree_json_exact_segments_only() {
        // The pass6 defects: mega alter-ground decorator
        // and pale-oak patch each missing one `}`.
        let malformed =
            format!("pre{ALTER_GROUND_MALFORMED}post");
        let fixed =
            format!("pre{ALTER_GROUND_FIXED}post");
        for kind in ["spruce_big", "pine_big"] {
            assert_eq!(
                repaired_tree_json(kind, malformed.clone()),
                fixed, "{kind}");
            // Already fixed upstream: byte-identical.
            assert_eq!(
                repaired_tree_json(kind, fixed.clone()),
                fixed, "{kind}");
        }
        // Scoped: another kind carrying the same bytes
        // is not rewritten.
        assert_eq!(
            repaired_tree_json("oak", malformed.clone()),
            malformed);
        let pale_bad =
            format!("pre{PALE_PATCH_MALFORMED_SUFFIX}");
        let pale_fixed =
            format!("pre{PALE_PATCH_FIXED_SUFFIX}");
        assert_eq!(
            repaired_tree_json("pale_oak", pale_bad.clone()),
            pale_fixed);
        assert_eq!(
            repaired_tree_json("pale_oak", pale_fixed.clone()),
            pale_fixed);
        assert_eq!(
            repaired_tree_json("oak", pale_bad.clone()),
            pale_bad);
    }

    #[test]
    fn mega_and_pale_presets_decode() {
        // Regression pin for the pass6 failures: these
        // three presets were malformed JSON and every
        // placement errored before Horizon ran. Mega
        // kinds must actually place on flat grass (the
        // alter-ground decorator runs); pale oak may
        // legitimately reject, decode may not.
        for kind in ["spruce_big", "pine_big", "pale_oak"] {
            let (out, cells) = run(kind, 7);
            assert_eq!(out.skipped_unknown, 0,
                       "{kind}: {out:?}");
            assert_eq!(out.stamped, cells.len(), "{kind}");
            if kind != "pale_oak" {
                assert!(out.placed, "{kind}: {out:?}");
                assert!(cells.iter().any(|c|
                    c.1 == "minecraft:spruce_log"), "{kind}");
            }
            if !out.placed {
                assert!(cells.is_empty(), "{kind}");
            }
        }
    }

    #[test]
    fn unknown_kind_draws_no_rng_and_stamps_nothing() {
        let mut rng = LegacyRandom::new(1);
        let mut stamped = 0;
        let out = stamp_tree(
            "nope", (0, 64, 0), &mut rng, ground,
            |_, _, _| stamped += 1);
        assert!(out.is_none());
        assert_eq!(stamped, 0);
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn obstructed_origin_rejects_without_stamping() {
        // Solid stone everywhere: max-free-height clips
        // below min_clipped_height, Horizon rejects,
        // and no partial cells reach the overlay.
        let mut stamped = 0;
        let out = stamp_tree(
            "oak", (8, 64, 8), &mut LegacyRandom::new(3),
            |_, _, _| Some("stone"),
            |_, _, _| stamped += 1)
            .expect("oak kind").expect("no decode error");
        assert!(!out.placed, "{out:?}");
        assert_eq!(out.stamped, 0);
        assert_eq!(stamped, 0);
    }

    #[test]
    fn rooted_dirt_stamps_as_dirt_with_roots() {
        // Azalea below-trunk rule excludes grass/dirt/
        // rooted_dirt, so `ground` never emits it; a
        // podzol top forces the provider to answer
        // rooted_dirt at the below-trunk cell.
        let mut placed = 0;
        for seed in 0..16 {
            let mut cells: Stamped = Vec::new();
            let out = stamp_tree(
                "azalea", (8, 64, 8),
                &mut LegacyRandom::new(seed),
                |_x, y, _z| {
                    if y < 63 {
                        Some("dirt")
                    } else if y == 63 {
                        Some("podzol")
                    } else {
                        None
                    }
                },
                |pos, name, props| {
                    cells.push((pos, name, props.to_vec()));
                })
                .expect("azalea kind")
                .unwrap_or_else(|e| panic!("azalea: {e}"));
            assert_eq!(out.skipped_unknown, 0, "seed {seed}");
            assert!(cells.iter().all(|c|
                c.1 != "minecraft:rooted_dirt"), "seed {seed}");
            if out.placed {
                placed += 1;
                assert!(cells.iter().any(|c|
                    c.0 == (8, 63, 8)
                        && c.1 == "minecraft:dirt_with_roots"),
                    "seed {seed}: {cells:?}");
            }
        }
        assert!(placed > 0, "azalea never placed");
        // Mega spruce alter-ground: podzol/coarse_dirt/
        // rooted_dirt in equal shares over many cells,
        // so some seed must stamp the Bedrock id.
        let rooted: usize = (0..16)
            .map(|seed| {
                let (out, cells) = run("spruce_big", seed);
                assert_eq!(out.skipped_unknown, 0,
                           "seed {seed}");
                cells.iter().filter(|c|
                    c.1 == "minecraft:dirt_with_roots").count()
            })
            .sum();
        assert!(rooted > 0, "alter-ground never rooted");
    }

    #[test]
    fn kind_must_match_exactly_and_touch_nothing() {
        use std::cell::Cell;
        for kind in ["", "Oak", "OAK", " oak", "oak ",
                     "minecraft:oak", "oak\0"] {
            let reads = Cell::new(0);
            let mut rng = LegacyRandom::new(9);
            let mut stamped = 0;
            let out = stamp_tree(
                kind, (8, 64, 8), &mut rng,
                |x, y, z| {
                    reads.set(reads.get() + 1);
                    ground(x, y, z)
                },
                |_, _, _| stamped += 1);
            assert!(out.is_none(), "{kind:?}");
            assert_eq!(reads.get(), 0, "{kind:?}");
            assert_eq!(stamped, 0, "{kind:?}");
            let mut expect = LegacyRandom::new(9);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{kind:?}: RNG drawn");
        }
        // Table itself: unique, caller-typable names.
        let mut seen = std::collections::HashSet::new();
        for kind in TREE_KINDS {
            assert!(seen.insert(kind), "dup {kind}");
            assert!(!kind.is_empty() && kind.bytes().all(
                |b| b.is_ascii_lowercase() || b == b'_'),
                "{kind}");
        }
    }

    #[test]
    fn extreme_origin_errs_and_touches_nothing() {
        use std::cell::Cell;
        for origin in [(i32::MAX, 64, 8), (8, i32::MAX, 8),
                       (8, 64, i32::MIN), (i32::MIN, 64, 8),
                       (ORIGIN_LIMIT + 1, 64, 8)] {
            let reads = Cell::new(0);
            let mut rng = LegacyRandom::new(9);
            let mut stamped = 0;
            let out = stamp_tree(
                "oak", origin, &mut rng,
                |x, y, z| {
                    reads.set(reads.get() + 1);
                    ground(x, y, z)
                },
                |_, _, _| stamped += 1)
                .expect("oak kind");
            assert!(out.is_err(), "{origin:?}: {out:?}");
            assert_eq!(reads.get(), 0, "{origin:?}");
            assert_eq!(stamped, 0, "{origin:?}");
            let mut expect = LegacyRandom::new(9);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{origin:?}: RNG drawn");
        }
    }

    fn cell(
        pos: (i32, i32, i32), name: &'static str,
        properties: Vec<(&'static str, &'static str)>,
    ) -> HorizonPlacedCell {
        HorizonPlacedCell { pos, name, properties }
    }

    #[test]
    fn prepare_stamp_dedupes_and_requires_a_cell() {
        let origin = (8, 64, 8);
        // Last write wins per position; air skipped;
        // unknown counted, never stamped.
        let (out, cells) = prepare_stamp(origin, true, vec![
            cell((8, 64, 8), "oak_leaves", vec![]),
            cell((8, 65, 8), "air", vec![]),
            cell((8, 66, 8), "stone", vec![]),
            cell((8, 64, 8), "oak_log",
                 vec![("axis", "y")]),
        ]).expect("prepares");
        assert!(out.placed);
        assert_eq!(out.stamped, 1);
        assert_eq!(out.skipped_unknown, 1);
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].1, "minecraft:oak_log");
        // Placed but nothing stampable: not placed, so
        // the caller reserves no spacing for a ghost.
        for cells_in in [
            vec![],
            vec![cell((8, 64, 8), "air", vec![])],
            vec![cell((8, 64, 8), "stone", vec![])],
        ] {
            let (out, cells) =
                prepare_stamp(origin, true, cells_in)
                    .expect("prepares");
            assert!(!out.placed, "{out:?}");
            assert_eq!(out.stamped, 0);
            assert!(cells.is_empty());
        }
        // Rejected outcome: partial writes ignored
        // wholesale, even corrupt ones.
        let (out, cells) = prepare_stamp(origin, false, vec![
            cell((i32::MAX, 64, 8), "oak_log", vec![]),
        ]).expect("rejected prepares empty");
        assert_eq!(out, TreeStamp::default());
        assert!(cells.is_empty());
    }

    #[test]
    fn prepare_stamp_rejects_corrupt_outcomes_atomically() {
        let origin = (8, 64, 8);
        // Out-of-reach stamped cell (each axis, both
        // directions, and i32-overflow distance).
        for pos in [(8 + MAX_REACH_XZ + 1, 64, 8),
                    (8 - MAX_REACH_XZ - 1, 64, 8),
                    (8, 64, 8 + MAX_REACH_XZ + 1),
                    (8, 64 + MAX_REACH_UP + 1, 8),
                    (8, 64 - MAX_REACH_DOWN - 1, 8),
                    (i32::MIN, 64, 8)] {
            assert!(prepare_stamp(origin, true, vec![
                cell((8, 64, 8), "oak_log", vec![]),
                cell(pos, "oak_leaves", vec![]),
            ]).is_err(), "{pos:?}");
        }
        // Boundary cells are in reach.
        let (out, _) = prepare_stamp(origin, true, vec![
            cell((8 + MAX_REACH_XZ, 64 - MAX_REACH_DOWN,
                  8 - MAX_REACH_XZ), "oak_log", vec![]),
            cell((8, 64 + MAX_REACH_UP, 8),
                 "oak_leaves", vec![]),
        ]).expect("boundary prepares");
        assert!(out.placed && out.stamped == 2);
        // Runaway cell / property counts.
        let many: Vec<_> = (0..=MAX_TREE_CELLS)
            .map(|_| cell((8, 64, 8), "oak_log", vec![]))
            .collect();
        assert!(prepare_stamp(origin, true, many).is_err());
        let props = vec![("facing", "north");
                         MAX_PROPERTIES + 1];
        assert!(prepare_stamp(origin, true, vec![
            cell((8, 64, 8), "cocoa", props),
        ]).is_err());
    }

    #[test]
    fn bedrock_properties_dedupe_after_rename() {
        // axis + literal pillar_axis collide after the
        // rename: one key, last value wins. Java-only
        // and empty entries never reach the caller.
        assert_eq!(
            bedrock_properties("oak_log", &[
                ("axis", "x"),
                ("distance", "3"),
                ("persistent", "false"),
                ("waterlogged", "true"),
                ("", "north"),
                ("facing", ""),
                ("pillar_axis", "z"),
            ]),
            vec![("pillar_axis", "z")]);
        assert!(bedrock_properties("oak_log", &[])
            .is_empty());
    }

    #[test]
    fn bedrock_properties_convert_decorator_states() {
        // Pass9: Java decorator keys used to pass
        // through and stamp at the Bedrock default.
        // Vine sides -> bits (north 1 + west 8).
        assert_eq!(
            bedrock_properties("vine", &[
                ("north", "true"), ("east", "false"),
                ("south", "false"), ("west", "true"),
                ("up", "false"),
            ]),
            vec![("vine_direction_bits", "9")]);
        // Cocoa facing points at the trunk; Bedrock
        // direction is the opposite log face (north
        // facing -> south face = 0), age passes.
        assert_eq!(
            bedrock_properties("cocoa", &[
                ("facing", "north"), ("age", "2"),
            ]),
            vec![("direction", "0"), ("age", "2")]);
        // Pink petals: flower_amount -> growth - 1,
        // facing -> cardinal superset.
        let petals = bedrock_properties("pink_petals", &[
            ("facing", "east"), ("flower_amount", "3"),
        ]);
        assert!(petals.contains(
            &("minecraft:cardinal_direction", "east")),
            "{petals:?}");
        assert!(petals.contains(&("growth", "2")),
                "{petals:?}");
        assert!(petals.iter().all(|(k, _)| *k != "facing"
            && *k != "flower_amount"), "{petals:?}");
        // Bee nest facing -> direction (west = 1).
        let nest = bedrock_properties("bee_nest", &[
            ("facing", "west"),
        ]);
        assert!(nest.contains(&("direction", "1")),
                "{nest:?}");
        // Propagule: stage -> propagule_stage, hanging
        // boolean -> int, age/waterlogged dropped.
        assert_eq!(
            bedrock_properties("mangrove_propagule", &[
                ("age", "4"), ("hanging", "true"),
                ("stage", "1"), ("waterlogged", "false"),
            ]),
            vec![("hanging", "1"),
                 ("propagule_stage", "1")]);
        // Snow layers -> height - 1 + covered_bit.
        assert_eq!(
            bedrock_properties("snow_layer", &[
                ("layers", "3"),
            ]),
            vec![("height", "2"), ("covered_bit", "0"),
                 ("layers", "3")]);
        // Pale moss carpet sides rename (Java `low`
        // -> Bedrock `short`), bottom drops; pale
        // hanging moss tip boolean -> int; creaking
        // heart natural boolean -> int.
        assert_eq!(
            bedrock_properties("pale_moss_carpet", &[
                ("bottom", "true"), ("north", "low"),
                ("east", "none"), ("south", "tall"),
                ("west", "none"),
            ]),
            vec![("pale_moss_carpet_side_north", "short"),
                 ("pale_moss_carpet_side_east", "none"),
                 ("pale_moss_carpet_side_south", "tall"),
                 ("pale_moss_carpet_side_west", "none")]);
        assert_eq!(
            bedrock_properties("pale_hanging_moss", &[
                ("tip", "true"),
            ]),
            vec![("tip", "1")]);
        assert_eq!(
            bedrock_properties("creaking_heart", &[
                ("axis", "y"), ("natural", "true"),
                ("creaking_heart_state", "awake"),
            ]),
            vec![("pillar_axis", "y"),
                 ("natural", "1"),
                 ("creaking_heart_state", "awake")]);
        // Unconvertible values drop, never guess.
        assert!(bedrock_properties("cocoa", &[
            ("facing", "sideways"),
        ]).is_empty());
        assert!(bedrock_properties("pink_petals", &[
            ("flower_amount", "0"),
        ]).is_empty());
    }

    #[test]
    fn bedrock_properties_drop_out_of_range_states() {
        // Pass12: boundary values convert, one past
        // the Java/Bedrock range drops (never stamps
        // a state find_state cannot match).
        assert_eq!(
            bedrock_properties("pink_petals", &[
                ("flower_amount", "4"),
            ]),
            vec![("growth", "3")]);
        assert!(bedrock_properties("pink_petals", &[
            ("flower_amount", "5"),
        ]).is_empty());
        assert_eq!(
            bedrock_properties("snow_layer", &[
                ("layers", "8"),
            ]),
            vec![("height", "7"), ("covered_bit", "0"),
                 ("layers", "8")]);
        assert!(bedrock_properties("snow_layer", &[
            ("layers", "9"),
        ]).is_empty());
        assert!(bedrock_properties("snow_layer", &[
            ("layers", "0"),
        ]).is_empty());
        assert_eq!(
            bedrock_properties("mangrove_propagule", &[
                ("stage", "4"),
            ]),
            vec![("propagule_stage", "4")]);
        assert_eq!(
            bedrock_properties("mangrove_propagule", &[
                ("stage", "0"),
            ]),
            vec![("propagule_stage", "0")]);
        for stage in ["5", "-1", "x", "1.0"] {
            assert!(bedrock_properties(
                "mangrove_propagule",
                &[("stage", stage)]).is_empty(),
                "stage {stage:?}");
        }
    }

    #[test]
    fn bedrock_properties_drop_invalid_enum_states() {
        // Pass13: invalid enum/boolean values drop,
        // never stamp a state find_state cannot match
        // (or silently read as false/default).
        assert!(bedrock_properties("oak_log", &[
            ("axis", "w"),
        ]).is_empty());
        assert!(bedrock_properties("oak_log", &[
            ("pillar_axis", "up"),
        ]).is_empty());
        assert_eq!(
            bedrock_properties("oak_log", &[
                ("axis", "x"),
            ]),
            vec![("pillar_axis", "x")]);
        assert!(bedrock_properties("mangrove_propagule", &[
            ("hanging", "yes"),
        ]).is_empty());
        assert!(bedrock_properties("pale_hanging_moss", &[
            ("tip", "1"),
        ]).is_empty());
        assert!(bedrock_properties("creaking_heart", &[
            ("natural", "yes"),
            ("creaking_heart_state", "sleepy"),
        ]).is_empty());
        assert_eq!(
            bedrock_properties("creaking_heart", &[
                ("creaking_heart_state", "uprooted"),
            ]),
            vec![("creaking_heart_state", "uprooted")]);
        // Carpet: Java low -> Bedrock short; the
        // Bedrock spelling and garbage are not Java
        // enum values and drop.
        assert_eq!(
            bedrock_properties("pale_moss_carpet", &[
                ("north", "low"), ("east", "short"),
                ("south", "medium"),
            ]),
            vec![("pale_moss_carpet_side_north", "short")]);
        // Cocoa age range 0..=2, canonicalised.
        assert_eq!(
            bedrock_properties("cocoa", &[("age", "02")]),
            vec![("age", "2")]);
        for age in ["3", "-1", "x"] {
            assert!(bedrock_properties(
                "cocoa", &[("age", age)]).is_empty(),
                "age {age:?}");
        }
        // Vine non-boolean side is not false: no bits
        // key at all when no side was valid, and a
        // valid side still stamps its bit alone.
        assert!(bedrock_properties("vine", &[
            ("north", "yes"), ("up", "maybe"),
        ]).is_empty());
        assert_eq!(
            bedrock_properties("vine", &[
                ("north", "yes"), ("east", "true"),
            ]),
            vec![("vine_direction_bits", "2")]);
    }

    #[test]
    fn sapling_cells_read_as_removed() {
        // Pass9 removeSapling: placement reads the
        // sapling cell as air even if the reader
        // answers a solid block there (caller verified
        // the sapling); without the override the stone
        // origin would clip/reject the trunk.
        let mut placed = false;
        for seed in 0..16 {
            let mut cells: Stamped = Vec::new();
            let out = stamp_sapling_tree(
                "oak_sapling", false, false, (8, 64, 8),
                &mut LegacyRandom::new(seed),
                |x, y, z| {
                    if (x, y, z) == (8, 64, 8) {
                        Some("stone")
                    } else {
                        ground(x, y, z)
                    }
                },
                |pos, name, props| {
                    cells.push((pos, name, props.to_vec()));
                })
                .expect("oak sapling")
                .unwrap_or_else(|e| panic!("oak: {e}"));
            if out.placed {
                assert!(cells.iter().any(|c|
                    c.0 == (8, 64, 8)
                        && c.1 == "minecraft:oak_log"),
                    "{cells:?}");
                placed = true;
                break;
            }
        }
        assert!(placed, "oak never placed over removed \
                         sapling cell");
        // Collect path: same override over owned names.
        let mut placed = false;
        for seed in 0..16 {
            let (_, out, cells) = collect_sapling_tree(
                "oak_sapling", (8, 64, 8),
                &mut LegacyRandom::new(seed),
                owned_world(&[((8, 64, 8), "stone")]))
                .expect("oak sapling")
                .unwrap_or_else(|e| panic!("oak: {e}"));
            if out.placed {
                assert!(cells.iter().any(|c|
                    c.0 == (8, 64, 8)
                        && c.1 == "minecraft:oak_log"),
                    "{cells:?}");
                placed = true;
                break;
            }
        }
        assert!(placed, "collect oak never placed");
    }

    #[test]
    fn bedrock_name_renames_and_rejects() {
        assert_eq!(bedrock_name("flowering_azalea_leaves"),
                   Some("minecraft:azalea_leaves_flowered"));
        assert_eq!(bedrock_name("rooted_dirt"),
                   Some("minecraft:dirt_with_roots"));
        assert_eq!(bedrock_name("oak_log"),
                   Some("minecraft:oak_log"));
        assert_eq!(bedrock_name("stone"), None);
        assert_eq!(bedrock_name("air"), None);
    }
    #[test]
    fn sapling_kinds_match_horizon_growers() {
        // Every grower kind is a real preset kind.
        for sapling in [
            "oak_sapling", "spruce_sapling",
            "birch_sapling", "jungle_sapling",
            "acacia_sapling", "cherry_sapling",
            "dark_oak_sapling", "pale_oak_sapling",
            "mangrove_propagule", "azalea",
            "flowering_azalea",
        ] {
            for kind in horizon_world::level::
                bedrock_sapling_tree_kinds(sapling)
                .expect(sapling) {
                assert!(TREE_KINDS.contains(&kind),
                        "{sapling}: {kind}");
            }
            // Prefixed form resolves identically.
            assert!(horizon_world::level::
                bedrock_sapling_known(
                    &format!("minecraft:{sapling}")));
        }
        // Oak 9:1 fancy, mangrove 15:85 tall, spruce
        // mega 1:1 big/pine — both outcomes reachable.
        let kinds = |sapling: &str, two: bool| {
            let mut seen = std::collections::HashSet::new();
            // Spaced seeds: sequential Java seeds
            // 0..200 all draw 1 for bound 2 (top-bit
            // correlation), hiding spruce_big.
            for seed in 0..200i64 {
                seen.insert(sapling_tree_kind(
                    sapling, two, false,
                    &mut LegacyRandom::new(
                        seed.wrapping_mul(2_654_435_761))));
            }
            seen
        };
        assert_eq!(kinds("oak_sapling", false),
                   [Some("oak"), Some("oak_fancy")]
                       .into_iter().collect());
        assert_eq!(kinds("mangrove_propagule", false),
                   [Some("mangrove"),
                    Some("mangrove_tall")]
                       .into_iter().collect());
        assert_eq!(kinds("spruce_sapling", true),
                   [Some("spruce_big"), Some("pine_big")]
                       .into_iter().collect());
        // No 2x2: spruce/jungle fall through to normal.
        assert_eq!(kinds("spruce_sapling", false),
                   [Some("spruce")].into_iter().collect());
        assert_eq!(kinds("jungle_sapling", false),
                   [Some("jungle")].into_iter().collect());
        assert_eq!(kinds("jungle_sapling", true),
                   [Some("jungle_big")].into_iter().collect());
        // Flowers pick the beehive lists.
        assert_eq!(kinds("birch_sapling", false),
                   [Some("birch")].into_iter().collect());
        let mut seen = std::collections::HashSet::new();
        for seed in 0..50 {
            seen.insert(sapling_tree_kind(
                "birch_sapling", false, true,
                &mut LegacyRandom::new(seed)));
        }
        assert_eq!(seen, [Some("birch_beehive")]
            .into_iter().collect());
    }

    #[test]
    fn cherry_near_flowers_consumes_horizon_draw() {
        // Pass10: Horizon's cherry flower list
        // (cherry_bees_005) is drawn when near
        // flowers; with no bee preset the kind is
        // still cherry, but the RNG stream must
        // advance exactly as the normal-list draw.
        for seed in 0..20 {
            let mut flower_rng = LegacyRandom::new(seed);
            assert_eq!(sapling_tree_kind(
                "cherry_sapling", false, true,
                &mut flower_rng), Some("cherry"));
            let mut plain_rng = LegacyRandom::new(seed);
            assert_eq!(sapling_tree_kind(
                "cherry_sapling", false, false,
                &mut plain_rng), Some("cherry"));
            assert_eq!(flower_rng.next_long(),
                       plain_rng.next_long(),
                       "seed {seed}: draw count diverged");
            // And the draw really happened: the stream
            // matches one manual next_int_bound(1).
            let mut manual = LegacyRandom::new(seed);
            assert_eq!(manual.next_int_bound_panic(1), 0);
            // flower_rng already spent one next_long
            // above; replay it on manual to align.
            let _ = manual.next_long();
            assert_eq!(flower_rng.next_long(),
                       manual.next_long(), "seed {seed}");
        }
    }

    #[test]
    fn lone_dark_pale_oak_never_grows() {
        for sapling in ["dark_oak_sapling",
                        "pale_oak_sapling"] {
            for seed in 0..20 {
                assert_eq!(sapling_tree_kind(
                    sapling, false, false,
                    &mut LegacyRandom::new(seed)), None,
                    "{sapling}");
                assert!(sapling_tree_kind(
                    sapling, true, false,
                    &mut LegacyRandom::new(seed)).is_some(),
                    "{sapling} 2x2");
            }
            // Nothing stamped for a lone sapling.
            let mut stamped = 0;
            let out = stamp_sapling_tree(
                sapling, false, false, (8, 64, 8),
                &mut LegacyRandom::new(1), ground,
                |_, _, _| stamped += 1);
            assert!(out.is_none() && stamped == 0);
        }
    }

    #[test]
    fn unknown_sapling_draws_nothing() {
        // Invented remap target, bamboo (not a tree),
        // typos and case variants are all unknown.
        for sapling in ["mangrove_sapling",
                        "bamboo_sapling", "Oak_sapling",
                        " oak_sapling", "", "oak",
                        // Horizon poplar grower: no
                        // Bedrock block/preset (pass10).
                        "poplar_sapling"] {
            let mut rng = LegacyRandom::new(9);
            assert_eq!(sapling_tree_kind(
                sapling, true, true, &mut rng), None,
                "{sapling:?}");
            let mut expect = LegacyRandom::new(9);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{sapling:?}: RNG drawn");
        }
    }

    #[test]
    fn stamp_sapling_tree_grows_oak_and_azalea() {
        for sapling in ["minecraft:oak_sapling",
                        "azalea", "flowering_azalea"] {
            // Placement may reject a given stream;
            // some seed must place an oak trunk.
            let mut placed = false;
            for seed in 0..16 {
                let mut cells: Stamped = Vec::new();
                let out = stamp_sapling_tree(
                    sapling, false, false, (8, 64, 8),
                    &mut LegacyRandom::new(seed), ground,
                    |pos, name, props| {
                        cells.push(
                            (pos, name, props.to_vec()));
                    })
                    .expect(sapling)
                    .unwrap_or_else(
                        |e| panic!("{sapling}: {e}"));
                assert_eq!(out.skipped_unknown, 0,
                           "{sapling}");
                if out.placed {
                    assert!(cells.iter().any(|c|
                        c.1 == "minecraft:oak_log"),
                        "{sapling}: {cells:?}");
                    placed = true;
                    break;
                }
                assert!(cells.is_empty(), "{sapling}");
            }
            assert!(placed, "{sapling} never placed");
        }
    }

    #[test]
    fn java_short_name_canonicalises_world_names() {
        // Air spellings, prefixed or not.
        for name in ["air", "minecraft:air", "cave_air",
                     "minecraft:void_air"] {
            assert_eq!(java_short_name(name), None, "{name}");
        }
        // Bedrock aliases reverse to dispatcher names.
        assert_eq!(java_short_name("minecraft:dirt_with_roots"),
                   Some("rooted_dirt"));
        assert_eq!(java_short_name("azalea_leaves_flowered"),
                   Some("flowering_azalea_leaves"));
        assert_eq!(java_short_name("minecraft:grass_path"),
                   Some("dirt_path"));
        assert_eq!(java_short_name("deadbush"),
                   Some("dead_bush"));
        assert_eq!(java_short_name("minecraft:flowing_water"),
                   Some("water"));
        // Pass13: replaceable cave vines (Java pair +
        // Bedrock berry aliases) and palette log-tag
        // members must not read as stone obstacles.
        assert_eq!(java_short_name("minecraft:cave_vines"),
                   Some("cave_vines"));
        assert_eq!(java_short_name("cave_vines_plant"),
                   Some("cave_vines_plant"));
        assert_eq!(java_short_name(
            "minecraft:cave_vines_head_with_berries"),
            Some("cave_vines"));
        assert_eq!(java_short_name(
            "minecraft:cave_vines_body_with_berries"),
            Some("cave_vines_plant"));
        for name in ["crimson_hyphae", "warped_hyphae",
                     "stripped_crimson_stem",
                     "stripped_warped_stem",
                     "mushroom_stem"] {
            assert_eq!(java_short_name(
                &format!("minecraft:{name}")), Some(name),
                "{name}");
        }
        // Identity names placement checks survive.
        for name in ["grass_block", "oak_sapling",
                     "mangrove_propagule", "flowering_azalea",
                     "dandelion", "sunflower", "oak_leaves",
                     "mud", "bee_nest"] {
            assert_eq!(java_short_name(
                &format!("minecraft:{name}")), Some(name),
                "{name}");
        }
        // Unlisted blocks are conservative obstacles,
        // never replaceable air/plants.
        for name in ["minecraft:diamond_block", "oak_planks",
                     "", "minecraft:"] {
            assert_eq!(java_short_name(name), Some("stone"),
                       "{name:?}");
        }
        // Every flower name canonicalises to itself,
        // or near-flowers could never see it.
        for name in FLOWER_NAMES {
            assert_eq!(java_short_name(name), Some(*name),
                       "{name}");
        }
    }

    /// Owned-name world: flat grass, air above, plus
    /// `minecraft:`-prefixed overrides (server shape).
    fn owned_world(
        overrides: &[((i32, i32, i32), &'static str)],
    ) -> impl Fn(i32, i32, i32) -> Option<String> {
        let map: HashMap<(i32, i32, i32), &'static str> =
            overrides.iter().copied().collect();
        move |x, y, z| {
            if let Some(name) = map.get(&(x, y, z)) {
                return Some(format!("minecraft:{name}"));
            }
            Some(if y < 63 {
                "minecraft:dirt".to_string()
            } else if y == 63 {
                "minecraft:grass_block".to_string()
            } else {
                "minecraft:air".to_string()
            })
        }
    }

    #[test]
    fn growth_plan_square_and_flower_detection() {
        // Spruce square clicked at its far corner:
        // Horizon order finds dx=dz=-1, origin is the
        // minimum corner, all four cells consumed.
        let square = [(8, 64, 8), (9, 64, 8),
                      (8, 64, 9), (9, 64, 9)];
        let overrides: Vec<_> = square.iter()
            .map(|&pos| (pos, "spruce_sapling")).collect();
        let plan = sapling_growth_plan(
            "minecraft:spruce_sapling", (9, 64, 9),
            owned_world(&overrides)).expect("spruce plan");
        assert_eq!(plan.two_by_two, Some(square));
        assert_eq!(plan.origin, (8, 64, 8));
        assert_eq!(plan.sapling_cells(), square.to_vec());
        assert!(!plan.near_flowers);
        // One cell a different species: no square.
        let mut mixed = overrides.clone();
        mixed[3].1 = "birch_sapling";
        let plan = sapling_growth_plan(
            "spruce_sapling", (9, 64, 9),
            owned_world(&mixed)).expect("spruce plan");
        assert_eq!(plan.two_by_two, None);
        assert_eq!(plan.origin, (9, 64, 9));
        // Oak has no mega list: its square is not a
        // mega square and only the clicked sapling is
        // consumed.
        let oak: Vec<_> = square.iter()
            .map(|&pos| (pos, "oak_sapling")).collect();
        let plan = sapling_growth_plan(
            "oak_sapling", (9, 64, 9), owned_world(&oak))
            .expect("oak plan");
        assert_eq!(plan.two_by_two, None);
        assert_eq!(plan.sapling_cells(), vec![(9, 64, 9)]);
        // Flower box boundary: dx=2, dy=1 counts;
        // dx=3 or dy=2 does not; tall flowers count.
        for (flower, expect) in [
            ((10, 65, 8), true), ((11, 64, 8), false),
            ((8, 66, 8), false), ((6, 63, 6), true),
        ] {
            let plan = sapling_growth_plan(
                "oak_sapling", (8, 64, 8),
                owned_world(&[((8, 64, 8), "oak_sapling"),
                              (flower, "sunflower")]))
                .expect("oak plan");
            assert_eq!(plan.near_flowers, expect,
                       "{flower:?}");
        }
        // Unknown sapling reads nothing.
        use std::cell::Cell;
        let reads = Cell::new(0);
        assert!(sapling_growth_plan::<String>(
            "mangrove_sapling", (8, 64, 8),
            |_, _, _| {
                reads.set(reads.get() + 1);
                None
            }).is_none());
        assert_eq!(reads.get(), 0);
    }

    #[test]
    fn collect_sapling_tree_from_owned_names() {
        // Oak through the server-shaped reader: some
        // seed places, trunk covers the sapling cell,
        // every collected name is Bedrock-ready.
        let mut placed = false;
        for seed in 0..16 {
            let (plan, out, cells) = collect_sapling_tree(
                "minecraft:oak_sapling", (8, 64, 8),
                &mut LegacyRandom::new(seed),
                owned_world(&[((8, 64, 8), "oak_sapling")]))
                .expect("oak sapling")
                .unwrap_or_else(|e| panic!("oak: {e}"));
            assert_eq!(plan.origin, (8, 64, 8));
            assert_eq!(out.skipped_unknown, 0);
            if out.placed {
                assert_eq!(out.stamped, cells.len());
                assert!(cells.iter().any(|c|
                    c.0 == (8, 64, 8)
                        && c.1 == "minecraft:oak_log"),
                    "{cells:?}");
                assert!(cells.iter().all(|c|
                    c.1.starts_with("minecraft:")));
                placed = true;
                break;
            }
            assert!(cells.is_empty());
        }
        assert!(placed, "oak never placed");
        // Mega spruce square: origin at the minimum
        // corner, 2x2 trunk covers all sapling cells.
        let square = [(8, 64, 8), (9, 64, 8),
                      (8, 64, 9), (9, 64, 9)];
        let overrides: Vec<_> = square.iter()
            .map(|&pos| (pos, "spruce_sapling")).collect();
        let mut placed = false;
        for seed in 0..16 {
            let (plan, out, cells) = collect_sapling_tree(
                "spruce_sapling", (9, 64, 9),
                &mut LegacyRandom::new(seed),
                owned_world(&overrides))
                .expect("spruce sapling")
                .unwrap_or_else(|e| panic!("spruce: {e}"));
            assert_eq!(plan.two_by_two, Some(square));
            assert_eq!(plan.origin, (8, 64, 8));
            if out.placed {
                for pos in square {
                    assert!(cells.iter().any(|c|
                        c.0 == pos
                            && c.1 == "minecraft:spruce_log"),
                        "{pos:?}: {cells:?}");
                }
                placed = true;
                break;
            }
            assert!(cells.is_empty());
        }
        assert!(placed, "mega spruce never placed");
    }

    #[test]
    fn collect_sapling_tree_rejects_untouched() {
        use std::cell::Cell;
        // Unknown sapling: no reads, no RNG draw.
        let reads = Cell::new(0);
        let mut rng = LegacyRandom::new(9);
        let out = collect_sapling_tree(
            "mangrove_sapling", (8, 64, 8), &mut rng,
            |x, y, z| {
                reads.set(reads.get() + 1);
                owned_world(&[])(x, y, z)
            });
        assert!(out.is_none());
        assert_eq!(reads.get(), 0);
        let mut expect = LegacyRandom::new(9);
        assert_eq!(rng.next_long(), expect.next_long());
        // Extreme pos: Err, likewise untouched.
        let reads = Cell::new(0);
        let mut rng = LegacyRandom::new(9);
        let out = collect_sapling_tree(
            "oak_sapling", (i32::MAX, 64, 8), &mut rng,
            |_, _, _| {
                reads.set(reads.get() + 1);
                None
            }).expect("oak sapling");
        assert!(out.is_err(), "{out:?}");
        assert_eq!(reads.get(), 0);
        let mut expect = LegacyRandom::new(9);
        assert_eq!(rng.next_long(), expect.next_long());
        // Lone dark oak: plan read, mega draw spent,
        // nothing collected (None), sapling stays.
        let out = collect_sapling_tree(
            "dark_oak_sapling", (8, 64, 8),
            &mut LegacyRandom::new(1),
            owned_world(&[((8, 64, 8), "dark_oak_sapling")]));
        assert!(out.is_none());
    }
}

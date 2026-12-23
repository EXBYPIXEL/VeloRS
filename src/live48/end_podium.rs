//! End exit podium placement, live from vendored Horizon.
//!
//! The podium stamp is NOT reimplemented here: every cell
//! below is written by Horizon's own
//! `horizon_world::worldgen::end_podium::EndPodiumFeature::
//! place` (crates/horizon-world/src/worldgen/end_podium.rs,
//! 174 lines, LGPL-3.0-or-later, see NOTICE.md), decoded
//! through its real `EndPodiumFeature::from_json(json,
//! &FeatureBlockBindings)` entry point (`{"active": bool}`,
//! default false). This module is only the Bedrock boundary
//! adapter, the same shape `features.rs` uses for ore /
//! huge fungus and the sibling `live48::end_gateway` lane
//! uses for the gateway:
//!
//! * a minimal synthetic Java registry (air / cave_air /
//!   void_air, which `FeatureBlockBindings::new` itself
//!   requires, plus bedrock / end_stone / end_portal /
//!   wall_torch[facing=north|east|south|west], the only
//!   other names `EndPodiumFeature::from_json` resolves) so
//!   the vendored decoder can bind its ids -- no Bedrock
//!   name ever resolves through it;
//! * a recording `FeatureWorld + PlacementContext` world
//!   that answers Horizon's `block()` reads from the
//!   caller's existing-block lookup, captures its
//!   `set_block` writes (flags 3, as vendored), and records
//!   its `destroy_block_without_entity(pos, true)` calls,
//!   handing all three back as Bedrock cells.
//!
//! Bedrock adaptation is exactly that boundary and nothing
//! else: Java `BlockStateId`s become Bedrock block names
//! (`minecraft:bedrock` / `minecraft:end_stone` /
//! `minecraft:end_portal` / `minecraft:air` exist under the
//! same id in Bedrock 1.21.50), and Java `wall_torch`
//! [facing=X] becomes Bedrock `minecraft:torch` with
//! `torch_facing_direction = X` -- the same mapping the
//! old local `dimensions::end_exit_podium_torches` stamp
//! already used, values north/east/south/west unchanged.
//! Cell order is Horizon's own write order (x fastest, then
//! y, then z over the [-4,-1,-4]..[4,32,4] box; the
//! r < 3.5 sphere gate means writes only land at
//! dy -1..=3 despite the tall box), then the bedrock
//! column origin..origin+3, then the four wall torches at
//! origin+2. That differs from the old local stamp's
//! dy/dx/dz order; apply in returned order (the column
//! overwrites the portal-disc centre, the torches
//! overwrite air cells) and the final overlay is identical
//! to the local copy's, cell for cell: 149 non-torch
//! writes + 4 torches, final active disc = 20 end_portal
//! cells around the bedrock column.
//!
//! Active vs inactive is Horizon's, not re-derived: when
//! `active`, the end-stone skirt / air-above / portal-disc
//! writes go through its `replace()`: a cell already
//! holding the same block kind (end_stone / air /
//! end_portal respectively) is skipped entirely, any other
//! existing block is destroyed with drops
//! (`destroy_block_without_entity(pos, true)`, recorded in
//! `EndPodiumPlacement::destroyed`) before the write. When
//! inactive, Horizon never reads or destroys: every cell
//! is a plain write and the disc centre is air. The
//! bedrock ring/column/torches are plain writes in both
//! modes. Callers that stamp into a live world should use
//! `end_podium_placement` with the real existing-block
//! lookup and drop loot for `destroyed`; the drop-in
//! `end_exit_podium_cells` below passes an "other block"
//! lookup so chunk generation gets the full unconditional
//! stamp (its fictitious `destroyed` list is discarded --
//! generation has nothing to drop).
//!
//! LIVE (pass8 re-grep, 2026-12-16; line numbers
//! drift under concurrent lanes, fn names are the
//! stable reference): `src/lib.rs` declares
//! `pub mod live48;`, `src/live48/mod.rs` declares
//! `pub mod end_podium;`, `src/dimensions.rs`
//! re-exports `END_EXIT_PORTAL_Y`,
//! `{end_exit_podium_cells, end_exit_podium_torches,
//! PodiumCell}` from here and wraps
//! `end_podium_placement` as
//! `end_fight_podium_stamp(active, existing)` /
//! `EndDragonFight::podium_stamp(existing)` (shape
//! allowlists `podium_cell_in_shape` /
//! `podium_torch_allowed` applied there; a test
//! below pins that every Horizon cell/torch
//! satisfies those bounds, so the allowlist drops
//! nothing today -- if vendored Horizon expands
//! the stamp, that test fails before generation
//! can silently clip it; the wrapper also clips
//! `destroyed_loot` to cells that survive the
//! allowlist). Production callers:
//! `dimensions::build_end_main_island_for_fight`
//! (chunk generation, via `fight.podium_stamp`
//! over the overlay lookup, loot list computed
//! then discarded -- generation has nothing to
//! drop) and `server.rs`
//! `Game::stamp_end_podium(&mut self, active)`
//! (live restamp, 5 call sites), which now
//! honours the full destroy-loot contract:
//! captures `stamp.destroyed_loot` BEFORE
//! stamping (container contents via
//! `containers.break_block`, runtime id, growth,
//! lootless upper-half/bed-foot), stamps cells in
//! order skipping only exact no-ops (torches:
//! same name AND same `torch_facing_direction`,
//! so a wrong-facing torch no longer survives),
//! then partner cleanup (`remove_block_partner`),
//! container/XP spill, and block loot only under
//! `gamerule_bool("dotiledrops", true)` through a
//! destroy-loot path -- `block_drops_enchanted`
//! (no silk, no fortune, real growth) with a
//! synthetic-tool `block_drops` fallback, NOT
//! bare `block_drops(name, None)` (tool-gated
//! player harvest, would under-drop stone/ores).
//! The pass7 REMAINDER is therefore closed in
//! the callers; nothing in this lane is left
//! unwired. Remaining limits, stated plainly:
//! name-only existing lookup cannot tell an own
//! torch from a foreign torch at a torch cell
//! (facing unchecked here; the plain torch write
//! still lands the correct facing, only the
//! spurious drop is suppressed -- pinned by
//! test), and packed/blue ice stay in the loot
//! list for the server destroy path to decide.
//! Horizon scope, pinned by tests: only the
//! active replace-kind cells (skirt / air-above /
//! disc) ever destroy, but the bedrock column
//! and torch cells sit inside that box, so a
//! foreign block there is destroyed by the
//! air/disc replace before the plain column/torch
//! write lands -- it does drop loot. The podium's
//! OWN bedrock column / torches there are
//! recognised at the adapter boundary
//! (`own_podium_same_kind`) and reported
//! same-kind, so re-activating an already-active
//! podium does not self-destroy them (no spurious
//! torch drops); a foreign block at those exact
//! cells still destroys, pinned by test. The
//! inner/ring bedrock cells (dy -1 inner, dy 0
//! outer ring) are plain writes even when active:
//! a foreign block there is overwritten lootless.
//! Inactive placements destroy nothing: a foreign
//! block anywhere under an inactive stamp (first
//! fight / re-summon) is overwritten lootless,
//! exactly as vendored Horizon (vanilla) does.
//! Pass9 harmonization fixes in this file only:
//! the no-drop filter's `_glass` suffix was eating
//! tinted/hard glass loot (both drop themselves
//! bare-handed in Bedrock -- registry drop column
//! and items.rs agree), technical/education blocks
//! (allow/deny/border/invisible_bedrock/jigsaw/
//! camera/info_update/reserved6/moving_block/
//! piston-arm collision), bubble_column, ice/
//! frosted_ice, powder_snow, amethyst buds and
//! suspicious sand/gravel joined the no-drop set,
//! `destroy_block_without_entity` now honours
//! `drop_resources=false` (never recorded as
//! loot), and an unknown written state trips a
//! debug_assert instead of silently stamping air.
//! Pass10 re-grep (2026-12-16): caller wiring above
//! re-verified in source -- `dimensions::
//! build_end_main_island_for_fight` generation stamp
//! and server `stamp_end_podium` with its 5 call
//! sites (first-fight / re-summon inactive, death /
//! cancel / between-fights active) all still route
//! through `EndDragonFight::podium_stamp` ->
//! `end_fight_podium_stamp` -> this module; no other
//! production caller and no local podium stamp
//! remains. Pass10 adds the missing fight-cycle
//! pins: deactivation over an active podium
//! (re-summon: unconditional, destroys nothing,
//! portal disc overwritten lootless) and
//! re-activation over that inactive podium (dragon
//! death: skirt/air-above same-kind skipped, only
//! the 20 non-centre air disc cells paper-destroy,
//! no loot). Report-only, NOT touched by this
//! lane: a misplaced duplicate adapter sits at
//! `crates/horizon-world/src/live48/end_podium.rs`
//! (468 lines, unmounted -- no `live48` declaration
//! in horizon-world, so it is not compiled; the
//! integrator should delete or relocate it, it is
//! not this file and must not be wired as-is).
//! No fully-live/vanilla claim from this lane:
//! compile + EXBY phone test are the integrator's
//! gate.
use std::collections::HashMap;

use horizon_world::registry::BlockStateId;
use horizon_world::worldgen::end_podium::EndPodiumFeature;
use horizon_world::worldgen::feature::FeatureWorld;
use horizon_world::worldgen::placement::{
    PlacementContext, PlacementQueryError,
};

/// Portal-disc Y of the exit podium at the End origin.
/// Was `dimensions::END_EXIT_PORTAL_Y`; wiring step 2
/// re-exports this so there is one definition.
pub const END_EXIT_PORTAL_Y: i32 = 64;

/// Synthetic-registry state ids, in build order below. A
/// test pins each to the registry's own default-state
/// lookup, so a reordered registry fails loudly instead
/// of silently stamping the wrong block.
const AIR: BlockStateId = BlockStateId(0);
const CAVE_AIR: BlockStateId = BlockStateId(1);
const VOID_AIR: BlockStateId = BlockStateId(2);
const BEDROCK: BlockStateId = BlockStateId(3);
const END_STONE: BlockStateId = BlockStateId(4);
const END_PORTAL: BlockStateId = BlockStateId(5);
const TORCH_NORTH: BlockStateId = BlockStateId(6);
const TORCH_EAST: BlockStateId = BlockStateId(7);
const TORCH_SOUTH: BlockStateId = BlockStateId(8);
const TORCH_WEST: BlockStateId = BlockStateId(9);

/// One podium write: stamp `name` at `pos`; when
/// `torch_facing` is set, `name` is `minecraft:torch`
/// and the facing is its Bedrock
/// `torch_facing_direction` state value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PodiumCell {
    pub pos: (i32, i32, i32),
    pub name: &'static str,
    pub torch_facing: Option<&'static str>,
}

/// What one Horizon podium placement produced, in
/// Horizon's write order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndPodiumPlacement {
    /// Every `set_block` Horizon issued, torches
    /// included. Apply in order: the bedrock column
    /// overwrites the disc centre and the torches
    /// overwrite air cells. When `active` and the
    /// existing lookup already held the same block kind,
    /// Horizon skipped the cell, so it is absent here.
    pub cells: Vec<PodiumCell>,
    /// Cells Horizon asked to destroy with drops before
    /// overwriting (`destroy_block_without_entity(pos,
    /// true)`; active placements only). The caller owns
    /// the loot; see the module header's REMAINDER note.
    pub destroyed: Vec<(i32, i32, i32)>,
    /// Same cells, same order, with the block name that
    /// was there BEFORE the stamp (the caller's
    /// existing-block lookup, captured at destroy time).
    /// Positions alone cannot drop loot once the cell is
    /// overwritten, so this is the loot contract.
    pub destroyed_blocks: Vec<((i32, i32, i32), String)>,
}

impl EndPodiumPlacement {
    /// Destroyed cells that can actually drop loot:
    /// `destroyed_blocks` minus the names that drop
    /// nothing under vanilla destroy-with-drops --
    /// air / cave_air / void_air (Horizon destroys
    /// them on paper when the disc/skirt replaces
    /// open air, 37 cells over air), the podium's
    /// own unobtainables bedrock / end_portal, and
    /// every other no-drop name in `drops_nothing`
    /// (portals, barrier/command/structure blocks,
    /// fire/fluids, glass without silk touch, ...)
    /// a foreign restamp can find sitting on a
    /// replace-kind cell. Filtering here, not in the
    /// caller, is the contract: server `block_drops`
    /// has no end_portal no-drop arm (see header),
    /// so this list must never hand it one. The
    /// server restamp feeds each entry to a
    /// destroy-loot path (NOT bare
    /// `block_drops(name, None)`, tool-gated player
    /// harvest -- see header WARNING).
    pub fn destroyed_loot_cells(
        &self,
    ) -> Vec<((i32, i32, i32), &str)> {
        self.destroyed_blocks
            .iter()
            .filter(|(_, name)| !drops_nothing(name))
            .map(|(pos, name)| (*pos, name.as_str()))
            .collect()
    }
}

/// Names that drop NOTHING under vanilla
/// destroy-with-drops, so `destroyed_loot_cells`
/// must never hand them to a loot path: air
/// variants, unobtainables (bedrock, portals,
/// gateway, barrier, command/structure blocks,
/// end_portal_frame, reinforced_deepslate,
/// budding_amethyst, spawners, light), Bedrock
/// technical/education blocks (allow/deny/border,
/// invisible_bedrock, jigsaw, camera, info_update,
/// reserved6, moving_block, piston arm collision
/// -- the registry drop column even names
/// info_update/reserved6 themselves, so the server
/// fallback would hand them out), fire and fluids
/// (incl. bubble_column), ice/frosted_ice and
/// powder_snow (bucket/silk only), amethyst buds
/// (only the cluster drops shards), suspicious
/// sand/gravel, and glass/panes (destroy has no
/// silk touch) EXCEPT tinted_glass and the hard
/// glass family, which drop themselves bare-handed
/// in Bedrock (registry drop column + items.rs
/// `block_drops_enchanted` arm) -- the plain
/// `_glass` suffix filter silently ate their loot
/// until pass9. Mirrors server `block_drops`'
/// no-drop set where it has one, plus the names
/// it lacks an arm for -- the same leak shape as
/// end_portal. Deliberately NOT here: packed/blue
/// ice (Bedrock drops them, Java needs silk --
/// the server destroy path decides) and
/// dragon_egg (drops itself).
fn drops_nothing(name: &str) -> bool {
    // Self-dropping glass first: tinted + hard glass
    // (incl. hard stained panes) are lootable even
    // though they match the suffix filter below.
    if name == "minecraft:tinted_glass"
        || name == "minecraft:hard_glass"
        || name == "minecraft:hard_glass_pane"
        || (name.starts_with("minecraft:hard_")
            && (name.ends_with("_stained_glass")
                || name.ends_with("_stained_glass_pane")))
    {
        return false;
    }
    name.is_empty()
        || name.ends_with("_glass")
        || name.ends_with("_glass_pane")
        || matches!(
            name,
            "minecraft:air"
                | "minecraft:cave_air"
                | "minecraft:void_air"
                | "minecraft:bedrock"
                | "minecraft:end_portal"
                | "minecraft:end_gateway"
                | "minecraft:portal"
                | "minecraft:nether_portal"
                | "minecraft:barrier"
                | "minecraft:command_block"
                | "minecraft:chain_command_block"
                | "minecraft:repeating_command_block"
                | "minecraft:structure_block"
                | "minecraft:structure_void"
                | "minecraft:end_portal_frame"
                | "minecraft:reinforced_deepslate"
                | "minecraft:budding_amethyst"
                | "minecraft:spawner"
                | "minecraft:mob_spawner"
                | "minecraft:trial_spawner"
                | "minecraft:light_block"
                | "minecraft:light"
                | "minecraft:fire"
                | "minecraft:soul_fire"
                | "minecraft:water"
                | "minecraft:flowing_water"
                | "minecraft:lava"
                | "minecraft:flowing_lava"
                | "minecraft:glass"
                | "minecraft:glass_pane"
                | "minecraft:unknown"
                | "minecraft:allow"
                | "minecraft:deny"
                | "minecraft:border_block"
                | "minecraft:invisible_bedrock"
                | "minecraft:jigsaw"
                | "minecraft:camera"
                | "minecraft:info_update"
                | "minecraft:reserved6"
                | "minecraft:moving_block"
                | "minecraft:piston_arm_collision"
                | "minecraft:sticky_piston_arm_collision"
                | "minecraft:bubble_column"
                | "minecraft:ice"
                | "minecraft:frosted_ice"
                | "minecraft:powder_snow"
                | "minecraft:small_amethyst_bud"
                | "minecraft:medium_amethyst_bud"
                | "minecraft:large_amethyst_bud"
                | "minecraft:suspicious_sand"
                | "minecraft:suspicious_gravel"
        )
}

/// Exit podium at `origin` (the portal-disc centre),
/// computed live by Horizon's `EndPodiumFeature::place`.
/// `existing(x, y, z)` names the block currently at a
/// cell (Bedrock name, e.g. from
/// `world.block_name(x, y, z, DIM_END)`); Horizon reads
/// it only when `active`, to skip same-kind cells and
/// destroy-with-drops the rest. Unknown names count as
/// "some other block": never same-kind, always replaced.
pub fn end_podium_placement<F, S>(
    active: bool,
    origin: (i32, i32, i32),
    existing: F,
) -> EndPodiumPlacement
where
    F: Fn(i32, i32, i32) -> S,
    S: AsRef<str>,
{
    let feature = horizon_end_podium_feature(active);
    let mut world = RecordingWorld {
        existing,
        origin: [origin.0, origin.1, origin.2],
        writes: Vec::new(),
        destroyed: Vec::new(),
    };
    // The recording world is infallible and Horizon
    // bounds its own work (9x34x9 = 2754 cells, far under
    // its 1,048,576 work limit), so place() cannot fail
    // here; if a future vendored change made it fallible
    // in a new way, a short stamp would fail the shape
    // tests below rather than panic chunk generation.
    let placed =
        feature.place(&mut world, [origin.0, origin.1, origin.2]);
    debug_assert!(placed.is_ok(), "end podium place: {placed:?}");
    let cells = world
        .writes
        .into_iter()
        .map(|([x, y, z], state)| {
            let (name, torch_facing) = bedrock_name(state);
            PodiumCell {
                pos: (x, y, z),
                name,
                torch_facing,
            }
        })
        .collect();
    let destroyed_blocks: Vec<((i32, i32, i32), String)> =
        world
            .destroyed
            .into_iter()
            .map(|([x, y, z], name)| ((x, y, z), name))
            .collect();
    EndPodiumPlacement {
        cells,
        destroyed: destroyed_blocks
            .iter()
            .map(|(pos, _)| *pos)
            .collect(),
        destroyed_blocks,
    }
}

/// Exit-podium cells at the origin portal Y, computed
/// live by Horizon -- drop-in replacement for the old
/// local `dimensions::end_exit_podium_cells` (identical
/// signature and final overlay: bedrock ring + end-stone
/// skirt below, portal disc when `active` else air,
/// air above, bedrock column portal_y..+3; torches are
/// NOT included, see `end_exit_podium_torches`). The
/// existing-block lookup answers "other block" so
/// generation stamps every cell unconditionally, as the
/// local copy did; live restamps that want vanilla
/// skip/destroy semantics use `end_podium_placement`.
#[cfg(test)]
pub fn end_exit_podium_cells(
    active: bool,
) -> Vec<((i32, i32, i32), &'static str)> {
    end_podium_placement(
        active,
        (0, END_EXIT_PORTAL_Y, 0),
        |_, _, _| "minecraft:stone",
    )
    .cells
    .into_iter()
    .filter(|cell| cell.torch_facing.is_none())
    .map(|cell| (cell.pos, cell.name))
    .collect()
}

/// Exit-podium wall torches, from Horizon's own torch
/// writes -- drop-in replacement for the old local
/// `dimensions::end_exit_podium_torches` (identical
/// signature: four `(pos, torch_facing_direction)`
/// pairs on the bedrock column at portal_y+2, facing
/// outward, in Horizon's north/east/south/west order).
#[cfg(test)]
pub fn end_exit_podium_torches(
) -> [((i32, i32, i32), &'static str); 4] {
    let placement = end_podium_placement(
        false,
        (0, END_EXIT_PORTAL_Y, 0),
        |_, _, _| "minecraft:stone",
    );
    let mut torches = [((0, 0, 0), "north"); 4];
    let mut found = 0;
    for cell in placement.cells {
        if let Some(facing) = cell.torch_facing {
            if found < 4 {
                torches[found] = (cell.pos, facing);
            }
            found += 1;
        }
    }
    debug_assert_eq!(found, 4, "Horizon podium torch count");
    torches
}

/// Java state id -> (Bedrock block name, torch facing).
/// Horizon writes only bedrock / end_stone / end_portal
/// / air / wall_torch here; cave_air / void_air exist in
/// the synthetic registry solely because
/// `FeatureBlockBindings::new` requires them, and map to
/// Bedrock air defensively should a vendored change ever
/// write one.
fn bedrock_name(
    state: BlockStateId,
) -> (&'static str, Option<&'static str>) {
    match state {
        BEDROCK => ("minecraft:bedrock", None),
        END_STONE => ("minecraft:end_stone", None),
        END_PORTAL => ("minecraft:end_portal", None),
        TORCH_NORTH => ("minecraft:torch", Some("north")),
        TORCH_EAST => ("minecraft:torch", Some("east")),
        TORCH_SOUTH => ("minecraft:torch", Some("south")),
        TORCH_WEST => ("minecraft:torch", Some("west")),
        AIR | CAVE_AIR | VOID_AIR => ("minecraft:air", None),
        other => {
            // A state outside the synthetic registry
            // means the vendored feature changed;
            // fail loudly in debug instead of silently
            // stamping air over a real cell.
            debug_assert!(false, "podium write of unknown state {other:?}");
            ("minecraft:air", None)
        }
    }
}

/// Bedrock existing-block name -> synthetic Java id, for
/// Horizon's active-mode same-kind test. Only end_stone
/// / air / end_portal can ever be "same kind" (Horizon's
/// `same_blocks` sets); cave_air / void_air keep their
/// own ids so they are destroyed and replaced, exactly
/// as Horizon's name-keyed sets dictate. Everything
/// else maps to bedrock, a state in no same-kind set,
/// i.e. "some other block".
fn existing_id(name: &str) -> BlockStateId {
    match name {
        "minecraft:air" => AIR,
        "minecraft:cave_air" => CAVE_AIR,
        "minecraft:void_air" => VOID_AIR,
        "minecraft:end_stone" => END_STONE,
        "minecraft:end_portal" => END_PORTAL,
        _ => BEDROCK,
    }
}

/// The podium's OWN final blocks that sit inside
/// Horizon's active replace box: the bedrock column
/// (origin..origin+3, whose centre cell the disc
/// replace reads and whose upper cells the air-above
/// replace reads) and the four torches at origin+2
/// (air-above replace). Horizon writes those cells
/// plain AFTER the box loop, so on a re-activation
/// its replace would otherwise see bedrock/torch,
/// judge them not same-kind, and destroy them --
/// dropping four spurious torch items -- before the
/// plain column/torch writes land on top. When the
/// existing block at exactly those cells already is
/// the podium's own final block, report the
/// replace-kind id Horizon is about to write
/// (end_portal at the disc centre, air above), so
/// the cell is skipped like every other same-kind
/// cell and only the unconditional bedrock/torch
/// writes remain. Name-only lookup cannot tell an
/// own torch from a foreign torch at a torch cell
/// (facing unchecked); the plain torch write still
/// overwrites it with the correct facing, so the
/// only difference is no spurious drop. Any OTHER
/// block at those cells (chest, stone, bedrock at
/// a torch cell, torch at a column cell) returns
/// None and destroys exactly as before.
fn own_podium_same_kind(
    origin: [i32; 3],
    position: [i32; 3],
    name: &str,
) -> Option<BlockStateId> {
    let delta = [
        position[0].wrapping_sub(origin[0]),
        position[1].wrapping_sub(origin[1]),
        position[2].wrapping_sub(origin[2]),
    ];
    match delta {
        [0, 0, 0] if name == "minecraft:bedrock" => {
            Some(END_PORTAL)
        }
        [0, 1, 0] | [0, 2, 0] | [0, 3, 0]
            if name == "minecraft:bedrock" =>
        {
            Some(AIR)
        }
        [0, 2, -1] | [1, 2, 0] | [0, 2, 1] | [-1, 2, 0]
            if name == "minecraft:torch" =>
        {
            Some(AIR)
        }
        _ => None,
    }
}

/// The ten-state Java registry Horizon's podium decoder
/// needs: air / cave_air / void_air for the bindings,
/// plus bedrock / end_stone / end_portal and the four
/// wall_torch facings for `EndPodiumFeature::from_json`
/// (its torch decode is `{"id":"wall_torch","properties":
/// {"facing":...}}`, so each facing must be a real state
/// or the codec silently keeps the default).
fn horizon_podium_registry(
) -> horizon_world::registry::BlockRegistry {
    use horizon_core::nbt::Tag;
    let state = |id: &str| {
        Tag::compound([("id", Tag::String(id.into()))])
    };
    let torch = |facing: &str| {
        Tag::compound([
            ("id", Tag::String("minecraft:wall_torch".into())),
            (
                "properties",
                Tag::compound([(
                    "facing",
                    Tag::String(facing.into()),
                )]),
            ),
        ])
    };
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            (
                "DataVersion",
                Tag::Int(horizon_world::DATA_VERSION),
            ),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:air"),
                    state("minecraft:cave_air"),
                    state("minecraft:void_air"),
                    state("minecraft:bedrock"),
                    state("minecraft:end_stone"),
                    state("minecraft:end_portal"),
                    torch("north"),
                    torch("east"),
                    torch("south"),
                    torch("west"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:cave_air", Tag::Int(1)),
                    ("minecraft:void_air", Tag::Int(2)),
                    ("minecraft:bedrock", Tag::Int(3)),
                    ("minecraft:end_stone", Tag::Int(4)),
                    ("minecraft:end_portal", Tag::Int(5)),
                    ("minecraft:wall_torch", Tag::Int(6)),
                ]),
            ),
        ]),
    )
    .expect("synthetic end-podium registry is valid")
}

/// Decode Horizon's podium feature for one `active`
/// value, cached per thread like the gateway lane: the
/// feature owns its bound ids, no registry reference
/// escapes, and restamping on every End entry / dragon
/// death does not re-decode.
fn horizon_end_podium_feature(active: bool) -> EndPodiumFeature {
    thread_local! {
        static CACHE: std::cell::RefCell<
            HashMap<bool, EndPodiumFeature>,
        > = std::cell::RefCell::new(HashMap::new());
    }
    CACHE.with(|cache| {
        if let Some(feature) = cache.borrow().get(&active) {
            return feature.clone();
        }
        // The exact JSON shape EndPodiumFeature::from_json
        // reads: optional "active", default false (the
        // "type" key feature_graph dispatches on is not
        // read by from_json itself).
        let json = format!("{{\"active\":{active}}}");
        let registry = horizon_podium_registry();
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry,
                std::collections::BTreeSet::new(),
            )
            .expect("synthetic end-podium bindings are valid");
        let feature = EndPodiumFeature::from_json(&json, &bindings)
            .expect("end-podium feature JSON is valid");
        cache
            .borrow_mut()
            .insert(active, feature.clone());
        feature
    })
}

/// Recording `FeatureWorld + PlacementContext`: reads
/// answer from writes so far, then the caller's
/// existing-block lookup; writes and destroy requests
/// are recorded in Horizon's order.
struct RecordingWorld<F> {
    existing: F,
    /// Podium origin, for `own_podium_same_kind`.
    origin: [i32; 3],
    writes: Vec<([i32; 3], BlockStateId)>,
    /// (pos, pre-stamp block name) per destroy request.
    destroyed: Vec<([i32; 3], String)>,
}

impl<F, S> FeatureWorld for RecordingWorld<F>
where
    F: Fn(i32, i32, i32) -> S,
    S: AsRef<str>,
{
    type Error = std::convert::Infallible;

    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, Self::Error> {
        if let Some((_, state)) = self
            .writes
            .iter()
            .rev()
            .find(|(at, _)| *at == position)
        {
            return Ok(*state);
        }
        let existing = (self.existing)(
            position[0], position[1], position[2],
        );
        if let Some(same_kind) = own_podium_same_kind(
            self.origin,
            position,
            existing.as_ref(),
        ) {
            return Ok(same_kind);
        }
        Ok(existing_id(existing.as_ref()))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.writes.push((position, state));
        Ok(true)
    }
}

impl<F, S> PlacementContext for RecordingWorld<F>
where
    F: Fn(i32, i32, i32) -> S,
    S: AsRef<str>,
{
    /// Bedrock End build range is y 0..=255; the podium
    /// disc sits at y 64, well inside it.
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext {
        horizon_world::worldgen::anchor::WorldGenerationContext::new(
            0, 256, 63,
        )
    }

    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(0)
    }

    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(255)
    }

    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<i32, PlacementQueryError> {
        // No heightmap in a recording world; podium
        // placement never asks. Unavailable, not a fake 0,
        // so a future vendored read fails visibly.
        Err(PlacementQueryError::Unavailable)
    }

    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.block(position).expect("infallible"))
    }

    /// The one PlacementContext call podium placement
    /// makes: record the destroy-with-drops request for
    /// the caller instead of the trait default's
    /// `Unavailable`, which would make Horizon fail the
    /// whole active placement. Returning true accepts
    /// the request, as a live level would.
    fn destroy_block_without_entity(
        &mut self,
        position: [i32; 3],
        drop_resources: bool,
    ) -> Result<bool, PlacementQueryError> {
        // Honour the flag: vendored Horizon always
        // passes true, but a destroy WITHOUT drops
        // must never enter the loot contract -- the
        // caller would invent items vanilla never
        // dropped. Accept the request either way, as
        // a live level would.
        if !drop_resources {
            return Ok(true);
        }
        // Capture what is being destroyed NOW: after the
        // stamp overwrites the cell the name is gone and
        // no loot can be dropped for it. A cell Horizon
        // already wrote this placement (does not happen
        // in the vendored box loop, which visits each
        // cell once) would report the written name, the
        // same answer `block()` gives.
        let name = match self
            .writes
            .iter()
            .rev()
            .find(|(at, _)| *at == position)
        {
            Some((_, state)) => {
                bedrock_name(*state).0.to_string()
            }
            None => (self.existing)(
                position[0], position[1], position[2],
            )
            .as_ref()
            .to_string(),
        };
        self.destroyed.push((position, name));
        Ok(true)
    }
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn at<'a>(
        cells: &'a [((i32, i32, i32), &'static str)],
        pos: (i32, i32, i32),
    ) -> Option<&'a str> {
        cells
            .iter()
            .rev()
            .find(|(p, _)| *p == pos)
            .map(|(_, name)| *name)
    }

    /// Final overlay after applying writes in order.
    fn final_map(
        placement: &EndPodiumPlacement,
    ) -> HashMap<(i32, i32, i32), &'static str> {
        placement
            .cells
            .iter()
            .map(|cell| (cell.pos, cell.name))
            .collect()
    }

    #[test]
    fn synthetic_registry_ids_are_pinned() {
        let registry = horizon_podium_registry();
        assert_eq!(registry.default_state("minecraft:air"), Some(AIR));
        assert_eq!(
            registry.default_state("minecraft:bedrock"),
            Some(BEDROCK)
        );
        assert_eq!(
            registry.default_state("minecraft:end_stone"),
            Some(END_STONE)
        );
        assert_eq!(
            registry.default_state("minecraft:end_portal"),
            Some(END_PORTAL)
        );
        assert_eq!(
            registry.default_state("minecraft:wall_torch"),
            Some(TORCH_NORTH)
        );
        // Each facing is a distinct real state, or the
        // codec would silently collapse all torches to
        // the default facing.
        for (facing, id) in [
            ("north", TORCH_NORTH),
            ("east", TORCH_EAST),
            ("south", TORCH_SOUTH),
            ("west", TORCH_WEST),
        ] {
            assert_eq!(
                registry
                    .id_by_properties(
                        "minecraft:wall_torch",
                        &[("facing", facing)],
                    ),
                Some(id),
                "wall_torch facing {facing}"
            );
        }
    }

    /// Same pins dimensions.rs puts on the local stamp,
    /// now against Horizon's live output.
    #[test]
    fn active_podium_shape_matches_dimensions_pins() {
        let pod = end_exit_podium_cells(true);
        let oy = END_EXIT_PORTAL_Y;
        assert_eq!(pod.len(), 149);
        assert_eq!(at(&pod, (0, oy, 0)), Some("minecraft:bedrock"));
        assert_eq!(
            at(&pod, (1, oy, 1)),
            Some("minecraft:end_portal")
        );
        assert_eq!(
            at(&pod, (2, oy, 0)),
            Some("minecraft:end_portal")
        );
        assert_eq!(at(&pod, (3, oy, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&pod, (2, oy, 2)), Some("minecraft:bedrock"));
        assert_eq!(
            at(&pod, (0, oy - 1, 0)),
            Some("minecraft:bedrock")
        );
        assert_eq!(
            at(&pod, (3, oy - 1, 0)),
            Some("minecraft:end_stone")
        );
        assert_eq!(
            at(&pod, (0, oy + 3, 0)),
            Some("minecraft:bedrock")
        );
        assert_eq!(
            at(&end_exit_podium_cells(false), (1, oy, 0)),
            Some("minecraft:air")
        );
        // Final active disc: 20 portal cells (the column
        // overwrites the 21st, the centre).
        let placement = end_podium_placement(
            true,
            (0, oy, 0),
            |_, _, _| "minecraft:stone",
        );
        let map = final_map(&placement);
        assert_eq!(
            map.values()
                .filter(|name| **name == "minecraft:end_portal")
                .count(),
            20
        );
        assert_eq!(map.len(), 145);
    }

    #[test]
    fn torches_match_dimensions_pins() {
        let oy = END_EXIT_PORTAL_Y;
        assert_eq!(
            end_exit_podium_torches(),
            [
                ((0, oy + 2, -1), "north"),
                ((1, oy + 2, 0), "east"),
                ((0, oy + 2, 1), "south"),
                ((-1, oy + 2, 0), "west"),
            ]
        );
        // Drop-in cells exclude torches (callers stamp
        // them separately, as with the local copy).
        assert!(end_exit_podium_cells(true)
            .iter()
            .all(|(_, name)| *name != "minecraft:torch"));
    }

    /// Inactive placement is unconditional: Horizon never
    /// reads the existing world and never destroys.
    #[test]
    fn inactive_never_reads_or_destroys() {
        let placement = end_podium_placement(
            false,
            (0, END_EXIT_PORTAL_Y, 0),
            |_, _, _| -> &'static str {
                panic!("inactive podium must not read existing")
            },
        );
        assert_eq!(placement.cells.len(), 153);
        assert!(placement.destroyed.is_empty());
        let map = final_map(&placement);
        assert_eq!(
            map.values()
                .filter(|name| **name == "minecraft:end_portal")
                .count(),
            0
        );
        assert_eq!(
            map.get(&(1, END_EXIT_PORTAL_Y, 0)),
            Some(&"minecraft:air")
        );
    }

    /// Active over air: air-above cells are same-kind and
    /// skipped; the end-stone skirt and portal disc
    /// destroy the air they replace (Horizon replace()).
    #[test]
    fn active_over_air_skips_same_kind_and_destroys_rest() {
        let placement = end_podium_placement(
            true,
            (0, END_EXIT_PORTAL_Y, 0),
            |_, _, _| "minecraft:air",
        );
        assert_eq!(placement.cells.len(), 82);
        assert_eq!(placement.destroyed.len(), 37);
        // No air write survives the skip.
        assert!(placement
            .cells
            .iter()
            .all(|cell| cell.name != "minecraft:air"));
        // Final overlay still the full active podium
        // minus the skipped (already-air) cells.
        let map = final_map(&placement);
        assert_eq!(
            map.values()
                .filter(|name| **name == "minecraft:end_portal")
                .count(),
            20
        );
    }

    /// Active over foreign blocks: every replace-kind
    /// cell destroys first (16 skirt + 71 air-above + 21
    /// disc = 108); bedrock/torch writes never destroy.
    #[test]
    fn active_over_foreign_blocks_destroys_each_replace() {
        let placement = end_podium_placement(
            true,
            (0, END_EXIT_PORTAL_Y, 0),
            |_, _, _| "minecraft:stone",
        );
        assert_eq!(placement.cells.len(), 153);
        assert_eq!(placement.destroyed.len(), 108);
        assert!(placement
            .destroyed
            .iter()
            .all(|pos| placement
                .cells
                .iter()
                .any(|cell| cell.pos == *pos)));
    }

    /// Re-activating an already-active podium is a no-op
    /// for the disc/skirt/air: same-kind everywhere.
    #[test]
    fn active_over_active_podium_skips_replace_cells() {
        let oy = END_EXIT_PORTAL_Y;
        let first = end_podium_placement(
            true,
            (0, oy, 0),
            |_, _, _| "minecraft:stone",
        );
        let map = final_map(&first);
        let second = end_podium_placement(true, (0, oy, 0), |x, y, z| {
            map.get(&(x, y, z))
                .copied()
                .unwrap_or("minecraft:air")
        });
        assert!(second.destroyed.is_empty());
        // Only the unconditional bedrock ring/column and
        // torches are rewritten.
        assert!(second.cells.iter().all(|cell| {
            cell.name == "minecraft:bedrock"
                || cell.name == "minecraft:torch"
        }));
        assert_eq!(second.cells.len(), 45);
    }

    #[test]
    fn origin_offsets_every_cell() {
        let placement = end_podium_placement(
            true,
            (10, 70, -5),
            |_, _, _| "minecraft:stone",
        );
        let map = final_map(&placement);
        assert_eq!(map.get(&(10, 70, -5)), Some(&"minecraft:bedrock"));
        assert_eq!(
            map.get(&(12, 70, -5)),
            Some(&"minecraft:end_portal")
        );
        assert_eq!(map.get(&(13, 69, -5)), Some(&"minecraft:end_stone"));
        assert!(placement.cells.iter().all(|cell| {
            (7..=13).contains(&cell.pos.0)
                && (69..=73).contains(&cell.pos.1)
                && (-8..=-2).contains(&cell.pos.2)
        }));
    }

    /// Destroy-loot contract: names are captured before
    /// the stamp, air destroys drop nothing, foreign
    /// blocks are all lootable, inactive destroys none.
    #[test]
    fn destroyed_blocks_carry_pre_stamp_names() {
        let oy = END_EXIT_PORTAL_Y;
        // Over air: 37 paper destroys, all air, no loot.
        let over_air = end_podium_placement(
            true, (0, oy, 0), |_, _, _| "minecraft:air");
        assert_eq!(over_air.destroyed_blocks.len(), 37);
        assert!(over_air.destroyed_blocks.iter().all(
            |(_, name)| name == "minecraft:air"));
        assert!(over_air.destroyed_loot_cells().is_empty());
        // destroyed and destroyed_blocks stay in lockstep.
        assert_eq!(
            over_air.destroyed,
            over_air.destroyed_blocks.iter()
                .map(|(pos, _)| *pos).collect::<Vec<_>>());
        // Over foreign blocks: every destroy is lootable
        // under its real name.
        let over_stone = end_podium_placement(
            true, (0, oy, 0), |_, _, _| "minecraft:stone");
        assert_eq!(over_stone.destroyed_loot_cells().len(), 108);
        assert!(over_stone.destroyed_loot_cells().iter().all(
            |(_, name)| *name == "minecraft:stone"));
        // A named block on the disc keeps its name (the
        // server drops chest loot, not stone/air).
        let with_chest = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (1, oy, 0) {
                    "minecraft:chest"
                } else if (x, y, z) == (2, oy, 0) {
                    "minecraft:cave_air"
                } else {
                    "minecraft:air"
                }
            });
        let loot = with_chest.destroyed_loot_cells();
        assert_eq!(loot, vec![((1, oy, 0), "minecraft:chest")]);
        assert!(with_chest.destroyed_blocks.iter().any(
            |(pos, name)| *pos == (2, oy, 0)
                && name == "minecraft:cave_air"));
        // Inactive: no destroys, no loot, whatever exists.
        let inactive = end_podium_placement(
            false, (0, oy, 0), |_, _, _| "minecraft:stone");
        assert!(inactive.destroyed_blocks.is_empty());
        assert!(inactive.destroyed_loot_cells().is_empty());
    }
    /// Pass6 contract edges the server lane relies on:
    /// destroyed positions are unique, in Horizon
    /// order, and each is overwritten by a later cell;
    /// bedrock/end_portal are destroyed (recorded in
    /// destroyed_blocks) but NEVER reach the loot
    /// list -- server block_drops has no end_portal
    /// no-drop arm, so the filter is pinned here;
    /// column/torch foreign blocks
    /// ARE destroyed (they sit in the air/disc
    /// replace box) before the plain write lands.
    #[test]
    fn destroy_loot_contract_edges() {
        let oy = END_EXIT_PORTAL_Y;
        let over_stone = end_podium_placement(
            true, (0, oy, 0), |_, _, _| "minecraft:stone");
        let mut seen = std::collections::HashSet::new();
        assert!(over_stone.destroyed.iter()
            .all(|pos| seen.insert(*pos)),
            "destroyed positions unique");
        // Loot list preserves destroyed order.
        assert_eq!(
            over_stone.destroyed_loot_cells().iter()
                .map(|(pos, _)| *pos).collect::<Vec<_>>(),
            over_stone.destroyed);
        // Bedrock on the disc + end_portal on the skirt
        // are destroyed and recorded, but filtered out
        // of the loot list; a stone beside them is not.
        let hard = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (1, oy, 0) {
                    "minecraft:bedrock"
                } else if (x, y, z) == (3, oy - 1, 0) {
                    "minecraft:end_portal"
                } else if (x, y, z) == (-1, oy, 0) {
                    "minecraft:stone"
                } else if (x, y, z) == (0, oy, 1) {
                    "minecraft:void_air"
                } else {
                    "minecraft:air"
                }
            });
        assert!(hard.destroyed_blocks.contains(
            &((1, oy, 0), "minecraft:bedrock".to_string())));
        assert!(hard.destroyed_blocks.contains(
            &((3, oy - 1, 0),
              "minecraft:end_portal".to_string())));
        assert!(hard.destroyed_blocks.contains(
            &((0, oy, 1), "minecraft:void_air".to_string())));
        assert_eq!(hard.destroyed_loot_cells(),
            vec![((-1, oy, 0), "minecraft:stone")]);
        // Same-kind end_portal ON the disc is skipped
        // outright: not destroyed, not rewritten.
        let disc = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (1, oy, 0) {
                    "minecraft:end_portal"
                } else {
                    "minecraft:air"
                }
            });
        assert!(!disc.destroyed.contains(&(1, oy, 0)));
        assert!(disc.cells.iter().all(
            |cell| cell.pos != (1, oy, 0)));
        // Chest on the bedrock column and on a torch
        // cell: the air-above replace destroys both
        // (loot) before the plain column/torch writes
        // land on top.
        let column = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (0, oy + 1, 0)
                    || (x, y, z) == (1, oy + 2, 0)
                {
                    "minecraft:chest"
                } else {
                    "minecraft:air"
                }
            });
        assert_eq!(column.destroyed_loot_cells(), vec![
            ((0, oy + 1, 0), "minecraft:chest"),
            ((1, oy + 2, 0), "minecraft:chest"),
        ]);
        let map = final_map(&column);
        assert_eq!(map.get(&(0, oy + 1, 0)),
            Some(&"minecraft:bedrock"));
        assert_eq!(map.get(&(1, oy + 2, 0)),
            Some(&"minecraft:torch"));
        // Chest on inner bedrock (0,oy-1,0) and on
        // the outer ring (3,oy,0): plain bedrock
        // writes, never destroyed, no loot.
        let ring = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (0, oy - 1, 0)
                    || (x, y, z) == (3, oy, 0)
                {
                    "minecraft:chest"
                } else {
                    "minecraft:air"
                }
            });
        assert!(ring.destroyed_loot_cells().is_empty());
        // Mixed same-kind: end_stone already on the
        // skirt is skipped (not destroyed, not
        // rewritten) while the air disc still destroys.
        let mixed = end_podium_placement(
            true, (0, oy, 0), |_, y, _| {
                if y == oy - 1 {
                    "minecraft:end_stone"
                } else {
                    "minecraft:air"
                }
            });
        assert!(mixed.destroyed.iter()
            .all(|pos| pos.1 != oy - 1));
        assert!(mixed.cells.iter().all(|cell|
            !(cell.pos.1 == oy - 1
                && cell.name == "minecraft:end_stone")));
    }
    /// Pass8: every Horizon cell/torch satisfies the
    /// dimensions shape allowlists (`podium_cell_in_
    /// shape` / `podium_torch_allowed`, private there,
    /// bounds mirrored here), active and inactive, so
    /// the generation/fight wrapper clips nothing.
    /// A vendored stamp expansion fails here first.
    #[test]
    fn every_cell_satisfies_dimensions_allowlists() {
        let oy = END_EXIT_PORTAL_Y;
        for active in [true, false] {
            let placement = end_podium_placement(
                active, (0, oy, 0), |_, _, _| "minecraft:stone");
            assert_eq!(placement.cells.len(), 153);
            for cell in &placement.cells {
                match cell.torch_facing {
                    Some(facing) => {
                        assert_eq!(cell.name, "minecraft:torch");
                        assert_eq!(cell.pos.1, oy + 2);
                        assert_eq!(
                            cell.pos.0.abs() + cell.pos.2.abs(), 1);
                        assert!(matches!(facing,
                            "north" | "east" | "south" | "west"));
                    }
                    None => {
                        assert!(cell.pos.0.abs() <= 3
                            && cell.pos.2.abs() <= 3
                            && (oy - 1..=oy + 3)
                                .contains(&cell.pos.1),
                            "cell out of shape: {cell:?}");
                        assert!(matches!(cell.name,
                            "minecraft:bedrock"
                            | "minecraft:end_stone"
                            | "minecraft:end_portal"
                            | "minecraft:air"),
                            "cell name not allowlisted: {cell:?}");
                    }
                }
            }
        }
        // Deterministic across the thread-local cache.
        assert_eq!(
            end_podium_placement(true, (0, oy, 0),
                |_, _, _| "minecraft:stone"),
            end_podium_placement(true, (0, oy, 0),
                |_, _, _| "minecraft:stone"));
    }

    /// Pass8: the widened no-drop filter, pinned name
    /// by name. Each name fills the whole replace box:
    /// Horizon destroys all 108 replace cells and
    /// records them, but none may reach the loot list
    /// (server destroy path has no no-drop arm for
    /// several of these -- the end_portal leak shape).
    /// Ambiguous/kept names stay lootable in full.
    #[test]
    fn destroyed_loot_filter_is_pinned_name_by_name() {
        let oy = END_EXIT_PORTAL_Y;
        for name in [
            "", "minecraft:unknown",
            "minecraft:air", "minecraft:cave_air",
            "minecraft:void_air", "minecraft:bedrock",
            "minecraft:end_gateway", "minecraft:portal",
            "minecraft:nether_portal", "minecraft:barrier",
            "minecraft:command_block",
            "minecraft:chain_command_block",
            "minecraft:repeating_command_block",
            "minecraft:structure_block",
            "minecraft:structure_void",
            "minecraft:end_portal_frame",
            "minecraft:reinforced_deepslate",
            "minecraft:budding_amethyst",
            "minecraft:spawner", "minecraft:mob_spawner",
            "minecraft:trial_spawner",
            "minecraft:light_block", "minecraft:light",
            "minecraft:fire", "minecraft:soul_fire",
            "minecraft:water", "minecraft:flowing_water",
            "minecraft:lava", "minecraft:flowing_lava",
            "minecraft:glass", "minecraft:glass_pane",
            "minecraft:stained_glass",
            "minecraft:stained_glass_pane",
            // Pass9: technical/education blocks, ice
            // family, buds, suspicious blocks.
            "minecraft:allow", "minecraft:deny",
            "minecraft:border_block",
            "minecraft:invisible_bedrock",
            "minecraft:jigsaw", "minecraft:camera",
            "minecraft:info_update", "minecraft:reserved6",
            "minecraft:moving_block",
            "minecraft:piston_arm_collision",
            "minecraft:sticky_piston_arm_collision",
            "minecraft:bubble_column", "minecraft:ice",
            "minecraft:frosted_ice", "minecraft:powder_snow",
            "minecraft:small_amethyst_bud",
            "minecraft:medium_amethyst_bud",
            "minecraft:large_amethyst_bud",
            "minecraft:suspicious_sand",
            "minecraft:suspicious_gravel",
        ] {
            // air/end_portal are same-kind on part of
            // the box, so they destroy fewer than 108;
            // the loot assertion is the contract.
            let placement = end_podium_placement(
                true, (0, oy, 0), |_, _, _| name);
            assert!(placement.destroyed_loot_cells().is_empty(),
                "{name:?} must never reach the loot list");
            assert_eq!(placement.destroyed.len(),
                placement.destroyed_blocks.len());
        }
        for name in [
            "minecraft:stone", "minecraft:chest",
            "minecraft:packed_ice", "minecraft:blue_ice",
            "minecraft:dragon_egg",
            "minecraft:obsidian", "minecraft:grass_block",
            // Pass9: self-dropping glass -- the plain
            // `_glass` suffix filter ate these until
            // the exemption landed (registry drop
            // column + items.rs enchanted arm).
            "minecraft:tinted_glass",
            "minecraft:hard_glass",
            "minecraft:hard_glass_pane",
            "minecraft:hard_white_stained_glass",
            "minecraft:hard_white_stained_glass_pane",
        ] {
            let placement = end_podium_placement(
                true, (0, oy, 0), |_, _, _| name);
            assert_eq!(placement.destroyed.len(), 108, "{name}");
            assert_eq!(
                placement.destroyed_loot_cells().len(), 108,
                "{name} stays lootable for the server path");
        }
    }

    /// Pass8: own-podium boundary edges. A torch at a
    /// torch cell (any facing -- name-only lookup) is
    /// not destroyed, but the plain write still lands
    /// the correct facing; bedrock at a torch cell and
    /// a torch at a column cell are foreign there and
    /// DO destroy (bedrock recorded, filtered from
    /// loot; torch lootable).
    #[test]
    fn own_podium_boundary_edges() {
        let oy = END_EXIT_PORTAL_Y;
        let own_torch = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (1, oy + 2, 0) {
                    "minecraft:torch"
                } else {
                    "minecraft:air"
                }
            });
        assert!(!own_torch.destroyed.contains(&(1, oy + 2, 0)));
        assert!(own_torch.destroyed_loot_cells().is_empty());
        assert!(own_torch.cells.iter().any(|cell|
            cell.pos == (1, oy + 2, 0)
                && cell.torch_facing == Some("east")));
        let foreign = end_podium_placement(
            true, (0, oy, 0), |x, y, z| {
                if (x, y, z) == (1, oy + 2, 0) {
                    "minecraft:bedrock"
                } else if (x, y, z) == (0, oy + 1, 0) {
                    "minecraft:torch"
                } else {
                    "minecraft:air"
                }
            });
        assert!(foreign.destroyed_blocks.contains(
            &((1, oy + 2, 0), "minecraft:bedrock".to_string())));
        assert_eq!(foreign.destroyed_loot_cells(),
            vec![((0, oy + 1, 0), "minecraft:torch")]);
        let map = final_map(&foreign);
        assert_eq!(map.get(&(1, oy + 2, 0)),
            Some(&"minecraft:torch"));
        assert_eq!(map.get(&(0, oy + 1, 0)),
            Some(&"minecraft:bedrock"));
    }

    /// Pass10 fight cycle: deactivation over an
    /// active podium (re-summon) is unconditional --
    /// destroys nothing, portal disc overwritten
    /// lootless -- and re-activation over that
    /// inactive podium (dragon death) skips every
    /// same-kind skirt/air-above cell, paper-
    /// destroys only the 20 non-centre air disc
    /// cells (centre is own bedrock), and loots
    /// nothing. The two transitions every fight
    /// actually makes, pinned end to end.
    #[test]
    fn deactivation_and_reactivation_cycle() {
        let oy = END_EXIT_PORTAL_Y;
        let active = end_podium_placement(
            true, (0, oy, 0), |_, _, _| "minecraft:stone");
        let active_map = final_map(&active);
        let lookup = |map: &HashMap<(i32, i32, i32), &'static str>| {
            let map = map.clone();
            move |x, y, z| {
                map.get(&(x, y, z))
                    .copied()
                    .unwrap_or("minecraft:air")
            }
        };
        // Re-summon: inactive stamp over the active
        // podium reads nothing, destroys nothing,
        // and the final overlay has no portal left.
        let inactive = end_podium_placement(
            false, (0, oy, 0), lookup(&active_map));
        assert_eq!(inactive.cells.len(), 153);
        assert!(inactive.destroyed.is_empty());
        assert!(inactive.destroyed_loot_cells().is_empty());
        let inactive_map = final_map(&inactive);
        assert_eq!(inactive_map.len(), 145);
        assert_eq!(
            inactive_map.values()
                .filter(|name| **name == "minecraft:end_portal")
                .count(),
            0);
        // Dragon death: active stamp over the
        // inactive podium. Skirt (16) and air-above
        // (71) are same-kind/own-podium and skipped;
        // the disc centre is own bedrock (skipped);
        // the other 20 disc cells destroy air on
        // paper. Writes = 45 unconditional bedrock/
        // torch + 20 portal = 65, loot empty, final
        // overlay identical to the first activation.
        let again = end_podium_placement(
            true, (0, oy, 0), lookup(&inactive_map));
        assert_eq!(again.cells.len(), 65);
        assert_eq!(again.destroyed.len(), 20);
        assert!(again.destroyed.iter()
            .all(|pos| pos.1 == oy && *pos != (0, oy, 0)));
        assert!(again.destroyed_blocks.iter()
            .all(|(_, name)| name == "minecraft:air"));
        assert!(again.destroyed_loot_cells().is_empty());
        assert_eq!(
            again.cells.iter()
                .filter(|cell| cell.name == "minecraft:end_portal")
                .count(),
            20);
        // Skipped cells keep their inactive-overlay
        // value, so merge before comparing overlays.
        let mut merged = inactive_map.clone();
        for cell in &again.cells {
            merged.insert(cell.pos, cell.name);
        }
        assert_eq!(merged, active_map);
    }

    /// Pass9: a destroy WITHOUT drops never enters
    /// the loot contract. Vendored Horizon always
    /// passes `drop_resources=true`; the adapter
    /// honours the flag anyway so a vendored change
    /// cannot make the caller invent loot.
    #[test]
    fn destroy_without_drops_records_nothing() {
        let mut world = RecordingWorld {
            existing: |_, _, _| "minecraft:chest",
            origin: [0, END_EXIT_PORTAL_Y, 0],
            writes: Vec::new(),
            destroyed: Vec::new(),
        };
        assert_eq!(
            world.destroy_block_without_entity(
                [1, END_EXIT_PORTAL_Y, 0], false),
            Ok(true));
        assert!(world.destroyed.is_empty());
        assert_eq!(
            world.destroy_block_without_entity(
                [1, END_EXIT_PORTAL_Y, 0], true),
            Ok(true));
        assert_eq!(world.destroyed, vec![
            ([1, END_EXIT_PORTAL_Y, 0],
             "minecraft:chest".to_string())]);
    }

}

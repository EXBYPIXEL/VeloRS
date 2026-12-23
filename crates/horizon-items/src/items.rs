//! Items from vanilla's default-component reports, block<->item mapping,
//! tool mining rules and block loot tables (`LootTable`/`LootPool` semantics
//! for the condition, entry and modifier types used by block drops).
//!
//! Bedrock status (honest demotion, not a live claim): the live-src slice
//! is `ItemStack`/`Items`/`BlocksAttacks`/`CRAFT_REMAINDERS`/
//! `ItemConsumable`/`ConsumeEffect`/`bedrock_craft_remainder`/
//! `fire_starter_sound`/
//! `fire_starter_pitch` (callers in
//! `src/items.rs`, `src/crafting.rs`, `src/containers.rs`,
//! `src/gameplay.rs`, `src/server.rs`), `parse_consumable`/
//! `parse_death_effects` and `Items::{get,instrument,
//! insert_mob_visibility_component,insert_goat_horn_instruments}`
//! plus `TagRegistry` (Route B catalog build/read in
//! `src/items.rs`), `loot_query::bedrock_beehive_interact_loot`
//! (`src/server.rs` dispenser-shear and hand-harvest hive rolls,
//! local honeycomb literal deleted there; the rest of
//! `loot_query` and the loot-roll cluster below stay
//! crate-internal), `bedrock_weapon_damage`
//! (Bedrock melee table; `src/gameplay.rs`/`src/entities.rs`
//! `weapon_damage` delegate, both local tables deleted),
//! `BEDROCK_COLOR_AUX_NAMES`/
//! `BEDROCK_BANNER_COLOR_AUX_NAMES` (root `src/items.rs`
//! creative-variant naming and `src/registry.rs` aux
//! resolution; both local tables deleted), `bedrock_drop_count`
//! (the handleKeybinds drop count, Bedrock-harmonized to an
//! explicit stack-request count; caller `src/inventory.rs`
//! stack-request `Drop` arm, its inline clamps deleted), plus
//! `Items::{empty,set_tags,
//! tag_members,item_in_tag,mining_damage,mining_speed,weapon_damage,
//! weapon_disable_blocking,villager_food,villager_food_points,
//! can_destroy_block}` (`villager_food` via
//! `src/entities.rs` `BedrockHorizonLevel::apply_back` over the Route B
//! catalog, whose `catalog_definition` projects the component; the
//! local `villager_food_of` table there, which wrongly credited cooked
//! beef/porkchop 4, is deleted; `src/villager.rs::food_points`
//! now delegates to `Items::villager_food_points` over that
//! catalog, its local table deleted) (`mining_speed` via `src/server.rs`
//! `effective_tool_speed` over the Route B catalog, gated by the
//! local tool-type match because the catalog projects no tool
//! rules/block tags yet, so its speed is `tool_default_speed`; the
//! shears (leaves/cobweb/wool/default) and sword-cobweb rule
//! speeds that catalog cannot
//! project are `bedrock_tool_rule_speed`, same caller, its inline
//! specials deleted; `bedrock_held_tool`, same caller plus
//! `tool_compatible`/tool-wear gate, its inline
//! `held_tool_info` deleted)
//! (`can_destroy_block` via `src/server.rs` `attack_block`/`break_block`
//! over the Route B catalog, whose `horizon_item_definition` projects
//! swords' `can_destroy_blocks_in_creative: false`; creative sword
//! breaks were previously allowed, no local table existed) and
//! `ItemInfo` fields read through the
//! Route B catalog `src/items.rs` builds locally (not `Items::load`/
//! `catalog`, which have no production caller today). The rest of this
//! body is vendored/internal or test-only; dead surface below is demoted
//! `pub(crate)`/`#[cfg(test)]`: the whole loot-roll cluster
//! (`block_drops`/`loot_table*`/`entity_drops*`/`BlockLootRoll`/
//! `LootLevels`/`BlockLootLevels`/`set_loot_tables`), tool mining
//! (`correct_for_drops`/
//! `stack_max_damage`/`mining_damage_capacity`), song
//! (`Song`/`Items::songs`; the vanilla `jukebox_song` comparator/length
//! slice of `condition_files` is live in `src/containers.rs`/`src/server.rs`
//! instead), `parse_consume_effect`, `load_tags`
//! and `install_declared_fluids`
//! (no production installer; only `tag_tests` calls it, so declared
//! fluids never reach `frozen_registry_ids` in production). None of
//! those has a caller outside this crate (grep-verified 2026-12-16);
//! re-`pub` only together with a real production caller and deletion
//! of the local duplicate it replaces (the `src/server.rs` block-drop
//! selection body is deleted; live path is `bedrock_block_drops` below,
//! loot-table cluster still awaits loaded tables).
//! Compile-enforced demotion (grep `src/` + `crates/`, 2026-12-17):
//! `ItemInfo::is`, `BlocksAttacks::bare`, `ItemStack::same_extra`,
//! `Items::{with_tags,load,catalog,block_in_tag,entity_type_in_tag,
//! fluid_in_tag}`, `Instrument::use_ticks`, `take_held_drop` and the
//! `#[cfg(test)]` `fluid_tag_list`/`bucket_contents` were `pub(crate)`
//! (private since the wave-2 demote below; same-file tests only)
//! (same-crate/test callers only; `load`/`catalog`/`with_tags`/
//! `entity_type_in_tag`/`fluid_in_tag`/`take_held_drop` have no
//! production caller anywhere, `block_in_tag`'s is same-crate
//! `enchant::default_enchant_power`). Fields with no external reader
//! are likewise `pub(crate)`: `ToolRule::{blocks,speed,correct}`,
//! (`ConsumeEffectSpec` fields stay `pub`: `id`/`duration`/`amplifier`
//! are read in `src/items.rs` and `ambient`/`show_particles`/
//! `show_icon` in `src/server.rs::apply_consume_effects`),
//! `Instrument::{sound,range,durability_damage}` (`use_duration` is
//! read in `src/items.rs`), and `Items::{block_tags,fluid_tags,
//! item_tag_order,block_tag_order,fluid_tag_order,biome_tag_order,
//! structure_tag_order,entity_type_tags,enchantments}` (external
//! readers/writers use `items`/`block_items`/`component_registry`/
//! `component_defaults`/`order`/`registry_order`/`item_tags` and
//! `set_tags`/`tag_members`/`item_in_tag` instead). Exceptions that
//! stay `pub` without a production caller, not live claims:
//! `BlocksAttacks::of_stack` (only external caller is a `src/items.rs`
//! test; demoting would break the root test compile) and
//! `Items::for_tests` (`test-support` feature, horizon-gameplay
//! tests). `Song`/`MobVisibility`/`BlockLootRoll` fields are
//! `pub(crate)` like their structs (same-crate readers/literal
//! construction only: `ingredient_defaults`, `loot_query`,
//! `loot_predicate_tests`). `ItemInfo`/
//! `BlocksAttacks`/`BlockReduction`/`ItemStack` fields stay `pub`
//! because `src/` constructs those literals (`..Default::default()`
//! included); that visibility is not a live-surface claim.
//! Mob visibility is live: the Route B catalog in `src/items.rs`
//! records each mob head's component via
//! `insert_mob_visibility_component`, and `src/entities.rs`
//! detection reads `Items::worn_visibility` (the hard-coded
//! head/species table there is deleted). Types that stay `pub` only
//! because they appear in public fields/signatures (`ToolRule`,
//! `ConsumeEffectSpec`, `BlockReduction`) are not thereby live.
//! Goat-horn instruments are live: `condition_files`' embedded vanilla
//! `instrument` definitions own the variant->sound/name tables the
//! Bedrock cue in `src/animations.rs` and creative aux naming in
//! `src/items.rs` read (their local tables are deleted), and
//! `Items::insert_goat_horn_instruments` seeds the Route B catalog's
//! instrument registry/tag order so `Items::instrument` resolves a
//! horn stack there. Id-spelling harmonization (2026-12-17):
//! `Items::get` (hence `villager_food*`/`mining_speed`/
//! `can_destroy_block`/`mining_damage`/`weapon_*`),
//! `worn_visibility`, `tag_members`/`item_in_tag`, the
//! goat-horn stack gate and `bedrock_craft_remainder` all
//! accept the bare Bedrock spelling (and `:path`/`#tag` where
//! an id/tag is taken) via the default `minecraft:` namespace,
//! exact key first, foreign namespaces never falling back;
//! before this a bare held/armor id silently missed the
//! Route B catalog those callers read. The same spelling rule
//! now covers block matching (`block_in_tag`/`block_matches`/
//! stack `tool` rules: bare/`:path`/`#tag` and `[state]`-suffixed
//! Bedrock block names match the qualified rule/tag entries) and
//! the empty-stack gate (bare/`:air` is air; `custom:air` is not).
//! Remaining-`pub` audit
//! (same date, grep `src/` + `crates/`): every other `pub`
//! method/free fn/re-export has a production caller in `src/`
//! or horizon-gameplay (`tag_members`/`item_in_tag` there),
//! and `ItemInfo`/`BlocksAttacks`/`BlockReduction`/
//! `ItemStack` fields cannot demote further: `src/` builds
//! those literals (with `..Default::default()`, which still
//! requires every field visible), so field visibility is
//! compile-enforced, not a live claim for fields no external
//! code reads. Duplicate note: `src/packets.rs::ItemStack` (Bedrock wire stack:
//! name/count/meta/stack_id/block_runtime_id/LE-NBT/bundle) is a parallel
//! model to this module's Java component `ItemStack`, and the local
//! `src/items.rs`/`src/crafting.rs`/`src/inventory.rs` bodies still run
//! alongside this crate. Single-owning the wire stack on this model needs
//! wire-format conversion proof (integrator work); it is not wired or
//! deleted here, and this module is not completely fully live until then.
//! Id-storage harmonization (2026-12-17): `set_tags`/`with_tags`,
//! `insert_mob_visibility_component`, the `holder_set` resolver,
//! `entity_spec`/`frozen_registry_ids` and `load_with`'s id fields
//! (use/crafting remainder, equip sound/asset, jukebox song incl.
//! its `{song}` object form, model, tooltip, block transformer,
//! template, modifier type/id, tool-rule blocks, component keys)
//! now store the default-namespace spelling `identifier_id` owns,
//! so a bare Bedrock spelling written once is found by the
//! qualified lookup (and vice versa); `load_songs` reads its sound
//! through `sound_event` like every other sound field instead of a
//! hand-rolled copy that kept bare ids bare. `with_tags` delegates
//! its block/item arms to `set_tags` (one tag-storage owner).
//! Dead-code warnings (snap-20261217-143047, this file only):
//! `Song` fields/`finished`, `install_declared_fluids`, the
//! loot-roll cluster methods above, `BlockLootLevels`/
//! `BlockLootRoll` and `EntitySlots` carry
//! `#[cfg_attr(not(test), allow(dead_code))]` -- that silences
//! the warning, it is not a live claim: none has a production
//! caller today. Wiring blocker (integrator-owned shared
//! callers, not edited here): block/entity drops still run
//! the local `src/server.rs` `block_drops` /
//! `src/items.rs` `block_drops_enchanted` bodies, and the
//! wire stack is still `src/packets.rs::ItemStack`; until an
//! integrator wires this crate's loot roll in and deletes
//! those local duplicates, this module is not completely
//! fully live. Caller prep (2026-12-17): the loot-roll
//! cluster and `Items::load` now accept the spellings a
//! Bedrock caller actually passes -- bare/`:path` table and
//! entity ids (foreign namespaces kept whole, never folded
//! into `minecraft:`), a bare-stored table catalog, and
//! bare block/item ids in `load`'s binding files -- and a
//! root roll marks its table visited under the canonical
//! id, so a self-nesting table cannot re-enter itself
//! under a different spelling (or, via `loot_table_from`/
//! `entity_drops*`, at all: those roots marked nothing). The
//! block root marks it too: `block_drops` enters the id
//! `block_loot_table` resolved (standing block's for a wall
//! variant, canonical over a bare-stored catalog key) around
//! `block_drops_raw`, whose roll marked nothing, so a
//! self-nesting block table no longer rolls itself twice.
//! Pool/entry arithmetic harmonized with horizon-world's loot
//! engine (2026-12-17): a pool with no `rolls` rolls once (the
//! codec default; explicit 0 still rolls nothing), and entry
//! choice uses `EntryBase.getWeight(luck)` =
//! `max(floor(weight + quality * luck), 0)`, filtering
//! non-positive effective weights before the draw, so a lone
//! weight-0 entry drops nothing. No constructor binds luck yet
//! (all pass 0.0), so the quality term is engine-side only until
//! an integrator wires a luck-bearing caller; no loot table data
//! was added or invented for this.
//! Still `pub(crate)`: re-`pub` lands with the integrator's
//! production caller and duplicate deletion, per above.
//! Re-audit (2026-12-18, grep `src/` + `crates/`): no further
//! demotion is compile-safe today. Every remaining `pub`
//! fn/method/re-export has a production caller outside this
//! crate -- including `bedrock_block_drops` + `DropRng`
//! (`src/server.rs` `block_drops` delegates to it and
//! `entities::Rng` implements the trait; the local selection
//! body there is gone, but `src/items.rs`
//! `block_drops_enchanted` still runs alongside, so the
//! loot-table cluster above stays unwired and this module
//! is still not completely fully live) and the
//! `condition_files` re-exports (`goat_horn_*` in
//! `src/animations.rs`/`src/items.rs`, `jukebox_*` in
//! `src/containers.rs`/`src/server.rs`) -- except the two
//! documented exceptions (`BlocksAttacks::of_stack`,
//! root-test-only; `Items::for_tests`, `test-support`).
//! `ToolRule`/`ConsumeEffectSpec`/`Instrument` have no
//! external name use but cannot demote: they appear in the
//! `pub` `ItemInfo::tool` field, the `pub` `ConsumeEffect`
//! variant and `Items::instrument`'s return type
//! respectively; that visibility is compile-enforced, not
//! a live claim. Likewise `Items`' `pub` fields all have
//! external readers/writers (Route B build in
//! `src/items.rs`, `item_tags` in horizon-gameplay
//! `piglins`), and `ItemInfo`/`BlocksAttacks`/
//! `BlockReduction`/`ItemStack` fields stay `pub` only
//! because `src/` builds those literals. No data was
//! added or invented; prepared resources for `load`/
//! `catalog` remain absent, so they stay `pub(crate)`
//! with no production caller.
//! Loot id-spelling unification (2026-12-18): `match_tool`,
//! tag-entry `tag_items`, `set_name`'s target and
//! `set_components`' patch keys now read through the one
//! `identifier_id`/`item_in_tag`/`tag_members` owner instead
//! of hand-rolled copies (a qualified `set_name` target was
//! stored `minecraft:minecraft:…`, a `:food` patch key stayed
//! unqualified, `match_tool` was exact-only). Still crate-
//! internal loot, not a live claim; blocker unchanged below.
//! Demoted in the same re-audit: `Items::{set_loot_tables,
//! loot_table_count,has_loot_table,loot_table_ids,
//! roll_loot_table}` are `pub(crate)` -- no production
//! caller installs or rolls loot tables today (grep
//! `src/` + `crates/`, 2026-12-18; only this file's tests
//! and internal `has_loot_table` gate), no loot data ships
//! in this repo, and `load`/`catalog` likewise stay
//! `pub(crate)` until a prepared data root exists.
//! Re-`pub` lands only with the integrator's real caller
//! (Route B catalog builder installing a
//! `horizon_world::loot::shared_tables` snapshot, missing
//! table = `None` with Bedrock fallback kept) and deletion
//! of the local duplicate it replaces; until then this is
//! not live loot.
//! Wave-2 demote/duplicate (2026-12-18, grep `src/` +
//! `crates/`): `MOD_*` root-file consts, `parse_instrument`,
//! `matches_block_state` and the `#[cfg(test)]`
//! `fluid_tag_list`/`bucket_contents` are private -- every
//! caller is in this file, so `pub(crate)` overstated the
//! surface. The asked-level adapter duplicated in
//! `entity_drops_asked`/`entity_drops_asked_with_target`
//! (both still `pub(crate)`, zero callers anywhere) now has
//! one owner, private `entity_drops_asked_with`. No further
//! `pub` demote is compile-safe: each remaining `pub`
//! fn/method/re-export was re-grepped to a production
//! caller outside this crate (the two documented
//! exceptions above aside), and the other `pub(crate)`
//! prep (`load`/`catalog`/loot-roll/`with_tags`/tag views)
//! stays for the integrator. Blockers unchanged: prepared
//! resources absent, local `src/items.rs`
//! `block_drops_enchanted` + wire `src/packets.rs::ItemStack`
//! duplicates are integrator-owned, not deleted here.
//! Production loot load (2026-12-18, EXBY decision): the
//! loot-roll cluster now has a production caller in this
//! file -- `bedrock_block_drops` (called by `src/server.rs`
//! `block_drops`) lazily loads the vanilla datapack loot
//! tables once (`production_loot_items`: `BH_LOOT_ROOT`, else
//! a `datapack/` or `.local-bundle/datapack/` beside the
//! working/exe dir or the bundle env dirs, validated by
//! `data/minecraft/loot_table/`; tables + predicates + item/
//! block tags via `shared_tables`/`load_predicates`/
//! `load_tags`, installed with `set_loot_tables`) and rolls
//! `blocks/<name>` for a correct-tool break, so the loaded
//! table -- not the hand table below -- owns drop selection
//! where it exists (the two duplicate selections are one:
//! hand table is fallback only when no data root/table, the
//! no-bundle mode). Duplicate stacks from either path merge
//! into one row per item (`merge_duplicate_drops`). The
//! roll takes the fallback's spellings (bare/`:path`/
//! `[state]`-suffixed block names) and a foreign namespace
//! rolls its own loaded `blocks/<path>` table, never a
//! vanilla one (2026-12-18; both silently kept the fallback
//! before, and a bare rolled `cobweb` dropped the Java name
//! instead of Bedrock `web`). Honest
//! limits: no loot data ships in the repo/binary (fetch-at-
//! install bundle still carries no `loot_table` leg, so a
//! stock install without a datapack beside it keeps the
//! fallback). This file's side of silk/fortune/state:
//! `bedrock_block_drops_with_context` takes the caller's
//! silk/fortune + Java-named state properties and rolls the
//! loaded table with them bound (TOOL enchantments, block
//! id, properties), and plain/stained glass rolls under
//! silk instead of being gated out before the table; the
//! no-data fallback now answers the full silk/fortune/
//! growth selection the local `src/items.rs`
//! `block_drops_enchanted` duplicate owns (every silk row
//! beyond glass/ice, ore/uniform-bonus fortune, crop
//! growth from `growth`/`age`, and its plain rows), so
//! that duplicate is deletable by the integrator without
//! changing no-bundle drops -- deleting it and its
//! server arm is integrator-owned, not done here. The
//! fallback is gate-respecting where the duplicate was
//! not (silk on a too-low/wrong tool drops nothing, as
//! vanilla harvest requires), and leaves keep the
//! bundle/registry pools (independent sapling/apple/
//! stick 1..=2 rolls, mangrove stick-only) with the
//! duplicate's fortune chance tables. Not phone-proven.
//! Loot-load audit (2026-12-19): the local datapack tree
//! carries 1,447 loot tables (incl. `blocks/stone`,
//! `blocks/diamond_ore`, `blocks/wheat`,
//! `blocks/oak_leaves`), 3 predicates and 236 item tags,
//! and the stock bundle wiring in `src/bundle_fetch.rs`
//! materializes the fetched maps into that tree and points
//! `BH_LOOT_ROOT` at it, so `production_loot_items` rolls
//! real tables on a stock install with a bundle. One bug
//! fixed here: a root carrying a loot tree whose tables /
//! predicates / tags failed to load used to fall through
//! silently to the next candidate or the hand fallback;
//! `load_loot_items_from` now logs the failing leg by name.
//! Still blocking PASS: the local duplicate
//! `src/items.rs::block_drops_enchanted` is still consulted
//! first by `src/server.rs::block_drop_selection`
//! (`enchanted_allowed` arm; its parity-gap comment there
//! is stale -- the fallback covers those rows, per above),
//! and the wire stack is still `src/packets.rs::ItemStack`.
//! Both deletions/conversions are integrator-owned; exact
//! steps are in the 2026-12-19 lane report. `Items::load` /
//! `catalog` also still have no production caller: the
//! default-component report they read (`items.json`, 1,658
//! items) was assembled locally 2026-12-19 from the pinned
//! jar's data-generator component reports under the
//! gitignored `.local-bundle/horizon-resources/`, but
//! fetch-at-install does not yet write that leg and no
//! caller installs the catalog (Route B in `src/items.rs`
//! still builds its own). Not phone-proven.
#[path = "ingredient_defaults.rs"]
mod ingredient_defaults;
#[path = "loot_query.rs"]
pub mod loot_query;
use crate::{Result, blocks::BlockFacts};
use horizon_core::random::RandomSource;
use horizon_world::registry::{BlockRegistry, BlockStateId};
use horizon_world::{
    item_defaults::ItemDefaults,
    loot::{MAX_LOOT_LEVEL, PackOverlay},
    tag_layers::TagLayers,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::{Arc, OnceLock},
};

mod loot_conditions;

fn tool_number(value: &horizon_core::nbt::Tag) -> Option<f32> {
    horizon_world::datafix::dynamic::as_number(value).map(|n| n.float_value())
}

/// The short id of a vanilla Bedrock id: bare (`shears`),
/// `minecraft:`-namespaced, or empty-namespaced (`:shears`, the
/// same default-namespace spelling [`identifier_id`] and
/// `is_air_id` already take, which these tables alone rejected),
/// with any embedded `[state]` suffix dropped. A foreign
/// namespace is not vanilla, however familiar its short name:
/// Horizon's identity is the whole id, so `custom:shears` /
/// `custom:iron_sword` must not inherit the vanilla tables
/// below (the same gate `bedrock_craft_remainder` already
/// applied to its table).
fn bedrock_vanilla_short(id: &str) -> Option<&str> {
    // The `[state]` suffix goes first: a state value may itself
    // carry a `:` (`[origin=minecraft:tree]`), and checking for
    // a namespace colon before dropping it rejected the whole
    // id. An id that is only a state (`[foo=bar]`) has no short
    // name at all, not an empty one.
    let bare = id.split('[').next().unwrap_or(id);
    let short = bare
        .strip_prefix("minecraft:")
        .or_else(|| bare.strip_prefix(':'))
        .unwrap_or(bare);
    if short.is_empty() || short.contains(':') {
        return None;
    }
    Some(short)
}

/// The vanilla `minecraft:tool` rule speeds the Route B catalog cannot
/// project (it records only `default_mining_speed`, no rule list/block
/// tags), Bedrock-harmonized to plain held/block ids: Horizon's
/// shears `tool` component mines `#leaves` and cobweb at rule speed
/// 15, `#wool` at 5, and everything else at its
/// `default_mining_speed` 2 (their catalog default is the flat 15,
/// so `Items::mining_speed` alone would mine wool at 15 too, while
/// a leaves-only rule mined cobweb/wool at hand speed), and a sword
/// mines cobweb at rule speed 15. The Bedrock registry names cobweb
/// `minecraft:web`
/// (Java `cobweb`) and flowering azalea leaves
/// `minecraft:azalea_leaves_flowered` (Java
/// `flowering_azalea_leaves`, in `#leaves` but not `_leaves`-suffixed);
/// both spellings are read here, since the live caller passes
/// registry names and the Java-only spellings never fired there.
/// `None` means no rule decides: the caller falls through
/// to its tool-type gate and `Items::mining_speed`. Live:
/// `src/server.rs` `effective_tool_speed`, whose inline shears/sword
/// specials are deleted.
pub fn bedrock_tool_rule_speed(held: Option<&str>, block: &str) -> Option<f32> {
    let short = bedrock_vanilla_short(held?)?;
    let block = bedrock_vanilla_short(block);
    if short == "shears" {
        // The component's rules in order, then its default speed:
        // `#leaves`/`cobweb` 15, `#wool` 5 (Bedrock's legacy wool
        // block is bare `wool`, the dyed blocks are `<colour>_wool`),
        // else `default_mining_speed` 2 -- which is also the vine /
        // glow-lichen speed, so those need no rule of their own.
        return Some(match block {
            Some(b)
                if b.ends_with("_leaves")
                    // Legacy Bedrock block ids (old saves/setblock):
                    // `leaves`/`leaves2` are the same #leaves blocks
                    // the registry otherwise stores as `<wood>_leaves`,
                    // like bare `wool` below.
                    || b == "leaves"
                    || b == "leaves2"
                    || b == "azalea_leaves_flowered"
                    || b == "flowering_azalea_leaves"
                    || b == "web"
                    || b == "cobweb" =>
            {
                15.0
            }
            Some(b) if b == "wool" || b.ends_with("_wool") => 5.0,
            _ => 2.0,
        });
    }
    // Only a real vanilla sword tier carries the cobweb rule; a
    // `leather_sword`-shaped id is not a sword Horizon knows.
    let sword = short
        .strip_suffix("_sword")
        .is_some_and(|tier| {
            matches!(
                tier,
                "wooden" | "golden" | "stone" | "iron" | "diamond" | "netherite"
            )
        });
    if sword && matches!(block, Some("web" | "cobweb")) {
        return Some(15.0);
    }
    None
}

/// The held item's Bedrock tool identity for the registry's
/// (tool, harvest level) block pair: tool ids follow the block
/// registry (1 pickaxe, 2 axe, 3 shovel, 4 hoe, 5 shears,
/// 6 sword; 0 = no tool) and harvest levels are shifted 1..=6
/// (wooden 1, golden 2, stone 3, iron 4, diamond 5, netherite 6)
/// to match that registry, not Horizon's 0..=4 tier. This is the
/// Bedrock-harmonized projection of Horizon's tool component
/// identity (the Route B catalog projects no tool rules, so the
/// correct-for-drops check reads the registry pair against this);
/// only a real vanilla tier carries it -- a foreign-namespace or
/// fake-tier (`leather_pickaxe`) id is no tool, the same gate
/// `bedrock_tool_rule_speed` applies, where the server's inline
/// copy took the short name after the last `:` and let
/// `custom:diamond_pickaxe` harvest like the vanilla tool.
/// Live: `src/server.rs` `tool_compatible`/`effective_tool_speed`
/// and its tool-wear gate, whose inline `held_tool_info` is deleted.
pub fn bedrock_held_tool(held: Option<&str>) -> (i32, i32) {
    let Some(short) = held.and_then(bedrock_vanilla_short) else {
        return (0, 0);
    };
    if short == "shears" {
        return (5, 0);
    }
    for (suffix, tool) in [
        ("_pickaxe", 1),
        ("_axe", 2),
        ("_shovel", 3),
        ("_hoe", 4),
        ("_sword", 6),
    ] {
        if let Some(tier) = short.strip_suffix(suffix) {
            let level = match tier {
                "wooden" => 1,
                "golden" => 2,
                "stone" => 3,
                "iron" => 4,
                "diamond" => 5,
                "netherite" => 6,
                _ => return (0, 0),
            };
            return (tool, level);
        }
    }
    (0, 0)
}

/// Bedrock melee damage (total, fist = 1) for a held item id, or
/// `None` for a non-weapon. Horizon's Java catalog carries melee
/// damage as `attack_damage` attribute modifiers, which the Route B
/// catalog does not project (`Items::weapon_damage` is the weapon
/// component's `item_damage_per_attack` wear, not melee damage), and
/// Java values differ where it matters (Java axes hit far harder
/// than Bedrock's, Java hoes deal only the fist's 1, and Java
/// shovels carry a half point Bedrock rounds away), so this is
/// the Bedrock-harmonized table, like `bedrock_tool_rule_speed`:
/// by material tier (wooden/golden, stone, iron, diamond,
/// netherite) sword 5/6/7/8/9, axe 4/5/6/7/8, pickaxe 3/4/5/6/7,
/// shovel 2/3/4/5/6, hoe 3/4/5/6/7 (a Bedrock hoe hits like the
/// same tier's pickaxe); these are totals including the base 1,
/// one above the Bedrock tooltip's item damage, not Horizon's
/// Java `attack_damage` modifier (sword 3/4/5/6/7) the previous
/// table restated, which made every player hit land 1 light
/// (hoes 2 light, shovels 0.5 light).
/// Trident melee 9 (thrown damage is a projectile path), mace 6
/// before its fall bonus. Live: `src/gameplay.rs` `weapon_damage`
/// and `src/entities.rs` `weapon_damage` both delegate here (their
/// local tables are deleted; the entities copy was a subset with
/// trident 8 and no shovel/hoe/mace, so mob-side and player-side
/// damage differed).
pub fn bedrock_weapon_damage(name: &str) -> Option<f64> {
    let short = bedrock_vanilla_short(name)?;
    match short {
        "trident" => return Some(9.0),
        "mace" => return Some(6.0),
        _ => {}
    }
    let (mat, kind) = short.split_once('_')?;
    let tier = match mat {
        "wooden" | "golden" => 0,
        "stone" => 1,
        "iron" => 2,
        "diamond" => 3,
        "netherite" => 4,
        _ => return None,
    };
    let base = match kind {
        "sword" => 5.0 + tier as f64,
        "axe" => 4.0 + tier as f64,
        "pickaxe" | "hoe" => 3.0 + tier as f64,
        "shovel" => 2.0 + tier as f64,
        _ => return None,
    };
    Some(base)
}

/// A fire starter's use sound: `SoundEvents.FIRECHARGE_USE` or
/// `FLINTANDSTEEL_USE`.
pub fn fire_starter_sound(fire_charge: bool) -> &'static str {
    if fire_charge {
        "minecraft:item.firecharge.use"
    } else {
        "minecraft:item.flintandsteel.use"
    }
}

/// The pitch of a fire starter's use sound, from the level's random:
/// `FlintAndSteelItem.useOn`'s `nextFloat() * 0.4 + 0.8`, or
/// `FireChargeItem.playSound`'s `(nextFloat() - nextFloat()) * 0.2 + 1.0`.
/// `next_float` draws one `[0, 1)` float per call (the Bedrock server's
/// rng does not implement `RandomSource`, so it passes a closure).
pub fn fire_starter_pitch(fire_charge: bool, next_float: &mut impl FnMut() -> f32) -> f32 {
    if fire_charge {
        (next_float() - next_float()) * 0.2 + 1.0
    } else {
        next_float() * 0.4 + 0.8
    }
}

#[derive(Clone, Debug)]
pub struct ToolRule {
    pub(crate) blocks: Vec<String>,
    pub(crate) speed: Option<f32>,
    pub(crate) correct: Option<bool>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ConsumeEffectSpec {
    pub id: String,
    pub duration: i32,
    pub amplifier: i32,
    /// `MobEffectInstance`'s `ambient` (default false) and `show_particles` (default true).
    pub ambient: bool,
    pub show_particles: bool,
    /// `show_icon`, which defaults to `show_particles`.
    pub show_icon: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConsumeEffect {
    ApplyEffects {
        effects: Vec<ConsumeEffectSpec>,
        probability: f32,
    },
    ClearAllEffects,
    RemoveEffects(Vec<String>),
    /// `TeleportRandomlyConsumeEffect`.
    TeleportRandomly(horizon_world::teleport_consume::TeleportConsume),
    PlaySound(String),
    /// A mod's own kind, kept as the file wrote it (the loader used to drop
    /// it silently): the game hands it to `native_consume_effect`.
    Native {
        kind: String,
        data: Arc<horizon_core::nbt::Tag>,
    },
}

/// Typed consumable shared by item prototypes and stack component patches.
pub type ItemConsumable = horizon_world::consumable::Consumable<String, ConsumeEffect>;

/// `Identifier.bySeparator` at a component decode boundary: a bare path
/// and an empty namespace (`:speed`) are both `minecraft:` ids, while a
/// foreign namespace is a different registry entry and stays whole.
/// The consume-effect *kind* already decoded this way; its nested sound,
/// effect, holder-set and instrument ids did not, so a valid bare
/// `entity.player.burp` / `:poison` / `ponder_goat_horn` reached the
/// Bedrock applier or registry lookup in a spelling neither owns.
fn identifier_id(id: &str) -> String {
    match id.split_once(':') {
        Some(("", path)) if !path.is_empty() => format!("minecraft:{path}"),
        Some(_) => id.to_owned(),
        None if !id.is_empty() => format!("minecraft:{id}"),
        None => id.to_owned(),
    }
}

/// [`identifier_id`] only when it changes the spelling (a bare path
/// or `:path`): `None` means the normalized id is `id` itself, so a
/// hot lookup that already missed the exact key need not allocate
/// (and re-hash) an identical `String` just to miss it again. The
/// qualified spelling is the common case on the mining/tag/item
/// paths below.
fn identifier_id_changed(id: &str) -> Option<String> {
    match id.split_once(':') {
        Some(("", path)) if !path.is_empty() => Some(format!("minecraft:{path}")),
        Some(_) => None,
        None if !id.is_empty() => Some(format!("minecraft:{id}")),
        None => None,
    }
}

/// Whether two ids name the same entry under [`identifier_id`],
/// without building either normalized spelling when both already
/// carry a namespace (or are empty): only a bare/`:path` side
/// allocates, and two such sides compare by path alone.
fn same_identifier_id(a: &str, b: &str) -> bool {
    match (identifier_id_changed(a), identifier_id_changed(b)) {
        (None, None) => a == b,
        (Some(normalized), None) => normalized == b,
        (None, Some(normalized)) => a == normalized,
        (Some(_), Some(_)) => {
            a.strip_prefix(':').unwrap_or(a) == b.strip_prefix(':').unwrap_or(b)
        }
    }
}

/// A holder-set entry: an id, or a `#tag` whose tag id follows the same
/// default-namespace rule (`#is_projectile` is `#minecraft:is_projectile`).
fn holder_identifier(id: &str) -> String {
    match id.strip_prefix('#') {
        Some(tag) => format!("#{}", identifier_id(tag)),
        None => identifier_id(id),
    }
}

/// An id with any embedded `[state]` suffix dropped (Bedrock
/// registry names carry one; Horizon's ids never do).
fn id_without_state(id: &str) -> &str {
    id.split('[').next().unwrap_or(id)
}

/// Whether `id` is the empty stack: bare/`minecraft:`/`:air`
/// (state suffix dropped), never a foreign `custom:air`.
/// Allocation-free spelling of
/// `identifier_id(id_without_state(id)) == "minecraft:air"`:
/// `identifier_id` only ever produces that string from exactly
/// these three inputs, and this gate runs on every
/// mining/weapon/can-destroy check, so it must not build a
/// `String` per call just to compare against a constant.
fn is_air_id(id: &str) -> bool {
    matches!(id_without_state(id), "air" | ":air" | "minecraft:air")
}

/// A tag id as stored/looked up: any leading `#` dropped, then the
/// default-namespace rule (`#axes` / `axes` / `:axes` are
/// `minecraft:axes`); a foreign namespace stays whole.
fn tag_id(tag: &str) -> String {
    identifier_id(tag.strip_prefix('#').unwrap_or(tag))
}

/// The one exact-then-qualified tag lookup every registry view
/// (`block`/`item`/`fluid`/`entity_type` sets, the `TagLoader`
/// order maps, biome/structure orders) shares: the exact key
/// first, so a catalog storing bare spellings still answers, then
/// the [`tag_id`] spelling.
fn tag_lookup<'a, V>(tags: &'a HashMap<String, V>, tag: &str) -> Option<&'a V> {
    tags.get(tag).or_else(|| {
        // The `tag_id` spelling, built only when it differs from
        // the exact key already missed: a qualified tag
        // (`minecraft:axes`) normalizes to itself, while
        // `#minecraft:axes` / `#` still look up the stripped key.
        let stripped = tag.strip_prefix('#').unwrap_or(tag);
        match identifier_id_changed(stripped) {
            Some(normalized) => tags.get(normalized.as_str()),
            None if stripped != tag => tags.get(stripped),
            None => None,
        }
    })
}

/// Whether `member` is in `tag`'s set, tag and member both taking
/// the default-namespace/`#tag` spellings (exact first).
fn tag_contains(tags: &HashMap<String, HashSet<String>>, tag: &str, member: &str) -> bool {
    tag_lookup(tags, tag).is_some_and(|s| {
        s.contains(member)
            || identifier_id_changed(member).is_some_and(|n| s.contains(n.as_str()))
    })
}

/// Decode `Consumable.CODEC` defaults and ordered effects at the load boundary.
/// Opaque mod payloads are converted once to retained NBT; invalid payloads refuse admission.
pub fn parse_consumable(
    cons: &Value,
) -> std::result::Result<ItemConsumable, horizon_core::json_nbt::JsonNbtError> {
    Ok(ItemConsumable {
        seconds: cons["consume_seconds"].as_f64().map_or(1.6, |s| s as f32),
        animation: crate::use_animation::consumable_animation(cons),
        // `SoundEvent.CODEC`: an id or the inline `{sound_id, range}` form.
        sound: sound_event(&cons["sound"])
            .unwrap_or_else(|| "minecraft:entity.generic.eat".to_owned()),
        particles: json_flag(&cons["has_consume_particles"]).unwrap_or(true),
        effects: cons["on_consume_effects"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|effect| {
                if let Some(kind) = effect["type"].as_str().filter(|k| {
                    k.contains(':') && !k.starts_with("minecraft:") && !k.starts_with(':')
                }) {
                    return horizon_core::json_nbt::json_to_tag(effect).map(|data| {
                        Some(ConsumeEffect::Native {
                            kind: kind.to_owned(),
                            data: Arc::new(data),
                        })
                    });
                }
                Ok(parse_consume_effect(effect))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect(),
    })
}

/// A default component by path, under any spelling the loader's
/// `components` list already records as the vanilla component
/// (`minecraft:food`, bare `food`, `:food`): reading only the
/// qualified key left `carries_component` true while the typed
/// food/consumable/death-protection value stayed absent.
fn component_value<'a>(components: &'a Value, path: &str) -> Option<&'a Value> {
    components
        .get(format!("minecraft:{path}").as_str())
        .or_else(|| components.get(path))
        .or_else(|| components.get(format!(":{path}").as_str()))
}

/// `FoodProperties.CODEC` at the defaults-load boundary: numeric
/// nutrition/saturation (an NBT float/double nutrition arrives as
/// a JSON float, which `as_u64` read as 0) and `can_always_eat`
/// as `Codec.BOOL` reads it (a `1b` arrives as a number, which
/// `as_bool` dropped, so an always-edible food lost the flag).
/// The loader stays lenient where the stack codec
/// (`item_data::food_properties`) refuses: a missing/negative
/// nutrition is 0 rather than failing the whole catalog load.
fn parse_food_component(components: &Value) -> (Option<(u32, f32)>, bool) {
    let Some(food) = component_value(components, "food") else {
        return (None, false);
    };
    let nutrition = food
        .get("nutrition")
        .and_then(json_int)
        .unwrap_or(0)
        .max(0) as u32;
    let saturation = food
        .get("saturation")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let can_always_eat = food
        .get("can_always_eat")
        .and_then(json_flag)
        .unwrap_or(false);
    (Some((nutrition, saturation)), can_always_eat)
}

/// One `on_consume_effects` entry. A bare type name is minecraft's own, as
/// a bare item id is: `apply_effects` and `:apply_effects` are
/// `minecraft:apply_effects`. A
/// namespaced kind outside `minecraft:` is the mod's own, kept whole for
/// the hook. An unknown `minecraft:` kind and a missing type are dropped.
pub(crate) fn parse_consume_effect(effect: &serde_json::Value) -> Option<ConsumeEffect> {
    let kind = effect.get("type")?.as_str()?;
    let kind = identifier_id(kind);
    match kind.as_str() {
        "minecraft:apply_effects" => {
            let probability = effect
                .get("probability")
                .and_then(|p| p.as_f64())
                .map_or(1.0, |p| p as f32);
            let specs = effect
                .get("effects")?
                .as_array()?
                .iter()
                .map(consume_effect_spec)
                .collect::<Option<Vec<_>>>()?;
            Some(ConsumeEffect::ApplyEffects {
                effects: specs,
                probability,
            })
        }
        "minecraft:clear_all_effects" => Some(ConsumeEffect::ClearAllEffects),
        "minecraft:remove_effects" => {
            let mut targets = Vec::new();
            if let Some(eff) = effect.get("effects") {
                if let Some(s) = eff.as_str() {
                    targets.push(holder_identifier(s));
                } else if let Some(arr) = eff.as_array() {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            targets.push(holder_identifier(s));
                        }
                    }
                }
            }
            Some(ConsumeEffect::RemoveEffects(targets))
        }
        "minecraft:teleport_randomly" => Some(ConsumeEffect::TeleportRandomly(
            horizon_world::teleport_consume::TeleportConsume {
                diameter: effect
                    .get("diameter")
                    .and_then(serde_json::Value::as_f64)
                    .map_or(16.0, |d| d as f32),
                directional_particles: effect
                    .get("directional_particles")
                    .and_then(json_flag)
                    .unwrap_or(true),
            },
        )),
        // Same `SoundEvent.CODEC` as the consumable's own sound: the
        // inline `{sound_id, range}` form is kept, not dropped.
        "minecraft:play_sound" => effect
            .get("sound")
            .and_then(sound_event)
            .map(ConsumeEffect::PlaySound),
        k if !k.starts_with("minecraft:") => Some(ConsumeEffect::Native {
            kind: k.to_owned(),
            data: Arc::new(horizon_core::json_nbt::json_to_tag(effect).ok()?),
        }),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct ItemInfo {
    pub id: Arc<str>,
    pub max_stack: u32,
    pub max_damage: u32,
    /// Prototype damage, cached when default components are loaded.
    pub damage: i32,
    pub block: Option<BlockStateId>,
    pub tool: Vec<ToolRule>,
    pub tool_default_speed: f32,
    /// The `tool` component's `damage_per_block`, when the item has the
    /// component (a mace or trident has one without rules).
    pub tool_damage_per_block: Option<u32>,
    /// `tool.can_destroy_blocks_in_creative` (defaults to true).
    pub can_destroy_blocks_in_creative: bool,
    pub food: Option<(u32, f32)>,
    pub can_always_eat: bool,
    /// `consumable`: its timing, sound, particles and `on_consume_effects`.
    pub consumable: Option<horizon_world::consumable::Consumable<String, ConsumeEffect>>,
    /// Death protection effects decoded at definition load.
    pub death_protection: Option<Vec<ConsumeEffect>>,
    /// Kinetic pose timing decoded once from the shared item prototype.
    pub kinetic_timing: Option<crate::kinetic_weapon::UseTiming>,
    /// `use_remainder`: what a finished use leaves (`UseRemainder`).
    pub use_remainder: Option<String>,
    /// `use_cooldown`: the cooldown a use starts (`UseCooldown`).
    pub use_cooldown: Option<crate::cooldowns::UseCooldown>,
    pub model: String,
    /// `tooltip_style`: the default tooltip background and frame style identifier.
    pub tooltip_style: Option<String>,
    /// Main-hand `attack_damage` / `attack_speed` modifier amounts.
    pub attack_damage: f32,
    pub attack_speed: f32,
    /// `cooking_fuel`: burn-time and speed-multiplier provider references.
    pub fuel: Option<(Value, Value)>,
    /// `brewing_fuel`: uses and speed-multiplier provider references.
    pub brewing_fuel: Option<(Value, Value)>,
    /// `compostable.layers`: the layers provider (`ComposterBlock.addLayer`).
    pub compostable: Option<Value>,
    /// Item left behind after crafting/fuel use (e.g. bucket).
    pub remainder: Option<String>,
    /// `equippable.slot` (head, chest, legs, feet, ...).
    pub equip_slot: Option<String>,
    /// `equippable.asset_id`: the equipment asset drawn when worn.
    pub equip_asset: Option<String>,
    /// Texture overlaid when worn in first person.
    pub equip_camera_overlay: Option<String>,
    /// All `attribute_modifiers`.
    pub modifiers: Vec<crate::item_data::ModifierRow>,
    /// `blocks_attacks` (shields).
    pub blocks_attacks: Option<BlocksAttacks>,
    /// The arm pose a mod item declares for a humanoid holding it (`arm_pose`).
    pub arm_pose: Option<horizon_core::arm_pose::ArmPose>,
    /// `weapon.disable_blocking_for_seconds` (axes).
    pub disable_blocking_seconds: f32,
    /// `weapon.item_damage_per_attack`, when the item is a weapon.
    pub weapon_damage: Option<u32>,
    /// `villager_food.nutrition`: what a villager gets from eating it.
    pub villager_food: Option<i32>,
    /// `use_effects.speed_multiplier` (UseEffects.DEFAULT: 0.2).
    pub use_speed: f32,
    /// `use_effects.can_sprint` (default false): sprinting may start while the
    /// item is in use.
    pub can_sprint: bool,
    /// `use_effects.interact_vibrations` (default true).
    pub interact_vibrations: bool,
    /// `glider` (elytra).
    pub glider: bool,
    /// `equippable.swappable` and `equip_sound`.
    pub swappable: bool,
    /// `equippable.dispensable` (dispensers may put it on an entity).
    pub equip_dispensable: bool,
    /// `equippable.damage_on_hurt`: the item wears when its wearer is hurt
    /// (false for the elytra).
    pub equip_damage_on_hurt: bool,
    /// `equippable.allowed_entities` resolved to entity type ids; None allows all.
    pub equip_allowed: Option<HashSet<String>>,
    pub equip_sound: Option<String>,
    /// `jukebox_playable`: the jukebox song it plays.
    pub jukebox_song: Option<String>,
    /// `crafting_remainder`: what stays in the grid when the item is used in a recipe.
    pub crafting_remainder: Option<String>,
    /// `dye`: the dye colour name (dyes, and anything else with the component).
    pub dye: Option<String>,
    /// `cushion/color`: the DyeColor name of a cushion item.
    pub cushion_color: Option<String>,
    /// `block_transformer`: the registry entry an axe, hoe or shovel uses on blocks.
    pub block_transformer: Option<String>,
    /// Has a default `bundle_contents` (the bundles, `BundleItem`).
    pub bundle: bool,
    /// The ids of the item's default components (its prototype's keys).
    pub components: Vec<String>,
    /// Opaque native component defaults, keyed by their registered name.
    pub custom_components: std::collections::BTreeMap<String, horizon_core::nbt::Tag>,
    /// A content mod's item: the vanilla item it copies (its `template`), whose
    /// behaviour it has where Horizon follows the template (`ItemInfo::is`).
    /// None for vanilla's items.
    pub template: Option<Arc<str>>,
    /// `Item.requiredFeatures`: the feature flags the item needs a level to
    /// enable (`ItemStack.isItemEnabled`). Empty is vanilla's default set,
    /// `FeatureFlags.VANILLA_SET` (`minecraft:vanilla`), which every item the
    /// resource tables load declares.
    pub required_features: Vec<String>,
}
/// Vanilla component defaults, matching the loader's `unwrap_or`s
/// above: a derived `Default` gave `can_destroy_blocks_in_creative:
/// false`, `tool_default_speed: 0.0`, `use_speed: 0.0` and
/// `max_stack: 0`, so any `..Default::default()` construction
/// (the Route B catalog in `src/items.rs` included) silently
/// forbade creative destruction and zeroed mining speed.
impl Default for ItemInfo {
    fn default() -> Self {
        Self {
            id: Arc::from(""),
            max_stack: 64,
            max_damage: 0,
            damage: 0,
            block: None,
            tool: Vec::new(),
            tool_default_speed: 1.0,
            tool_damage_per_block: None,
            can_destroy_blocks_in_creative: true,
            food: None,
            can_always_eat: false,
            consumable: None,
            death_protection: None,
            kinetic_timing: None,
            use_remainder: None,
            use_cooldown: None,
            model: String::new(),
            tooltip_style: None,
            attack_damage: 0.0,
            attack_speed: 0.0,
            fuel: None,
            brewing_fuel: None,
            compostable: None,
            remainder: None,
            equip_slot: None,
            equip_asset: None,
            equip_camera_overlay: None,
            modifiers: Vec::new(),
            blocks_attacks: None,
            arm_pose: None,
            disable_blocking_seconds: 0.0,
            weapon_damage: None,
            villager_food: None,
            use_speed: 0.2,
            can_sprint: false,
            interact_vibrations: true,
            glider: false,
            swappable: true,
            equip_dispensable: true,
            equip_damage_on_hurt: true,
            equip_allowed: None,
            equip_sound: None,
            jukebox_song: None,
            crafting_remainder: None,
            dye: None,
            cushion_color: None,
            block_transformer: None,
            bundle: false,
            components: Vec::new(),
            custom_components: std::collections::BTreeMap::new(),
            template: None,
            required_features: Vec::new(),
        }
    }
}
impl ItemInfo {
    /// Whether this item is the vanilla item `vanilla`, or a content mod's item
    /// copied from it: what vanilla's `instanceof` on the item's class asks
    /// (a content item copies its template's class, as a NeoForge mod's
    /// `new FishingRodItem(...)` would).
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn is(&self, vanilla: &str) -> bool {
        &*self.id == vanilla || self.template.as_deref() == Some(vanilla)
    }
}
/// `Item.Properties.craftRemainder` (not a data component, so not in the
/// default-component report): what an item leaves in the grid when crafted with.
/// Bedrock normal colour aux order, white 0..black 15: the
/// single owner (the former local copies in the root crate's
/// `src/items.rs` and `src/registry.rs` are deleted; both now
/// read this). Sourced 16/16 for the normal colour families
/// (carpet/wool/concrete_powder/glass/terracotta) in
/// `docs/AUX_ORDER_EVIDENCE.md`; its application to
/// `bed`/`concrete` is still unproven there and is left
/// unchanged -- do not flip without new evidence. Same order
/// as `firework::DYE_FIREWORK_COLORS` names.
pub const BEDROCK_COLOR_AUX_NAMES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime",
    "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown",
    "green", "red", "black",
];

/// Bedrock reversed colour aux order, black 0..white 15: the
/// sourced order for `banner` (`*_banner.json` results, red
/// wool ingredient still follows [`BEDROCK_COLOR_AUX_NAMES`])
/// and legacy `dye` aux 0..=15. Exactly
/// [`BEDROCK_COLOR_AUX_NAMES`] reversed; kept explicit so the
/// sourced values are pinned as written.
pub const BEDROCK_BANNER_COLOR_AUX_NAMES: [&str; 16] = [
    "black", "red", "green", "brown", "blue", "purple", "cyan",
    "light_gray", "gray", "pink", "lime", "yellow", "light_blue",
    "magenta", "orange", "white",
];

pub const CRAFT_REMAINDERS: [(&str, &str); 5] = [
    ("minecraft:water_bucket", "minecraft:bucket"),
    ("minecraft:lava_bucket", "minecraft:bucket"),
    ("minecraft:milk_bucket", "minecraft:bucket"),
    ("minecraft:dragon_breath", "minecraft:glass_bottle"),
    ("minecraft:honey_bottle", "minecraft:glass_bottle"),
];
/// Bedrock harmonization of `Item.Properties.craftRemainder`: the
/// container a consumed crafting ingredient leaves behind, from
/// [`CRAFT_REMAINDERS`] exactly. Bedrock grid stacks carry bare or
/// `minecraft:`-qualified names, so both spellings resolve; any
/// other namespace, or a name that merely ends like a container
/// (`foo_milk_bucket`), leaves nothing. Live caller:
/// `src/crafting.rs` `container_remainder` (grid consume and
/// recipe-book plan), whose local suffix matcher this replaces --
/// that matcher missed `dragon_breath` and accepted invented
/// suffix names.
pub fn bedrock_craft_remainder(name: &str) -> Option<&'static str> {
    // Same vanilla gate as the weapon/tool tables: bare or
    // `minecraft:`-qualified, `[state]` suffix dropped, foreign
    // namespace (or an empty id) leaves nothing. The hand-rolled
    // strip here missed the `[state]` form those tables accept.
    let short = bedrock_vanilla_short(name)?;
    CRAFT_REMAINDERS
        .iter()
        .find(|(item, _)| item.strip_prefix("minecraft:") == Some(short))
        .map(|(_, remainder)| *remainder)
}
/// In a root built by `mod_content::build`: the content mods' items' crafting
/// remainders, by item. Other roots have none.
const MOD_CRAFT_REMAINDERS: &str = "horizon-mod-craft-remainders.json";
/// In a root built by `mod_content::build`: the content mods' items' vanilla
/// templates, by item (`ItemInfo::template`). Other roots have none.
const MOD_ITEM_TEMPLATES: &str = "horizon-mod-item-templates.json";
/// The mod items' declared arm poses (`arm_pose`): item id to the pose's name.
const MOD_ITEM_ARM_POSES: &str = "horizon-mod-item-arm-poses.json";
/// Explicit item-to-block mappings from content mods (not block drops).
const MOD_ITEM_BLOCKS: &str = "horizon-mod-item-blocks.json";
/// A reduction of `blocks_attacks.damage_reductions`.
#[derive(Clone, Debug)]
pub struct BlockReduction {
    pub horizontal_angle: f32,
    /// Damage type ids or `#tags`; None blocks every type.
    pub types: Option<Vec<String>>,
    pub base: f32,
    pub factor: f32,
}
/// The `blocks_attacks` component.
#[derive(Clone, Debug)]
pub struct BlocksAttacks {
    pub delay_seconds: f32,
    pub disable_scale: f32,
    pub reductions: Vec<BlockReduction>,
    /// item_damage: (threshold, base, factor)
    pub item_damage: (f32, f32, f32),
    /// `bypassed_by`: damage type ids and `#tags`, as `RegistryCodecs.holderSet` takes them.
    pub bypassed_by: Option<Vec<String>>,
    pub block_sound: Option<String>,
    pub disabled_sound: Option<String>,
}
/// A holder set's JSON forms: one id (or `#tag`), or a list of them
/// (`ExtraCodecs.compactListCodec`).
fn holder_set(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::String(s) => Some(vec![holder_identifier(s)]),
        Value::Array(a) => Some(
            a.iter()
                .filter_map(|t| t.as_str().map(holder_identifier))
                .collect(),
        ),
        _ => None,
    }
}
/// `SoundEvent.CODEC`: an id, or the inline `{sound_id, range}`.
fn sound_event(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(identifier_id(s)),
        Value::Object(o) => o.get("sound_id")?.as_str().map(identifier_id),
        _ => None,
    }
}
impl BlocksAttacks {
    /// The `blocks_attacks` `stack` has (`ItemStack.get(DataComponents.BLOCKS_ATTACKS)`):
    /// its own component when it carries one (`/give @s diamond_sword[blocks_attacks={}]`,
    /// or a server's item), else its item's (`item`, a shield's). A
    /// `!minecraft:blocks_attacks` removal patch leaves the lookup empty, so
    /// the item's component does not come back.
    pub fn of_stack<'a>(
        stack: &ItemStack,
        item: Option<&'a ItemInfo>,
    ) -> Option<std::borrow::Cow<'a, Self>> {
        if !stack.carries_component(item, "minecraft:blocks_attacks") {
            return None;
        }
        if let Some(own) = stack
            .data()
            .and_then(|d| d.other("minecraft:blocks_attacks"))
        {
            let json = horizon_client_core::scoreboard::tag_to_json(own);
            return Self::parse(&json).map(std::borrow::Cow::Owned);
        }
        item?
            .blocks_attacks
            .as_ref()
            .map(std::borrow::Cow::Borrowed)
    }
    /// `blocks_attacks={}`: the codec's defaults, what a stack that only a mod's item
    /// ability makes block attacks (`shield_block`) blocks with.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn bare() -> &'static Self {
        static DEFAULT: std::sync::LazyLock<BlocksAttacks> = std::sync::LazyLock::new(|| {
            BlocksAttacks::parse(&Value::Object(Default::default())).expect("an object parses")
        });
        &DEFAULT
    }
    fn parse(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let f = |v: &Value, d: f64| v.as_f64().unwrap_or(d) as f32;
        let reductions = match v["damage_reductions"].as_array() {
            Some(list) => list
                .iter()
                .map(|r| BlockReduction {
                    horizontal_angle: f(&r["horizontal_blocking_angle"], 90.0),
                    types: holder_set(&r["type"]),
                    base: f(&r["base"], 0.0),
                    factor: f(&r["factor"], 0.0),
                })
                .collect(),
            // BlocksAttacks.CODEC default: block everything within 90 degrees.
            None => vec![BlockReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 1.0,
            }],
        };
        let d = &v["item_damage"];
        Some(Self {
            delay_seconds: f(&v["block_delay_seconds"], 0.0),
            disable_scale: f(&v["disable_cooldown_scale"], 1.0),
            reductions,
            item_damage: if d.is_object() {
                (
                    f(&d["threshold"], 1.0),
                    f(&d["base"], 0.0),
                    f(&d["factor"], 1.0),
                )
            } else {
                (1.0, 0.0, 1.0)
            },
            bypassed_by: holder_set(&v["bypassed_by"]),
            block_sound: sound_event(&v["block_sound"]),
            disabled_sound: sound_event(&v["disabled_sound"]),
        })
    }
}
#[derive(Clone)]
pub struct ItemStack {
    pub item: Arc<str>,
    pub count: u32,
    pub damage: u32,
    /// Components beyond count and damage (see `item_data`); None when default. Shared between a stack and its
    /// clones until one of them is written (`data_mut`, `Arc::make_mut`): a clone costs a count, and a stack
    /// compares equal to its clone by the pointer ([`ItemStack::same_extra`]).
    pub extra: Option<Arc<crate::item_data::StackData>>,
    /// Internal provenance metadata, independent of stack equality and components.
    pub stack_id: horizon_core::provenance::StackId,
}
impl std::fmt::Debug for ItemStack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut stack = f.debug_struct("ItemStack");
        stack
            .field("item", &self.item)
            .field("count", &self.count)
            .field("damage", &self.damage)
            .field("extra", &self.extra);
        if self.stack_id.is_tracked() {
            stack.field("stack_id", &self.stack_id);
        }
        stack.finish()
    }
}
/// Field by field, with the components compared by pointer first. The provenance id is metadata and never
/// takes part.
impl PartialEq for ItemStack {
    fn eq(&self, other: &Self) -> bool {
        self.item == other.item
            && self.count == other.count
            && self.damage == other.damage
            && self.same_extra(other)
    }
}
impl ItemStack {
    /// Whether the two stacks' components are equal (both none, or equal `StackData`). Components that are the
    /// same allocation (a clone not written since) are equal without a look at them.
    pub(crate) fn same_extra(&self, other: &Self) -> bool {
        match (&self.extra, &other.extra) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || **a == **b,
            _ => false,
        }
    }
}
impl std::hash::Hash for ItemStack {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.count, state);
        self.hash_item_and_components(state);
    }
}
/// `order`'s items in the registry's order (`command-registries.json`'s
/// `items`, exported from the game); `order` itself when that is missing.
fn registry_order(root: &Path, order: &[Arc<str>]) -> Vec<Arc<str>> {
    let listed: Vec<String> = fs::read(root.join("command-registries.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| serde_json::from_value(v["items"].clone()).ok())
        .unwrap_or_default();
    if listed.is_empty() {
        return order.to_vec();
    }
    let known: HashSet<&str> = order.iter().map(|i| &**i).collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: Vec<Arc<str>> = listed
        .iter()
        .filter(|i| known.contains(i.as_str()) && seen.insert(i.as_str()))
        .map(|i| Arc::from(i.as_str()))
        .collect();
    // A partial or stale export must not drop the items it does not
    // list (nor duplicate the ones it lists twice): unlisted items
    // keep their `order` place after the listed ones.
    out.extend(
        order
            .iter()
            .filter(|i| !seen.contains(&***i))
            .cloned(),
    );
    out
}
/// Item ids standing for a loot table's `minecraft:dynamic` entries.
const DYNAMIC: &str = "#dynamic:";
/// The item id standing for a chosen `minecraft:loot_table` entry, whose
/// table then rolls in full (`NestedLootTable`).
const NESTED: &str = "#loot_table";
/// The item id standing for an unexpanded `minecraft:tag` entry, which emits
/// a stack of every item in the tag when chosen (`TagEntry`).
const TAG: &str = "#tag";
thread_local! {
    /// The nested tables rolling now, outermost first: a table never rolls
    /// inside itself (`LootContext.pushVisitedElement`).
    static NESTED_ROLLS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// A loot table's identity for the visited set: Horizon's
/// `Identifier.parse` owner, so the bare Bedrock spelling a caller
/// rolls (`blocks/stone`) and the qualified spelling a nested entry
/// writes (`minecraft:blocks/stone`) are the same table. Compared
/// raw, a self-nesting table re-entered itself once per spelling.
/// A foreign namespace stays whole; an invalid id is kept as written.
fn canonical_loot_table_id(id: &str) -> String {
    horizon_core::identifier::parse_or_keep(id)
}
/// Mark `id`'s table as rolling (a root roll: always entered, even
/// re-entrantly); pair with [`leave_loot_table`].
fn enter_loot_table(id: &str) {
    NESTED_ROLLS.with(|v| v.borrow_mut().push(canonical_loot_table_id(id)));
}
fn leave_loot_table() {
    NESTED_ROLLS.with(|v| v.borrow_mut().pop());
}
/// The tags a `minecraft:custom_data` component matcher may decode to. A
/// data pack may write the component as SNBT text (`CustomData.CODEC` reads
/// NBT) or as JSON; vanilla's JSON-to-NBT decode turns a whole number into the
/// smallest NBT integer, so `{"k":1}` matches saved `1b` as `"{k:1b}"` does.
/// This engine has always decoded a whole JSON number to `Int`, so that tag
/// stays a candidate too: a JSON `{"k":5}` keeps matching saved `Int(5)`.
/// Either tag matches exactly; the SNBT path is parsed as written.
fn custom_data_tags(value: &Value) -> Option<Vec<horizon_core::nbt::Tag>> {
    if value.is_string() {
        return horizon_world::loot::nbt_predicate_tag(value).map(|tag| vec![tag]);
    }
    let minimal = horizon_world::loot::nbt_predicate_tag(value)?;
    let int = horizon_client_core::scoreboard::json_to_tag(value);
    Some(if minimal == int {
        vec![minimal]
    } else {
        vec![minimal, int]
    })
}

/// The held stack's `minecraft:custom_data` compound, for the loot
/// `match_tool` custom_data predicate (`CustomData.matchedBy` reads
/// the component's compound; a stack without one, or with a
/// non-compound value a save/mod left there, has none and matches
/// only an empty pattern, as `custom_data_matches` treats `{}`).
/// Read through the public `data()`/`other()` component accessors
/// here rather than an `ItemStack::custom_data` accessor in
/// `item_data.rs`: that accessor does not exist in every snapshot
/// this file is built against (snapshot compile error at the
/// `match_tool` call site), and this file is the predicate's only
/// caller, so the read lives with it.
fn held_custom_data(stack: &ItemStack) -> Option<&horizon_core::nbt::Compound> {
    match stack.data()?.other("minecraft:custom_data")? {
        horizon_core::nbt::Tag::Compound(map) => Some(map),
        _ => None,
    }
}

#[derive(Clone)]
pub struct Items {
    /// Immutable item definitions shared by local and server tag views.
    pub items: Arc<HashMap<Arc<str>, ItemInfo>>,
    /// Shared Block.getItem snapshot, including blocks sharing another block's item.
    pub block_items: Arc<HashMap<String, String>>,
    /// Registry snapshot used to validate ingredient component payloads.
    pub component_registry: Arc<horizon_client_core::registries::Registries>,
    /// Loaded component prototypes for concrete ingredient predicates.
    pub component_defaults: Arc<HashMap<String, horizon_core::nbt::Compound>>,
    /// Default `minecraft:mob_visibility` by item id, with the `equippable`
    /// slot it applies in (`LivingEntity.getVisibilityPercent`).
    mob_visibility: HashMap<Arc<str>, (String, MobVisibility)>,
    pub order: Vec<Arc<str>>,
    /// The same items in item registry (network id) order, as vanilla lists
    /// them; sorted by name when the registry export is missing.
    pub registry_order: Vec<Arc<str>>,
    /// Block tag name (without '#') -> member block names.
    pub(crate) block_tags: HashMap<String, HashSet<String>>,
    pub item_tags: HashMap<String, HashSet<String>>,
    /// Fluid tag name -> member fluid names (`minecraft:water` holds `minecraft:water` and
    /// `minecraft:flowing_water`).
    pub(crate) fluid_tags: HashMap<String, HashSet<String>>,
    /// Item tags in vanilla's order (`TagLoader`: file order, nested tags in
    /// place, first occurrence kept), the order `TagSlotDisplay` resolves.
    pub(crate) item_tag_order: HashMap<String, Vec<String>>,
    /// Block tags in the same order.
    pub(crate) block_tag_order: HashMap<String, Vec<String>>,
    /// Fluid tags in the same order.
    pub(crate) fluid_tag_order: HashMap<String, Vec<String>>,
    /// Biome tags in the same order: what a `location_check`'s `biomes`
    /// `#tag` reads (`LocationPredicate.biomes`).
    pub(crate) biome_tag_order: HashMap<String, Vec<String>>,
    /// Structure tags in the same order: what a `location_check`'s
    /// `structures` `#tag` reads.
    pub(crate) structure_tag_order: HashMap<String, Vec<String>>,
    /// Entity type tag name -> member type ids, a world's data packs' over the game's own
    /// (`TagLoader.loadTagsForExistingRegistries`): what `Entity.is(TagKey)` reads.
    pub(crate) entity_type_tags: Arc<HashMap<String, HashSet<String>>>,
    loot: Arc<horizon_world::loot::LootTables>,
    /// `Registries.PREDICATE`: what a table's string condition names, which a
    /// pack replaces or adds to (`LootItemCondition.CODEC`).
    predicates: Arc<HashMap<String, Value>>,
    /// The `jukebox_song` registry.
    pub(crate) songs: HashMap<String, Song>,
    /// The `instrument` registry (goat horns).
    pub(crate) instruments: HashMap<String, Instrument>,
    /// Instrument tags in `TagLoader` order (`regular_goat_horns` and friends):
    /// what `Goat.createHorn` picks a dropped horn's instrument from.
    pub(crate) instrument_tag_order: HashMap<String, Vec<String>>,
    /// The enchantment registry: loot functions enchant the items they roll
    /// (`EnchantWithLevelsFunction`, `EnchantRandomlyFunction`), and the
    /// station menus share this copy.
    pub(crate) enchantments: Arc<crate::enchant::Enchantments>,
}
/// A `JukeboxSong`.
#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
pub(crate) struct Song {
    pub(crate) sound: String,
    pub(crate) length_ticks: i64,
    pub(crate) comparator: i32,
    pub(crate) description: Value,
}
impl Song {
    /// `hasFinished`: the length plus one second.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn finished(&self, ticks: i64) -> bool {
        ticks >= self.length_ticks + 20
    }
}
/// An `Instrument`: what a goat horn plays.
#[derive(Clone, Debug)]
pub struct Instrument {
    #[cfg_attr(not(test), allow(dead_code))] // no external reader (see header)
    pub(crate) sound: String,
    /// Seconds the horn stays up, and its cooldown.
    pub use_duration: f32,
    /// How far it carries, in blocks (`range / 16` is its volume).
    #[cfg_attr(not(test), allow(dead_code))] // no external reader (see header)
    pub(crate) range: f32,
    /// Durability the horn loses each time it plays (`Instrument.durabilityDamage`).
    #[cfg_attr(not(test), allow(dead_code))] // no external reader (see header)
    pub(crate) durability_damage: i32,
}
impl Instrument {
    /// `InstrumentItem.getUseDuration`: `Mth.floor(useDuration * 20)`.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn use_ticks(&self) -> i32 {
        instrument_use_ticks(self.use_duration)
    }
}
/// `InstrumentItem.getUseDuration`: floor after the float multiplication.
pub(crate) fn instrument_use_ticks(seconds: f32) -> i32 {
    (seconds * 20.0).floor() as i32
}
/// The id of a goat horn's instrument (`InstrumentItem.getInstrument`): the
/// stack's own `instrument` component, else the item's `ponder_goat_horn`.
/// None for an inline instrument (see `inline_instrument`).
pub(crate) fn instrument_id(stack: &ItemStack) -> Option<String> {
    match goat_horn_component(stack)? {
        Some(horizon_core::nbt::Tag::String(id)) => Some(identifier_id(&id.to_string_lossy())),
        Some(horizon_core::nbt::Tag::Compound(_)) => None,
        _ => Some("minecraft:ponder_goat_horn".to_owned()),
    }
}
/// The one goat-horn gate both instrument readers share: `None`
/// when the stack is not a horn (bare Bedrock spelling is the same
/// horn; a foreign namespace's `goat_horn` is not) or carries a
/// `!minecraft:instrument` removal patch (which beats both the
/// registry id and an inline compound still sitting in `other`,
/// as the removal checks in `mining_damage`/`weapon_damage` beat
/// their own components: `Items::instrument` reads the inline
/// form first, so without this a removed horn still played);
/// `Some(None)` for a horn with no `instrument` component (the
/// `ponder_goat_horn` default), `Some(Some(tag))` for the
/// component as written.
fn goat_horn_component(stack: &ItemStack) -> Option<Option<&horizon_core::nbt::Tag>> {
    if bedrock_vanilla_short(&stack.item) != Some("goat_horn") {
        return None;
    }
    if stack
        .data()
        .is_some_and(|d| d.other("!minecraft:instrument").is_some())
    {
        return None;
    }
    Some(stack.data().and_then(|d| d.other("minecraft:instrument")))
}
/// A goat horn's inline `instrument` component (`Instrument.CODEC` also
/// takes the instrument itself instead of a registry id).
pub(crate) fn inline_instrument(stack: &ItemStack) -> Option<&horizon_core::nbt::Tag> {
    match goat_horn_component(stack)? {
        Some(tag @ horizon_core::nbt::Tag::Compound(_)) => Some(tag),
        _ => None,
    }
}
/// `Instrument.DIRECT_CODEC`: a `sound_event` that is an id or `{sound_id}`,
/// `use_duration`, `range` and `durability_damage`, clamped to 0 when negative
/// and 0 when the instrument leaves it out, as the built-in goat horn
/// instruments do.
fn parse_instrument(v: &Value) -> Instrument {
    let sound = sound_event(&v["sound_event"]).unwrap_or_default();
    Instrument {
        sound,
        use_duration: v["use_duration"].as_f64().unwrap_or(0.0) as f32,
        range: v["range"].as_f64().unwrap_or(0.0) as f32,
        durability_damage: v["durability_damage"]
            .as_i64()
            .unwrap_or(0)
            .clamp(0, i32::MAX as i64) as i32,
    }
}
#[path = "condition_files.rs"]
mod condition_files;
pub use condition_files::{
    goat_horn_sound, goat_horn_use_duration_ticks, goat_horn_variant_name, goat_horn_volume,
    jukebox_comparator_output, jukebox_disc_accepted, jukebox_disc_data,
    jukebox_length_ticks,
};
pub(crate) use condition_files::data_files;
use condition_files::goat_horn_instrument_definitions;
fn load_instruments(root: &Path, overlay: &PackOverlay) -> HashMap<String, Instrument> {
    data_files(root, "instrument", overlay)
        .into_iter()
        .map(|(id, v)| (id, parse_instrument(&v)))
        .collect()
}
fn load_songs(root: &Path, overlay: &PackOverlay) -> HashMap<String, Song> {
    data_files(root, "jukebox_song", overlay)
        .into_iter()
        .map(|(id, v)| {
            // Same `SoundEvent.CODEC` as `parse_instrument`:
            // bare/`:path` ids take the default namespace.
            let sound = sound_event(&v["sound_event"]).unwrap_or_default();
            (
                id,
                Song {
                    sound,
                    length_ticks: (v["length_in_seconds"].as_f64().unwrap_or(0.0) as f32 * 20.0)
                        .ceil() as i64,
                    comparator: v["comparator_output"].as_i64().unwrap_or(0) as i32,
                    description: v["description"].clone(),
                },
            )
        })
        .collect()
}
pub(crate) fn load_tags(
    root: &Path,
    kind: &str,
    overlay: &PackOverlay,
) -> Result<HashMap<String, HashSet<String>>> {
    Ok(load_tag_lists(root, kind, overlay)?
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect())
}
/// The vanilla-backed `c:` item conventions NeoForge supplies to recipe
/// ingredients. These are seeded below content mods, which can extend or
/// replace them with their own `data/c/tags/item` files.
const VANILLA_CONVENTION_ITEM_TAGS: &[(&str, &[&str])] = &[
    ("c:ingots/iron", &["minecraft:iron_ingot"]),
    ("c:ingots/copper", &["minecraft:copper_ingot"]),
    ("c:nuggets/iron", &["minecraft:iron_nugget"]),
    ("c:dusts/redstone", &["minecraft:redstone"]),
    ("c:glass_blocks/colorless", &["minecraft:glass"]),
];
/// The fluid tags of `root` and `overlay` (`data/<ns>/tags/fluid`): each tag
/// id to the fluids it names, in the sources' order. What a recipe load puts
/// into its context, for the fluid ingredients' `#tags`.
#[cfg(test)]
fn fluid_tag_list(root: &Path, overlay: &PackOverlay) -> Result<HashMap<String, Vec<String>>> {
    load_tag_lists(root, "fluid", overlay)
}
/// The registries whose tags a mod can list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagRegistry {
    Block,
    Item,
    Fluid,
}
/// Every tag's contents in `TagLoader.tryBuildTag` order (a `LinkedHashSet`).
/// `overlay` adds a world's data packs over the game's own tag files.
pub(crate) fn load_tag_lists(
    root: &Path,
    kind: &str,
    overlay: &PackOverlay,
) -> Result<HashMap<String, Vec<String>>> {
    let mut raw: HashMap<String, TagLayers> = HashMap::new();
    /// Through `json_folder`: from the prepared data file, and read once for
    /// the tables a load builds from the same tags.
    fn walk(
        dir: &Path,
        namespace: &str,
        kind: &str,
        overlay: &PackOverlay,
        raw: &mut HashMap<String, TagLayers>,
    ) -> Result<()> {
        for file in &horizon_world::json_folder::read(dir)?.files {
            // A pack's filter hides the game's own tag file.
            if overlay.hides(namespace, &format!("tags/{kind}/{}.json", file.name)) {
                continue;
            }
            // One malformed prepared file is skipped with a warning naming
            // its tag, as in vanilla's `TagLoader.load`; the remaining
            // files still load.
            let tag = format!("{namespace}:{}", file.name);
            let bytes = match file.bytes() {
                Ok(bytes) => bytes,
                Err(e) => {
                    log::warn!(
                        "Horizon: tag {tag} from {} skipped: {e}",
                        file.path.display()
                    );
                    continue;
                }
            };
            let v: Value = match serde_json::from_slice(bytes) {
                Ok(v) => v,
                Err(e) => {
                    log::warn!(
                        "Horizon: tag {tag} from {} skipped: {e}",
                        file.path.display()
                    );
                    continue;
                }
            };
            if namespace == "c" && kind == "item" {
                raw.entry(tag).or_default().push(&v);
            } else {
                raw.insert(tag, TagLayers::from_file(&v));
            }
        }
        Ok(())
    }
    // Vanilla's tags; with content mods also the convention (`c`) tags and the mods' own.
    let namespaces = crate::content_namespaces::tag_namespaces(root);
    if kind == "item" && namespaces.iter().any(|namespace| namespace == "c") {
        for (id, values) in VANILLA_CONVENTION_ITEM_TAGS {
            let Some((namespace, path)) = id.split_once(':') else {
                continue;
            };
            if overlay.hides(namespace, &format!("tags/{kind}/{path}.json")) {
                continue;
            }
            let file = serde_json::json!({"values": values});
            raw.insert((*id).to_owned(), TagLayers::from_file(&file));
        }
    }
    for namespace in namespaces {
        let dir = root.join(format!("data/{namespace}/tags/{kind}"));
        if dir.exists() {
            walk(&dir, &namespace, kind, overlay, &mut raw)?;
        }
    }
    // The packs' entries join the game's own, in pack order; a `replace`
    // file drops what the lower sources put in and `remove` takes entries
    // out (`TagLoader.load` walks the resource stack the same way).
    // `tag_kind` reads the packs' keys
    // (`tags/<ns>:<registry>/<path>`) and yields the `ns:path` ids the raw
    // map is keyed by.
    for (id, files) in overlay.tag_kind(kind) {
        for bytes in files {
            // A malformed pack file is skipped with a warning naming its
            // tag, as in vanilla's `TagLoader.load`.
            match serde_json::from_slice::<Value>(bytes) {
                Ok(v) => {
                    raw.entry(id.to_owned()).or_default().push(&v);
                }
                Err(e) => {
                    log::warn!("Horizon: tag {id} from a data pack skipped: {e}");
                }
            }
        }
    }
    // The instrument registry is data-driven, so its members are the
    // instruments the packs define (`load_instruments`), not a frozen
    // export's: a tag element naming no loaded instrument is missing like
    // any other registry's (`ElementLookup.fromFrozenRegistry` over the
    // registry being built). A root carrying no instrument files at all
    // keeps every element, as a root without the export does above.
    let known = if kind == "instrument" {
        let ids: HashSet<String> = load_instruments(root, overlay).into_keys().collect();
        (!ids.is_empty()).then_some(ids)
    } else {
        frozen_registry_ids(root, kind)
    };
    Ok(TagLayers::resolve_all(raw, |id| {
        known.as_ref().is_none_or(|ids| ids.contains(id))
    }))
}
/// The fluids the loaded mods declared with `declare_fluid`, to be plugged
/// in by the game layer at startup (an engine crate cannot depend on the
/// mod vocabulary): a tank-only fluid is in no registry export, but vanilla
/// registers every declared fluid, so a fluid tag may name it. NOT wired:
/// no production caller installs a source today (only `tag_tests`), so
/// this is always empty in production until an integrator re-`pub`s
/// `install_declared_fluids` and calls it from the mod-loading layer.
static DECLARED_FLUIDS: OnceLock<fn() -> Vec<String>> = OnceLock::new();

/// Install the declared-fluids source once; a second installation keeps
/// the first. Crate-internal/test-only until the integrator wiring above.
#[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
pub(crate) fn install_declared_fluids(source: fn() -> Vec<String>) {
    let _ = DECLARED_FLUIDS.set(source);
}

fn declared_fluid_ids() -> Vec<String> {
    DECLARED_FLUIDS
        .get()
        .map_or_else(Vec::new, |source| source())
}

/// The ids of the built-in registry `kind`'s tags name, which a tag's
/// elements are checked against (`ElementLookup.fromFrozenRegistry`): the
/// blocks, items and fluids of `command-registries.json`, which content mods'
/// join, and the entity types of `entity-types.json`, which holds the mods'
/// too. None for a data-driven registry, or a root without the export: then
/// every element is taken.
fn frozen_registry_ids(root: &Path, kind: &str) -> Option<HashSet<String>> {
    // `identifier_id`, not a hand-rolled qualify: a `:path`
    // export entry is `minecraft:path`, not a foreign id.
    let qualify = identifier_id;
    if kind == "entity_type"
        && let Ok(bytes) = fs::read(root.join("entity-types.json"))
    {
        let rows: HashMap<String, serde::de::IgnoredAny> = serde_json::from_slice(&bytes)
            .inspect_err(|e| log::warn!("Horizon: entity-types.json is unreadable: {e}"))
            .ok()?;
        return Some(rows.keys().map(|id| qualify(id)).collect());
    }
    if !matches!(kind, "block" | "item" | "fluid" | "entity_type") {
        return None;
    }
    #[derive(serde::Deserialize)]
    struct Export<'a> {
        #[serde(borrow, default)]
        by_registry: HashMap<String, &'a serde_json::value::RawValue>,
    }
    #[derive(serde::Deserialize)]
    struct Ids {
        ids: Vec<String>,
    }
    let bytes = fs::read(root.join("command-registries.json")).ok()?;
    let export: Export = serde_json::from_slice(&bytes)
        .inspect_err(|e| log::warn!("Horizon: command-registries.json is unreadable: {e}"))
        .ok()?;
    let ids: Ids =
        serde_json::from_str(export.by_registry.get(&format!("minecraft:{kind}"))?.get()).ok()?;
    let mut known: HashSet<String> = ids.ids.iter().map(|id| qualify(id)).collect();
    if kind == "fluid" {
        // A tank-only fluid a mod declared with `declare_fluid` is in no
        // export, but vanilla registers every declared fluid, so a tag may
        // name it (`c:steam` and its kin).
        known.extend(declared_fluid_ids());
    }
    Some(known)
}
/// An entity type id or `#tag` as the set of entity type ids it names.
/// A bare id or tag is minecraft's own (`Identifier.bySeparator`, as
/// `item_in_tag` already reads item tags): without qualifying it,
/// `targeting_entity_types: "skeleton"` or `"#skeletons"` never matched
/// the `minecraft:skeleton` a caller asks `worn_visibility` about, and
/// the component was silently dropped when its set came out empty.
fn entity_spec(tags: &HashMap<String, HashSet<String>>, spec: &str) -> HashSet<String> {
    match spec.strip_prefix('#') {
        Some(tag) => tags
            .get(identifier_id(tag).as_str())
            .or_else(|| tags.get(tag))
            .cloned()
            .unwrap_or_default(),
        // An empty spec names nothing; it used to qualify to
        // `minecraft:` and count as a targeting type.
        None if spec.is_empty() => HashSet::new(),
        None => HashSet::from([identifier_id(spec)]),
    }
}
/// `MobVisibility`: entity types a worn item hides its wearer from, and the
/// factor `LivingEntity.getVisibilityPercent` multiplies by.
#[derive(Clone, Debug)]
pub(crate) struct MobVisibility {
    pub(crate) targeting: HashSet<String>,
    pub(crate) visibility: f32,
}
/// `minecraft:mob_visibility` (`targeting_entity_types` is one id, a `#tag`,
/// or a list) when the object is present and names at least one type.
fn parse_mob_visibility(
    v: &Value,
    tags: &HashMap<String, HashSet<String>>,
) -> Option<MobVisibility> {
    if !v.is_object() {
        return None;
    }
    let visibility = v.get("visibility")?.as_f64()? as f32;
    let targeting = match v.get("targeting_entity_types")? {
        Value::String(spec) => entity_spec(tags, spec),
        Value::Array(list) => list
            .iter()
            .filter_map(Value::as_str)
            .flat_map(|spec| entity_spec(tags, spec))
            .collect(),
        _ => return None,
    };
    if targeting.is_empty() {
        return None;
    }
    Some(MobVisibility {
        targeting,
        visibility,
    })
}
/// The item's `equippable.slot` and `mob_visibility`, when both are set.
/// `getVisibilityPercent` multiplies only when the stack is in that slot.
fn worn_mob_visibility(
    components: &Value,
    tags: &HashMap<String, HashSet<String>>,
) -> Option<(String, MobVisibility)> {
    let slot = components
        .get("minecraft:equippable")?
        .get("slot")?
        .as_str()?
        .to_owned();
    Some((
        slot,
        parse_mob_visibility(components.get("minecraft:mob_visibility")?, tags)?,
    ))
}

impl Items {
    /// This table with a server's block, item and entity type tags in place
    /// of its own (`ClientboundUpdateTagsPacket`): each tag's members in the
    /// order sent, which is `TagLoader`'s. `None` keeps this table's tags of
    /// that kind.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn with_tags(
        &self,
        block_tags: Option<HashMap<String, Vec<String>>>,
        item_tags: Option<HashMap<String, Vec<String>>>,
        entity_type_tags: Option<HashMap<String, Vec<String>>>,
    ) -> Self {
        let mut items = self.clone();
        // One tag-storage owner: `set_tags` (which also stores the
        // default-namespace spelling of tag/member ids).
        if let Some(tags) = block_tags {
            items.set_tags(TagRegistry::Block, tags);
        }
        if let Some(tags) = item_tags {
            items.set_tags(TagRegistry::Item, tags);
        }
        if let Some(tags) = entity_type_tags {
            items.entity_type_tags = Arc::new(
                tags.into_iter()
                    .map(|(name, members)| (name, members.into_iter().collect()))
                    .collect(),
            );
        }
        items
    }
    /// Load item data; bind the world's damage catalog before preparing recipes.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn load(
        root: &Path,
        registry: &BlockRegistry,
        facts: &BlockFacts,
        overlay: &PackOverlay,
        defaults: &ItemDefaults,
    ) -> Result<Self> {
        // Keys in the default-namespace spelling `load_with` looks up:
        // a facts/binding row spelling its item bare (`stone`, `:stone`)
        // used to be stored under that spelling and never found by the
        // qualified defaults name, so the item loaded blockless.
        let mut block_for_item: HashMap<String, BlockStateId> = HashMap::new();
        for (i, s) in facts.states.iter().enumerate() {
            let default = registry.default_state(&s.name);
            if default == Some(BlockStateId(i as u32)) && !is_air_id(&s.item) {
                block_for_item
                    .entry(identifier_id(&s.item))
                    .or_insert(BlockStateId(i as u32));
            }
        }
        // Block.asItem is not an inverse of BlockItem.getBlock: several items
        // may place the same block. Read their normal compiled bindings too.
        #[derive(Default, serde::Deserialize)]
        struct Bindings {
            #[serde(default)]
            items: HashMap<String, Binding>,
        }
        #[derive(serde::Deserialize)]
        struct Binding {
            #[serde(default)]
            class: Vec<String>,
            #[serde(default)]
            fields: Fields,
        }
        #[derive(Default, serde::Deserialize)]
        struct Fields {
            block: Option<String>,
        }
        let bindings = match fs::read(root.join("block-behaviours.json")) {
            Ok(bytes) => serde_json::from_slice::<Bindings>(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Bindings::default(),
            Err(error) => return Err(error.into()),
        };
        for (item, binding) in &bindings.items {
            if binding.class.iter().any(|name| name == "BlockItem")
                && let Some(state) = binding.fields.block.as_deref().and_then(|block| {
                    registry
                        .default_state(block)
                        .or_else(|| registry.default_state(&identifier_id(block)))
                })
            {
                block_for_item
                    .entry(identifier_id(item))
                    .or_insert(state);
            }
        }
        let mut items = Self::load_with(root, &block_for_item, overlay, defaults)?;
        items.block_items = Arc::new(ingredient_defaults::block_items_from_facts(
            facts, registry,
        ));
        // Same damage-registry bind as `catalog`: no world caller binds
        // the frozen catalog afterwards, so without this the load path
        // leaves `component_registry`'s damage types empty and
        // `damage_type_in_tag`/ingredient codecs see no registry.
        ingredient_defaults::load_component_damage_registry(root, overlay, &mut items)?;
        let path = root.join(MOD_ITEM_BLOCKS);
        match fs::read(&path) {
            Ok(bytes) => {
                let mappings: HashMap<String, String> = serde_json::from_slice(&bytes)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                for (item, block) in mappings {
                    let state = registry
                        .default_state(&block)
                        .or_else(|| registry.default_state(&identifier_id(&block)))
                        .ok_or_else(|| format!("{item}: block {block:?} is not a block"))?;
                    let items = Arc::make_mut(&mut items.items);
                    let info = match items.get_mut(item.as_str()) {
                        Some(info) => info,
                        None => items
                            .get_mut(identifier_id(&item).as_str())
                            .ok_or_else(|| format!("{item}: not an item"))?,
                    };
                    info.block = Some(state);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", path.display()).into()),
        }
        Ok(items)
    }
    /// Every item's defaults, tags and block-to-item identities, without
    /// placement state ids (for headless tools that never place blocks).
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn catalog(root: &Path, overlay: &PackOverlay, defaults: &ItemDefaults) -> Result<Self> {
        let mut items = Self::load_with(root, &HashMap::new(), overlay, defaults)?;
        items.block_items = Arc::new(ingredient_defaults::block_items(root)?);
        ingredient_defaults::load_component_damage_registry(root, overlay, &mut items)?;
        Ok(items)
    }
    fn load_with(
        root: &Path,
        block_for_item: &HashMap<String, BlockStateId>,
        overlay: &PackOverlay,
        defaults: &ItemDefaults,
    ) -> Result<Self> {
        let entity_tags = load_tags(root, "entity_type", overlay)?;
        let by_item = |name: &str| -> Result<HashMap<String, String>> {
            let path = root.join(name);
            match fs::read(&path) {
                Ok(bytes) => Ok(serde_json::from_slice(&bytes)
                    .map_err(|e| format!("{}: {e}", path.display()))?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
                Err(e) => Err(format!("{}: {e}", path.display()).into()),
            }
        };
        let mod_remainders = by_item(MOD_CRAFT_REMAINDERS)?;
        let mod_templates = by_item(MOD_ITEM_TEMPLATES)?;
        let path = root.join(MOD_ITEM_ARM_POSES);
        let mod_arm_poses: HashMap<String, horizon_core::arm_pose::ArmPose> =
            match fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes)
                    .map_err(|e| format!("{}: {e}", path.display()))?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
                Err(e) => return Err(format!("{}: {e}", path.display()).into()),
            };
        let mut items = HashMap::new();
        let mut order = Vec::new();
        let mut mob_visibility = HashMap::new();
        for (name, c) in defaults.entries() {
            let id: Arc<str> = Arc::from(name.as_str());
            let tool = c["minecraft:tool"]["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| ToolRule {
                    blocks: match &r["blocks"] {
                        Value::String(s) => vec![holder_identifier(s)],
                        Value::Array(a) => a
                            .iter()
                            .filter_map(|v| v.as_str().map(holder_identifier))
                            .collect(),
                        _ => vec![],
                    },
                    speed: r["speed"].as_f64().map(|v| v as f32),
                    correct: r["correct_for_drops"].as_bool(),
                })
                .collect();
            let modifier = |kind: &str| -> f32 {
                c["minecraft:attribute_modifiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| {
                        m["type"].as_str() == Some(kind)
                            && m["operation"].as_str() == Some("add_value")
                    })
                    .filter_map(|m| m["amount"].as_f64())
                    .sum::<f64>() as f32
            };
            let (food, can_always_eat) = parse_food_component(c);
            items.insert(
                id.clone(),
                ItemInfo {
                    id: id.clone(),
                    max_stack: c["minecraft:max_stack_size"].as_u64().unwrap_or(64) as u32,
                    max_damage: c["minecraft:max_damage"].as_u64().unwrap_or(0) as u32,
                    damage: c["minecraft:damage"].as_i64().unwrap_or(0).max(0) as i32,
                    block: block_for_item
                        .get(name.as_str())
                        .or_else(|| block_for_item.get(identifier_id(name).as_str()))
                        .copied(),
                    tool,
                    tool_default_speed: c["minecraft:tool"]["default_mining_speed"]
                        .as_f64()
                        .unwrap_or(1.0) as f32,
                    tool_damage_per_block: c
                        .get("minecraft:tool")
                        .map(|t| t["damage_per_block"].as_u64().unwrap_or(1) as u32),
                    can_destroy_blocks_in_creative:
                        c["minecraft:tool"]["can_destroy_blocks_in_creative"]
                            .as_bool()
                            .unwrap_or(true),
                    food,
                    can_always_eat,
                    kinetic_timing: c
                        .get("minecraft:kinetic_weapon")
                        .and_then(crate::kinetic_weapon::UseTiming::from_json),
                    // Consumable.CODEC's defaults.
                    death_protection: component_value(c, "death_protection")
                        .map(parse_death_effects)
                        .transpose()
                        .map_err(|e| format!("{name}: {e}"))?,
                    consumable: component_value(c, "consumable")
                        .map(parse_consumable)
                        .transpose()
                        .map_err(|e| format!("{name}: {e}"))?,
                    use_remainder: c["minecraft:use_remainder"]["id"]
                        .as_str()
                        .map(identifier_id),
                    use_cooldown: c
                        .get("minecraft:use_cooldown")
                        .and_then(crate::cooldowns::UseCooldown::from_json),
                    model: identifier_id(
                        c["minecraft:item_model"].as_str().unwrap_or(name),
                    ),
                    tooltip_style: c["minecraft:tooltip_style"]
                        .as_str()
                        .map(identifier_id),
                    glider: c["minecraft:glider"].is_object(),
                    swappable: c["minecraft:equippable"]["swappable"]
                        .as_bool()
                        .unwrap_or(true),
                    equip_dispensable: c["minecraft:equippable"]["dispensable"]
                        .as_bool()
                        .unwrap_or(true),
                    equip_damage_on_hurt: c["minecraft:equippable"]["damage_on_hurt"]
                        .as_bool()
                        .unwrap_or(true),
                    equip_allowed: match &c["minecraft:equippable"]["allowed_entities"] {
                        Value::String(spec) => Some(entity_spec(&entity_tags, spec)),
                        Value::Array(list) => Some(
                            list.iter()
                                .filter_map(Value::as_str)
                                .flat_map(|spec| entity_spec(&entity_tags, spec))
                                .collect(),
                        ),
                        _ => None,
                    },
                    // `equip_sound` is a `SoundEvent.CODEC` (id or
                    // `{sound_id}`), not a plain string.
                    equip_sound: sound_event(&c["minecraft:equippable"]["equip_sound"]),
                    // `jukebox_playable` is `{song: <id>}` in the
                    // component report (the plain-string form is
                    // what ingredient_defaults projects); reading
                    // only the string left every loaded disc songless.
                    jukebox_song: c["minecraft:jukebox_playable"]
                        .as_str()
                        .or_else(|| c["minecraft:jukebox_playable"]["song"].as_str())
                        .map(identifier_id),
                    dye: c["minecraft:dye"].as_str().map(str::to_owned),
                    cushion_color: c["minecraft:cushion/color"].as_str().map(str::to_owned),
                    block_transformer: c["minecraft:block_transformer"]
                        .as_str()
                        .map(identifier_id),
                    bundle: c.get("minecraft:bundle_contents").is_some(),
                    // Component ids take the default namespace
                    // too: a bare `tool` key is `minecraft:tool`,
                    // not a custom component, and `carries_component`
                    // compares against the qualified spelling.
                    components: c
                        .as_object()
                        .map(|c| c.keys().map(|k| identifier_id(k)).collect())
                        .unwrap_or_default(),
                    custom_components: c
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(name, value)| (identifier_id(name), value))
                        .filter(|(name, _)| !name.starts_with("minecraft:"))
                        .map(|(name, value)| {
                            (
                                name,
                                horizon_client_core::scoreboard::json_to_tag(value),
                            )
                        })
                        .collect(),
                    // One remainder owner: `bedrock_craft_remainder`
                    // takes the bare/`:path` spellings a defaults
                    // entry may carry, where the exact-string table
                    // scan here left a bare `milk_bucket` remainderless
                    // while the live crafting caller resolved it. A
                    // mod remainder keyed under the other spelling of
                    // the same id (`minecraft:stew` for a bare `stew`
                    // entry, or the reverse) is the same item too.
                    crafting_remainder: bedrock_craft_remainder(name)
                        .map(str::to_owned)
                        .or_else(|| {
                            mod_remainders
                                .iter()
                                .find(|(item, _)| same_identifier_id(item, name))
                                .map(|(_, r)| identifier_id(r))
                        }),
                    template: mod_templates
                        .get(name)
                        .map(|t| Arc::from(identifier_id(t).as_str())),
                    // The resource tables record no required features: every
                    // loaded item declares vanilla's default set when empty.
                    required_features: Vec::new(),
                    villager_food: c["minecraft:villager_food"]["nutrition"]
                        .as_i64()
                        .map(|n| n as i32),
                    use_speed: c["minecraft:use_effects"]["speed_multiplier"]
                        .as_f64()
                        .unwrap_or(0.2) as f32,
                    can_sprint: c["minecraft:use_effects"]["can_sprint"]
                        .as_bool()
                        .unwrap_or(false),
                    interact_vibrations: c["minecraft:use_effects"]["interact_vibrations"]
                        .as_bool()
                        .unwrap_or(true),
                    blocks_attacks: BlocksAttacks::parse(&c["minecraft:blocks_attacks"]),
                    arm_pose: mod_arm_poses.get(name).copied(),
                    disable_blocking_seconds: c["minecraft:weapon"]["disable_blocking_for_seconds"]
                        .as_f64()
                        .unwrap_or(0.0) as f32,
                    weapon_damage: c["minecraft:weapon"].is_object().then(|| {
                        c["minecraft:weapon"]["item_damage_per_attack"]
                            .as_u64()
                            .unwrap_or(1) as u32
                    }),
                    equip_asset: c["minecraft:equippable"]["asset_id"]
                        .as_str()
                        .map(identifier_id),
                    equip_camera_overlay: c["minecraft:equippable"]["camera_overlay"]
                        .as_str()
                        .map(identifier_id),
                    equip_slot: c["minecraft:equippable"]["slot"]
                        .as_str()
                        .map(str::to_owned),
                    modifiers: c["minecraft:attribute_modifiers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|m| {
                            Some(crate::item_data::ModifierRow::new(
                                &identifier_id(m["type"].as_str()?),
                                &identifier_id(m["id"].as_str()?),
                                m["amount"].as_f64()?,
                                m["operation"].as_str().unwrap_or("add_value"),
                                m["slot"].as_str().unwrap_or("any"),
                            ))
                        })
                        .collect(),
                    fuel: c
                        .get("minecraft:cooking_fuel")
                        .map(|f| (f["burn_time"].clone(), f["speed_multiplier"].clone())),
                    brewing_fuel: c
                        .get("minecraft:brewing_fuel")
                        .map(|f| (f["uses"].clone(), f["speed_multiplier"].clone())),
                    compostable: c.get("minecraft:compostable").map(|f| f["layers"].clone()),
                    remainder: c["minecraft:use_remainder"]["id"]
                        .as_str()
                        .or(c["minecraft:crafting_remainder"]["id"].as_str())
                        .or(c["minecraft:crafting_remainder"].as_str())
                        .map(identifier_id),
                    attack_damage: modifier("minecraft:attack_damage"),
                    attack_speed: modifier("minecraft:attack_speed"),
                },
            );
            if let Some(parsed) = worn_mob_visibility(c, &entity_tags) {
                mob_visibility.insert(id.clone(), parsed);
            }
            order.push(id);
        }
        // Every loot table, keyed by its id (blocks/stone, entities/sheep/white,
        // gameplay/chicken_lay, shearing/sheep/red...), of every namespace
        // (content mods' tables, docs/modpacks.md), with the packs' over the
        // game's own: one map with the loot data of the same root and packs.
        let loot = horizon_world::loot::shared_tables(root, overlay)?;
        let predicates = horizon_world::loot::load_predicates(root, overlay)?;
        let registry_order = registry_order(root, &order);
        let enchantments = Arc::new(crate::enchant::Enchantments::load_with(
            root, overlay, defaults,
        )?);
        Ok(Self {
            items: Arc::new(items),
            block_items: Default::default(),
            component_registry: ingredient_defaults::component_registry(
                root,
                &enchantments,
                &entity_tags,
            )?,
            component_defaults: ingredient_defaults::component_defaults(defaults)?,
            mob_visibility,
            order,
            registry_order,
            block_tags: load_tags(root, "block", overlay)?,
            item_tags: load_tags(root, "item", overlay)?,
            fluid_tags: load_tags(root, "fluid", overlay)?,
            item_tag_order: load_tag_lists(root, "item", overlay)?,
            block_tag_order: load_tag_lists(root, "block", overlay)?,
            fluid_tag_order: load_tag_lists(root, "fluid", overlay)?,
            biome_tag_order: load_tag_lists(root, "worldgen/biome", overlay)?,
            structure_tag_order: load_tag_lists(root, "worldgen/structure", overlay)?,
            entity_type_tags: Arc::new(entity_tags),
            loot,
            predicates: Arc::new(predicates),
            songs: load_songs(root, overlay),
            instruments: load_instruments(root, overlay),
            instrument_tag_order: load_tag_lists(root, "instrument", overlay)?,
            enchantments,
        })
    }
    /// Install the server's loaded loot-table snapshot
    /// (`horizon_world::loot::shared_tables` over a real data root)
    /// on a catalog built without one (the Bedrock Route B
    /// catalog): item/block/entity rolls then read these tables.
    /// Installing an empty snapshot is a no-op in effect:
    /// `has_loot_table` stays false and `roll_loot_table` returns
    /// `None`, so a caller keeps its existing fallback instead of
    /// rolling invented loot. No table data ships in this repo
    /// today, so production installs nothing until a data root
    /// exists; this is the integrator's wiring point, not a live
    /// loot claim. Production caller: `production_loot_items`
    /// below (see header).
    pub(crate) fn set_loot_tables(&mut self, tables: Arc<horizon_world::loot::LootTables>) {
        self.loot = tables;
    }
    /// How many loot tables are installed (0 on the Route B
    /// catalog until `set_loot_tables` runs): the audit count a
    /// caller logs to prove tables really loaded.
    pub(crate) fn loot_table_count(&self) -> usize {
        self.loot.len()
    }

    pub fn get(&self, id: &str) -> Option<&ItemInfo> {
        // Bedrock callers hand over bare registry names as often
        // as `minecraft:`-qualified ones (`held_name`, villager
        // inventory rows); Horizon's `Identifier` default
        // namespace makes them the same item, so a bare/`:path`
        // id falls back to its `minecraft:` entry. Exact key
        // first: a catalog that really keys the bare spelling
        // (or a foreign namespace, which never falls back)
        // answers exactly as before. This is what lets
        // `villager_food`/`mining_speed`/`can_destroy_block`/
        // `weapon_damage` see a bare held id at all.
        self.items
            .get(id)
            .or_else(|| identifier_id_changed(id).and_then(|n| self.items.get(n.as_str())))
    }
    /// `item`'s `villager_food` nutrition (`DataComponents.VILLAGER_FOOD`) in
    /// this registry: 0 for an item without the component, `None` for an item
    /// the registry lacks.
    pub fn villager_food(&self, item: &str) -> Option<i32> {
        self.get(item).map(|i| i.villager_food.unwrap_or(0))
    }
    /// Villager food points for `item`: Horizon's `food_points`
    /// (`horizon-client-lib` mobs) over this registry — the
    /// `villager_food` nutrition, 0 for an item without the
    /// component or one the registry lacks. Single owner of the
    /// points table; Bedrock callers (`src/villager.rs`
    /// pickup/eat/share over the Route B catalog) read it here
    /// instead of restating bread 4 / carrot-potato-beetroot 1.
    pub fn villager_food_points(&self, item: &str) -> i32 {
        self.villager_food(item).unwrap_or(0)
    }
    /// `ItemStack.get(DataComponents.MOB_VISIBILITY).visibility()` when the
    /// prototype's equippable slot is `slot` and `targeting` is in
    /// `targetingEntityTypes`. None otherwise (`getVisibilityPercent` skips it).
    pub fn worn_visibility(&self, item: &str, slot: &str, targeting: &str) -> Option<f32> {
        // Same default-namespace fallback as `get`, for the worn
        // head id and the targeting species alike: the Bedrock
        // armor row may spell either bare.
        let (equip, vis) = self.mob_visibility.get(item).or_else(|| {
            identifier_id_changed(item).and_then(|n| self.mob_visibility.get(n.as_str()))
        })?;
        if equip == slot
            && (vis.targeting.contains(targeting)
                || identifier_id_changed(targeting)
                    .is_some_and(|n| vis.targeting.contains(n.as_str())))
        {
            Some(vis.visibility)
        } else {
            None
        }
    }
    /// Record one prototype's `equippable` and `mob_visibility` the way `load`
    /// reads them from the default-component report: a `#tag`
    /// `targeting_entity_types` resolves against this table's entity type
    /// tags, as in `load_with`, instead of being dropped against an
    /// empty tag map.
    pub fn insert_mob_visibility_component(&mut self, id: &str, components: &Value) {
        if let Some(parsed) = worn_mob_visibility(components, &self.entity_type_tags) {
            // Store the qualified spelling `worn_visibility`'s
            // fallback looks up: a bare inserted id was missed by
            // a qualified query (exact miss, no fallback fires).
            self.mob_visibility
                .insert(Arc::from(identifier_id(id).as_str()), parsed);
        }
    }
    /// The instrument a goat horn plays: its `instrument` component's
    /// registry entry or inline instrument.
    pub fn instrument(&self, stack: &ItemStack) -> Option<Instrument> {
        // An empty stack plays nothing, the same count gate
        // `mining_damage`/`weapon_damage` apply (the goat-horn
        // name gate in `inline_instrument`/`instrument_id`
        // already excludes air and foreign namespaces).
        if stack.count == 0 {
            return None;
        }
        if let Some(tag) = inline_instrument(stack) {
            return Some(parse_instrument(
                &horizon_client_core::scoreboard::tag_to_json(tag),
            ));
        }
        self.instruments.get(&instrument_id(stack)?).cloned()
    }
    /// Seed the eight built-in goat-horn instruments and their
    /// `regular_goat_horns`/`screaming_goat_horns` tag order from
    /// `condition_files`' embedded vanilla `instrument` definitions,
    /// the way `load` reads them from the instrument registry files:
    /// a catalog built without those files (the Bedrock Route B
    /// catalog) still resolves `instrument` for a horn stack.
    pub fn insert_goat_horn_instruments(&mut self) {
        let definitions = goat_horn_instrument_definitions();
        for (id, definition) in definitions {
            self.instruments
                .insert(id.clone(), parse_instrument(definition));
        }
        let tag = |ids: &[(String, Value)]| {
            ids.iter().map(|(id, _)| id.clone()).collect()
        };
        self.instrument_tag_order.insert(
            "minecraft:regular_goat_horns".to_owned(),
            tag(&definitions[..4]),
        );
        self.instrument_tag_order.insert(
            "minecraft:screaming_goat_horns".to_owned(),
            tag(&definitions[4..]),
        );
    }
    /// A table with nothing in it: the tags a client was sent go in with `set_tags`.
    pub fn empty() -> Self {
        Self {
            items: Default::default(),
            block_items: Default::default(),
            component_registry: Default::default(),
            component_defaults: Default::default(),
            mob_visibility: HashMap::new(),
            order: Vec::new(),
            registry_order: Vec::new(),
            block_tags: HashMap::new(),
            item_tags: HashMap::new(),
            fluid_tags: HashMap::new(),
            item_tag_order: HashMap::new(),
            block_tag_order: HashMap::new(),
            fluid_tag_order: HashMap::new(),
            biome_tag_order: HashMap::new(),
            structure_tag_order: HashMap::new(),
            entity_type_tags: Default::default(),
            loot: Default::default(),
            predicates: Default::default(),
            songs: HashMap::new(),
            instruments: HashMap::new(),
            instrument_tag_order: HashMap::new(),
            enchantments: Arc::new(crate::enchant::Enchantments::default()),
        }
    }
    /// An item table with only tags, for unit tests of item rules.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_tests(item_tags: HashMap<String, HashSet<String>>) -> Self {
        Self {
            item_tag_order: item_tags
                .iter()
                .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
                .collect(),
            item_tags,
            ..Self::empty()
        }
    }
    /// Replace one registry's tags with `tags`, each tag's members in order.
    /// Tag and member ids are stored in the default-namespace
    /// spelling: the lookups (`item_in_tag`/`tag_members`/…) fall
    /// back from a bare query to the qualified key, but not from a
    /// qualified query to a bare stored key/member, so a catalog
    /// seeded with bare Bedrock spellings answered nothing.
    pub fn set_tags(&mut self, registry: TagRegistry, tags: HashMap<String, Vec<String>>) {
        let tags: HashMap<String, Vec<String>> = tags
            .into_iter()
            .map(|(tag, members)| {
                (
                    tag_id(&tag),
                    members.iter().map(|m| holder_identifier(m)).collect(),
                )
            })
            .collect();
        let (sets, order) = match registry {
            TagRegistry::Block => (&mut self.block_tags, &mut self.block_tag_order),
            TagRegistry::Item => (&mut self.item_tags, &mut self.item_tag_order),
            TagRegistry::Fluid => (&mut self.fluid_tags, &mut self.fluid_tag_order),
        };
        *sets = tags
            .iter()
            .map(|(tag, members)| (tag.clone(), members.iter().cloned().collect()))
            .collect();
        *order = tags;
    }
    /// Whether `block` is in the block tag `tag` (`minecraft:fire`, no `#`).
    pub(crate) fn block_in_tag(&self, tag: &str, block: &str) -> bool {
        // Same default-namespace/`#tag`/`[state]` spellings as
        // `item_in_tag`: a bare Bedrock block name used to miss
        // every qualified tag member, so tool rules keyed on
        // `#minecraft:mineable/...` never fired for it.
        tag_contains(&self.block_tags, tag, id_without_state(block))
    }
    /// Whether the entity type `entity` is in the entity type tag `tag` (`minecraft:undead`, no
    /// `#`): `EntityType.is(TagKey)`, with a world's data packs' tags.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn entity_type_in_tag(&self, tag: &str, entity: &str) -> bool {
        tag_contains(&self.entity_type_tags, tag, entity)
    }
    /// Whether `fluid` is in the fluid tag `tag` (`minecraft:water`, no `#`): `FluidState.is(TagKey)`.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn fluid_in_tag(&self, tag: &str, fluid: &str) -> bool {
        tag_contains(&self.fluid_tags, tag, fluid)
    }
    /// A loaded tag's members in `TagLoader` order, or `None` for a tag that isn't loaded.
    pub fn tag_members(&self, registry: TagRegistry, tag: &str) -> Option<&[String]> {
        let order = match registry {
            TagRegistry::Block => &self.block_tag_order,
            TagRegistry::Item => &self.item_tag_order,
            TagRegistry::Fluid => &self.fluid_tag_order,
        };
        // Exact key first, then the holder-set spelling
        // (`#axes` / `axes` / `:axes` are `minecraft:axes`, as
        // `holder_identifier` decodes them): `item_in_tag`
        // already normalized its tag while this lookup did
        // not, so the two disagreed on the same tag id.
        tag_lookup(order, tag).map(Vec::as_slice)
    }
    /// Whether an item belongs to a loaded item tag.
    pub fn item_in_tag(&self, tag: &str, item: &str) -> bool {
        // Tag and member both take the default-namespace /
        // `#tag` spellings (exact key/member first, so a
        // catalog storing bare spellings still answers): a
        // `#minecraft:axes` tag or a bare `iron_axe` member
        // used to miss a tag it plainly belongs to.
        tag_contains(&self.item_tags, tag, item)
    }
    fn block_matches(&self, spec: &str, block: &str) -> bool {
        match spec.strip_prefix('#') {
            Some(tag) => self.block_in_tag(tag, block),
            // Exact first, then the default-namespace spelling
            // with any `[state]` suffix dropped on either side;
            // a foreign namespace stays a different block.
            None => {
                spec == block
                    || same_identifier_id(id_without_state(spec), id_without_state(block))
            }
        }
    }
    /// A published HolderSet (`#tag`, an id or a list of ids) resolved from
    /// the tags this engine holds: blocks, items, fluids, and the biomes and
    /// structures a `location_check` names. Any other registry resolves to
    /// nothing, so a location check that asks for one fails.
    fn holder_set(&self, registry: &str, v: &Value) -> Vec<String> {
        match v {
            Value::String(s) => match s.strip_prefix('#') {
                Some(tag) => {
                    // Biome/structure orders bypass `tag_members`,
                    // so they take the same `tag_lookup` here:
                    // `#plains` missed `minecraft:plains`.
                    let members = match registry {
                        "block" => self.tag_members(TagRegistry::Block, tag),
                        "item" => self.tag_members(TagRegistry::Item, tag),
                        "fluid" => self.tag_members(TagRegistry::Fluid, tag),
                        "worldgen/biome" => {
                            tag_lookup(&self.biome_tag_order, tag).map(Vec::as_slice)
                        }
                        "worldgen/structure" => {
                            tag_lookup(&self.structure_tag_order, tag).map(Vec::as_slice)
                        }
                        _ => None,
                    };
                    members
                        .map(|m| m.iter().map(|id| identifier_id(id)).collect())
                        .unwrap_or_default()
                }
                None => vec![identifier_id(s)],
            },
            // A list entry may itself be a `#tag` (mixed holder
            // sets); expand it like the whole-value form instead
            // of returning the literal `#...` as an id.
            Value::Array(a) => a
                .iter()
                .filter_map(Value::as_str)
                .flat_map(|entry| self.holder_set(registry, &Value::String(entry.to_owned())))
                .collect(),
            _ => Vec::new(),
        }
    }
    /// `Item.canDestroyBlock`: a tool may forbid block destruction with instabuild.
    pub fn can_destroy_block(&self, held: Option<&ItemStack>, creative: bool) -> bool {
        if !creative {
            return true;
        }
        let Some(held) = held.filter(|s| s.count > 0 && !is_air_id(&s.item)) else {
            return true;
        };
        if held
            .data()
            .is_some_and(|d| d.other("!minecraft:tool").is_some())
        {
            return true;
        }
        if let Some(tool) = held.data().and_then(|d| d.other("minecraft:tool")) {
            return tool
                .get("can_destroy_blocks_in_creative")
                .and_then(|v| match v {
                    horizon_core::nbt::Tag::Byte(v) => Some(*v),
                    _ => None,
                })
                .is_none_or(|v| v != 0);
        }
        self.get(&held.item)
            .is_none_or(|info| info.can_destroy_blocks_in_creative)
    }
    /// `Tool.getMiningSpeed` for the held item (1.0 without a tool component).
    pub fn mining_speed(&self, held: Option<&ItemStack>, block: &str) -> f32 {
        let held = held.filter(|s| s.count > 0 && !is_air_id(&s.item));
        if let Some(stack) = held {
            if stack
                .data()
                .is_some_and(|d| d.other("!minecraft:tool").is_some())
            {
                return 1.0;
            }
            if let Some(tool) = stack.data().and_then(|d| d.other("minecraft:tool")) {
                return self
                    .stack_tool_rule(tool, block, "speed")
                    .and_then(tool_number)
                    .or_else(|| tool.get("default_mining_speed").and_then(tool_number))
                    .unwrap_or(1.0);
            }
        }
        let Some(info) = held.and_then(|s| self.get(&s.item)) else {
            return 1.0;
        };
        for rule in &info.tool {
            if let Some(speed) = rule.speed
                && rule.blocks.iter().any(|b| self.block_matches(b, block))
            {
                return speed;
            }
        }
        // `Tool.getMiningSpeed` falls back to `defaultMiningSpeed` whenever
        // the component is present, even with no rules (a mace/trident), and
        // a catalog that records only the default speed (no rule list) must
        // not lose it. `tool_damage_per_block` marks component presence;
        // without the component the speed is the hand's 1.0.
        if info.tool.is_empty() && info.tool_damage_per_block.is_none() {
            1.0
        } else {
            info.tool_default_speed
        }
    }
    /// `Tool.isCorrectForDrops`.
    pub(crate) fn correct_for_drops(&self, held: Option<&ItemStack>, block: &str) -> bool {
        let held = held.filter(|s| s.count > 0 && !is_air_id(&s.item));
        if let Some(stack) = held {
            if stack
                .data()
                .is_some_and(|d| d.other("!minecraft:tool").is_some())
            {
                return false;
            }
            if let Some(tool) = stack.data().and_then(|d| d.other("minecraft:tool")) {
                return horizon_world::datafix::dynamic::as_bool(
                    self.stack_tool_rule(tool, block, "correct_for_drops"),
                    false,
                );
            }
        }
        let Some(info) = held.and_then(|s| self.get(&s.item)) else {
            return false;
        };
        for rule in &info.tool {
            if let Some(correct) = rule.correct
                && rule.blocks.iter().any(|b| self.block_matches(b, block))
            {
                return correct;
            }
        }
        false
    }
    fn stack_tool_rule<'a>(
        &self,
        tool: &'a horizon_core::nbt::Tag,
        block: &str,
        field: &str,
    ) -> Option<&'a horizon_core::nbt::Tag> {
        use horizon_core::nbt::Tag;
        let Tag::List(rules) = tool.get("rules")? else {
            return None;
        };
        rules.iter().find_map(|rule| {
            let value = rule.get(field)?;
            let matches = |value: &Tag| match value {
                Tag::String(spec) => spec.to_string().is_ok_and(|s| {
                    let tag = s.starts_with('#');
                    let id = s.strip_prefix('#').unwrap_or(&s);
                    horizon_world::datafix::identifier(id).is_some_and(|(namespace, path)| {
                        let id = format!("{namespace}:{path}");
                        if tag {
                            self.block_in_tag(&id, block)
                        } else {
                            // `identifier_id` of the state-stripped
                            // block, built only when it changes
                            // the spelling; unchanged compares
                            // against the stripped id itself.
                            let stripped = id_without_state(block);
                            id == block
                                || match identifier_id_changed(stripped) {
                                    Some(normalized) => id == normalized,
                                    None => id == stripped,
                                }
                        }
                    })
                }),
                _ => false,
            };
            match rule.get("blocks")? {
                Tag::List(blocks) if blocks.iter().any(matches) => Some(value),
                spec if matches(spec) => Some(value),
                _ => None,
            }
        })
    }
    /// The stack's TOOL component, including its default mining wear.
    pub fn mining_damage(&self, stack: &ItemStack) -> Option<u32> {
        if stack.count == 0 || is_air_id(&stack.item) {
            return None;
        }
        if stack
            .data()
            .is_some_and(|d| d.other("!minecraft:tool").is_some())
        {
            return None;
        }
        if let Some(tool) = stack.data().and_then(|d| d.other("minecraft:tool")) {
            return Some(
                horizon_world::datafix::dynamic::as_int(tool.get("damage_per_block"), 1).max(0)
                    as u32,
            );
        }
        self.get(&stack.item)?.tool_damage_per_block
    }
    /// `Weapon.disableBlockingForSeconds`: the stack's `weapon` component,
    /// else the item's prototype; zero without one.
    pub fn weapon_disable_blocking(&self, stack: &ItemStack) -> f32 {
        if stack.count == 0 || is_air_id(&stack.item) {
            return 0.0;
        }
        if stack
            .data()
            .is_some_and(|d| d.other("!minecraft:weapon").is_some())
        {
            return 0.0;
        }
        if let Some(weapon) = stack.data().and_then(|d| d.other("minecraft:weapon")) {
            return horizon_world::datafix::dynamic::as_float(
                weapon.get("disable_blocking_for_seconds"),
                0.0,
            );
        }
        self.get(&stack.item)
            .map_or(0.0, |i| i.disable_blocking_seconds)
    }

    /// `Weapon.itemDamagePerAttack`: the stack's `weapon` component, else the
    /// item's prototype. A removed component leaves no weapon.
    pub fn weapon_damage(&self, stack: &ItemStack) -> Option<u32> {
        if stack.count == 0 || is_air_id(&stack.item) {
            return None;
        }
        if stack
            .data()
            .is_some_and(|d| d.other("!minecraft:weapon").is_some())
        {
            return None;
        }
        if let Some(weapon) = stack.data().and_then(|d| d.other("minecraft:weapon")) {
            return Some(
                horizon_world::datafix::dynamic::as_int(weapon.get("item_damage_per_attack"), 1)
                    .max(0) as u32,
            );
        }
        self.get(&stack.item)?.weapon_damage
    }
    /// The stack's damage capacity (`crate::durability::stack_max_damage`).
    pub(crate) fn stack_max_damage(&self, stack: &ItemStack) -> u32 {
        crate::durability::stack_max_damage(self, stack)
    }
    /// The damage capacity mining wear uses (`stack_max_damage`).
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn mining_damage_capacity(&self, stack: &ItemStack) -> u32 {
        self.stack_max_damage(stack)
    }
    /// Whether a loot table (`minecraft:blocks/stone`, ...) is
    /// installed. `pub(crate)` gate prep only: no production
    /// caller checks it today (see header); an integrator's
    /// caller would keep its Bedrock fallback for tables this
    /// catalog does not hold.
    pub(crate) fn has_loot_table(&self, id: &str) -> bool {
        self.loot_table_value(id).is_some()
    }
    /// The table `id` names, in any spelling a caller or a catalog
    /// may carry: exact, canonical (`blocks/stone` ->
    /// `minecraft:blocks/stone`, via `LootTables::get`), or the bare
    /// key a Bedrock-seeded catalog stored it under when the caller
    /// asks qualified. A foreign namespace never falls back.
    fn loot_table_value(&self, id: &str) -> Option<&Value> {
        self.loot.get(id).or_else(|| {
            id.strip_prefix("minecraft:")
                .and_then(|bare| self.loot.get(bare))
        })
    }
    /// Every loot table's id: the root's (vanilla's and the content mods')
    /// and the packs' over them, in no order.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn loot_table_ids(&self) -> impl Iterator<Item = &str> {
        self.loot.ids()
    }
    /// `LootTable.getRandomItems` of an inline table.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn inline_loot_table<R: RandomSource>(
        &self,
        table: &Value,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.inline_loot_table_with_tool(table, None, random)
    }
    /// `LootCommand.dropFishingLoot`: evaluate an inline table with its TOOL.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn inline_loot_table_with_tool<R: RandomSource>(
        &self,
        table: &Value,
        held: Option<&ItemStack>,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.inline_loot_table_for_command(table, held, random, false)
    }
    /// `LootCommand.dropFishingLoot`: output-list adapter; replacement keeps emitted empties.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn inline_loot_table_for_command<R: RandomSource>(
        &self,
        table: &Value,
        held: Option<&ItemStack>,
        random: &mut R,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        let empty = horizon_world::chunk::BlockProperties::new();
        let ctx = LootContext {
            keep_empty,
            ..<LootContext<'_, R>>::base(self, &empty, held)
        };
        ctx.evaluate_root(table, random)
    }
    /// The id of the block's loot table (`minecraft:blocks/stone`), when it
    /// has one. `Blocks.wallVariant`: wall signs, banners, heads, fans and
    /// torches use the standing block's table.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn block_loot_table(
        &self,
        registry: &BlockRegistry,
        state: BlockStateId,
    ) -> Option<String> {
        let block = registry.state(state)?;
        let (namespace, name) = block
            .name
            .split_once(':')
            .unwrap_or(("minecraft", &block.name));
        let own = format!("{namespace}:blocks/{name}");
        if self.has_loot_table(&own) {
            return Some(own);
        }
        let standing = name.replacen("_wall_", "_", 1);
        let standing = standing.strip_prefix("wall_").unwrap_or(&standing);
        let standing = standing.replacen("wall_", "", 1);
        let standing = format!("{namespace}:blocks/{standing}");
        self.has_loot_table(&standing).then_some(standing)
    }
    /// `BlockPredicate` state matching shared with block loot conditions.
    fn matches_block_state(
        &self,
        c: &Value,
        block: &str,
        properties: &horizon_world::chunk::BlockProperties,
    ) -> bool {
        let blocks_ok = match &c["blocks"].as_str().or(c["block"].as_str()) {
            Some(spec) => self.block_matches(spec, block),
            None => true,
        };
        // `BlockPredicate.components`: each listed component must equal the
        // block entity's collected value exactly (not a subset pattern), as
        // the item side compares a stack's saved components.
        let components_ok = c["components"].as_object().is_none_or(|components| {
            // `BlockPredicate.matchesBlockEntity` skips an empty matcher.
            if components.is_empty() {
                return true;
            }
            let Some(place) = horizon_world::loot::current_native_loot_place() else {
                return false;
            };
            let Some(horizon_core::nbt::Tag::Compound(have)) =
                place.block_entity_components.as_ref()
            else {
                return false;
            };
            components.iter().all(|(id, expected)| {
                let expected = if id == "minecraft:custom_data" {
                    custom_data_tags(expected)
                } else {
                    Some(vec![horizon_client_core::scoreboard::json_to_tag(expected)])
                };
                // A matcher that does not decode matches nothing, not an
                // absent component.
                let Some(expected) = expected else {
                    return false;
                };
                let Some(actual) = have.get(&horizon_core::nbt::JavaString::from(id.as_str()))
                else {
                    return false;
                };
                expected.iter().any(|tag| tag == actual)
            })
        });
        blocks_ok
            && components_ok
            && c["state"]
                .as_object()
                .into_iter()
                .flatten()
                .chain(c["properties"].as_object().into_iter().flatten())
                .all(|(k, v)| {
                    let have = properties.get(k).map(String::as_str);
                    match v {
                        Value::String(s) => have == Some(s.as_str()),
                        Value::Object(r) => {
                            let have: i64 = have.and_then(|h| h.parse().ok()).unwrap_or(0);
                            r.get("min")
                                .and_then(Value::as_i64)
                                .is_none_or(|m| have >= m)
                                && r.get("max")
                                    .and_then(Value::as_i64)
                                    .is_none_or(|m| have <= m)
                        }
                        _ => true,
                    }
                })
    }
    /// `Block.getDrops`: the block's loot table rolled with `roll`, drawing
    /// from the table's random sequence when it has one (`sequences`: the
    /// world's sequences and seed), else from `random`. The results come
    /// before `LootTable.createStackSplitter`, one per result, so a caller can
    /// copy the block entity's components onto each first; then it splits
    /// them with [`Self::split_stacks`].
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn block_drops(
        &self,
        registry: &BlockRegistry,
        state: BlockStateId,
        roll: BlockLootRoll<'_>,
        random: &mut impl RandomSource,
        sequences: Option<(&mut crate::random_sequences::RandomSequences, i64)>,
    ) -> Vec<ItemStack> {
        // A root roll visits its table first, as `table_raw` does:
        // `block_drops_raw` rolls the table value it resolved without
        // marking the visit, so a self-nesting block table rolled
        // itself once more through its own nested entry before that
        // entry's visit stopped the third roll. The id is the one
        // `block_loot_table` resolved (the standing block's for a wall
        // variant, canonical even when the catalog stored it bare).
        let table_id = self.block_loot_table(registry, state);
        if let Some(id) = &table_id {
            enter_loot_table(id);
        }
        let drops = self.block_drops_raw(registry, state, roll, random, sequences);
        if table_id.is_some() {
            leave_loot_table();
        }
        if !drops.iter().any(|d| d.item.starts_with(DYNAMIC)) {
            return drops;
        }
        drops
            .into_iter()
            .flat_map(|d| {
                if d.item.starts_with(DYNAMIC) {
                    roll.dynamic.to_vec()
                } else {
                    vec![d]
                }
            })
            .collect()
    }
    /// `LootTable.createStackSplitter` over [`Self::block_drops`]' results, in order.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn split_stacks(&self, stacks: Vec<ItemStack>) -> Vec<ItemStack> {
        let mut out = Vec::with_capacity(stacks.len());
        for stack in stacks {
            split_stack(self, stack, &mut out);
        }
        out
    }

    fn roll_block_table<R: RandomSource>(
        &self,
        table: &Value,
        block: &str,
        properties: &horizon_world::chunk::BlockProperties,
        roll: BlockLootRoll<'_>,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.roll_block_table_at(table, block, properties, roll, random, roll.location)
    }
    fn roll_block_table_at<R: RandomSource>(
        &self,
        table: &Value,
        block: &str,
        properties: &horizon_world::chunk::BlockProperties,
        roll: BlockLootRoll<'_>,
        random: &mut R,
        location: Option<&dyn Fn(&Value) -> Option<bool>>,
    ) -> Vec<ItemStack> {
        let ask = |_: &mut R, id: &str, level: u32| roll.levels.map_or(level, |ask| ask(id, level));
        let ctx = LootContext {
            block,
            explosion_radius: roll.explosion,
            this_entity: roll.breaker,
            block_levels: roll.levels.map(|_| &ask as &LootLevels<'_, R>),
            location,
            keep_empty: roll.keep_empty,
            ..<LootContext<'_, R>>::base(self, properties, roll.held)
        };
        ctx.evaluate(table, random)
    }
    /// Evaluate an entity's loot table (`minecraft:entities/<name>`).
    /// Evaluate any loot table by id (e.g. `minecraft:gameplay/chicken_lay`).
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn loot_table<R: RandomSource>(
        &self,
        id: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.loot_table_for_command(id, killed_by_player, held, random, false)
    }
    /// `LootCommand.dropChestLoot`: output-list adapter; replacement keeps emitted empties.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn loot_table_for_command<R: RandomSource>(
        &self,
        id: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        self.table_raw(
            id,
            killed_by_player,
            held,
            false,
            EntitySlots::default(),
            random,
            keep_empty,
        )
        .unwrap_or_default()
    }
    /// `LootTable.getRandomItems` of table `id` with `target` as THIS_ENTITY
    /// (an advancement reward's player, `LootParams` with ORIGIN and
    /// THIS_ENTITY): `entity_properties` on `this` asks `matcher`, as
    /// [`Self::entity_drops_with_target`] does for a death's table. The
    /// stacks come after the stack splitter. Empty when there is no table.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn loot_table_with_target<R: RandomSource>(
        &self,
        id: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        target: &horizon_world::loot::LootEntity,
        matcher: &dyn Fn(&Value, &horizon_world::loot::LootEntity) -> bool,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.table_raw(
            id,
            killed_by_player,
            held,
            true,
            EntitySlots {
                this: Some((target, matcher)),
                ..Default::default()
            },
            random,
            false,
        )
        .unwrap_or_default()
    }
    /// `LootTable.getRandomItems` of table `id` under
    /// `LootContextParamSets.ENTITY_INTERACT`
    /// (`LivingEntity.dropFromEntityInteractLootTable`): `target` as
    /// TARGET_ENTITY, `interacting` as INTERACTING_ENTITY (none for a
    /// dispenser), `held` as TOOL; no THIS_ENTITY and no ORIGIN, so
    /// `entity_properties` on `this` fails, on
    /// `target_entity`/`interacting_entity` asks `matcher`, and every
    /// `location_check` fails. The stacks
    /// come after the stack splitter. Empty when there is no table.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn loot_table_entity_interact<R: RandomSource>(
        &self,
        id: &str,
        held: Option<&ItemStack>,
        target: Option<&horizon_world::loot::LootEntity>,
        interacting: Option<&horizon_world::loot::LootEntity>,
        matcher: &dyn Fn(&Value, &horizon_world::loot::LootEntity) -> bool,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.table_raw(
            id,
            false,
            held,
            false,
            EntitySlots {
                target: target.map(|entity| (entity, matcher)),
                interacting: interacting.map(|entity| (entity, matcher)),
                // No ORIGIN in ENTITY_INTERACT: `LocationCheck` fails.
                location: Some(&|_| Some(false)),
                ..Default::default()
            },
            random,
            false,
        )
        .unwrap_or_default()
    }
    /// `LootTable.getRandomItems(LootParams)` of table `id` with an ORIGIN,
    /// `held` as the TOOL and, when `this_entity`, a THIS_ENTITY: the context
    /// `/loot … fish` gives (`LootContextParamSets.FISHING`). The stacks come
    /// after the stack splitter, each at most its item's stack size, empties
    /// left out. None when there is no such table. No production
    /// caller today (the block roll binds block/state via
    /// `roll_block_loot_table` below); tests only.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn roll_loot_table<R: RandomSource>(
        &self,
        id: &str,
        held: Option<&ItemStack>,
        this_entity: bool,
        random: &mut R,
    ) -> Option<Vec<ItemStack>> {
        self.table_raw(
            id,
            false,
            held,
            this_entity,
            EntitySlots::default(),
            random,
            false,
        )
    }
    /// `LootTable.getRandomItems` of a block's table `id` with the
    /// block, its state `properties` and the TOOL bound, as
    /// `BlockState.getDrops` binds them: `block_state_property` /
    /// `match_block` / `copy_state` read the real state, and
    /// `match_tool` / `apply_bonus` / `table_bonus` read the
    /// tool's silk/fortune. The context-free `roll_loot_table`
    /// above bound none of these (empty block, empty
    /// properties), so a production block roll through it read
    /// state defaults and an unenchanted tool. None when there
    /// is no such table. Production caller:
    /// `loot_block_drops_with` below.
    pub(crate) fn roll_block_loot_table<R: RandomSource>(
        &self,
        id: &str,
        block: &str,
        properties: &horizon_world::chunk::BlockProperties,
        held: Option<&ItemStack>,
        random: &mut R,
    ) -> Option<Vec<ItemStack>> {
        let table = self.loot_table_value(id)?;
        let ctx = LootContext {
            block,
            this_entity: true,
            ..<LootContext<'_, R>>::base(self, properties, held)
        };
        enter_loot_table(id);
        let out = ctx.evaluate_named_root(table, random, id);
        leave_loot_table();
        Some(out)
    }
    /// `LootTable.getRandomItems` of table `id` with no block (split stacks).
    fn table_raw<R: RandomSource>(
        &self,
        id: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        this_entity: bool,
        slots: EntitySlots<'_>,
        random: &mut R,
        keep_empty: bool,
    ) -> Option<Vec<ItemStack>> {
        let table = self.loot_table_value(id)?;
        let empty = horizon_world::chunk::BlockProperties::new();
        let ctx = LootContext {
            killed_by_player,
            this_entity,
            target: slots.this,
            interact_target: slots.target,
            interact_actor: slots.interacting,
            location: slots.location,
            keep_empty,
            ..<LootContext<'_, R>>::base(self, &empty, held)
        };
        // LootTable.getRandomItemsRaw visits the table itself first,
        // under its canonical id (see `canonical_loot_table_id`);
        // `evaluate_named_root` owns the roll + query-finish ordering
        // (the manual copy here duplicated it).
        enter_loot_table(id);
        let out = ctx.evaluate_named_root(table, random, id);
        leave_loot_table();
        Some(out)
    }
    /// `loot_table` drawing from any random (a random sequence).
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn loot_table_from(
        &self,
        id: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut impl RandomSource,
    ) -> Vec<ItemStack> {
        let Some(table) = self.loot_table_value(id) else {
            return vec![];
        };
        let empty = horizon_world::chunk::BlockProperties::new();
        let ctx = LootContext {
            killed_by_player,
            ..LootContext::base(self, &empty, held)
        };
        // A root roll visits its table first, as `table_raw` does:
        // without this a self-nesting table rolled itself once more
        // through its own nested entry before that entry's visit
        // stopped the third roll.
        enter_loot_table(id);
        let out = ctx.evaluate_named_root(table, random, id);
        leave_loot_table();
        out
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn entity_drops<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
    ) -> Vec<ItemStack> {
        self.entity_drops_with(entity, killed_by_player, held, random, None, None, false)
    }
    /// Command output retains emitted empty positions when replacing slots.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn entity_drops_for_command<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        self.entity_drops_with(
            entity,
            killed_by_player,
            held,
            random,
            None,
            None,
            keep_empty,
        )
    }
    /// [`Self::entity_drops`] with `level` asked each time
    /// `enchanted_count_increase` or `random_chance_with_enchanted_bonus`
    /// reads the attacker's level.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn entity_drops_asked<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
        level: &mut horizon_world::loot::EnchantedLevel<'_, R>,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        self.entity_drops_asked_with(
            entity,
            killed_by_player,
            held,
            random,
            level,
            None,
            keep_empty,
        )
    }
    /// Command drops with a live entity predicate context.
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn entity_drops_with_target<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        target: &horizon_world::loot::LootEntity,
        matcher: &dyn Fn(&Value, &horizon_world::loot::LootEntity) -> bool,
        random: &mut R,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        self.entity_drops_with(
            entity,
            killed_by_player,
            held,
            random,
            None,
            Some((target, matcher)),
            keep_empty,
        )
    }
    /// Command drops with a live target and an answer at each enchanted-level read.
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
    pub(crate) fn entity_drops_asked_with_target<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        target: &horizon_world::loot::LootEntity,
        matcher: &dyn Fn(&Value, &horizon_world::loot::LootEntity) -> bool,
        random: &mut R,
        level: &mut horizon_world::loot::EnchantedLevel<'_, R>,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        self.entity_drops_asked_with(
            entity,
            killed_by_player,
            held,
            random,
            level,
            Some((target, matcher)),
            keep_empty,
        )
    }
    /// The one asked-level adapter both `entity_drops_asked`
    /// wrappers share: the caller's `FnMut` answer behind the
    /// `Fn` levels view `entity_drops_with` reads (read level
    /// clamped to `i32`, answer floored at 0).
    #[allow(clippy::too_many_arguments)]
    fn entity_drops_asked_with<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
        level: &mut horizon_world::loot::EnchantedLevel<'_, R>,
        target: Option<EntityTarget<'_>>,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        let level = std::cell::RefCell::new(level);
        let levels = |random: &mut R, id: &str, read: u32| {
            let read = read.min(i32::MAX as u32) as i32;
            (level.borrow_mut())(random, id, read).max(0) as u32
        };
        self.entity_drops_with(
            entity,
            killed_by_player,
            held,
            random,
            Some(&levels),
            target,
            keep_empty,
        )
    }
    fn entity_drops_with<R: RandomSource>(
        &self,
        entity: &str,
        killed_by_player: bool,
        held: Option<&ItemStack>,
        random: &mut R,
        levels: Option<&LootLevels<'_, R>>,
        target: Option<EntityTarget<'_>>,
        keep_empty: bool,
    ) -> Vec<ItemStack> {
        // The entity's own namespace owns its table: bare/`:pig` is
        // `minecraft:entities/pig`, `custom:pig` is
        // `custom:entities/pig` (it used to fold into
        // `minecraft:entities/custom:pig`, a table no catalog holds,
        // and a repeated `minecraft:` prefix was stripped twice).
        let canonical = canonical_loot_table_id(entity);
        let Some((namespace, name)) = canonical.split_once(':') else {
            return vec![];
        };
        if name.is_empty() || name.contains(':') {
            return vec![];
        }
        let table_id = format!("{namespace}:entities/{name}");
        let Some(table) = self.loot_table_value(&table_id) else {
            return vec![];
        };
        let empty = horizon_world::chunk::BlockProperties::new();
        let ctx = LootContext {
            killed_by_player,
            entity_levels: levels,
            target,
            keep_empty,
            ..<LootContext<'_, R>>::base(self, &empty, held)
        };
        // Root visit, as in `loot_table_from` above.
        enter_loot_table(&table_id);
        let out = ctx.evaluate_named_root(table, random, &table_id);
        leave_loot_table();
        out
    }
}
/// `DataComponents.BLOCK_STATE`.
const BLOCK_STATE: &str = "minecraft:block_state";
/// `LootTable.createStackSplitter` (every item is enabled): a stack below its
/// stack size as it is, else copies of at most the stack size, in order. The
/// size is the stack's own `max_stack_size` (1 when it removes it), else its
/// item's (64 when the item has no facts, `Item.Properties`' default, as
/// `Items::load` and the world's loot facts give it).
fn split_stack(items: &Items, stack: ItemStack, out: &mut Vec<ItemStack>) {
    let info = items.get(&stack.item);
    let removed = stack
        .data()
        .is_some_and(|data| data.other("!minecraft:max_stack_size").is_some());
    let max = if removed || stack.carries_component(None, "minecraft:max_stack_size") {
        crate::bundle::max_stack(items, &stack)
    } else {
        info.map_or(64, |info| info.max_stack.max(1))
    };
    if stack.count < max {
        out.push(stack);
        return;
    }
    let mut count = stack.count;
    while count > 0 {
        let mut copy = stack.clone();
        copy.count = max.min(count);
        count -= copy.count;
        out.push(copy);
    }
}
/// What a roll asks when its table reads an enchantment level: given the
/// roll's random, the enchantment and the level, the level to use. The random
/// is the roll's own, so whoever answers can keep draws made meanwhile in order.
pub(crate) type LootLevels<'a, R> = dyn Fn(&mut R, &str, u32) -> u32 + 'a;
/// The game's say on an enchantment level a block's table reads: the
/// enchantment and the tool's level in, the level to use out. A block's
/// listeners make no draws, so the roll's random isn't theirs.
#[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
pub(crate) type BlockLootLevels<'a> = dyn Fn(&str, u32) -> u32 + 'a;
/// What a block's table rolls with, beside the block (`LootParams` as
/// `BlockState.getDrops` is given them).
#[derive(Clone, Copy, Default)]
#[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
pub(crate) struct BlockLootRoll<'a> {
    /// Location predicate reader for command block loot, absent for ordinary breaks.
    pub(crate) location: Option<&'a dyn Fn(&Value) -> Option<bool>>,
    /// Retain emitted empty slots for command replacement output.
    pub(crate) keep_empty: bool,
    /// `LootContextParams.TOOL`; none is the empty stack.
    pub(crate) held: Option<&'a ItemStack>,
    /// What the `minecraft:dynamic` entries become
    /// (`LootParams.withDynamicDrop`: a decorated pot's sherds).
    pub(crate) dynamic: &'a [ItemStack],
    /// `LootContextParams.EXPLOSION_RADIUS`: the radius of an explosion that
    /// decays drops (`DESTROY_WITH_DECAY`).
    pub(crate) explosion: Option<f32>,
    /// `LootContextParams.THIS_ENTITY` is set (a player broke the block).
    pub(crate) breaker: bool,
    /// Asked at each level `ApplyBonusCount` and `BonusLevelTableCondition`
    /// read, in the roll's order; none keeps the tool's.
    pub(crate) levels: Option<&'a BlockLootLevels<'a>>,
}
type EntityTarget<'a> = (
    &'a horizon_world::loot::LootEntity,
    &'a dyn Fn(&Value, &horizon_world::loot::LootEntity) -> bool,
);
/// The entity slots a table roll binds, by their JSON names:
/// `this` (THIS_ENTITY), and the `ENTITY_INTERACT` pair `target_entity`
/// (who was used on) and `interacting_entity` (who used).
#[derive(Default)]
#[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
struct EntitySlots<'a> {
    this: Option<EntityTarget<'a>>,
    target: Option<EntityTarget<'a>>,
    interacting: Option<EntityTarget<'a>>,
    /// Bound only by `ENTITY_INTERACT`, which has no ORIGIN: answers
    /// false to every `location_check`, as vanilla's missing ORIGIN does.
    location: Option<&'a dyn Fn(&Value) -> Option<bool>>,
}
struct LootContext<'a, R> {
    query: std::rc::Rc<horizon_world::loot::query::LootQuery>,
    items: &'a Items,
    block: &'a str,
    properties: &'a horizon_world::chunk::BlockProperties,
    held: Option<&'a ItemStack>,
    killed_by_player: bool,
    luck: f32,
    /// `LootContextParams.EXPLOSION_RADIUS`: an explosion that decays drops.
    explosion_radius: Option<f32>,
    /// `LootContextParams.THIS_ENTITY` is set (a player broke the block).
    this_entity: bool,
    /// Asked only at entity enchantment readers; None keeps vanilla's level.
    entity_levels: Option<&'a LootLevels<'a, R>>,
    /// Asked only at block enchantment readers; None keeps vanilla's level.
    block_levels: Option<&'a LootLevels<'a, R>>,
    target: Option<EntityTarget<'a>>,
    /// `LootContextParams.TARGET_ENTITY` (`"target_entity"`), under
    /// `LootContextParamSets.ENTITY_INTERACT`.
    interact_target: Option<EntityTarget<'a>>,
    /// `LootContextParams.INTERACTING_ENTITY` (`"interacting_entity"`):
    /// who used on `interact_target`; none for a dispenser.
    interact_actor: Option<EntityTarget<'a>>,
    /// Bound only for the actual loot-mine location subset.
    location: Option<&'a dyn Fn(&Value) -> Option<bool>>,
    /// Command replacement consumes the emitted list positions, including empty stacks.
    keep_empty: bool,
}
impl<'a, R: RandomSource> LootContext<'a, R> {
    /// The one base every production roll context starts from (no
    /// block, no entity slots, no luck/explosion, vanilla levels);
    /// each caller overrides only the fields its param set binds
    /// via struct-update syntax, so the defaults have one owner
    /// instead of a copy per roll entry point.
    fn base(
        items: &'a Items,
        properties: &'a horizon_world::chunk::BlockProperties,
        held: Option<&'a ItemStack>,
    ) -> Self {
        Self {
            query: horizon_world::loot::query::current_query(),
            items,
            block: "",
            properties,
            held,
            killed_by_player: false,
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        }
    }
    /// `LootTable.getRandomItems`: the table's stacks through
    /// `LootTable.createStackSplitter`, so none is larger than its stack size.
    /// The splitter draws nothing from `random`. A nested table entry rolls
    /// `getRandomItemsRaw` ([`Self::evaluate`]), unsplit.
    fn roll(&self, table: &Value, random: &mut R) -> Vec<ItemStack> {
        let raw = self.evaluate(table, random);
        let mut out = Vec::with_capacity(raw.len());
        for stack in raw {
            // A `minecraft:dynamic` marker becomes the dynamic drops later, whatever its count.
            if stack.item.starts_with(DYNAMIC) {
                out.push(stack);
            } else {
                split_stack(self.items, stack, &mut out);
            }
        }
        out
    }
    /// `LootTable.getRandomItemsRaw`.
    fn evaluate(&self, table: &Value, random: &mut R) -> Vec<ItemStack> {
        let ctx = self;
        let mut out = Vec::new();
        for pool in table["pools"].as_array().into_iter().flatten() {
            if !ctx.conditions(pool, random) {
                continue;
            }
            // LootPool.addRandomItems: base rolls before bonus_rolls.
            // `LootPool`'s codec defaults a missing `rolls` to one (an
            // explicit 0 still rolls nothing), as in horizon-world's
            // loot engine; a missing field used to roll zero times.
            let base = if pool["rolls"].is_null() {
                1
            } else {
                Self::int_number(&pool["rolls"], random)
            };
            let bonus = if pool["bonus_rolls"].is_null() {
                0.0
            } else {
                Self::number(&pool["bonus_rolls"], random)
            };
            let rolls = (base + (bonus * ctx.luck).floor() as i32).max(0) as u32;
            for _ in 0..rolls {
                let mut produced = Vec::new();
                ctx.choose(
                    pool["entries"].as_array().map_or(&[][..], Vec::as_slice),
                    random,
                    &mut produced,
                );
                for (mut stack, emitted) in produced {
                    ctx.modifiers(&pool["modifier"], &mut stack, random);
                    ctx.modifiers(&table["modifier"], &mut stack, random);
                    if &*stack.item == "minecraft:air" {
                        stack.count = 0;
                    }
                    if stack.count > 0 || (ctx.keep_empty && emitted) {
                        out.push(stack);
                    }
                }
            }
        }
        out
    }
    /// Level of an enchantment on the tool / killer's weapon.
    fn enchantment_level(&self, id: &str) -> u32 {
        self.held.map_or(0, |h| h.enchantment_level(id))
    }
    /// The level `EnchantedCountIncreaseFunction` and
    /// `LootItemRandomChanceWithEnchantedBonusCondition` use: the attacker's
    /// (a player's, 0 without one), as `levels` leaves it, up to what a table
    /// reads.
    fn attacker_level(&self, id: &str, random: &mut R) -> u32 {
        let level = if self.killed_by_player && self.block.is_empty() {
            self.enchantment_level(id)
        } else {
            0
        };
        let level = self
            .entity_levels
            .map_or(level, |levels| levels(random, id, level));
        level.min(MAX_LOOT_LEVEL as u32)
    }
    /// The level `ApplyBonusCount.run` and `BonusLevelTableCondition.test`
    /// use: the tool's, as the game leaves it, up to what a table reads.
    fn bonus_level(&self, id: &str, random: &mut R) -> i32 {
        let level = self.enchantment_level(id);
        let level = self
            .block_levels
            .map_or(level, |levels| levels(random, id, level));
        level.min(MAX_LOOT_LEVEL as u32) as i32
    }
    fn number(v: &Value, random: &mut R) -> f32 {
        match v {
            Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
            Value::Object(o) => match o
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:uniform")
            {
                "minecraft:constant" => {
                    o.get("value").and_then(Value::as_f64).unwrap_or(0.0) as f32
                }
                "minecraft:uniform" => {
                    let min = Self::number(o.get("min").unwrap_or(&Value::Null), random);
                    let max = Self::number(o.get("max").unwrap_or(&Value::Null), random);
                    // UniformGenerator.getFloatUnsafe / getIntUnsafe (Mth.nextInt) differ; use int for counts.
                    if max <= min {
                        min
                    } else {
                        min + random.next_float() * (max - min)
                    }
                }
                "minecraft:binomial" => {
                    let n = Self::number(o.get("n").unwrap_or(&Value::Null), random) as u32;
                    let p = Self::number(o.get("p").unwrap_or(&Value::Null), random);
                    (0..n).filter(|_| random.next_float() < p).count() as f32
                }
                // An unknown type gives 0, as in loot.rs `int` and `float`.
                _ => 0.0,
            },
            _ => 0.0,
        }
    }
    fn int_number(v: &Value, random: &mut R) -> i32 {
        if let Value::Object(o) = v
            && o.get("type")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:uniform")
                == "minecraft:uniform"
        {
            let min = Self::int_number(o.get("min").unwrap_or(&Value::Null), random);
            let max = Self::int_number(o.get("max").unwrap_or(&Value::Null), random);
            if max <= min {
                return min;
            }
            // The span in i64: a datapack uniform over (nearly) the
            // whole i32 range overflowed `max - min + 1` -- a panic
            // in debug, a wrapped non-positive bound in release.
            // An oversized span falls back to one unsigned long
            // modulo the span, as the weighted pick below does; the
            // ordinary span keeps the exact vanilla int draw.
            let span = i64::from(max) - i64::from(min) + 1;
            let draw = if span <= i64::from(i32::MAX) {
                i64::from(random.next_int_bound(span as i32).unwrap_or(0))
            } else {
                (random.next_long() as u64 % span as u64) as i64
            };
            return (i64::from(min) + draw) as i32;
        }
        // An int provider's constant goes through Codec.INT, which takes
        // `Number.intValue`: 2.5 is 2 and -2.5 is -2, not rounded.
        let constant = match v {
            Value::Object(o)
                if o.get("type").and_then(Value::as_str) == Some("minecraft:constant") =>
            {
                o.get("value").unwrap_or(&Value::Null)
            }
            _ => v,
        };
        if let Value::Number(n) = constant {
            // `intValue` keeps the low 32 bits of the integer (a decimal is
            // cut toward zero first); f64 holds that integer exactly up to 2^53.
            return match (n.as_i64(), n.as_u64()) {
                (Some(i), _) => i as i32,
                (_, Some(u)) => u as i32,
                _ => (n.as_f64().unwrap_or(0.0).trunc() as i128) as i32,
            };
        }
        Self::number(v, random).round() as i32
    }
    fn condition(&self, c: &Value, random: &mut R) -> bool {
        if let Some(holds) = self.stock_condition(c) {
            return holds;
        }
        let (kind, c) = match c {
            Value::Null => return true,
            Value::Array(list) => return list.iter().all(|c| self.condition(c, random)),
            // A string names a `Registries.PREDICATE` id (`LootItemCondition.CODEC`).
            Value::String(id) => return self.named_condition(id, random),
            Value::Object(o) => (o.get("type").and_then(Value::as_str).unwrap_or(""), c),
            _ => return false,
        };
        match kind {
            // ExplosionCondition: 1 / radius under a decaying explosion.
            "minecraft:survives_explosion" => self
                .explosion_radius
                .is_none_or(|r| random.next_float() <= 1.0 / r),
            "minecraft:inverted" => !self.condition(&c["term"], random),
            "minecraft:any_of" => c["terms"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|t| self.condition(t, random)),
            "minecraft:all_of" => c["terms"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|t| self.condition(t, random)),
            "minecraft:random_chance" => random.next_float() < Self::number(&c["chance"], random),
            "minecraft:table_bonus" => {
                // BonusLevelTableCondition: chances[min(level, len - 1)].
                let level =
                    self.bonus_level(c["enchantment"].as_str().unwrap_or(""), random) as usize;
                let chances = c["chances"].as_array().map_or(&[][..], Vec::as_slice);
                let chance = chances
                    .get(level.min(chances.len().saturating_sub(1)))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32;
                random.next_float() < chance
            }
            "minecraft:match_block" | "minecraft:block_state_property" => self
                .items
                .matches_block_state(c, self.block, self.properties),
            "minecraft:match_tool" => {
                let items = &c["predicate"]["items"];
                let items_ok = match (self.held, items) {
                    (_, Value::Null) => self.held.is_some(),
                    // The one tag/id spelling owner (`item_in_tag` /
                    // `identifier_id`): the exact-only lookup here
                    // missed a bare/`#tag`/`:path` predicate against
                    // the qualified catalog, and a bare held id
                    // against a qualified predicate.
                    (Some(h), Value::String(s)) => match s.strip_prefix('#') {
                        Some(tag) => self.items.item_in_tag(tag, &h.item),
                        None => same_identifier_id(s, &h.item),
                    },
                    _ => false,
                };
                // ItemPredicate "minecraft:enchantments": each entry needs a level in range.
                let enchants_ok = c["predicate"]["predicates"]["minecraft:enchantments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|e| {
                        let level =
                            self.enchantment_level(e["enchantments"].as_str().unwrap_or(""));
                        let min = e["levels"]["min"].as_u64().unwrap_or(1) as u32;
                        let max = e["levels"]["max"].as_u64().map_or(u32::MAX, |m| m as u32);
                        level >= min.max(1) && level <= max
                    });
                let custom_ok = c["predicate"]["predicates"]
                    .get("minecraft:custom_data")
                    .is_none_or(|pattern| {
                        horizon_world::loot::custom_data_matches(
                            pattern,
                            self.held.and_then(held_custom_data),
                        )
                    });
                items_ok && enchants_ok && custom_ok
            }
            "minecraft:killed_by_player" => self.killed_by_player,
            "minecraft:random_chance_with_enchanted_bonus" => {
                let level = self.attacker_level(c["enchantment"].as_str().unwrap_or(""), random);
                let chance = if level > 0 {
                    crate::enchant::level_value(&c["enchanted_chance"], level)
                } else {
                    c["unenchanted_chance"].as_f64().unwrap_or(0.0) as f32
                };
                random.next_float() < chance
            }
            "minecraft:entity_properties"
                if c["entity"].as_str() == Some("this") && self.target.is_some() =>
            {
                let (target, matcher) = self.target.unwrap();
                matcher(&c["predicate"], target)
            }
            // `ENTITY_INTERACT`: `target_entity` is who was used on and
            // `interacting_entity` who used; a dispenser names no
            // interactor, so that slot fails, as a missing parameter does.
            // (`this` has no slot here and falls through to false.)
            "minecraft:entity_properties"
                if matches!(
                    c["entity"].as_str(),
                    Some("target_entity" | "interacting_entity")
                ) =>
            {
                let slot = if c["entity"].as_str() == Some("target_entity") {
                    self.interact_target
                } else {
                    self.interact_actor
                };
                slot.is_some_and(|(entity, matcher)| matcher(&c["predicate"], entity))
            }
            // `this` with no checks (snow, chorus flower) holds when an entity
            // broke the block (LootItemEntityPropertyCondition needs the entity).
            "minecraft:entity_properties"
                if self.this_entity
                    && c["entity"].as_str() == Some("this")
                    && c["predicate"].as_object().is_none_or(|p| p.is_empty()) =>
            {
                true
            }
            // Entity flags, equipment and damage-source predicates: none hold
            // for an unenchanted player kill without fire or lightning.
            "minecraft:entity_properties" | "minecraft:damage_source_properties" => false,
            // A command's block-loot roll binds its own reader. Every other
            // roll reads the place the game captured around it (a broken
            // block's drops, an explosion's): the fields it holds answer, and
            // the ones it cannot answer fail, as `loot.rs` requires. A roll
            // with no captured place keeps this engine's historical answer of
            // true (a double plant's other half is taken as there). The place
            // holds the origin's facts only, so a check at an offset has
            // nothing to read and keeps that answer too: `tall_grass` and
            // `large_fern` gate each pool on the other half one block up or
            // down (`BlockLootSubProvider.createDoublePlantWithSeedDrops`).
            // Unknown types fail, as in loot.rs.
            "minecraft:location_check" => match self.location {
                Some(location) => location(c).unwrap_or(true),
                None => horizon_world::loot::current_native_loot_place()
                    .as_deref()
                    .is_none_or(|place| {
                        ["offsetX", "offsetY", "offsetZ"]
                            .iter()
                            .any(|axis| c[*axis].as_i64().is_some_and(|n| n != 0))
                            || horizon_world::loot::evaluate_location_check(
                                c,
                                Some(place),
                                None,
                                &|registry, value| self.items.holder_set(registry, value),
                            )
                    }),
            },
            // A mod's own kind: the condition hook answers.
            k if !c.is_null() && k.contains(':') && !k.starts_with("minecraft:") => {
                let ctx = self.native_loot_context(random);
                let mut holds = false;
                horizon_world::loot::native_invoke_loot_condition(
                    k, c, &ctx, &mut holds, self.items,
                );
                holds
            }
            _ => false,
        }
    }
    /// `EntryBase.getWeight(luck)`: `max(floor(weight + quality *
    /// luck), 0)`, the weight `choose` filters and draws by, as in
    /// horizon-world's loot engine. `weight` defaults to 1 and
    /// `quality` to 0; both read as codec ints (a decimal truncates).
    /// No constructor binds luck yet (all pass 0.0), so today the
    /// quality term is engine-side only, ready for the integrator's
    /// luck-bearing caller; the zero-weight filter below already
    /// applies at luck 0.
    fn entry_weight(&self, e: &Value) -> i32 {
        let int = |v: &Value| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64));
        let weight = int(&e["weight"]).unwrap_or(1) as f32
            + int(&e["quality"]).unwrap_or(0) as f32 * self.luck;
        weight.floor().max(0.0) as i32
    }
    /// Expand entries; returns whether an entry succeeded (for alternatives).
    /// The last candidate field distinguishes emitted items from empty/deferred
    /// placeholders, without changing existing selection/modifier draws.
    fn expand(
        &self,
        e: &Value,
        random: &mut R,
        out: &mut Vec<(i32, ItemStack, Value, bool)>,
    ) -> bool {
        if !self.conditions(e, random) {
            return false;
        }
        match e["type"].as_str().unwrap_or("") {
            "minecraft:item" => {
                let Some(name) = e["name"].as_str().filter(|s| !s.is_empty()) else {
                    return false;
                };
                out.push((
                    self.entry_weight(e),
                    ItemStack {
                        stack_id: horizon_core::provenance::StackId::NONE,
                        item: Arc::from(name),
                        count: 1,
                        damage: 0,
                        extra: None,
                    },
                    e["modifier"].clone(),
                    true,
                ));
                true
            }
            "minecraft:alternatives" => {
                for child in e["children"].as_array().into_iter().flatten() {
                    if self.expand(child, random, out) {
                        return true;
                    }
                }
                false
            }
            "minecraft:group" => {
                for child in e["children"].as_array().into_iter().flatten() {
                    self.expand(child, random, out);
                }
                true
            }
            "minecraft:sequence" => {
                for child in e["children"].as_array().into_iter().flatten() {
                    if !self.expand(child, random, out) {
                        break;
                    }
                }
                true
            }
            // DynamicLoot: what the block entity adds (a cracked decorated
            // pot's sherds), filled in by `block_drops`.
            "minecraft:dynamic" => {
                out.push((
                    self.entry_weight(e),
                    ItemStack {
                        stack_id: horizon_core::provenance::StackId::NONE,
                        item: Arc::from(format!("{DYNAMIC}{}", e["name"].as_str().unwrap_or(""))),
                        count: 1,
                        damage: 0,
                        extra: None,
                    },
                    Value::Null,
                    false,
                ));
                true
            }
            // NestedLootTable: chosen by its weight like an item; `choose`
            // then rolls its table (an id or inline) and applies its functions.
            "minecraft:loot_table" => {
                out.push((
                    self.entry_weight(e),
                    ItemStack {
                        stack_id: horizon_core::provenance::StackId::NONE,
                        item: Arc::from(NESTED),
                        count: 1,
                        damage: 0,
                        extra: None,
                    },
                    e.clone(),
                    true,
                ));
                true
            }
            "minecraft:empty" => {
                out.push((
                    self.entry_weight(e),
                    ItemStack {
                        stack_id: horizon_core::provenance::StackId::NONE,
                        item: Arc::from("minecraft:air"),
                        count: 0,
                        damage: 0,
                        extra: None,
                    },
                    Value::Null,
                    false,
                ));
                true
            }
            // TagEntry: expanded, one candidate per item in the tag; not
            // expanded, one candidate that emits every item when chosen.
            "minecraft:tag" => {
                if e["expand"].as_bool().unwrap_or(false) {
                    for item in self.tag_items(&e["items"]) {
                        out.push((
                            self.entry_weight(e),
                            ItemStack {
                                stack_id: horizon_core::provenance::StackId::NONE,
                                item: Arc::from(item),
                                count: 1,
                                damage: 0,
                                extra: None,
                            },
                            e["modifier"].clone(),
                            true,
                        ));
                    }
                } else {
                    out.push((
                        self.entry_weight(e),
                        ItemStack {
                            stack_id: horizon_core::provenance::StackId::NONE,
                            item: Arc::from(TAG),
                            count: 1,
                            damage: 0,
                            extra: None,
                        },
                        e.clone(),
                        true,
                    ));
                }
                true
            }
            _ => false,
        }
    }
    /// A tag entry's `items` (`HolderSet`): a tag's members in `TagLoader`
    /// order, one item id, or a list of ids.
    fn tag_items(&self, v: &Value) -> Vec<String> {
        match v {
            // `tag_members` owns the tag spelling (exact, then
            // default-namespace) and `identifier_id` the member/id
            // spelling, as `holder_set` already reads them: the
            // hand-rolled normalization here kept a bare-stored
            // member/id bare in the rolled stack.
            Value::String(s) => match s.strip_prefix('#') {
                Some(tag) => self
                    .items
                    .tag_members(TagRegistry::Item, tag)
                    .map(|members| members.iter().map(|id| holder_identifier(id)).collect())
                    .unwrap_or_default(),
                None => vec![identifier_id(s)],
            },
            Value::Array(a) => a
                .iter()
                .filter_map(Value::as_str)
                .map(holder_identifier)
                .collect(),
            _ => Vec::new(),
        }
    }
    fn choose(&self, entries: &[Value], random: &mut R, produced: &mut Vec<(ItemStack, bool)>) {
        let mut candidates = Vec::new();
        for e in entries {
            self.expand(e, random, &mut candidates);
        }
        // `LootPool.addRandomItem` keeps only choices whose effective
        // weight is positive: a lone weight-0 entry drops nothing (it
        // used to drop always), and a weight-0 entry with quality
        // rolls only under luck. A lone survivor draws nothing, as
        // in horizon-world's loot engine.
        candidates.retain(|c| c.0 > 0);
        if candidates.is_empty() {
            return;
        }
        let pick = if candidates.len() == 1 {
            0
        } else {
            let total: i64 = candidates.iter().map(|c| i64::from(c.0)).sum();
            // Vanilla's int draw; an oversized pack total falls back
            // to one unsigned long modulo the total, as loot.rs does.
            let mut r = if total <= i64::from(i32::MAX) {
                i64::from(random.next_int_bound(total as i32).unwrap_or(0))
            } else {
                (random.next_long() as u64 % total as u64) as i64
            };
            let mut chosen = 0;
            for (i, c) in candidates.iter().enumerate() {
                r -= i64::from(c.0);
                if r < 0 {
                    chosen = i;
                    break;
                }
            }
            chosen
        };
        let (_, mut stack, modifiers, emitted) = candidates.swap_remove(pick);
        if &*stack.item == NESTED {
            self.nested(&modifiers, random, produced);
            return;
        }
        if &*stack.item == TAG {
            for item in self.tag_items(&modifiers["items"]) {
                let mut stack = ItemStack {
                    stack_id: horizon_core::provenance::StackId::NONE,
                    item: Arc::from(item),
                    count: 1,
                    damage: 0,
                    extra: None,
                };
                self.modifiers(&modifiers["modifier"], &mut stack, random);
                produced.push((stack, true));
            }
            return;
        }
        self.modifiers(&modifiers, &mut stack, random);
        produced.push((stack, emitted));
    }
    /// `NestedLootTable.createItemStack`: the entry's table rolls in full
    /// (its pools and its own functions), then the entry's functions apply to
    /// each stack. A table already rolling further out adds nothing.
    fn nested(&self, entry: &Value, random: &mut R, produced: &mut Vec<(ItemStack, bool)>) {
        // A named table is visited under its canonical id, so it
        // cannot re-enter itself under the other spelling. An inline
        // table has no id to visit: two distinct inline tables are
        // not the same table (both used to share the `"<inline>"`
        // visited key, so an inline table inside an inline table
        // added nothing), and an inline table can only loop back
        // through a named table, whose visit stops it.
        let (name, table) = match &entry["value"] {
            Value::String(name) => (
                Some(canonical_loot_table_id(name)),
                self.items.loot_table_value(name),
            ),
            inline @ Value::Object(_) => (None, Some(inline)),
            _ => return,
        };
        let Some(table) = table else { return };
        if let Some(name) = &name {
            let entered = NESTED_ROLLS.with(|v| {
                let mut v = v.borrow_mut();
                let fresh = !v.iter().any(|n| n == name);
                if fresh {
                    v.push(name.clone());
                }
                fresh
            });
            if !entered {
                return;
            }
        }
        let stacks = self.evaluate(table, random);
        if name.is_some() {
            leave_loot_table();
        }
        for mut stack in stacks {
            self.modifiers(&entry["modifier"], &mut stack, random);
            produced.push((stack, true));
        }
    }
    /// An enchantment function's `options` (`HolderSet`): a tag, a list or
    /// one id; every enchantment when absent (`registryAccess().listElements`).
    fn enchant_pool(e: &crate::enchant::Enchantments, options: &Value) -> Vec<Arc<str>> {
        match options {
            Value::String(s) if s.starts_with('#') => e.tag(s).to_vec(),
            Value::String(s) => vec![Arc::from(s.as_str())],
            Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(Arc::from)).collect(),
            _ => e.list.iter().map(|x| Arc::clone(&x.id)).collect(),
        }
    }
    fn modifiers(&self, m: &Value, stack: &mut ItemStack, random: &mut R) {
        let list: Vec<&Value> = match m {
            Value::Array(a) => a.iter().collect(),
            Value::Object(_) => vec![m],
            _ => return,
        };
        for f in list {
            if !self.conditions(f, random) {
                continue;
            }
            match f["type"].as_str().or(f["function"].as_str()).unwrap_or("") {
                "minecraft:set_count" => {
                    let n = Self::int_number(&f["count"], random);
                    let base = if f["add"].as_bool() == Some(true) {
                        stack.count as i32
                    } else {
                        0
                    };
                    let total = base.saturating_add(n).max(0);
                    stack.count = total as u32;
                }
                // SetItemDamageFunction.run: check damageability before the
                // float provider, so ineligible stacks do not draw randomness.
                "minecraft:set_damage" => {
                    // Damageability and cap are owned by
                    // `durability::stack_max_damage` (prototype
                    // UNBREAKABLE/DAMAGE and own-set-beats-removal
                    // included); no local re-derivation here.
                    let max = self.items.stack_max_damage(stack);
                    if max == 0 {
                        continue;
                    }
                    let base = if f["add"].as_bool() == Some(true) {
                        1.0 - stack.damage as f32 / max as f32
                    } else {
                        0.0
                    };
                    let remaining = (Self::number(&f["damage"], random) + base).clamp(0.0, 1.0);
                    stack.damage = ((1.0 - remaining) * max as f32).floor() as u32;
                }
                "minecraft:apply_bonus" => {
                    let level = self.bonus_level(f["enchantment"].as_str().unwrap_or(""), random);
                    let count = stack.count as i32;
                    let params = &f["parameters"];
                    stack.count = match f["formula"].as_str().unwrap_or("") {
                        "minecraft:ore_drops" if level > 0 => {
                            let bound = level.saturating_add(2);
                            let bonus = (random.next_int_bound(bound).unwrap_or(0) - 1).max(0);
                            count.saturating_mul(bonus + 1)
                        }
                        "minecraft:uniform_bonus_count" => {
                            let multiplier = params["bonusMultiplier"].as_i64().unwrap_or(1) as i32;
                            let bound = multiplier.saturating_mul(level).saturating_add(1).max(1);
                            count.saturating_add(random.next_int_bound(bound).unwrap_or(0))
                        }
                        "minecraft:binomial_with_bonus_count" => {
                            let (extra, p) = (
                                params["extra"].as_i64().unwrap_or(0) as i32,
                                params["probability"].as_f64().unwrap_or(0.0) as f32,
                            );
                            let mut n = count;
                            for _ in 0..level.saturating_add(extra) {
                                if random.next_float() < p {
                                    n = n.saturating_add(1);
                                }
                            }
                            n
                        }
                        _ => count,
                    }
                    .max(0) as u32;
                }
                "minecraft:enchanted_count_increase" => {
                    // Attacker's level x count, rounded (looting).
                    let level =
                        self.attacker_level(f["enchantment"].as_str().unwrap_or(""), random);
                    if level > 0 {
                        let add = level as f32 * Self::number(&f["count"], random);
                        // ItemStack.grow: an int sum, which wraps as in Java.
                        // Math.round(float): ties go up, so -1.5 adds -1.
                        let add = horizon_core::jmath::round_f32(add);
                        let count = (stack.count as i32).wrapping_add(add);
                        stack.count = count.max(0) as u32;
                        if let Some(limit) = f["limit"].as_i64().filter(|l| *l > 0) {
                            stack.count = stack.count.min(limit as u32);
                        }
                    }
                }
                // CopyBlockState: the listed properties of the broken block
                // become the item's `block_state` component.
                "minecraft:copy_state" => {
                    use horizon_core::nbt::Tag;
                    let mut copied = match stack.data().and_then(|d| d.other(BLOCK_STATE)) {
                        Some(Tag::Compound(c)) => c.clone(),
                        _ => Default::default(),
                    };
                    for name in f["properties"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        if let Some(value) = self.properties.get(name) {
                            copied.insert(name.into(), Tag::String(value.as_str().into()));
                        }
                    }
                    if !copied.is_empty() {
                        stack
                            .data_mut()
                            .set_other(BLOCK_STATE, Some(Tag::Compound(copied)));
                    }
                }
                // ApplyExplosionDecay: each item survives with 1 / radius.
                "minecraft:explosion_decay" => {
                    if let Some(radius) = self.explosion_radius {
                        let probability = 1.0 / radius;
                        stack.count = (0..stack.count)
                            .filter(|_| random.next_float() <= probability)
                            .count() as u32;
                    }
                }
                // SetPotionFunction (the barter's fire resistance potions).
                "minecraft:set_potion" => {
                    if let Some(id) = f["id"].as_str() {
                        *stack = std::mem::replace(stack, ItemStack::new("minecraft:air", 0))
                            .with_potion(id);
                    }
                }
                // EnchantWithLevelsFunction: EnchantmentHelper.enchantItem on
                // the context's random (the End cities' gear).
                "minecraft:enchant_with_levels" => {
                    let cost = Self::int_number(&f["levels"], random);
                    let e = &self.items.enchantments;
                    let pool = Self::enchant_pool(e, &f["options"]);
                    let chosen = e.select(self.items, random, stack, cost, &pool);
                    // EnchantmentHelper.enchantItem: a book becomes one
                    // enchanted book (the fresh stack's count).
                    if &*stack.item == "minecraft:book" {
                        *stack = ItemStack::new("minecraft:enchanted_book", 1);
                    }
                    for (id, level) in chosen {
                        stack.enchant(&id, level);
                    }
                }
                // EnchantRandomlyFunction: one enchantment the item accepts,
                // at a level between its min and max.
                "minecraft:enchant_randomly" => {
                    let e = &self.items.enchantments;
                    let book = &*stack.item == "minecraft:book";
                    let only_compatible = f["only_compatible"].as_bool().unwrap_or(true);
                    let options: Vec<Arc<str>> = Self::enchant_pool(e, &f["options"])
                        .into_iter()
                        .filter(|id| {
                            book || !only_compatible || e.can_enchant(self.items, id, &stack.item)
                        })
                        .collect();
                    if options.is_empty() {
                        continue;
                    }
                    let id = options
                        [random.next_int_bound(options.len() as i32).unwrap_or(0) as usize]
                        .clone();
                    let max = e.get(&id).map_or(1, |d| d.max_level).max(1);
                    // `Mth.nextInt(random, 1, max)`: a single-level
                    // enchantment (Mending) returns 1 without drawing, so the
                    // rolls after this one keep vanilla's sequence.
                    let level = if max <= 1 {
                        1
                    } else {
                        1 + random.next_int_bound(max as i32).unwrap_or(0) as u32
                    };
                    if book {
                        *stack = ItemStack::new("minecraft:enchanted_book", 1);
                    }
                    stack.enchant(&id, level);
                }
                "minecraft:limit_count" => {
                    // `LimitCountFunction` clamps the int count to the
                    // `IntRange` (min first, then max): a negative min
                    // raises nothing and a negative max empties the
                    // stack. Casting the raw i64 to u32 wrapped both
                    // (`min: -1` made the count `u32::MAX`, which the
                    // stack splitter then cloned into tens of millions
                    // of stacks; `max: -1` capped nothing), and a max
                    // past u32 wrapped to a small cap. Saturate into
                    // the count's range instead.
                    let limit = &f["limit"];
                    if let Some(min) = limit["min"].as_i64() {
                        stack.count =
                            stack.count.max(min.clamp(0, i64::from(u32::MAX)) as u32);
                    }
                    if let Some(max) = limit["max"].as_i64() {
                        stack.count =
                            stack.count.min(max.clamp(0, i64::from(u32::MAX)) as u32);
                    }
                }
                // SetNameFunction.run: the component the target names
                // (custom_name by default), set as a chest's roll sets it. As in
                // the main loot engine, an `entity` resolver is not modelled.
                "minecraft:set_name" if !f["name"].is_null() => {
                    let target = f["target"].as_str().unwrap_or("custom_name");
                    // `identifier_id` owns the spelling: prefixing
                    // unconditionally stored a qualified target as
                    // `minecraft:minecraft:item_name` (and a foreign
                    // one under `minecraft:`), where `set_loot_name`
                    // keys the modelled field by the qualified id.
                    let id = identifier_id(target);
                    stack.data_mut().set_loot_name(&id, &f["name"]);
                    stack.tidy();
                }
                "minecraft:set_components" => apply_components(stack, &f["components"], self.items),
                // A mod's own kind: the function hook changes the stack, as it
                // does in the main loot engine.
                k if k.contains(':') && !k.starts_with("minecraft:") => {
                    let ctx = self.native_loot_context(random);
                    mod_function(k, f, &ctx, stack, |kind, data, ctx, stack| {
                        horizon_world::loot::native_invoke_loot_function(
                            kind, data, ctx, stack, self.items,
                        );
                    });
                }
                _ => {}
            }
        }
    }
}

/// `SetComponentsFunction.run`: `ItemStack.applyComponentsAndValidate` with
/// the patch (`!id` removes a component), so a patch whose result fails
/// `validateStrict` — count over a lowered max stack size, max damage beside
/// stackability, an over-size or overweight contained stack — reverts to the
/// pre-patch stack whole, as vanilla's `restorePatch` does. The validating
/// port is the one `/item modify` uses; modelled components (a potion's
/// contents, a book's pages) land in their fields through it too.
fn apply_components(stack: &mut ItemStack, patch: &Value, items: &Items) {
    use horizon_core::nbt::Tag;
    let mut compound = horizon_core::nbt::Compound::new();
    for (key, value) in patch.as_object().into_iter().flatten() {
        let (removed, id) = key
            .strip_prefix('!')
            .map_or((false, &**key), |id| (true, id));
        // `identifier_id` owns the spelling: a `:food` patch key
        // contains a colon, so the hand-rolled check kept it
        // unqualified and the removal/set missed the component
        // the qualified catalog stores.
        let id = identifier_id(id);
        let key = if removed { format!("!{id}") } else { id };
        let value = if removed {
            Tag::compound(Vec::<(&str, Tag)>::new())
        } else {
            horizon_client_core::scoreboard::json_to_tag(value)
        };
        compound.insert(key.as_str().into(), value);
    }
    crate::item_data::apply_components_and_validate(stack, &compound, items);
}

/// The items engine's stack as the loot engine's (`LootStack`), for a mod's
/// function hook: the parts of it the hook can change and the engine takes
/// back. Saved components retain their exact NBT types.
fn loot_of(stack: &ItemStack) -> horizon_world::loot::LootStack {
    let mut components: Vec<(String, Option<horizon_core::nbt::Tag>)> = Vec::new();
    if let Some(data) = stack.data() {
        for (id, value) in &data.other {
            components.push((id.clone(), Some(value.clone())));
        }
        if let Some(name) = &data.custom_name {
            components.push(("minecraft:custom_name".to_owned(), Some(name.clone())));
        }
        if let Some(trim) = &data.trim {
            components.push((
                "minecraft:trim".to_owned(),
                Some(crate::item_data::trim::to_nbt(trim)),
            ));
        }
    }
    horizon_world::loot::LootStack {
        item: stack.item.to_string(),
        count: stack.count as i32,
        damage: stack.damage as i32,
        enchantments: stack
            .crafting_enchantments()
            .iter()
            .map(|(id, level)| (id.to_string(), *level as i32))
            .collect(),
        potion: stack.potion().map(str::to_owned),
        map: false,
        exploration: None,
        ominous_amplifier: stack
            .data()
            .and_then(|d| d.ominous_amplifier)
            .map(i32::from),
        stew_effects: stack
            .data()
            .map(|d| {
                d.stew_effects
                    .iter()
                    .map(|(effect, ticks)| (effect.to_string(), *ticks))
                    .collect()
            })
            .unwrap_or_default(),
        names: Vec::new(),
        components,
    }
}

/// What a mod's loot function left in its stack, applied to the engine's.
/// Only what changed is written, so a field the hook did not touch keeps the
/// engine's own form of it.
fn apply_loot(
    before: &horizon_world::loot::LootStack,
    after: &horizon_world::loot::LootStack,
    stack: &mut ItemStack,
) {
    if after.item != before.item {
        stack.item = Arc::from(after.item.as_str());
    }
    if after.count != before.count {
        stack.count = after.count.max(0) as u32;
    }
    if after.damage != before.damage {
        stack.damage = after.damage.max(0) as u32;
    }
    if after.enchantments != before.enchantments {
        let levels = after
            .enchantments
            .iter()
            .filter(|(_, level)| *level > 0)
            .map(|(id, level)| (Arc::from(id.as_str()), *level as u32))
            .collect();
        stack.set_crafting_enchantments(levels);
    }
    if after.potion != before.potion {
        stack.data_mut().potion = after.potion.as_deref().map(Arc::from);
    }
    if after.ominous_amplifier != before.ominous_amplifier {
        stack.data_mut().ominous_amplifier = after.ominous_amplifier.map(|a| a.clamp(0, 255) as u8);
    }
    if after.stew_effects != before.stew_effects {
        stack.data_mut().stew_effects = after
            .stew_effects
            .iter()
            .map(|(effect, ticks)| (Arc::from(effect.as_str()), *ticks))
            .collect();
    }
    // `SetNameFunction`'s components: the names the hook set.
    for (id, text) in &after.names {
        if !before.names.iter().any(|(i, t)| i == id && t == text) {
            stack.data_mut().set_loot_name(id, text);
        }
    }
    // `SetComponentsFunction`'s patch: the components the hook changed or
    // added are set, and the ones it dropped (gone from the stack) removed.
    for (id, value) in &after.components {
        // Replay changed per-ID sequences in order, not unchanged captured values:
        // an unrelated patch must not undo a separately edited loot name.
        let unchanged = before
            .components
            .iter()
            .filter(|(key, _)| key == id)
            .map(|(_, value)| value)
            .eq(after
                .components
                .iter()
                .filter(|(key, _)| key == id)
                .map(|(_, value)| value));
        if !unchanged {
            stack.data_mut().set_loot_component(id, value);
        }
    }
    for (id, _) in &before.components {
        if !after.components.iter().any(|(i, _)| i == id) {
            stack.data_mut().set_loot_component(id, &None);
        }
    }
    stack.tidy();
}

/// `native_invoke_loot_function` with the items engine's stack: the stack as the
/// loot engine's, the hook, and back what it changed. `hook` is the hook
/// point (`horizon_world::loot::native_invoke_loot_function`); a test passes its own.
fn mod_function(
    kind: &str,
    data: &Value,
    ctx: &horizon_world::loot::LootContext<'_>,
    stack: &mut ItemStack,
    hook: impl FnOnce(
        &str,
        &Value,
        &horizon_world::loot::LootContext<'_>,
        &mut horizon_world::loot::LootStack,
    ),
) {
    let before = loot_of(stack);
    let mut after = before.clone();
    hook(kind, data, ctx, &mut after);
    apply_loot(&before, &after, stack);
}

/// `DispensibleContainerItem`: shared contents for hand use and dispensers.
#[cfg(test)]
fn bucket_contents(
    item: &str,
) -> Option<(horizon_world::level::BucketContent, &str, Option<&str>)> {
    use horizon_world::{fluid::FluidKind, level::BucketContent as C};
    // A bucket of a fluid empties with that fluid's sound.
    let fluid = |kind| {
        Some((
            C::Fluid(kind),
            horizon_world::level::fluid_empty_sound(kind)?,
            None,
        ))
    };
    Some(match item {
        _ if !item.starts_with("minecraft:") => fluid(FluidKind::Mod(
            horizon_world::fluid::mod_fluid_of_bucket(item)?,
        ))?,
        "minecraft:water_bucket" => fluid(FluidKind::Water)?,
        "minecraft:lava_bucket" => fluid(FluidKind::Lava)?,
        "minecraft:powder_snow_bucket" => {
            (C::Powder, "minecraft:item.bucket.empty_powder_snow", None)
        }
        "minecraft:cod_bucket" => (C::MobWater, "minecraft:item.bucket.empty_fish", Some("cod")),
        "minecraft:salmon_bucket" => (
            C::MobWater,
            "minecraft:item.bucket.empty_fish",
            Some("salmon"),
        ),
        "minecraft:pufferfish_bucket" => (
            C::MobWater,
            "minecraft:item.bucket.empty_fish",
            Some("pufferfish"),
        ),
        "minecraft:tropical_fish_bucket" => (
            C::MobWater,
            "minecraft:item.bucket.empty_fish",
            Some("tropical_fish"),
        ),
        "minecraft:axolotl_bucket" => (
            C::MobWater,
            "minecraft:item.bucket.empty_axolotl",
            Some("axolotl"),
        ),
        "minecraft:tadpole_bucket" => (
            C::MobWater,
            "minecraft:item.bucket.empty_tadpole",
            Some("tadpole"),
        ),
        "minecraft:sulfur_cube_bucket" => (
            C::Nothing,
            "minecraft:item.bucket.empty_sulfur_cube",
            Some("sulfur_cube"),
        ),
        _ => return None,
    })
}

/// One `MobEffectInstance` of an `apply_effects` consume effect (its codec's defaults).
/// `DeathProtection.CODEC`: the `death_effects` of a `minecraft:death_protection`
/// component, in order (`applyEffects` runs each one). A missing or empty
/// list, as in `death_protection={}`, has none.
pub fn parse_death_effects(
    component: &Value,
) -> std::result::Result<Vec<ConsumeEffect>, horizon_core::json_nbt::JsonNbtError> {
    parse_consumable(&serde_json::json!({"on_consume_effects": component.get("death_effects").cloned().unwrap_or_else(|| serde_json::json!([]))})).map(|value| value.effects)
}

#[cfg(test)]
mod death_effects_tests {
    use super::*;
    #[test]
    fn the_totems_component_reads_clear_then_three_effects() {
        let totem = serde_json::json!({"death_effects": [
            {"type": "minecraft:clear_all_effects"},
            {"type": "minecraft:apply_effects", "effects": [
                {"amplifier": 1, "duration": 900, "id": "minecraft:regeneration", "show_icon": true},
                {"amplifier": 1, "duration": 100, "id": "minecraft:absorption", "show_icon": true},
                {"duration": 800, "id": "minecraft:fire_resistance", "show_icon": true}
            ]}
        ]});
        let effects = parse_death_effects(&totem).unwrap();
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[0], ConsumeEffect::ClearAllEffects);
        let ConsumeEffect::ApplyEffects {
            effects,
            probability,
        } = &effects[1]
        else {
            panic!("second effect is apply_effects");
        };
        assert_eq!(*probability, 1.0);
        let ids: Vec<_> = effects
            .iter()
            .map(|e| (e.id.as_str(), e.duration, e.amplifier))
            .collect();
        assert_eq!(
            ids,
            [
                ("minecraft:regeneration", 900, 1),
                ("minecraft:absorption", 100, 1),
                ("minecraft:fire_resistance", 800, 0)
            ]
        );
    }
    #[test]
    fn an_empty_component_has_no_effects() {
        assert!(
            parse_death_effects(&serde_json::json!({}))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn effect_flags_read_as_bytes_too() {
        let spec = consume_effect_spec(&serde_json::json!({
            "id": "minecraft:nausea",
            "duration": 40,
            "show_particles": 0,
            "show_icon": 0
        }))
        .unwrap();
        assert!(!spec.show_particles && !spec.show_icon);
        let spec = consume_effect_spec(
            &serde_json::json!({"id": "minecraft:nausea", "show_particles": 1}),
        )
        .unwrap();
        assert!(spec.show_particles && spec.show_icon);
        assert_eq!(json_flag(&serde_json::json!(true)), Some(true));
        assert_eq!(json_flag(&serde_json::json!("x")), None);
    }
}

/// A flag as `Codec.BOOL` reads it: a boolean, or a number (a component's
/// `0b`/`1b` arrives as a number through NBT), non-zero being true.
fn json_flag(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| v.as_f64().map(|n| n != 0.0))
}

/// A numeric component field as Java's integer conversion reads it
/// (`properties::component_int` over NBT): any JSON number, float
/// included, truncates toward zero and saturates, instead of
/// `as_i64`/`as_u64` reading a float-spelled `100.0` duration or
/// nutrition as absent (0).
fn json_int(v: &Value) -> Option<i32> {
    v.as_f64().map(|n| n as i32)
}

fn consume_effect_spec(e: &Value) -> Option<ConsumeEffectSpec> {
    let flag = |key: &str, default: bool| e.get(key).and_then(json_flag).unwrap_or(default);
    Some(ConsumeEffectSpec {
        id: identifier_id(e.get("id")?.as_str()?),
        duration: e.get("duration").and_then(json_int).unwrap_or(0),
        amplifier: e.get("amplifier").and_then(json_int).unwrap_or(0),
        ambient: flag("ambient", false),
        show_particles: flag("show_particles", true),
        show_icon: flag("show_icon", flag("show_particles", true)),
    })
}

#[cfg(test)]
mod bucket_use_tests {
    use super::*;
    #[test]
    fn every_filled_bucket_has_the_native_content_and_sound() {
        use horizon_world::level::BucketContent as C;
        assert_eq!(
            bucket_contents("minecraft:powder_snow_bucket"),
            Some((C::Powder, "minecraft:item.bucket.empty_powder_snow", None))
        );
        assert_eq!(
            bucket_contents("minecraft:tadpole_bucket"),
            Some((
                C::MobWater,
                "minecraft:item.bucket.empty_tadpole",
                Some("tadpole")
            ))
        );
        assert_eq!(
            bucket_contents("minecraft:sulfur_cube_bucket"),
            Some((
                C::Nothing,
                "minecraft:item.bucket.empty_sulfur_cube",
                Some("sulfur_cube")
            ))
        );
        for id in ["cod", "salmon", "pufferfish", "tropical_fish", "axolotl"] {
            assert!(bucket_contents(&format!("minecraft:{id}_bucket")).is_some());
        }
        assert!(bucket_contents("minecraft:bucket").is_none());
        assert!(bucket_contents("minecraft:milk_bucket").is_none());
    }
}

/// The items of the prepared resources, when they are on this machine, for
/// tests: the block registry and facts as the client's `Assets::load` reads them.
#[cfg(test)]
pub(crate) fn prepared_items() -> Option<Items> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local/horizon-client/26.3");
    if !root.join("items.json").exists() {
        return None;
    }
    let (registry, _) =
        BlockRegistry::from_facts_json_with_flags(fs::File::open(root.join("facts.json")).ok()?)
            .ok()?;
    let facts = BlockFacts::load(&root, &registry).ok()?;
    let defaults = horizon_world::item_defaults::read(&root).ok()?;
    Items::load(&root, &registry, &facts, &PackOverlay::NONE, &defaults).ok()
}

#[cfg(test)]
mod consume_effect_tests {
    use super::*;

    #[test]
    fn play_sound_keeps_the_inline_sound_event_form() {
        // `SoundEvent.CODEC` inline form, as `blocks_attacks` sounds and
        // the consumable's own sound already accept: `{sound_id, range}`.
        let inline = serde_json::json!({
            "type": "minecraft:play_sound",
            "sound": {"sound_id": "minecraft:item.honey_bottle.drink", "range": 16.0}
        });
        assert_eq!(
            parse_consume_effect(&inline),
            Some(ConsumeEffect::PlaySound(
                "minecraft:item.honey_bottle.drink".to_owned()
            ))
        );
        // The plain id form is unchanged, and a malformed inline form
        // (no string `sound_id`) is still dropped, not defaulted.
        let plain = serde_json::json!({
            "type": "minecraft:play_sound",
            "sound": "minecraft:entity.player.burp"
        });
        assert_eq!(
            parse_consume_effect(&plain),
            Some(ConsumeEffect::PlaySound(
                "minecraft:entity.player.burp".to_owned()
            ))
        );
        for bad in [
            serde_json::json!({"type": "minecraft:play_sound", "sound": {"range": 16.0}}),
            serde_json::json!({"type": "minecraft:play_sound", "sound": {"sound_id": 7}}),
            serde_json::json!({"type": "minecraft:play_sound"}),
        ] {
            assert_eq!(parse_consume_effect(&bad), None);
        }
        // Through the live entry points: a consumable carrying the inline
        // effect keeps it, its own inline sound is kept, and the same
        // effect in `death_effects` survives `parse_death_effects`.
        let consumable = parse_consumable(&serde_json::json!({
            "sound": {"sound_id": "minecraft:item.goat_horn.sound.0", "range": 64.0},
            "on_consume_effects": [inline]
        }))
        .unwrap();
        assert_eq!(consumable.sound, "minecraft:item.goat_horn.sound.0");
        assert_eq!(
            consumable.effects,
            [ConsumeEffect::PlaySound(
                "minecraft:item.honey_bottle.drink".to_owned()
            )]
        );
        let death = parse_death_effects(&serde_json::json!({"death_effects": [
            {"type": "minecraft:play_sound",
             "sound": {"sound_id": "minecraft:item.totem.use", "range": 32.0}}
        ]}))
        .unwrap();
        assert_eq!(
            death,
            [ConsumeEffect::PlaySound(
                "minecraft:item.totem.use".to_owned()
            )]
        );
        // No sound at all still defaults to the generic eat sound.
        assert_eq!(
            parse_consumable(&serde_json::json!({})).unwrap().sound,
            "minecraft:entity.generic.eat"
        );
    }

    #[test]
    fn numeric_component_fields_survive_float_and_byte_spellings() {
        // An NBT float/double duration (`duration:100.0f` in a stack
        // patch) reaches this decoder as a JSON float; `as_i64`
        // read it as absent, so the effect applied for 0 ticks.
        // -1 (infinite) spelled as a float must stay -1, not 0.
        let consumable = parse_consumable(&serde_json::json!({
            "on_consume_effects": [
                {"type": "minecraft:apply_effects", "effects": [
                    {"id": "minecraft:speed", "duration": 100.0, "amplifier": 1.0},
                    {"id": "minecraft:regeneration", "duration": -1.0}
                ]},
                {"type": "minecraft:remove_effects",
                 "effects": ["#is_poison", "#minecraft:bad", "poison"]}
            ]
        }))
        .unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } = &consumable.effects[0] else {
            panic!("first effect applies status effects");
        };
        assert_eq!((effects[0].duration, effects[0].amplifier), (100, 1));
        assert_eq!(effects[1].duration, -1);
        // Holder-set entries keep their `#tag` form (the tag
        // expansion registry is not at this boundary; mangling to
        // `minecraft:#is_poison` also broke the ingredient
        // projection round-trip), bare ids still qualify.
        assert_eq!(
            consumable.effects[1],
            ConsumeEffect::RemoveEffects(vec![
                "#minecraft:is_poison".to_owned(),
                "#minecraft:bad".to_owned(),
                "minecraft:poison".to_owned(),
            ])
        );
        // Food: float nutrition, byte-spelled can_always_eat, and
        // the bare component key the `components` list records as
        // `minecraft:food` all decode; absent food stays absent.
        assert_eq!(
            parse_food_component(&serde_json::json!({
                "food": {"nutrition": 4.0, "saturation": 9.6, "can_always_eat": 1}
            })),
            (Some((4, 9.6)), true)
        );
        assert_eq!(
            parse_food_component(&serde_json::json!({
                ":food": {"nutrition": 5, "saturation": 6, "can_always_eat": 0}
            })),
            (Some((5, 6.0)), false)
        );
        assert_eq!(
            parse_food_component(&serde_json::json!({"minecraft:food": {}})),
            (Some((0, 0.0)), false)
        );
        assert_eq!(
            parse_food_component(&serde_json::json!({})),
            (None, false)
        );
        // Bare consumable/death-protection keys resolve the same way.
        let components = serde_json::json!({"consumable": {}, ":death_protection": {}});
        assert!(component_value(&components, "consumable").is_some());
        assert!(component_value(&components, "death_protection").is_some());
        assert!(component_value(&components, "food").is_none());
    }

    #[test]
    fn teleport_effect_keeps_numeric_particle_flags() {
        let mut effect = serde_json::json!({"type": "minecraft:teleport_randomly"});
        let particles = |effect: &Value| {
            let Some(ConsumeEffect::TeleportRandomly(teleport)) = parse_consume_effect(effect)
            else {
                panic!("expected a teleport consume effect");
            };
            teleport.directional_particles
        };

        assert!(particles(&effect));
        effect["directional_particles"] = serde_json::json!(0);
        assert!(!particles(&effect));
        effect["directional_particles"] = serde_json::json!(1);
        assert!(particles(&effect));
        effect["directional_particles"] = serde_json::json!(false);
        assert!(!particles(&effect));
    }

    #[test]
    fn effects_keep_their_ambient_and_particle_flags() {
        let quiet =
            serde_json::json!({"id": "minecraft:haste", "duration": 3600, "show_particles": false});
        let s = consume_effect_spec(&quiet).unwrap();
        assert_eq!(
            (s.id.as_str(), s.duration, s.amplifier),
            ("minecraft:haste", 3600, 0)
        );
        assert!(!s.ambient && !s.show_particles);
        let plain =
            consume_effect_spec(&serde_json::json!({"id": "minecraft:regeneration"})).unwrap();
        assert!(!plain.ambient && plain.show_particles);
    }

    #[test]
    fn invalid_native_consume_payload_refuses_component() {
        let bad =
            serde_json::json!({"on_consume_effects": [{"type": "mymod:charge", "data": null}]});
        assert!(parse_consumable(&bad).is_err());
        let good =
            serde_json::json!({"on_consume_effects": [{"type": "mymod:charge", "amount": 42}]});
        let value = parse_consumable(&good).unwrap();
        let copy = value.clone();
        let (ConsumeEffect::Native { data: a, .. }, ConsumeEffect::Native { data: b, .. }) =
            (&value.effects[0], &copy.effects[0])
        else {
            panic!("native payload")
        };
        assert!(Arc::ptr_eq(a, b));
    }

    #[test]
    fn a_mods_own_consume_effect_kind_is_kept() {
        let v = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        // A mod's own kind: Native with its JSON.
        let native =
            parse_consume_effect(&v(r#"{"type":"mymod:energy_boost","amount":42}"#)).unwrap();
        assert!(matches!(&native, ConsumeEffect::Native { kind, data }
            if kind == "mymod:energy_boost" && data.get("amount") == Some(&horizon_core::nbt::Tag::Byte(42))));
        // A bare vanilla name and its namespaced form are the same kind.
        let bare = parse_consume_effect(&v(
            r#"{"type":"apply_effects","effects":[{"id":"minecraft:speed","duration":100}]}"#,
        ))
        .unwrap();
        assert!(matches!(bare, ConsumeEffect::ApplyEffects { .. }));
        let named = parse_consume_effect(
            &v(r#"{"type":"minecraft:apply_effects","effects":[{"id":"minecraft:speed","duration":100}]}"#),
        ).unwrap();
        assert!(matches!(named, ConsumeEffect::ApplyEffects { .. }));
        // An empty namespace is minecraft's too (`Identifier.bySeparator`).
        let empty = parse_consume_effect(&v(r#"{"type":":clear_all_effects"}"#)).unwrap();
        assert!(matches!(empty, ConsumeEffect::ClearAllEffects));
        // An unknown minecraft: kind and a missing type are dropped.
        assert!(parse_consume_effect(&v(r#"{"type":"minecraft:future"}"#)).is_none());
        assert!(parse_consume_effect(&v(r#"{"amount":42}"#)).is_none());
    }

    #[test]
    fn nested_component_ids_take_the_default_namespace() {
        // The kind was not the only Identifier in the component: nested
        // sound/effect ids in bare or empty-namespace form are the same
        // vanilla entries as their `minecraft:` spellings, while a
        // foreign namespace stays a different entry.
        let consumable = parse_consumable(&serde_json::json!({
            "sound": ":entity.generic.drink",
            "on_consume_effects": [
                {"type": "apply_effects", "effects": [
                    {"id": "speed", "duration": 100},
                    {"id": "mymod:haste", "duration": 100}
                ]},
                {"type": "remove_effects", "effects": [":poison", "mymod:curse"]},
                {"type": "play_sound", "sound": {"sound_id": "entity.player.burp"}}
            ]
        }))
        .unwrap();
        assert_eq!(consumable.sound, "minecraft:entity.generic.drink");
        let ConsumeEffect::ApplyEffects { effects, .. } = &consumable.effects[0] else {
            panic!("first effect applies status effects");
        };
        assert_eq!(effects[0].id, "minecraft:speed");
        assert_eq!(effects[1].id, "mymod:haste");
        assert_eq!(
            consumable.effects[1],
            ConsumeEffect::RemoveEffects(vec![
                "minecraft:poison".to_owned(),
                "mymod:curse".to_owned()
            ])
        );
        assert_eq!(
            consumable.effects[2],
            ConsumeEffect::PlaySound("minecraft:entity.player.burp".to_owned())
        );

        // Holder sets and instrument ids decode through the same rule:
        // `#is_projectile` is the vanilla tag, and a bare horn instrument
        // resolves against the seeded registry instead of missing it.
        let blocks = BlocksAttacks::parse(&serde_json::json!({
            "damage_reductions": [{"type": ["arrow", "#:is_projectile", "mymod:beam"]}],
            "bypassed_by": "#bypasses_armor",
            "block_sound": "item.shield.block"
        }))
        .unwrap();
        assert_eq!(
            blocks.reductions[0].types.as_deref(),
            Some(
                [
                    "minecraft:arrow".to_owned(),
                    "#minecraft:is_projectile".to_owned(),
                    "mymod:beam".to_owned()
                ]
                .as_slice()
            )
        );
        assert_eq!(
            blocks.bypassed_by.as_deref(),
            Some(["#minecraft:bypasses_armor".to_owned()].as_slice())
        );
        assert_eq!(
            blocks.block_sound.as_deref(),
            Some("minecraft:item.shield.block")
        );

        let mut horn = ItemStack::new("minecraft:goat_horn", 1);
        horn.data_mut().set_other(
            "minecraft:instrument",
            Some(horizon_core::nbt::Tag::String("ponder_goat_horn".into())),
        );
        assert_eq!(
            instrument_id(&horn).as_deref(),
            Some("minecraft:ponder_goat_horn")
        );
        assert_eq!(
            parse_instrument(&serde_json::json!({
                "sound_event": {"sound_id": ":item.goat_horn.sound.0"}
            }))
            .sound,
            "minecraft:item.goat_horn.sound.0"
        );
    }
}

#[cfg(test)]
mod tests {
    mod enchant_select_tests {
        include!("enchant_select_tests.rs");
    }
    use super::*;
    use horizon_core::random::LegacyRandom;
    use serde_json::json;

    /// `Instrument.DIRECT_CODEC` reads `durability_damage` as a non-negative
    /// int that defaults to 0: the built-in instruments leave it out, and a
    /// datapack's or an inline instrument sets how much a horn wears per use.
    #[test]
    fn an_instrument_durability_damage_is_a_non_negative_int() {
        let instrument = |durability_damage: Option<i32>| {
            let mut value = json!({
                "sound_event": "minecraft:item.goat_horn.sound.0",
                "use_duration": 1.0,
                "range": 64.0,
            });
            if let Some(damage) = durability_damage {
                value["durability_damage"] = json!(damage);
            }
            parse_instrument(&value).durability_damage
        };
        assert_eq!(instrument(None), 0);
        assert_eq!(instrument(Some(3)), 3);
        // NON_NEGATIVE_INT: a negative value never wears a horn.
        assert_eq!(instrument(Some(-3)), 0);
    }

    /// A uniform int provider spanning (nearly) the whole i32
    /// range must not overflow `max - min + 1`; an ordinary span
    /// keeps the exact vanilla `next_int_bound` draw.
    #[test]
    fn uniform_int_provider_wide_range_does_not_overflow() {
        let draw = |value: &Value, seed: i64| {
            LootContext::<'_, LegacyRandom>::int_number(value, &mut LegacyRandom::new(seed))
        };
        let full = json!({"type": "minecraft:uniform", "min": i32::MIN, "max": i32::MAX});
        let wide = json!({"type": "minecraft:uniform", "min": -1, "max": i32::MAX});
        for seed in 0..16 {
            // Any i32 is in range; the assertion is that it returns
            // at all instead of panicking on the span arithmetic.
            let _ = draw(&full, seed);
            assert!(draw(&wide, seed) >= -1, "seed {seed}");
        }
        let ordinary = json!({"type": "minecraft:uniform", "min": 1, "max": 3});
        assert_eq!(
            draw(&ordinary, 7),
            1 + LegacyRandom::new(7).next_int_bound(3).unwrap()
        );
    }

    /// Variant 0..=7 is the Bedrock aux order over the regular
    /// then screaming instruments, and a catalog seeded with
    /// `insert_goat_horn_instruments` resolves a bare horn stack
    /// to ponder (the item's default instrument).
    #[test]
    fn goat_horn_variants_and_seeded_registry_resolve() {
        for variant in 0..8u8 {
            assert_eq!(
                goat_horn_sound(variant),
                Some(match variant {
                    0 => "item.goat_horn.sound.0",
                    1 => "item.goat_horn.sound.1",
                    2 => "item.goat_horn.sound.2",
                    3 => "item.goat_horn.sound.3",
                    4 => "item.goat_horn.sound.4",
                    5 => "item.goat_horn.sound.5",
                    6 => "item.goat_horn.sound.6",
                    _ => "item.goat_horn.sound.7",
                })
            );
        }
        assert_eq!(goat_horn_sound(8), None);
        let mut items = Items::empty();
        assert!(items
            .instrument(&ItemStack::new("minecraft:goat_horn", 1))
            .is_none());
        items.insert_goat_horn_instruments();
        let ponder = items
            .instrument(&ItemStack::new("minecraft:goat_horn", 1))
            .expect("seeded ponder instrument");
        assert_eq!(ponder.sound, "minecraft:item.goat_horn.sound.0");
        assert_eq!(ponder.use_ticks(), 140);
        assert_eq!(
            items.instrument_tag_order["minecraft:screaming_goat_horns"][3],
            "minecraft:dream_goat_horn"
        );
    }

    /// The ids `/loot ... loot <id>` takes: a content mod's table in the
    /// root and a world pack's table over it.
    #[test]
    fn weapon_damage_comes_from_the_stack() {
        let items = Items::for_tests(HashMap::new());
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1);
        sword.data_mut().set_other(
            "minecraft:weapon",
            Some(horizon_core::nbt::Tag::compound([(
                "item_damage_per_attack",
                horizon_core::nbt::Tag::Int(3),
            )])),
        );
        assert_eq!(items.weapon_damage(&sword), Some(3));
        sword.data_mut().set_other(
            "!minecraft:weapon",
            Some(horizon_core::nbt::Tag::compound(Vec::<(
                &str,
                horizon_core::nbt::Tag,
            )>::new())),
        );
        assert_eq!(items.weapon_damage(&sword), None);
    }

    #[test]
    fn bedrock_weapon_damage_table() {
        // Tier ladder per kind, namespaced and bare spellings.
        // Bedrock totals (base 1 included), not Java modifiers:
        // wooden sword 5, netherite sword 9, hoe = pickaxe.
        assert_eq!(bedrock_weapon_damage("minecraft:wooden_sword"), Some(5.0));
        assert_eq!(bedrock_weapon_damage("golden_sword"), Some(5.0));
        assert_eq!(bedrock_weapon_damage("minecraft:netherite_sword"), Some(9.0));
        assert_eq!(bedrock_weapon_damage("minecraft:iron_axe"), Some(6.0));
        assert_eq!(bedrock_weapon_damage("minecraft:diamond_pickaxe"), Some(6.0));
        assert_eq!(bedrock_weapon_damage("minecraft:stone_shovel"), Some(3.0));
        assert_eq!(bedrock_weapon_damage("minecraft:wooden_hoe"), Some(3.0));
        assert_eq!(bedrock_weapon_damage("minecraft:netherite_hoe"), Some(7.0));
        // Bedrock trident melee is 9 (the deleted entities table said 8).
        assert_eq!(bedrock_weapon_damage("minecraft:trident"), Some(9.0));
        assert_eq!(bedrock_weapon_damage("minecraft:mace"), Some(6.0));
        // Non-weapons and fake tiers are not weapons.
        assert_eq!(bedrock_weapon_damage("minecraft:stick"), None);
        assert_eq!(bedrock_weapon_damage("minecraft:leather_sword"), None);
        assert_eq!(bedrock_weapon_damage("minecraft:diamond_block"), None);
        // A foreign namespace is not vanilla, however familiar the
        // short name: identity is the whole id.
        assert_eq!(bedrock_weapon_damage("custom:iron_sword"), None);
        assert_eq!(bedrock_weapon_damage("custom:trident"), None);
        assert_eq!(bedrock_weapon_damage("minecraft:custom:iron_sword"), None);
    }

    /// Bare ids and `#tag`s in `targeting_entity_types` are minecraft's
    /// own, and `insert_mob_visibility_component` resolves the tag
    /// against the table's entity type tags: neither form may be
    /// dropped before `worn_visibility` is asked about the qualified id.
    #[test]
    fn mob_visibility_bare_ids_and_tags_resolve() {
        let mut items = Items::empty();
        items.entity_type_tags = Arc::new(HashMap::from([(
            "minecraft:skeletons".to_owned(),
            HashSet::from(["minecraft:skeleton".to_owned()]),
        )]));
        items.insert_mob_visibility_component(
            "minecraft:skeleton_skull",
            &json!({
                "minecraft:equippable": {"slot": "head"},
                "minecraft:mob_visibility": {
                    "targeting_entity_types": ["#skeletons", "zombie"],
                    "visibility": 0.5,
                },
            }),
        );
        assert_eq!(
            items.worn_visibility("minecraft:skeleton_skull", "head", "minecraft:skeleton"),
            Some(0.5)
        );
        assert_eq!(
            items.worn_visibility("minecraft:skeleton_skull", "head", "minecraft:zombie"),
            Some(0.5)
        );
        assert_eq!(
            items.worn_visibility("minecraft:skeleton_skull", "head", "minecraft:creeper"),
            None
        );
    }

    /// A partial registry export reorders the items it lists without
    /// dropping or duplicating the rest of `order`.
    #[test]
    fn registry_order_keeps_unlisted_items_once() {
        let root = std::env::temp_dir().join(format!(
            "horizon-registry-order-{}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("command-registries.json"),
            r#"{"items":["minecraft:b","minecraft:b","minecraft:unknown"]}"#,
        )
        .unwrap();
        let order: Vec<Arc<str>> = ["minecraft:a", "minecraft:b", "minecraft:c"]
            .iter()
            .map(|id| Arc::from(*id))
            .collect();
        let got: Vec<String> = registry_order(&root, &order)
            .iter()
            .map(|id| id.to_string())
            .collect();
        assert_eq!(got, ["minecraft:b", "minecraft:a", "minecraft:c"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn weapon_disable_blocking_comes_from_the_stack() {
        let root = std::env::temp_dir().join(format!(
            "horizon-weapon-disable-blocking-{}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("items.json"),
            r#"{"minecraft:stick":{},"minecraft:diamond_axe":{"minecraft:weapon":{"disable_blocking_for_seconds":5.0}}}"#,
        )
        .unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let items = Items::catalog(&root, &PackOverlay::NONE, &defaults).unwrap();
        let mut axe = ItemStack::new("minecraft:diamond_axe", 1);
        assert_eq!(items.weapon_disable_blocking(&axe), 5.0);
        for item in ["minecraft:stick", "test:unknown", "minecraft:air"] {
            assert_eq!(items.weapon_disable_blocking(&ItemStack::new(item, 1)), 0.0);
        }

        // A replacement component uses the codec's zero default, not the axe's.
        let empty = crate::item_data::command_components("[weapon={}]").unwrap();
        (axe.damage, axe.extra) = crate::item_data::decode_components(Some(&empty));
        assert_eq!(items.weapon_disable_blocking(&axe), 0.0);

        let custom =
            crate::item_data::command_components("[weapon={disable_blocking_for_seconds:1.5f}]")
                .unwrap();
        (axe.damage, axe.extra) = crate::item_data::decode_components(Some(&custom));
        assert_eq!(items.weapon_disable_blocking(&axe), 1.5);
        let mut stick = ItemStack::new("minecraft:stick", 1);
        (stick.damage, stick.extra) = crate::item_data::decode_components(Some(&custom));
        assert_eq!(items.weapon_disable_blocking(&stick), 1.5);
        stick.count = 0;
        assert_eq!(items.weapon_disable_blocking(&stick), 0.0);
        stick.count = 1;
        stick.item = "minecraft:air".into();
        assert_eq!(items.weapon_disable_blocking(&stick), 0.0);

        axe.data_mut().set_other(
            "!minecraft:weapon",
            Some(horizon_core::nbt::Tag::compound(Vec::<(
                &str,
                horizon_core::nbt::Tag,
            )>::new())),
        );
        assert_eq!(items.weapon_disable_blocking(&axe), 0.0);
        let removal = crate::item_data::command_components("[!weapon]").unwrap();
        (axe.damage, axe.extra) = crate::item_data::decode_components(Some(&removal));
        let restored = crate::item_nbt::item_from_nbt(&crate::item_nbt::item_to_nbt(&axe)).unwrap();
        assert_eq!(items.weapon_disable_blocking(&restored), 0.0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loot_table_ids_list_the_roots_and_the_packs_tables() {
        let root = std::env::temp_dir().join(format!("horizon-loot-ids-{}", std::process::id()));
        fs::create_dir_all(root.join("data/mymod/loot_table/rooms")).unwrap();
        fs::write(root.join("items.json"), "{}").unwrap();
        fs::write(
            root.join("data/mymod/loot_table/rooms/a.json"),
            r#"{"pools":[]}"#,
        )
        .unwrap();
        let pack = [(
            "loot_table/mypack:b".to_owned(),
            vec![br#"{"pools":[]}"#.to_vec()],
        )];
        let items = Items::catalog(
            &root,
            &PackOverlay::new(&pack),
            &horizon_world::item_defaults::read(&root).unwrap(),
        )
        .unwrap();
        let mut ids: Vec<&str> = items.loot_table_ids().collect();
        ids.sort();
        assert_eq!(ids, ["mymod:rooms/a", "mypack:b"]);
        fs::remove_dir_all(root).unwrap();
    }

    /// The integrator wiring surface: a catalog built without loot
    /// (Route B) reports none and rolls `None` (caller keeps its
    /// fallback, nothing invented); after `set_loot_tables` with a
    /// caller-supplied snapshot the same catalog gates, counts and
    /// rolls that table, and a missing id still rolls `None`.
    /// The table here is a test fixture, not shipped loot data.
    #[test]
    fn installed_loot_tables_gate_count_and_roll() {
        let mut items = Items::empty();
        assert_eq!(items.loot_table_count(), 0);
        assert!(!items.has_loot_table("minecraft:chests/fixture"));
        assert!(items
            .roll_loot_table(
                "minecraft:chests/fixture",
                None,
                false,
                &mut LegacyRandom::new(1),
            )
            .is_none());
        let table = json!({"pools":[{"rolls":1,"entries":[
            {"type":"minecraft:item","name":"minecraft:stick"}]}]});
        items.set_loot_tables(Arc::new(
            [("minecraft:chests/fixture".to_owned(), table)]
                .into_iter()
                .collect(),
        ));
        assert_eq!(items.loot_table_count(), 1);
        assert!(items.has_loot_table("chests/fixture"));
        assert_eq!(
            items.loot_table_ids().collect::<Vec<_>>(),
            ["minecraft:chests/fixture"]
        );
        let rolled = items
            .roll_loot_table(
                "chests/fixture",
                None,
                false,
                &mut LegacyRandom::new(1),
            )
            .expect("installed table rolls");
        assert_eq!(
            rolled
                .iter()
                .map(|s| (s.item.as_str(), s.count))
                .collect::<Vec<_>>(),
            [("minecraft:stick", 1)]
        );
        assert!(items
            .roll_loot_table(
                "minecraft:chests/absent",
                None,
                false,
                &mut LegacyRandom::new(1),
            )
            .is_none());
    }

    /// Songs load under their own namespace beside vanilla's through the resource overlay.
    #[test]
    fn content_mod_songs_load_under_their_namespace() {
        let root = std::env::temp_dir().join(format!("horizon-songs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for ns in ["minecraft", "mymod"] {
            fs::create_dir_all(root.join(format!("data/{ns}/jukebox_song"))).unwrap();
        }
        fs::write(root.join("items.json"), "{}").unwrap();
        let song = json!({"sound_event": "mymod:music_disc.tune", "length_in_seconds": 5.0, "comparator_output": 3, "description": "tune"});
        fs::write(
            root.join("data/mymod/jukebox_song/tune.json"),
            song.to_string(),
        )
        .unwrap();
        fs::write(
            root.join("data/minecraft/jukebox_song/cat.json"),
            json!({"sound_event": "minecraft:music_disc.cat", "length_in_seconds": 185.0, "comparator_output": 2, "description": "cat"}).to_string(),
        )
        .unwrap();

        let songs = load_songs(&root, &PackOverlay::NONE);
        assert!(songs.contains_key("minecraft:cat"));
        assert!(songs.contains_key("mymod:tune"));
        let tune = &songs["mymod:tune"];
        assert_eq!(tune.sound, "mymod:music_disc.tune");
        assert_eq!((tune.length_ticks, tune.comparator), (100, 3));
        assert!(songs.contains_key("minecraft:cat"));
        assert!(!songs.contains_key("minecraft:tune"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn server_json_conditions_filter_selected_songs_instruments_and_enchantments() {
        let root = std::env::temp_dir().join(format!("horizon-server-json-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut files = Vec::new();
        for kind in ["jukebox_song", "instrument", "enchantment"] {
            let dir = root.join("data/demo").join(kind);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("entry.json"), "{}").unwrap();
            files.push((format!("{kind}/demo:entry"), vec![
                b"{}".to_vec(),
                json!({"neoforge:conditions":[{"type":"neoforge:mod_loaded","modid":"provider"}],"description":"winning","max_level":7}).to_string().into_bytes(),
            ]));
            files.push((
                format!("{kind}/demo:unknown"),
                vec![
                    json!({"neoforge:conditions":[{"type":"unsupported"}]})
                        .to_string()
                        .into_bytes(),
                ],
            ));
        }
        let off = PackOverlay {
            files: &files,
            ..PackOverlay::NONE
        };
        let enabled = horizon_world::conditions::LoadConditions::new(["provider"]);
        let on = PackOverlay {
            files: &files,
            conditions: &enabled,
            hidden: &[],
        };
        for kind in ["jukebox_song", "instrument", "enchantment"] {
            assert!(data_files(&root, kind, &off).is_empty());
            let selected = data_files(&root, kind, &on);
            assert_eq!(selected.len(), 1);
            assert_eq!(selected["demo:entry"]["description"], "winning");
        }
        assert!(load_songs(&root, &off).is_empty());
        assert_eq!(
            load_songs(&root, &on)["demo:entry"].description,
            json!("winning")
        );
        assert!(load_instruments(&root, &off).is_empty());
        assert!(load_instruments(&root, &on).contains_key("demo:entry"));
        fs::write(root.join("items.json"), "{}").unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        assert!(
            crate::enchant::Enchantments::load_with(&root, &off, &defaults)
                .unwrap()
                .list
                .is_empty()
        );
        let enchantments = crate::enchant::Enchantments::load_with(&root, &on, &defaults).unwrap();
        assert_eq!(enchantments.list.len(), 1);
        assert_eq!(enchantments.list[0].max_level, 7);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tag_conditions_use_enabled_server_ids_before_each_replace_and_reload() {
        use horizon_mod_package::enabled::EnabledMods;
        use mod_vocab::Side;
        let root = std::env::temp_dir().join(format!(
            "horizon-conditional-tags-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("data/visuals/tags/block");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            root.join(crate::content_namespaces::MARKER),
            r#"["visuals"]"#,
        )
        .unwrap();
        let condition = json!([{"type":"neoforge:mod_loaded","modid":"code_only"}]);
        fs::write(
            dir.join("base.json"),
            serde_json::to_vec(&json!({
                "neoforge:conditions": condition,
                "values": ["minecraft:stone"]
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            dir.join("namespace.json"),
            serde_json::to_vec(&json!({
                "neoforge:conditions": [{"type":"neoforge:mod_loaded","modid":"visuals"}],
                "values": ["minecraft:stone"]
            }))
            .unwrap(),
        )
        .unwrap();
        let bytes = |value: Value| serde_json::to_vec(&value).unwrap();
        let files = vec![
            (
                "tags/visuals:block/layers".to_owned(),
                vec![
                    bytes(json!({"values":["minecraft:stone"]})),
                    bytes(json!({"neoforge:conditions": condition, "replace":true,
                    "values":["minecraft:dirt"]})),
                    bytes(json!({"neoforge:conditions":[{"type":"unknown:condition"}],
                    "replace":true,"values":["minecraft:iron_block"]})),
                    bytes(json!({"values":["minecraft:gold_block"]})),
                ],
            ),
            (
                "tags/visuals:block/absent".to_owned(),
                vec![bytes(json!({
                    "neoforge:conditions":[{"type":"neoforge:not","value":{"type":"neoforge:true"}}],
                    "replace":true,"values":["minecraft:iron_block"]
                }))],
            ),
        ];
        let overlay = PackOverlay::new(&files);
        for side in [None, Some(Side::Client), Some(Side::Both), None] {
            let inventory = EnabledMods::new(side.map(|side| ("code_only".into(), side)));
            fs::write(
                root.join(horizon_mod_package::enabled::MARKER),
                serde_json::to_vec(&inventory).unwrap(),
            )
            .unwrap();
            let loaded = load_tag_lists(&root, "block", &overlay).unwrap();
            assert_eq!(
                loaded["visuals:layers"],
                ["minecraft:iron_block", "minecraft:gold_block"]
            );
            assert_eq!(loaded["visuals:base"], ["minecraft:stone"]);
            assert!(
                loaded.contains_key("visuals:namespace"),
                "tag conditions are not evaluated"
            );
            assert!(
                loaded.contains_key("visuals:absent"),
                "tag conditions do not skip layers"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// A pack's `filter` hides the root's own tag file: only the pack's
    /// entries are left, as if the pack had `"replace": true`.
    #[test]
    fn a_pack_filter_hides_the_roots_tag_file() {
        let root = std::env::temp_dir().join(format!("horizon-tag-filter-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/tags/item")).unwrap();
        fs::write(
            root.join("data/minecraft/tags/item/logs.json"),
            json!({"values": ["minecraft:oak_log"]}).to_string(),
        )
        .unwrap();
        let filter = horizon_world::pack_filter::PackFilter::from_meta(
            "file/test",
            &json!({"filter": {"block": [{"namespace": "minecraft", "path": "^tags/item/"}]}}),
        )
        .unwrap();
        let files = [(
            "tags/minecraft:item/logs".to_owned(),
            vec![
                json!({"values": ["minecraft:stone"]})
                    .to_string()
                    .into_bytes(),
            ],
        )];
        let hidden = [filter];
        let overlay = PackOverlay {
            files: &files,
            hidden: &hidden,
            ..PackOverlay::NONE
        };
        let loaded = load_tag_lists(&root, "item", &overlay).unwrap();
        assert_eq!(loaded["minecraft:logs"], ["minecraft:stone"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_higher_packs_remove_takes_entries_out_of_a_tag() {
        let root = std::env::temp_dir().join(format!("horizon-tag-remove-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let bytes = |value: Value| serde_json::to_vec(&value).unwrap();
        let files = vec![
            (
                "tags/test:item/things".to_owned(),
                vec![
                    bytes(json!({"values": ["minecraft:stone", "minecraft:dirt", "#test:other"]})),
                    bytes(json!({"values": [], "remove": ["minecraft:dirt", "#test:other"]})),
                    bytes(json!({"neoforge:conditions": [{"type": "neoforge:not",
                    "value": {"type": "neoforge:true"}}], "values": [], "remove": ["minecraft:stone"]})),
                ],
            ),
            (
                "tags/test:item/other".to_owned(),
                vec![bytes(json!({"values": ["minecraft:sand"]}))],
            ),
        ];
        let loaded = load_tag_lists(&root, "item", &PackOverlay::new(&files)).unwrap();
        assert!(loaded["test:things"].is_empty());
        assert_eq!(loaded["test:other"], ["minecraft:sand"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_tag_files_are_skipped_and_valid_ones_still_load() {
        let root = std::env::temp_dir().join(format!(
            "horizon-tag-malformed-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("data/minecraft/tags/worldgen/biome");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("valid.json"),
            json!({"values": ["minecraft:plains"]}).to_string(),
        )
        .unwrap();
        fs::write(dir.join("broken.json"), "{").unwrap();
        let files = vec![
            (
                "tags/minecraft:worldgen/biome/valid".to_owned(),
                vec![
                    json!({"values": ["minecraft:desert"]})
                        .to_string()
                        .into_bytes(),
                ],
            ),
            (
                "tags/minecraft:worldgen/biome/packbroken".to_owned(),
                vec![
                    b"{".to_vec(),
                    json!({"values": ["minecraft:taiga"]})
                        .to_string()
                        .into_bytes(),
                ],
            ),
        ];
        let loaded = load_tag_lists(&root, "worldgen/biome", &PackOverlay::new(&files)).unwrap();
        assert_eq!(
            loaded["minecraft:valid"],
            ["minecraft:plains", "minecraft:desert"]
        );
        assert!(!loaded.contains_key("minecraft:broken"), "{loaded:?}");
        assert_eq!(loaded["minecraft:packbroken"], ["minecraft:taiga"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn attribute_modifiers_come_from_the_stack() {
        let items = Items::for_tests(HashMap::new());
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1);
        let attack = horizon_core::nbt::Tag::compound([
            (
                "type",
                horizon_core::nbt::Tag::String("minecraft:attack_damage".into()),
            ),
            (
                "id",
                horizon_core::nbt::Tag::String("minecraft:test".into()),
            ),
            ("amount", horizon_core::nbt::Tag::Double(0.1f64.to_bits())),
            (
                "operation",
                horizon_core::nbt::Tag::String("add_value".into()),
            ),
            ("slot", horizon_core::nbt::Tag::String("mainhand".into())),
        ]);
        sword.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(horizon_core::nbt::Tag::List(vec![attack])),
        );
        let modifiers = sword.default_attribute_modifiers(&items);
        assert_eq!(modifiers.len(), 1);
        assert_eq!(modifiers[0].attribute, "minecraft:attack_damage");
        // A double, as `AttributeModifier.amount`: not rounded through a float.
        assert_eq!(modifiers[0].amount, 0.1);
        drop(modifiers);
        sword.data_mut().set_other(
            "!minecraft:attribute_modifiers",
            Some(horizon_core::nbt::Tag::compound(Vec::<(
                &str,
                horizon_core::nbt::Tag,
            )>::new())),
        );
        assert!(sword.default_attribute_modifiers(&items).is_empty());
    }

    #[test]
    fn admitted_tool_rules_override_defaults_and_removals_survive_saving() {
        let root =
            std::env::temp_dir().join(format!("horizon-tool-components-{}", std::process::id()));
        fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        fs::write(root.join("items.json"), r#"{"minecraft:stick":{},"minecraft:diamond_pickaxe":{"minecraft:max_damage":1561,"minecraft:tool":{"rules":[{"blocks":"minecraft:stone","speed":8.0,"correct_for_drops":true}],"damage_per_block":1}},"minecraft:mace":{"minecraft:tool":{"rules":[],"default_mining_speed":2.5,"damage_per_block":2}}}"#).unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let items = Items::catalog(&root, &PackOverlay::NONE, &defaults).unwrap();
        let mut pick = ItemStack::new("minecraft:diamond_pickaxe", 1);
        assert_eq!(items.mining_speed(Some(&pick), "minecraft:stone"), 8.0);
        assert!(items.correct_for_drops(Some(&pick), "minecraft:stone"));
        // A tool component with no rules still mines at its
        // `default_mining_speed`; an item without the component is 1.0.
        let mace = ItemStack::new("minecraft:mace", 1);
        assert_eq!(items.mining_speed(Some(&mace), "minecraft:stone"), 2.5);
        let bare_stick = ItemStack::new("minecraft:stick", 1);
        assert_eq!(items.mining_speed(Some(&bare_stick), "minecraft:stone"), 1.0);
        let removal = crate::item_data::command_components("[!tool]").unwrap();
        (pick.damage, pick.extra) = crate::item_data::decode_components(Some(&removal));
        let restored =
            crate::item_nbt::item_from_nbt(&crate::item_nbt::item_to_nbt(&pick)).unwrap();
        assert_eq!(items.mining_speed(Some(&restored), "minecraft:stone"), 1.0);
        assert!(!items.correct_for_drops(Some(&restored), "minecraft:stone"));
        assert_eq!(items.mining_damage(&restored), None);
        let mut stick = ItemStack::new("minecraft:stick", 1);
        let tool = crate::item_data::command_components(r#"[tool={rules:[{blocks:"stone",correct_for_drops:false},{blocks:["stone","dirt"],speed:7.0f,correct_for_drops:true},{blocks:"stone",speed:90.0f}],default_mining_speed:2.0f,damage_per_block:3}]"#).unwrap();
        (stick.damage, stick.extra) = crate::item_data::decode_components(Some(&tool));
        assert_eq!(items.mining_speed(Some(&stick), "minecraft:stone"), 7.0);
        assert!(!items.correct_for_drops(Some(&stick), "minecraft:stone"));
        assert_eq!(items.mining_speed(Some(&stick), "minecraft:cobweb"), 2.0);
        assert_eq!(items.mining_damage(&stick), Some(3));
        assert_eq!(items.mining_damage_capacity(&stick), 0);
        stick.data_mut().set_other(
            "minecraft:max_damage",
            Some(horizon_core::nbt::Tag::Int(20)),
        );
        assert_eq!(
            items.mining_damage_capacity(&stick),
            0,
            "MAX_DAMAGE alone does not supply DAMAGE"
        );
        stick.count = 0;
        assert_eq!(items.mining_speed(Some(&stick), "minecraft:stone"), 1.0);
        assert!(!items.correct_for_drops(Some(&stick), "minecraft:stone"));
        assert_eq!(items.mining_damage(&stick), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bedrock_tool_rule_speed_shears_and_sword() {
        // Shears: leaves/cobweb at rule speed 15, wool at 5, and
        // everything else at the component's default speed 2 (never
        // the catalog's flat 15 default, never hand speed).
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:shears"), "minecraft:oak_leaves"),
            Some(15.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:shears"), "minecraft:web"),
            Some(15.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:shears"), "minecraft:white_wool"),
            Some(5.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:shears"), "minecraft:wool"),
            Some(5.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:shears"), "minecraft:stone"),
            Some(2.0)
        );
        // Sword: cobweb only; other blocks fall through to the
        // caller's tool-type gate / `mining_speed`.
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:diamond_sword"), "minecraft:cobweb"),
            Some(15.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:diamond_sword"), "minecraft:stone"),
            None
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:diamond_pickaxe"), "minecraft:cobweb"),
            None
        );
        assert_eq!(bedrock_tool_rule_speed(None, "minecraft:cobweb"), None);
        // The live caller passes Bedrock registry names: cobweb is
        // `minecraft:web` there, and flowering azalea leaves are
        // `azalea_leaves_flowered` (no `_leaves` suffix). State
        // suffixes on the block name do not hide the rule either.
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:diamond_sword"), "minecraft:web"),
            Some(15.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(
                Some("minecraft:shears"),
                "minecraft:azalea_leaves_flowered"
            ),
            Some(15.0)
        );
        assert_eq!(
            bedrock_tool_rule_speed(
                Some("shears"),
                "minecraft:oak_leaves[persistent_bit=true]"
            ),
            Some(15.0)
        );
        // Foreign namespaces and fake sword tiers carry no vanilla
        // rule: `None`, so the caller's catalog decides instead of
        // a forced hand speed / cobweb speed.
        assert_eq!(
            bedrock_tool_rule_speed(Some("custom:shears"), "minecraft:oak_leaves"),
            None
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("custom:diamond_sword"), "minecraft:web"),
            None
        );
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:leather_sword"), "minecraft:web"),
            None
        );
        // Legacy Bedrock leaves ids are #leaves too.
        for legacy in ["minecraft:leaves", "minecraft:leaves2"] {
            assert_eq!(
                bedrock_tool_rule_speed(Some("minecraft:shears"), legacy),
                Some(15.0),
                "{legacy}"
            );
        }
        // A foreign block matches no rule, so the component's
        // default speed still applies.
        assert_eq!(
            bedrock_tool_rule_speed(Some("minecraft:shears"), "custom:oak_leaves"),
            Some(2.0)
        );
    }

    #[test]
    fn bedrock_held_tool_registry_identity() {
        // Registry tool ids + shifted 1..=6 harvest levels.
        assert_eq!(bedrock_held_tool(Some("minecraft:diamond_pickaxe")), (1, 5));
        assert_eq!(bedrock_held_tool(Some("iron_axe")), (2, 4));
        assert_eq!(bedrock_held_tool(Some("minecraft:stone_shovel")), (3, 3));
        assert_eq!(bedrock_held_tool(Some("minecraft:golden_hoe")), (4, 2));
        assert_eq!(bedrock_held_tool(Some("minecraft:shears")), (5, 0));
        assert_eq!(bedrock_held_tool(Some("minecraft:netherite_sword")), (6, 6));
        assert_eq!(bedrock_held_tool(Some("minecraft:wooden_pickaxe")), (1, 1));
        // No tool: empty hand, non-tool, fake tier, and a foreign
        // namespace that merely shares the vanilla short name.
        assert_eq!(bedrock_held_tool(None), (0, 0));
        assert_eq!(bedrock_held_tool(Some("minecraft:stick")), (0, 0));
        assert_eq!(bedrock_held_tool(Some("minecraft:leather_pickaxe")), (0, 0));
        assert_eq!(bedrock_held_tool(Some("custom:diamond_pickaxe")), (0, 0));
        assert_eq!(bedrock_held_tool(Some("custom:shears")), (0, 0));
    }

    #[test]
    fn bedrock_vanilla_tables_take_empty_namespace_and_state_colons() {
        // `:path` is the default namespace, as `identifier_id` /
        // `is_air_id` / `Items::get` already read it: every table
        // gated on `bedrock_vanilla_short` answers it like the
        // bare and `minecraft:` spellings.
        assert_eq!(bedrock_held_tool(Some(":diamond_pickaxe")), (1, 5));
        assert_eq!(bedrock_weapon_damage(":iron_sword"), Some(7.0));
        assert_eq!(
            bedrock_craft_remainder(":milk_bucket"),
            Some("minecraft:bucket")
        );
        // A `:` inside the dropped `[state]` suffix is not a
        // namespace colon, on the held item or the block alike.
        assert_eq!(
            bedrock_tool_rule_speed(Some(":shears"), ":oak_leaves[origin=minecraft:tree]"),
            Some(15.0)
        );
        assert_eq!(
            bedrock_craft_remainder("minecraft:milk_bucket[origin=minecraft:bar]"),
            Some("minecraft:bucket")
        );
        // Degenerate and doubly-namespaced spellings stay out:
        // only one leading `:` is the empty namespace, and an id
        // that is only a state has no short name.
        for id in ["::shears", ":custom:shears", "minecraft::shears", ":", "[foo=bar]"] {
            assert_eq!(bedrock_held_tool(Some(id)), (0, 0), "{id}");
            assert_eq!(bedrock_craft_remainder(id), None, "{id}");
        }
    }

    #[test]
    fn air_gate_takes_only_the_vanilla_spellings() {
        // The three spellings `identifier_id` maps to
        // `minecraft:air`, state suffix dropped.
        for id in [
            "air",
            ":air",
            "minecraft:air",
            "air[foo=bar]",
            ":air[foo=bar]",
            "minecraft:air[foo=bar]",
        ] {
            assert!(is_air_id(id), "{id}");
        }
        // A foreign namespace, a longer path, and degenerate ids
        // are real (or no) items, never the empty stack.
        for id in [
            "custom:air",
            "minecraft:airx",
            "airx",
            "minecraft:air:extra",
            "",
            ":",
            "minecraft:",
            "[foo=bar]",
        ] {
            assert!(!is_air_id(id), "{id}");
        }
    }

    #[test]
    fn item_info_default_carries_vanilla_component_defaults() {
        let info = ItemInfo::default();
        assert!(info.can_destroy_blocks_in_creative);
        assert_eq!(info.tool_default_speed, 1.0);
        assert_eq!(info.use_speed, 0.2);
        assert_eq!(info.max_stack, 64);
        assert!(info.interact_vibrations);
        assert!(info.swappable && info.equip_dispensable && info.equip_damage_on_hurt);
    }

    #[test]
    fn can_destroy_block_creative_sword_gate() {
        // Prototype path (Route B catalog shape): sword forbids, pickaxe allows.
        let mut items = Items::empty();
        let sword_info = ItemInfo {
            can_destroy_blocks_in_creative: false,
            ..Default::default()
        };
        items.items = Arc::new(HashMap::from([
            (Arc::from("minecraft:iron_sword"), sword_info),
            (Arc::from("minecraft:iron_pickaxe"), ItemInfo::default()),
        ]));
        let sword = ItemStack::new("minecraft:iron_sword", 1);
        let pick = ItemStack::new("minecraft:iron_pickaxe", 1);
        assert!(!items.can_destroy_block(Some(&sword), true));
        assert!(items.can_destroy_block(Some(&sword), false));
        assert!(items.can_destroy_block(Some(&pick), true));
        assert!(items.can_destroy_block(None, true));
        // Stack component override wins over an allowing prototype.
        let mut patched = pick.clone();
        patched.data_mut().set_other(
            "minecraft:tool",
            Some(horizon_core::nbt::Tag::compound([(
                "can_destroy_blocks_in_creative",
                horizon_core::nbt::Tag::Byte(0),
            )])),
        );
        assert!(!items.can_destroy_block(Some(&patched), true));
    }

    #[test]
    fn tool_rules_and_air_gate_take_bedrock_spellings() {
        // Rule keyed on a qualified block tag; the live caller
        // hands over bare / `[state]`-suffixed Bedrock names.
        let mut items = Items::empty();
        items.set_tags(
            TagRegistry::Block,
            HashMap::from([(
                "minecraft:mineable/pickaxe".to_owned(),
                vec!["minecraft:stone".to_owned()],
            )]),
        );
        let pick_info = ItemInfo {
            tool: vec![ToolRule {
                blocks: vec!["#minecraft:mineable/pickaxe".to_owned()],
                speed: Some(6.0),
                correct: Some(true),
            }],
            tool_default_speed: 2.0,
            ..Default::default()
        };
        items.items = Arc::new(HashMap::from([
            (Arc::from("minecraft:iron_pickaxe"), pick_info),
            (
                Arc::from("minecraft:air"),
                ItemInfo {
                    can_destroy_blocks_in_creative: false,
                    ..Default::default()
                },
            ),
        ]));
        let pick = ItemStack::new("iron_pickaxe", 1);
        for block in ["stone", ":stone", "minecraft:stone[foo=bar]"] {
            assert_eq!(items.mining_speed(Some(&pick), block), 6.0, "{block}");
            assert!(items.correct_for_drops(Some(&pick), block), "{block}");
        }
        assert_eq!(items.mining_speed(Some(&pick), "dirt"), 2.0);
        assert!(!items.correct_for_drops(Some(&pick), "custom:stone"));
        // Bare air is the empty stack even with a weapon
        // component and a forbidding catalog row; `custom:air`
        // is a real (foreign) item.
        let mut air = ItemStack::new("air", 1);
        air.data_mut().set_other(
            "minecraft:weapon",
            Some(horizon_core::nbt::Tag::compound([(
                "item_damage_per_attack",
                horizon_core::nbt::Tag::Int(3),
            )])),
        );
        assert_eq!(items.weapon_damage(&air), None);
        assert!(items.can_destroy_block(Some(&air), true));
        let mut foreign = ItemStack::new("custom:air", 1);
        foreign.data_mut().set_other(
            "minecraft:weapon",
            Some(horizon_core::nbt::Tag::compound([(
                "item_damage_per_attack",
                horizon_core::nbt::Tag::Int(3),
            )])),
        );
        assert_eq!(items.weapon_damage(&foreign), Some(3));
    }

    #[test]
    fn command_loot_keeps_zero_positions_without_changing_filtered_rolls() {
        let mut items = Items::for_tests(HashMap::new());
        let zero = json!({"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:iron_ingot",
            "modifier":{"type":"minecraft:set_count","count":0}}]});
        let positive =
            json!({"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:iron_ingot"}]});
        let flat = json!({"pools":[zero, positive]});
        let empty = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:empty"}]}]});
        let nested =
            json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table","value":flat}]}]});
        let random = json!({"pools":[zero, {"rolls":{"type":"minecraft:uniform","min":1,"max":3},
            "entries":[{"type":"minecraft:item","name":"minecraft:iron_ingot"},
                       {"type":"minecraft:item","name":"minecraft:gold_ingot"}]}]});
        let summary = |stacks: Vec<ItemStack>| {
            stacks
                .into_iter()
                .map(|s| (s.item.to_string(), s.count))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summary(items.inline_loot_table_for_command(
                &flat,
                None,
                &mut LegacyRandom::new(39),
                true
            )),
            vec![
                ("minecraft:iron_ingot".into(), 0),
                ("minecraft:iron_ingot".into(), 1)
            ]
        );
        assert!(
            items
                .inline_loot_table_for_command(&empty, None, &mut LegacyRandom::new(39), true)
                .is_empty(),
            "EmptyLootItem emits nothing, rather than an empty item position"
        );
        let deferred = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:dynamic","name":"minecraft:contents"}],
            "modifier":{"type":"minecraft:set_count","count":0}}]});
        assert!(
            items
                .inline_loot_table_for_command(&deferred, None, &mut LegacyRandom::new(39), true)
                .is_empty(),
            "deferred dynamic placeholders are not emitted items"
        );
        for table in [flat, empty, nested, random, deferred] {
            items.loot = Arc::new(
                [
                    ("test:table".into(), table.clone()),
                    ("minecraft:entities/pig".into(), table.clone()),
                ]
                .into_iter()
                .collect(),
            );
            for seed in 0..32 {
                let mut natural_rng = LegacyRandom::new(seed);
                let natural =
                    summary(items.inline_loot_table_with_tool(&table, None, &mut natural_rng));
                let continuation = natural_rng.next_long();
                let mut command_rng = LegacyRandom::new(seed);
                let command =
                    items.inline_loot_table_for_command(&table, None, &mut command_rng, true);
                assert_eq!(
                    summary(command.into_iter().filter(|s| s.count > 0).collect()),
                    natural
                );
                assert_eq!(
                    command_rng.next_long(),
                    continuation,
                    "output policy consumes no randomness"
                );
                let mut named_rng = LegacyRandom::new(seed);
                let named =
                    items.loot_table_for_command("test:table", false, None, &mut named_rng, true);
                assert_eq!(
                    summary(named.into_iter().filter(|s| s.count > 0).collect()),
                    natural
                );
                assert_eq!(named_rng.next_long(), continuation);
                let mut entity_rng = LegacyRandom::new(seed);
                let entity = items.entity_drops_for_command(
                    "minecraft:pig",
                    false,
                    None,
                    &mut entity_rng,
                    true,
                );
                assert_eq!(
                    summary(entity.into_iter().filter(|s| s.count > 0).collect()),
                    natural
                );
                assert_eq!(entity_rng.next_long(), continuation);
            }
        }
    }

    /// `LootCommand.dropFishingLoot` carries TOOL even for an inline holder.
    #[test]
    fn inline_fishing_keeps_the_actual_tool_context() {
        let mut items = Items::for_tests(HashMap::new());
        let table = |tool| {
            json!({"type":"minecraft:fishing","pools":[{"rolls":1,"entries":[{
                "type":"minecraft:item","name":"minecraft:diamond",
                "condition":{"type":"minecraft:match_tool","predicate":{"items":tool}}
            }]}]})
        };
        let rod_table = table("minecraft:fishing_rod");
        let stick_table = table("minecraft:stick");
        let unconditioned = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]}]});
        items.loot = Arc::new(
            [
                ("test:rod".to_owned(), rod_table.clone()),
                ("test:stick".to_owned(), stick_table.clone()),
                ("test:plain".to_owned(), unconditioned.clone()),
            ]
            .into_iter()
            .collect(),
        );
        let rod = ItemStack::new("minecraft:fishing_rod", 1);
        let stick = ItemStack::new("minecraft:stick", 1);
        let summary = |drops: Vec<ItemStack>| {
            drops
                .into_iter()
                .map(|s| (s.item.to_string(), s.count))
                .collect::<Vec<_>>()
        };
        for (id, table, matches) in [
            ("test:rod", &rod_table, [false, true, false]),
            ("test:stick", &stick_table, [false, false, true]),
            ("test:plain", &unconditioned, [true, true, true]),
        ] {
            for (held, matches) in [None, Some(&rod), Some(&stick)].into_iter().zip(matches) {
                let expected = if matches {
                    vec![("minecraft:diamond".to_owned(), 1)]
                } else {
                    vec![]
                };
                let mut named_rng = LegacyRandom::new(41);
                assert_eq!(
                    summary(items.loot_table(id, false, held, &mut named_rng)),
                    expected
                );
                let mut inline_rng = LegacyRandom::new(41);
                assert_eq!(
                    summary(items.inline_loot_table_with_tool(table, held, &mut inline_rng)),
                    expected
                );
                let mut command_rng = LegacyRandom::new(41);
                assert_eq!(
                    summary(items.inline_loot_table_for_command(
                        table,
                        held,
                        &mut command_rng,
                        true
                    )),
                    expected
                );
                let continuation = named_rng.next_long();
                assert_eq!(
                    inline_rng.next_long(),
                    continuation,
                    "same evaluator draw order"
                );
                assert_eq!(
                    command_rng.next_long(),
                    continuation,
                    "command output keeps TOOL and draw order"
                );
            }
            let mut random = LegacyRandom::new(41);
            let legacy = summary(items.inline_loot_table(table, &mut random));
            assert_eq!(
                legacy,
                if matches[0] {
                    vec![("minecraft:diamond".to_owned(), 1)]
                } else {
                    vec![]
                }
            );
        }
    }

    #[test]
    fn loaded_block_and_item_tags_answer_membership() {
        let mut items = super::Items::for_tests(std::collections::HashMap::from([(
            "test:items".into(),
            ["test:apple".into()].into_iter().collect(),
        )]));
        items.block_tags.insert(
            "test:blocks".into(),
            ["test:stone".into()].into_iter().collect(),
        );
        assert!(items.block_in_tag("test:blocks", "test:stone"));
        assert!(!items.block_in_tag("test:blocks", "test:dirt"));
        assert!(!items.block_in_tag("test:missing", "test:stone"));
        assert!(items.item_in_tag("test:items", "test:apple"));
        assert!(!items.item_in_tag("test:items", "test:stone"));
        assert!(!items.item_in_tag("test:missing", "test:apple"));
    }

    /// `LootTable.createStackSplitter`: a block's or a mob's drop above its
    /// item's stack size comes out as stacks of at most that size, in order,
    /// an unstackable item one by one; splitting draws nothing from the random.
    #[test]
    fn oversized_drops_split_into_full_stacks() {
        let mut items = Items::for_tests(HashMap::new());
        for (id, max) in [
            ("minecraft:ender_pearl", 16),
            ("minecraft:diamond_sword", 1),
        ] {
            Arc::make_mut(&mut items.items).insert(
                Arc::from(id),
                ItemInfo {
                    id: Arc::from(id),
                    max_stack: max,
                    components: vec!["minecraft:max_stack_size".into()],
                    ..ItemInfo::default()
                },
            );
        }
        let table = json!({"pools":[
            {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:ender_pearl",
                "modifier":[{"type":"minecraft:set_count","count":40}]}]},
            {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond_sword",
                "modifier":[{"type":"minecraft:set_count","count":3}]}]},
            {"rolls":1,"condition":{"type":"minecraft:random_chance","chance":0.0},"entries":[
                {"type":"minecraft:item","name":"minecraft:stick"}]}]});
        items.loot = Arc::new(
            [("minecraft:entities/test".to_owned(), table.clone())]
                .into_iter()
                .collect(),
        );
        let summary = |drops: Vec<ItemStack>| {
            drops
                .into_iter()
                .map(|s| format!("{} {}", s.item, s.count))
                .collect::<Vec<_>>()
        };
        let expected = [
            "minecraft:ender_pearl 16",
            "minecraft:ender_pearl 16",
            "minecraft:ender_pearl 8",
            "minecraft:diamond_sword 1",
            "minecraft:diamond_sword 1",
            "minecraft:diamond_sword 1",
        ];
        let props = horizon_world::chunk::BlockProperties::new();
        let mut random = LegacyRandom::new(5);
        let block = items.roll_block_table(
            &table,
            "minecraft:stone",
            &props,
            BlockLootRoll::default(),
            &mut random,
        );
        assert_eq!(summary(items.split_stacks(block)), expected);
        let mut unsplit = LegacyRandom::new(5);
        let _ = ctx(&items, None, &props, "minecraft:stone").evaluate(&table, &mut unsplit);
        // The last pool's chance draws: the random has moved on, as far as unsplit.
        assert_ne!(random.clone().next_long(), LegacyRandom::new(5).next_long());
        assert_eq!(random.next_long(), unsplit.next_long());
        let mob = items.entity_drops("minecraft:test", false, None, &mut LegacyRandom::new(5));
        assert_eq!(summary(mob), expected);
    }

    /// `NestedLootTable`: a `loot_table` entry, by id or inline, rolls that
    /// table in full and applies its own functions to each stack; a table
    /// never rolls inside itself.
    #[test]
    fn loot_table_entries_roll_their_table() {
        let mut items = Items::for_tests(HashMap::new());
        let diamond = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]}]});
        items.loot = Arc::new(
            [
                ("test:inner", diamond.clone()),
                ("test:outer", json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table",
                    "value":"test:inner","modifier":[{"type":"minecraft:set_count","count":3}]}]}]})),
                ("test:inline", json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table",
                    "value":diamond}]}]})),
                ("test:loop", json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table",
                    "value":"test:loop"}]},{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stick"}]}]})),
            ]
            .map(|(id, t)| (id.to_owned(), t))
            .into_iter()
            .collect(),
        );
        let roll = |id: &str| {
            items
                .loot_table(id, false, None, &mut LegacyRandom::new(1))
                .into_iter()
                .map(|s| format!("{} {}", s.item, s.count))
                .collect::<Vec<_>>()
        };
        assert_eq!(roll("test:outer"), ["minecraft:diamond 3"]);
        assert_eq!(roll("test:inline"), ["minecraft:diamond 1"]);
        // `test:loop` is already rolling: its own entry adds nothing.
        assert_eq!(roll("test:loop"), ["minecraft:stick 1"]);
    }

    /// Pool/entry arithmetic matches horizon-world's loot engine:
    /// a missing `rolls` is the codec default one, and choice uses
    /// the effective weight `max(floor(weight + quality * luck),
    /// 0)`, filtering non-positive weights before the draw. The
    /// tables here are synthetic fixtures, not vanilla data.
    #[test]
    fn pool_rolls_default_and_effective_entry_weight() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let summary = |stacks: Vec<ItemStack>| {
            stacks
                .into_iter()
                .map(|s| s.item.to_string())
                .collect::<Vec<_>>()
        };
        let entry = |name: &str, weight: i64, quality: i64| {
            json!({"type":"minecraft:item","name":name,"weight":weight,"quality":quality})
        };
        // Missing `rolls` rolls once; explicit 0 rolls nothing.
        let no_rolls = json!({"pools":[{"entries":[entry("minecraft:stone", 1, 0)]}]});
        assert_eq!(
            summary(items.inline_loot_table(&no_rolls, &mut LegacyRandom::new(1))),
            ["minecraft:stone"]
        );
        let zero_rolls =
            json!({"pools":[{"rolls":0,"entries":[entry("minecraft:stone", 1, 0)]}]});
        assert!(items
            .inline_loot_table(&zero_rolls, &mut LegacyRandom::new(1))
            .is_empty());
        // A lone weight-0 entry drops nothing at luck 0, and the
        // filtered choice consumes no randomness.
        let weightless = json!({"pools":[{"rolls":1,"entries":[entry("minecraft:stone", 0, 2)]}]});
        let mut rng = LegacyRandom::new(7);
        assert!(items.inline_loot_table(&weightless, &mut rng).is_empty());
        assert_eq!(rng.next_long(), LegacyRandom::new(7).next_long());
        // Quality only counts through luck, floored: quality 1 at
        // luck 0.5 is still weight 0; at luck 1 it rolls.
        let mut half = ctx(&items, None, &props, "");
        half.luck = 0.5;
        assert!(half.evaluate(&weightless, &mut LegacyRandom::new(7)).is_empty());
        let mut lucky = ctx(&items, None, &props, "");
        lucky.luck = 1.0;
        assert_eq!(
            summary(lucky.evaluate(&weightless, &mut LegacyRandom::new(7))),
            ["minecraft:stone"]
        );
        // Luck reweights both ways deterministically: at luck 0 the
        // weight-1 entry is the lone survivor; at luck 1 its
        // quality -1 zeroes it and the weight-0/quality-2 entry is.
        let pair = json!({"pools":[{"rolls":1,"entries":[
            entry("minecraft:stone", 1, -1), entry("minecraft:diamond", 0, 2)]}]});
        assert_eq!(
            summary(items.inline_loot_table(&pair, &mut LegacyRandom::new(7))),
            ["minecraft:stone"]
        );
        let mut lucky = ctx(&items, None, &props, "");
        lucky.luck = 1.0;
        assert_eq!(
            summary(lucky.evaluate(&pair, &mut LegacyRandom::new(7))),
            ["minecraft:diamond"]
        );
    }

    /// Caller prep: a self-nesting table cannot re-enter itself
    /// under the other id spelling, whichever root entry point rolls
    /// it, and an inline table inside an inline table still rolls.
    #[test]
    fn loot_self_nesting_is_visited_under_the_canonical_id() {
        let mut items = Items::for_tests(HashMap::new());
        let loop_table = |nested: &str| {
            json!({"pools":[
                {"rolls":1,"entries":[{"type":"minecraft:loot_table","value":nested}]},
                {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stick"}]}]})
        };
        items.loot = Arc::new(
            [
                ("minecraft:blocks/loop", loop_table("blocks/loop")),
                ("minecraft:entities/loop", loop_table(":entities/loop")),
                // A catalog seeded with the bare Bedrock key.
                ("blocks/bare", loop_table("minecraft:blocks/bare")),
            ]
            .map(|(id, t)| (id.to_owned(), t))
            .into_iter()
            .collect(),
        );
        let summary = |stacks: Vec<ItemStack>| {
            stacks
                .into_iter()
                .map(|s| format!("{} {}", s.item, s.count))
                .collect::<Vec<_>>()
        };
        // Bare root, bare nested entry, qualified catalog key.
        assert_eq!(
            summary(items.loot_table("blocks/loop", false, None, &mut LegacyRandom::new(1))),
            ["minecraft:stick 1"]
        );
        // `loot_table_from` and `entity_drops` roots mark the visit
        // too (each used to roll the table a second time: two sticks).
        assert_eq!(
            summary(items.loot_table_from(
                ":blocks/loop",
                false,
                None,
                &mut LegacyRandom::new(1)
            )),
            ["minecraft:stick 1"]
        );
        assert_eq!(
            summary(items.entity_drops("loop", false, None, &mut LegacyRandom::new(1))),
            ["minecraft:stick 1"]
        );
        // Bare-stored catalog, qualified caller and nested entry.
        assert!(items.has_loot_table("minecraft:blocks/bare"));
        assert!(items.has_loot_table("blocks/bare"));
        assert_eq!(
            summary(items.loot_table(
                "minecraft:blocks/bare",
                false,
                None,
                &mut LegacyRandom::new(1)
            )),
            ["minecraft:stick 1"]
        );
        // Inline inside inline: distinct tables, both roll.
        let inline = json!({"pools":[{"rolls":1,"entries":[
            {"type":"minecraft:loot_table","value":
                {"pools":[{"rolls":1,"entries":[
                    {"type":"minecraft:item","name":"minecraft:diamond"}]}]}}]}]});
        assert_eq!(
            summary(items.inline_loot_table(&inline, &mut LegacyRandom::new(1))),
            ["minecraft:diamond 1"]
        );
    }

    /// Caller prep: the block root marks its table visited too. A
    /// self-nesting block table stored under the bare catalog key,
    /// nesting itself by the qualified spelling, rolls once through
    /// `block_drops` (it used to roll twice: two sticks), and the
    /// visit is left behind, so a second break rolls the same.
    /// The table here is a synthetic fixture, not vanilla data.
    #[test]
    fn block_drops_root_marks_its_table_visited() {
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:loop":0},"states":[["loop",false,false,"","minecraft:loop"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "blocks/loop".to_owned(),
                json!({"pools":[
                    {"rolls":1,"entries":[{"type":"minecraft:loot_table",
                        "value":"minecraft:blocks/loop"}]},
                    {"rolls":1,"entries":[{"type":"minecraft:item",
                        "name":"minecraft:stick"}]}]}),
            )]
            .into_iter()
            .collect(),
        );
        let summary = |stacks: Vec<ItemStack>| {
            stacks
                .into_iter()
                .map(|s| format!("{} {}", s.item, s.count))
                .collect::<Vec<_>>()
        };
        for _ in 0..2 {
            assert_eq!(
                summary(items.block_drops(
                    &registry,
                    BlockStateId(0),
                    BlockLootRoll::default(),
                    &mut LegacyRandom::new(1),
                    None,
                )),
                ["minecraft:stick 1"]
            );
        }
    }

    /// Caller prep: an entity's table lives in the entity's own
    /// namespace; bare/`:path` spellings are `minecraft:`'s.
    #[test]
    fn entity_drops_keep_the_entity_namespace() {
        let mut items = Items::for_tests(HashMap::new());
        let table = |item: &str| {
            json!({"pools":[{"rolls":1,"entries":[
                {"type":"minecraft:item","name":item}]}]})
        };
        items.loot = Arc::new(
            [
                ("minecraft:entities/pig", table("minecraft:porkchop")),
                ("custom:entities/pig", table("minecraft:gold_ingot")),
            ]
            .map(|(id, t)| (id.to_owned(), t))
            .into_iter()
            .collect(),
        );
        let roll = |entity: &str| {
            items
                .entity_drops(entity, false, None, &mut LegacyRandom::new(1))
                .into_iter()
                .map(|s| s.item.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(roll("pig"), ["minecraft:porkchop"]);
        assert_eq!(roll(":pig"), ["minecraft:porkchop"]);
        assert_eq!(roll("minecraft:pig"), ["minecraft:porkchop"]);
        assert_eq!(roll("custom:pig"), ["minecraft:gold_ingot"]);
        assert!(roll("").is_empty());
        assert!(roll("minecraft:minecraft:pig").is_empty());
    }

    /// `TagEntry`: with `expand` the tag entry is one choice per item in the
    /// tag; without it, choosing the entry emits a stack of every item.
    #[test]
    fn loot_tag_entries_expand_per_item_or_emit_the_whole_tag() {
        let mut items = Items::for_tests(HashMap::new());
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([(
                "minecraft:wool".to_owned(),
                vec![
                    "minecraft:white_wool".to_owned(),
                    "minecraft:orange_wool".to_owned(),
                    "minecraft:red_wool".to_owned(),
                ],
            )]),
        );
        let table = |expand: bool| {
            json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:tag",
                "items":"#minecraft:wool","expand":expand}]}]})
        };
        let summary = |stacks: Vec<ItemStack>| {
            stacks
                .into_iter()
                .map(|s| s.item.to_string())
                .collect::<Vec<_>>()
        };
        // Expanded, a roll takes exactly one of the tag's items, and every
        // item is a candidate of its own.
        let mut seen = HashSet::new();
        for seed in 0..32 {
            let rolled =
                summary(items.inline_loot_table(&table(true), &mut LegacyRandom::new(seed)));
            assert_eq!(
                rolled.len(),
                1,
                "one expanded candidate and one roll is one stack: {rolled:?}"
            );
            seen.extend(rolled);
        }
        assert_eq!(
            seen,
            HashSet::from([
                "minecraft:white_wool".to_owned(),
                "minecraft:orange_wool".to_owned(),
                "minecraft:red_wool".to_owned(),
            ])
        );
        // Unexpanded, the chosen entry emits the whole tag, in tag order.
        assert_eq!(
            summary(items.inline_loot_table(&table(false), &mut LegacyRandom::new(1))),
            [
                "minecraft:white_wool",
                "minecraft:orange_wool",
                "minecraft:red_wool"
            ]
        );
    }

    /// An unqualified tag name (`#wool`) resolves in the `minecraft`
    /// namespace, exactly like `#minecraft:wool` (`ResourceLocation`).
    #[test]
    fn loot_tag_entry_without_namespace_uses_the_minecraft_default() {
        let mut items = Items::for_tests(HashMap::new());
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([(
                "minecraft:wool".to_owned(),
                vec![
                    "minecraft:white_wool".to_owned(),
                    "minecraft:orange_wool".to_owned(),
                    "minecraft:red_wool".to_owned(),
                ],
            )]),
        );
        let table = |expand: bool| {
            json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:tag",
                "items":"#wool","expand":expand}]}]})
        };
        // Unexpanded, `#wool` emits every member of `minecraft:wool`.
        let rolled = items.inline_loot_table(&table(false), &mut LegacyRandom::new(1));
        assert_eq!(
            rolled
                .iter()
                .map(|s| s.item.to_string())
                .collect::<Vec<_>>(),
            [
                "minecraft:white_wool",
                "minecraft:orange_wool",
                "minecraft:red_wool"
            ]
        );
        // Expanded, it yields one candidate per member, so one roll is one stack.
        let expanded = items.inline_loot_table(&table(true), &mut LegacyRandom::new(1));
        assert_eq!(expanded.len(), 1, "one expanded candidate: {expanded:?}");
    }

    /// `Blocks.wallVariant`: a wall block without a table of its own drops
    /// from its standing block's (vanilla's tables: `blocks/torch` for
    /// `wall_torch`, `blocks/oak_sign` for `oak_wall_sign`...).
    #[test]
    fn wall_blocks_use_the_standing_blocks_table() {
        let facts = br#"{"defaults":{"minecraft:air":0,"minecraft:wall_torch":1,
            "minecraft:oak_wall_sign":2,"minecraft:skeleton_wall_skull":3,
            "minecraft:dead_brain_coral_wall_fan":4,"test:wall_lamp":5,"minecraft:cobblestone_wall":6},
            "states":[
            ["air",true,false,"","minecraft:air"],
            ["a",false,false,"","minecraft:wall_torch"],
            ["b",false,false,"","minecraft:oak_wall_sign"],
            ["c",false,false,"","minecraft:skeleton_wall_skull"],
            ["d",false,false,"","minecraft:dead_brain_coral_wall_fan"],
            ["e",false,false,"","test:wall_lamp"],
            ["f",false,false,"","minecraft:cobblestone_wall"]
        ]}"#;
        let registry = BlockRegistry::from_facts_json(&facts[..]).unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [
                "minecraft:blocks/torch",
                "minecraft:blocks/oak_sign",
                "minecraft:blocks/skeleton_skull",
                "minecraft:blocks/dead_brain_coral_fan",
                "test:blocks/wall_lamp",
                "test:blocks/lamp",
                "minecraft:blocks/cobblestone_wall",
            ]
            .map(|id| (id.to_owned(), json!({"pools": []})))
            .into_iter()
            .collect(),
        );
        let table = |state| items.block_loot_table(&registry, BlockStateId(state));
        assert_eq!(table(1).as_deref(), Some("minecraft:blocks/torch"));
        assert_eq!(table(2).as_deref(), Some("minecraft:blocks/oak_sign"));
        assert_eq!(table(3).as_deref(), Some("minecraft:blocks/skeleton_skull"));
        assert_eq!(
            table(4).as_deref(),
            Some("minecraft:blocks/dead_brain_coral_fan")
        );
        // A table of its own wins over the standing block's.
        assert_eq!(table(5).as_deref(), Some("test:blocks/wall_lamp"));
        assert_eq!(
            table(6).as_deref(),
            Some("minecraft:blocks/cobblestone_wall")
        );
        assert_eq!(table(0), None);
    }

    #[test]
    fn content_mod_blocks_keep_their_namespace_in_loot_table_ids() {
        let facts = br#"{"defaults":{"minecraft:air":0,"loot_repro:glowing_amethyst":1},
            "states":[
            ["air",true,false,"","minecraft:air"],
            ["amethyst",false,false,"","loot_repro:glowing_amethyst"]
        ]}"#;
        let registry = BlockRegistry::from_facts_json(&facts[..]).unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "loot_repro:blocks/glowing_amethyst".to_owned(),
                json!({"pools": []}),
            )]
            .into_iter()
            .collect(),
        );

        assert_eq!(
            items
                .block_loot_table(&registry, BlockStateId(1))
                .as_deref(),
            Some("loot_repro:blocks/glowing_amethyst")
        );
    }

    #[test]
    fn entity_target_context_leaves_unaffected_rolls_and_rng_continuation_unchanged() {
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new([("minecraft:entities/test".into(), json!({"pools":[{
            "rolls":{"type":"minecraft:uniform","min":1,"max":3},
            "condition":{"type":"minecraft:all_of","terms":[
                {"type":"minecraft:killed_by_player"},
                {"type":"minecraft:match_tool","predicate":{"items":"minecraft:stick"}}]},
            "entries":[{"type":"minecraft:item","name":"minecraft:diamond","weight":1},
                       {"type":"minecraft:item","name":"minecraft:iron_ingot","weight":3}],
            "modifier":[{"type":"minecraft:set_count","count":{"type":"minecraft:uniform","min":1,"max":4}}]
        }]}))].into_iter().collect());
        let target = horizon_world::loot::LootEntity::new("minecraft:sheep");
        let held = ItemStack::new("minecraft:stick", 1);
        let unused = |_: &Value, _: &horizon_world::loot::LootEntity| -> bool {
            panic!("no entity predicate on this unaffected path")
        };
        for seed in [0, 1, 99, i64::MAX] {
            for by_player in [false, true] {
                let mut old = LegacyRandom::new(seed);
                let mut bound = old.clone();
                let expected =
                    items.entity_drops("minecraft:test", by_player, Some(&held), &mut old);
                let actual = items.entity_drops_with_target(
                    "minecraft:test",
                    by_player,
                    Some(&held),
                    &target,
                    &unused,
                    &mut bound,
                    false,
                );
                assert_eq!(actual, expected);
                assert_eq!(bound.next_long(), old.next_long());
                assert_eq!(bound.next_int_bound(137), old.next_int_bound(137));
            }
        }
    }

    #[test]
    fn entity_target_context_reuses_the_loaded_matcher_only_for_this() {
        use horizon_world::loot::{LootData, LootEntity};
        let root = std::env::temp_dir().join(format!("h036-items-matcher-{}", std::process::id()));
        std::fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        std::fs::write(root.join("items.json"), "{}").unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let data = LootData::load(&root, &PackOverlay::NONE, &defaults).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let matcher = |p: &Value, e: &LootEntity| data.entity_matches(p, Some(e));
        let mut items = Items::for_tests(HashMap::new());
        for who in ["this", "attacker"] {
            items.loot = Arc::new(
                [(
                    "minecraft:entities/sheep".into(),
                    json!({"pools":[{"rolls":1,"entries":[{
                        "type":"minecraft:item","name":"minecraft:white_wool",
                        "condition":{"type":"minecraft:entity_properties","entity":who,"predicate":{
                            "minecraft:components":{"minecraft:sheep/color":"white"},
                            "minecraft:type_specific/sheep":{"sheared":false}}}
                    }]}]}),
                )]
                .into_iter()
                .collect(),
            );
            for (color, sheared) in [("white", false), ("white", true), ("red", false)] {
                let mut target = LootEntity::new("minecraft:sheep");
                target.sheep = Some((color.into(), sheared));
                let mut random = LegacyRandom::new(36);
                let actual = items.entity_drops_with_target(
                    "minecraft:sheep",
                    true,
                    None,
                    &target,
                    &matcher,
                    &mut random,
                    false,
                );
                assert_eq!(
                    !actual.is_empty(),
                    who == "this" && color == "white" && !sheared
                );
                assert!(
                    items
                        .entity_drops("minecraft:sheep", true, None, &mut LegacyRandom::new(36))
                        .is_empty()
                );
            }
        }
    }

    /// `ENTITY_INTERACT` (`dropFromEntityInteractLootTable`): the roll
    /// binds `target_entity` and `interacting_entity` and no `this`, so a
    /// condition on `this` fails even when both slots are bound, and a
    /// missing interactor (a dispenser) fails its slot alone. With no
    /// ORIGIN in the param set, a `location_check` fails too.
    #[test]
    fn entity_interact_context_binds_target_and_interacting_only() {
        let mut items = Items::for_tests(HashMap::new());
        let gated = |entity: &str, item: &str| {
            json!({"rolls":1,"entries":[{
                "type":"minecraft:item","name":item,
                "condition":{"type":"minecraft:entity_properties","entity":entity,"predicate":{
                    "minecraft:entity_type": if entity == "interacting_entity" {
                        "minecraft:player"
                    } else {
                        "minecraft:armadillo"
                    }}}
            }]})
        };
        items.loot = Arc::new(
            [(
                "minecraft:test/interact".into(),
                json!({"pools":[
                    gated("target_entity", "minecraft:emerald"),
                    gated("interacting_entity", "minecraft:diamond"),
                    gated("this", "minecraft:stick"),
                    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:iron_ingot",
                        "condition":{"type":"minecraft:location_check","predicate":{
                            "dimension":"minecraft:overworld"}}}]},
                    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:armadillo_scute"}]}
                ]}),
            )]
            .into_iter()
            .collect(),
        );
        let target = horizon_world::loot::LootEntity::new("minecraft:armadillo");
        let player = horizon_world::loot::LootEntity::new("minecraft:player");
        let matcher = |predicate: &Value, entity: &horizon_world::loot::LootEntity| {
            predicate["minecraft:entity_type"].as_str() == Some(entity.kind.as_str())
        };
        let roll = |interacting: Option<&horizon_world::loot::LootEntity>| {
            items
                .loot_table_entity_interact(
                    "minecraft:test/interact",
                    None,
                    Some(&target),
                    interacting,
                    &matcher,
                    &mut LegacyRandom::new(36),
                )
                .iter()
                .map(|s| s.item.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            roll(Some(&player)),
            [
                "minecraft:emerald",
                "minecraft:diamond",
                "minecraft:armadillo_scute"
            ],
            "both slots bind; `this` stays unbound"
        );
        assert_eq!(
            roll(None),
            ["minecraft:emerald", "minecraft:armadillo_scute"],
            "a missing interactor fails only its own slot"
        );
    }

    /// An advancement reward's roll (`AdvancementRewards.grant`):
    /// THIS_ENTITY is the player and ORIGIN their position, so an
    /// `entity_properties` distance gate on `this` and a `location_check`
    /// dimension gate both read the captured place. Without a place the
    /// entity gate fails closed (vanilla has no entity to test) while the
    /// location gate keeps this engine's no-place answer.
    #[test]
    fn advancement_target_and_place_gate_entity_and_location_conditions() {
        use horizon_world::loot::{LootData, LootLevel, LootPlace, with_native_loot_place};
        let root =
            std::env::temp_dir().join(format!("items-advancement-target-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        std::fs::write(root.join("items.json"), "{}").unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let data = LootData::load(&root, &PackOverlay::NONE, &defaults).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        let matcher =
            |p: &Value, e: &horizon_world::loot::LootEntity| data.entity_matches(p, Some(e));
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:test/advancement".into(),
                json!({"pools":[
                    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond",
                        "condition":{"type":"minecraft:entity_properties","entity":"this","predicate":{
                            "minecraft:distance":{"absolute":{"max":1.0}}}}}]},
                    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:iron_ingot",
                        "condition":{"type":"minecraft:location_check","predicate":{
                            "dimension":"minecraft:overworld"}}}]}
                ]}),
            )]
            .into_iter()
            .collect(),
        );
        let mut player = horizon_world::loot::LootEntity::new("minecraft:player");
        player.position = Some([0.5, 64.0, 0.5]);
        let place = |origin: [f64; 3]| LootPlace {
            origin: Some(origin),
            level: Some(LootLevel {
                dimension: "minecraft:overworld".to_owned(),
                ..LootLevel::default()
            }),
            ..LootPlace::default()
        };
        let roll = |place: Option<LootPlace>| {
            let mut random = LegacyRandom::new(35);
            match place {
                Some(place) => with_native_loot_place(place, || {
                    items.loot_table_with_target(
                        "minecraft:test/advancement",
                        false,
                        None,
                        &player,
                        &matcher,
                        &mut random,
                    )
                }),
                None => items.loot_table_with_target(
                    "minecraft:test/advancement",
                    false,
                    None,
                    &player,
                    &matcher,
                    &mut random,
                ),
            }
            .iter()
            .map(|s| s.item.to_string())
            .collect::<Vec<_>>()
        };
        assert_eq!(
            roll(Some(place([0.5, 64.0, 0.5]))),
            ["minecraft:diamond", "minecraft:iron_ingot"]
        );
        assert_eq!(
            roll(Some(place([10.5, 64.0, 0.5]))),
            ["minecraft:iron_ingot"]
        );
        assert_eq!(roll(None), ["minecraft:iron_ingot"]);
    }

    /// An advancement reward roll now carries the player's place, so its
    /// `location_check` biomes and structures `#tag`s must resolve against
    /// that place (`LocationPredicate.biomes` / `.structures`): a tag the
    /// player is a member of passes, a literal id still passes, and both
    /// fail outside the tag. Before the place was captured these passed
    /// vacuously through the no-place answer.
    #[test]
    fn advancement_reward_biome_and_structure_tags_match_the_place() {
        use horizon_world::loot::{LootLevel, LootPlace, LootStructure, with_native_loot_place};
        let mut items = Items::for_tests(HashMap::new());
        items.biome_tag_order = [(
            "minecraft:is_jungle".to_owned(),
            vec!["minecraft:jungle".to_owned()],
        )]
        .into_iter()
        .collect();
        items.structure_tag_order = [(
            "minecraft:villages".to_owned(),
            vec!["minecraft:village_plains".to_owned()],
        )]
        .into_iter()
        .collect();
        let entry = |name: &str, predicate: Value| {
            json!({"type": "minecraft:item", "name": name,
                "condition": {"type": "minecraft:location_check", "predicate": predicate}})
        };
        items.loot = Arc::new(
            [(
                "minecraft:test/advancement-biome".into(),
                json!({"pools":[
                    {"rolls":1,"entries":[entry("minecraft:diamond",
                        json!({"biomes": "#minecraft:is_jungle"}))]},
                    {"rolls":1,"entries":[entry("minecraft:emerald",
                        json!({"biomes": "minecraft:jungle"}))]},
                    {"rolls":1,"entries":[entry("minecraft:iron_ingot",
                        json!({"structures": "#minecraft:villages"}))]}
                ]}),
            )]
            .into_iter()
            .collect(),
        );
        let player = horizon_world::loot::LootEntity::new("minecraft:player");
        let matcher = |_p: &Value, _e: &horizon_world::loot::LootEntity| true;
        let place = |biome: &str, structures: Vec<LootStructure>| LootPlace {
            origin: Some([0.5, 64.0, 0.5]),
            level: Some(LootLevel {
                dimension: "minecraft:overworld".to_owned(),
                ..LootLevel::default()
            }),
            biome: Some(biome.to_owned()),
            structures: Some(structures),
            ..LootPlace::default()
        };
        let roll = |place: LootPlace| {
            let mut random = LegacyRandom::new(35);
            with_native_loot_place(place, || {
                items.loot_table_with_target(
                    "minecraft:test/advancement-biome",
                    false,
                    None,
                    &player,
                    &matcher,
                    &mut random,
                )
            })
            .iter()
            .map(|s| s.item.to_string())
            .collect::<Vec<_>>()
        };
        assert_eq!(
            roll(place(
                "minecraft:jungle",
                vec![LootStructure {
                    name: "minecraft:village_plains".to_owned(),
                    piece: true,
                }],
            )),
            [
                "minecraft:diamond",
                "minecraft:emerald",
                "minecraft:iron_ingot"
            ]
        );
        assert_eq!(
            roll(place("minecraft:desert", vec![])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn location_context_preserves_unaffected_rolls_and_rng_continuation() {
        let registry = BlockRegistry::from_facts_json(&br#"{"defaults":{"minecraft:stone":0},"states":[["stone",false,false,"","minecraft:stone"]]}"#[..]).unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new([("minecraft:blocks/stone".into(), json!({"pools":[{
            "rolls":{"type":"minecraft:uniform","min":1,"max":3},
            "condition":{"type":"minecraft:match_tool","predicate":{"items":"minecraft:stick"}},
            "entries":[{"type":"minecraft:item","name":"minecraft:diamond","weight":1},
                       {"type":"minecraft:item","name":"minecraft:emerald","weight":3}],
            "modifier":[{"type":"minecraft:set_count","count":{"type":"minecraft:uniform","min":1,"max":4}}]
        }]}))].into_iter().collect());
        let unused = |_: &Value| -> Option<bool> {
            panic!("unaffected conditions must not invoke location reader")
        };
        for seed in [0, 1, 79, i64::MAX] {
            for held in [None, Some(ItemStack::new("minecraft:stick", 1))] {
                let mut old = LegacyRandom::new(seed);
                let mut contextual = old.clone();
                assert_eq!(
                    items.block_drops(
                        &registry,
                        BlockStateId(0),
                        BlockLootRoll {
                            held: held.as_ref(),
                            ..Default::default()
                        },
                        &mut old,
                        None
                    ),
                    items.block_drops(
                        &registry,
                        BlockStateId(0),
                        BlockLootRoll {
                            held: held.as_ref(),
                            location: Some(&unused),
                            ..Default::default()
                        },
                        &mut contextual,
                        None,
                    )
                );
                assert_eq!(old.next_long(), contextual.next_long());
                assert_eq!(old.next_int_bound(137), contextual.next_int_bound(137));
            }
        }
    }

    #[test]
    fn location_context_keeps_unbound_and_unsupported_legacy_behavior() {
        let items = Items::for_tests(HashMap::new());
        let properties = horizon_world::chunk::BlockProperties::new();
        let condition = json!({"type":"minecraft:location_check","predicate":{"block":{"blocks":"minecraft:stone"}}});
        let table = json!({"pools":[{"rolls":1,"condition":condition,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]}]});
        let unbound = ctx(&items, None, &properties, "minecraft:stone");
        assert_eq!(
            unbound.evaluate(&table, &mut LegacyRandom::new(79)).len(),
            1
        );
        for value in [Some(false), Some(true), None] {
            let reader = |_: &Value| value;
            let bound = LootContext {
                location: Some(&reader),
                ..ctx(&items, None, &properties, "minecraft:stone")
            };
            assert_eq!(
                bound.evaluate(&table, &mut LegacyRandom::new(79)).len(),
                usize::from(value.unwrap_or(true))
            );
        }
    }

    /// `BlockPredicate.matchesBlockEntity`: an empty component matcher never
    /// requires a block entity, but a nonempty matcher does.
    #[test]
    fn match_block_empty_components_need_no_block_entity() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        assert!(items.matches_block_state(
            &json!({"blocks":"minecraft:stone","components":{}}),
            "minecraft:stone",
            &props,
        ));
        assert!(!items.matches_block_state(
            &json!({"blocks":"minecraft:chest","components":{}}),
            "minecraft:stone",
            &props,
        ));
        assert!(!items.matches_block_state(
            &json!({"blocks":"minecraft:stone","components":{"minecraft:custom_name":"Loot"}}),
            "minecraft:stone",
            &props,
        ));
    }

    /// `BlockPredicate.components`: every listed component must equal the
    /// block entity's collected value exactly; a different value, or one the
    /// entity does not carry, does not match.
    #[test]
    fn match_block_reads_the_block_entity_components() {
        use horizon_world::loot::{LootPlace, with_native_loot_place};
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let collected = || {
            horizon_core::nbt::parse_snbt(
                r#"{"minecraft:container":[{slot:4,item:{id:"minecraft:stone",count:5}}],"minecraft:custom_name":"Loot"}"#,
            )
            .unwrap()
            .0
        };
        let matched = |predicate: Value| {
            let place = LootPlace {
                block_entity_components: Some(collected()),
                ..LootPlace::default()
            };
            with_native_loot_place(place, || {
                items.matches_block_state(&predicate, "minecraft:chest", &props)
            })
        };
        assert!(
            matched(json!({"blocks":"minecraft:chest","components":{
                "minecraft:container":[{"slot":4,"item":{"id":"minecraft:stone","count":5}}],
                "minecraft:custom_name":"Loot"}})),
            "the collected component values match"
        );
        assert!(
            !matched(json!({"blocks":"minecraft:chest","components":{
                "minecraft:container":[{"slot":4,"item":{"id":"minecraft:stone","count":6}}]}})),
            "a different component value does not"
        );
        assert!(
            !matched(json!({"blocks":"minecraft:chest","components":{
                "minecraft:custom_data":{"k":1}}})),
            "a component the entity does not carry does not"
        );
        assert!(
            !matched(json!({"blocks":"minecraft:chest","components":{
                "minecraft:custom_data":"{} trailing"}})),
            "invalid SNBT does not match a missing component"
        );
    }

    /// `BlockPredicate.components`: a JSON `custom_data` value and the same
    /// value as SNBT decode compatibly, so a whole JSON number matches saved
    /// `1b`; the JSON whole number also keeps its old `Int` match. Every
    /// other value stays exact.
    #[test]
    fn match_block_custom_data_json_and_snbt_decode_alike() {
        use horizon_world::loot::{LootPlace, with_native_loot_place};
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let matched = |collected: &str, custom_data: Value| {
            let place = LootPlace {
                block_entity_components: Some(horizon_core::nbt::parse_snbt(collected).unwrap().0),
                ..LootPlace::default()
            };
            with_native_loot_place(place, || {
                items.matches_block_state(
                    &json!({"blocks":"minecraft:chest","components":{
                        "minecraft:custom_data":custom_data}}),
                    "minecraft:chest",
                    &props,
                )
            })
        };
        let byte = r#"{"minecraft:custom_data":{k:1b}}"#;
        let int = r#"{"minecraft:custom_data":{k:5}}"#;
        assert!(
            matched(byte, json!({"k":1})),
            "JSON 1 matches saved Byte(1)"
        );
        assert!(matched(byte, json!("{k:1b}")), "SNBT 1b still matches");
        assert!(
            matched(int, json!({"k":5})),
            "JSON 5 keeps matching saved Int(5)"
        );
        assert!(matched(int, json!("{k:5}")), "SNBT 5 matches saved Int(5)");
        assert!(
            !matched(byte, json!({"k":2})),
            "a different JSON value does not"
        );
        assert!(
            !matched(byte, json!("{k:2b}")),
            "a different SNBT value does not"
        );
    }

    /// A block's drops read the `LootPlace` the game captured around the roll
    /// (`block_loot_at`'s `with_native_loot_place`): a `location_check` the
    /// place answers holds, one it cannot answer fails, and a roll with no
    /// captured place keeps the engine's historical answer of true.
    #[test]
    fn block_drops_read_the_captured_place_for_location_check() {
        use horizon_world::loot::{LootBlockState, LootPlace, with_native_loot_place};
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:stone":0,"minecraft:dirt":1},"states":[["stone",false,false,"","minecraft:stone"],["dirt",false,false,"","minecraft:dirt"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:blocks/stone".into(),
                json!({"pools":[{"rolls":1,
                    "condition":{"type":"minecraft:location_check","predicate":{"block":{"blocks":"minecraft:stone"}}},
                    "entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]}]}),
            )]
            .into_iter()
            .collect(),
        );
        let place = |name: &str| LootPlace {
            origin: Some([0.5, 64.0, 0.5]),
            block: Some(LootBlockState {
                name: name.to_owned(),
                properties: horizon_world::chunk::BlockProperties::new(),
            }),
            ..LootPlace::default()
        };
        let drops = |place: Option<LootPlace>| {
            let mut random = LegacyRandom::new(1);
            match place {
                Some(place) => with_native_loot_place(place, || {
                    items.block_drops(
                        &registry,
                        BlockStateId(0),
                        BlockLootRoll::default(),
                        &mut random,
                        None,
                    )
                }),
                None => items.block_drops(
                    &registry,
                    BlockStateId(0),
                    BlockLootRoll::default(),
                    &mut random,
                    None,
                ),
            }
        };
        assert_eq!(drops(Some(place("minecraft:stone"))).len(), 1);
        assert!(
            drops(Some(place("minecraft:dirt"))).is_empty(),
            "a mismatched block fails"
        );
        assert_eq!(
            drops(None).len(),
            1,
            "an unbound roll keeps the legacy answer"
        );
    }

    /// `BlockLootSubProvider.createDoublePlantWithSeedDrops`: each pool of
    /// `tall_grass` is gated by a `location_check` for the other half, one
    /// block up or down. The captured place holds the broken half's origin
    /// only, so those checks keep the engine's answer of true: the plant
    /// still drops when it is broken, with the origin's facts captured.
    #[test]
    fn a_double_plants_offset_location_checks_still_hold_with_a_captured_place() {
        use horizon_world::loot::{LootBlockState, LootPlace, with_native_loot_place};
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:tall_grass":0},"states":[["tall_grass",false,false,"","minecraft:tall_grass"]]}"#[..],
        )
        .unwrap();
        let other_half = |half: &str, offset_y: i64| {
            json!({"type":"minecraft:location_check","offsetY":offset_y,
                "predicate":{"block":{"blocks":"minecraft:tall_grass","state":{"half":half}}}})
        };
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:blocks/tall_grass".into(),
                json!({"pools":[
                    {"rolls":1,"conditions":[other_half("upper", 1)],
                     "entries":[{"type":"minecraft:item","name":"minecraft:wheat_seeds"}]},
                    {"rolls":1,"conditions":[other_half("lower", -1)],
                     "entries":[{"type":"minecraft:item","name":"minecraft:wheat_seeds"}]},
                ]}),
            )]
            .into_iter()
            .collect(),
        );
        let mut properties = horizon_world::chunk::BlockProperties::new();
        properties.insert("half".to_owned(), "lower".to_owned());
        let place = LootPlace {
            origin: Some([0.5, 64.0, 0.5]),
            block: Some(LootBlockState {
                name: "minecraft:tall_grass".to_owned(),
                properties,
            }),
            ..LootPlace::default()
        };
        let mut random = LegacyRandom::new(1);
        let drops = with_native_loot_place(place, || {
            items.block_drops(
                &registry,
                BlockStateId(0),
                BlockLootRoll::default(),
                &mut random,
                None,
            )
        });
        assert_eq!(drops.len(), 2, "both pools hold, one per half");
    }

    fn ctx<'a>(
        items: &'a Items,
        held: Option<&'a ItemStack>,
        props: &'a horizon_world::chunk::BlockProperties,
        block: &'a str,
    ) -> LootContext<'a, LegacyRandom> {
        LootContext {
            query: horizon_world::loot::query::current_query(),
            items,
            block,
            properties: props,
            held,
            killed_by_player: block.is_empty(),
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        }
    }

    /// A mod's kind nobody claims fails; a reference by name isn't a kind,
    /// and fails too.
    #[test]
    fn an_unclaimed_condition_of_a_mods_kind_fails() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let table = |condition: Value| {
            json!({"pools":[{"rolls":1,"entries":[
                {"type":"minecraft:item","name":"minecraft:stone","condition":condition}]}]})
        };
        let mut random = LegacyRandom::new(7);
        let mut drops = |condition: Value, block: &str| {
            ctx(&items, None, &props, block)
                .evaluate(&table(condition), &mut random)
                .len()
        };
        assert_eq!(drops(json!({"type":"mymod:always"}), "minecraft:stone"), 0);
        assert_eq!(drops(json!({"type":"mymod:always"}), ""), 0);
        assert_eq!(drops(json!("mymod:always"), "minecraft:stone"), 0);
        assert_eq!(drops(Value::Null, "minecraft:stone"), 1);
    }

    /// A mod's function kind changes the stack the items engine drops: what
    /// the hook leaves in the stack comes back (item, count, a component),
    /// through the conversion the block-drop path uses.
    #[test]
    fn a_mod_function_changes_the_stack_the_items_engine_drops() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let mut random = LegacyRandom::new(7);
        let block = ctx(&items, None, &props, "minecraft:stone");
        let native = block.native_loot_context(&mut random);
        let mut stack = ItemStack::new("minecraft:stone", 1);
        mod_function(
            "mymod:seven",
            &json!({"type": "mymod:seven"}),
            &native,
            &mut stack,
            |_, _, _, loot| {
                loot.item = "minecraft:diamond".to_owned();
                loot.count = 7;
                loot.components.push((
                    "minecraft:custom_data".to_owned(),
                    Some(
                        horizon_core::json_nbt::json_to_tag(&json!({"machine": "furnace"}))
                            .unwrap(),
                    ),
                ));
            },
        );
        assert_eq!(&*stack.item, "minecraft:diamond");
        assert_eq!(stack.count, 7);
        assert_eq!(
            stack.data().and_then(|d| d.other("minecraft:custom_data")),
            Some(&horizon_client_core::scoreboard::json_to_tag(
                &json!({"machine": "furnace"})
            ))
        );
    }

    #[test]
    fn loot_patches_keep_nbt_types_removals_and_order() {
        use horizon_core::nbt::Tag;
        let mut stack = ItemStack::new("minecraft:stone", 1);
        stack
            .data_mut()
            .set_other("test:array", Some(Tag::ByteArray(vec![7])));
        stack.data_mut().set_other("test:byte", Some(Tag::Byte(7)));
        let before = loot_of(&stack);
        assert!(
            before
                .components
                .contains(&("test:array".into(), Some(Tag::ByteArray(vec![7]))))
        );
        assert!(
            before
                .components
                .contains(&("test:byte".into(), Some(Tag::Byte(7))))
        );
        let mut after = before.clone();
        after.components.extend([
            ("test:array".into(), Some(Tag::List(vec![Tag::Int(7)]))),
            ("test:array".into(), None),
            ("test:array".into(), Some(Tag::ByteArray(vec![7]))),
            ("test:byte".into(), None),
        ]);
        apply_loot(&before, &after, &mut stack);
        assert_eq!(
            stack.data().unwrap().other("test:array"),
            Some(&Tag::ByteArray(vec![7]))
        );
        assert_eq!(stack.data().unwrap().other("test:byte"), None);
    }

    #[test]
    fn loot_trim_patch_decodes_materializes_captures_and_removes() {
        use horizon_core::nbt::Tag;
        let mut stack = ItemStack::new("minecraft:iron_chestplate", 1);
        let before = loot_of(&stack);
        let mut after = before.clone();
        let trim = horizon_core::json_nbt::json_to_tag(
            &json!({"material": "minecraft:gold", "pattern": "minecraft:sentry"}),
        )
        .unwrap();
        after.components.push(("minecraft:trim".into(), Some(trim)));
        apply_loot(&before, &after, &mut stack);
        assert_eq!(
            stack.data().unwrap().trim.as_ref().cloned(),
            Some((
                crate::item_data::trim::Holder::Named("minecraft:gold".into()),
                crate::item_data::trim::Holder::Named("minecraft:sentry".into())
            ))
        );
        let captured = loot_of(&stack);
        assert_eq!(
            captured.components,
            vec![(
                "minecraft:trim".into(),
                Some(Tag::Compound(
                    [
                        ("material".into(), Tag::String("minecraft:gold".into())),
                        ("pattern".into(), Tag::String("minecraft:sentry".into())),
                    ]
                    .into()
                ))
            )]
        );
        let mut removed = captured.clone();
        removed.components.push(("minecraft:trim".into(), None));
        apply_loot(&captured, &removed, &mut stack);
        assert!(stack.data().is_none_or(|data| data.trim.is_none()));
    }

    #[test]
    fn an_unrelated_loot_patch_does_not_restore_a_captured_name() {
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack
            .data_mut()
            .set_loot_name("minecraft:custom_name", &json!("Old"));
        let before = loot_of(&stack);
        let mut after = before.clone();
        after
            .names
            .push(("minecraft:custom_name".into(), json!("New")));
        after
            .components
            .push(("test:byte".into(), Some(horizon_core::nbt::Tag::Byte(7))));
        apply_loot(&before, &after, &mut stack);
        assert_eq!(
            stack.data().unwrap().custom_name,
            Some(horizon_core::nbt::Tag::String("New".into()))
        );
    }

    /// A function that leaves the stack alone keeps its own form: the round
    /// trip through the loot engine's stack changes nothing.
    #[test]
    fn a_mod_function_that_changes_nothing_keeps_the_stacks_form() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let mut random = LegacyRandom::new(7);
        let block = ctx(&items, None, &props, "minecraft:stone");
        let native = block.native_loot_context(&mut random);
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.enchant("minecraft:sharpness", 3);
        stack
            .data_mut()
            .set_loot_name("minecraft:custom_name", &json!("Excalibur"));
        let before = stack.clone();
        mod_function(
            "mymod:nothing",
            &json!({"type": "mymod:nothing"}),
            &native,
            &mut stack,
            |_, _, _, _| {},
        );
        assert_eq!(stack, before);
    }

    /// The items engine reaches the function hook: a pool whose function kind
    /// is a mod's draws the hook's one `next_long` where a vanilla pool draws
    /// none. The hook is unclaimed here, so the drop keeps its count.
    #[test]
    fn a_mod_function_kind_reaches_the_items_engines_roll() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let vanilla = json!({"pools":[{"rolls":1,"entries":[
            {"type":"minecraft:item","name":"minecraft:stone"}]}]});
        let modded = json!({"pools":[{"rolls":1,"entries":[
            {"type":"minecraft:item","name":"minecraft:stone"}],
            "modifier":[{"type":"mymod:duplicate","factor":2}]}]});
        let mut a = LegacyRandom::new(100);
        let mut b = LegacyRandom::new(100);
        let _ = ctx(&items, None, &props, "minecraft:stone").evaluate(&vanilla, &mut a);
        let expected: Vec<i64> = (0..5).map(|_| b.next_long()).collect();
        let got: Vec<i64> = (0..5).map(|_| a.next_long()).collect();
        assert_eq!(got, expected, "a vanilla table shifted the random");

        let mut c = LegacyRandom::new(100);
        let mut d = LegacyRandom::new(100);
        let drops = ctx(&items, None, &props, "minecraft:stone").evaluate(&modded, &mut c);
        let _ = d.next_long(); // the hook's seed
        let expected: Vec<i64> = (0..5).map(|_| d.next_long()).collect();
        let got: Vec<i64> = (0..5).map(|_| c.next_long()).collect();
        assert_eq!(got, expected, "the mod function did not draw its seed");
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].count, 1);
    }

    #[test]
    fn fortune_silk_touch_and_looting() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let mut pick = ItemStack::new("minecraft:diamond_pickaxe", 1);
        pick.enchant("minecraft:fortune", 3);
        let ore = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:alternatives","children":[
            {"type":"minecraft:item","condition":"minecraft:tool/can_silk_touch","name":"minecraft:diamond_ore"},
            {"type":"minecraft:item","name":"minecraft:diamond","modifier":[{"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:ore_drops"}]}]}]}]});
        let mut random = LegacyRandom::new(7);
        let n = 20000;
        let total: u32 = (0..n)
            .map(|_| {
                ctx(&items, Some(&pick), &props, "minecraft:diamond_ore")
                    .evaluate(&ore, &mut random)
                    .iter()
                    .map(|s| s.count)
                    .sum::<u32>()
            })
            .sum();
        // Fortune III ore drops average (1 + 1 + 2 + 3 + 4) / 5 = 2.2 diamonds.
        let mean = f64::from(total) / f64::from(n);
        assert!((mean - 2.2).abs() < 0.05, "{mean}");
        let mut silk = ItemStack::new("minecraft:diamond_pickaxe", 1);
        silk.enchant("minecraft:silk_touch", 1);
        let drops =
            ctx(&items, Some(&silk), &props, "minecraft:diamond_ore").evaluate(&ore, &mut random);
        assert_eq!(&*drops[0].item, "minecraft:diamond_ore");
        let plain = ItemStack::new("minecraft:diamond_pickaxe", 1);
        let drops =
            ctx(&items, Some(&plain), &props, "minecraft:diamond_ore").evaluate(&ore, &mut random);
        assert_eq!((&*drops[0].item, drops[0].count), ("minecraft:diamond", 1));
        // Looting III adds level x uniform(0, 1) on player kills.
        let flesh = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:rotten_flesh","modifier":[
            {"type":"minecraft:set_count","count":{"type":"minecraft:uniform","min":0.0,"max":2.0}},
            {"type":"minecraft:enchanted_count_increase","count":{"type":"minecraft:uniform","min":0.0,"max":1.0},"enchantment":"minecraft:looting"}]}]}]});
        let mut sword = ItemStack::new("minecraft:iron_sword", 1);
        sword.enchant("minecraft:looting", 3);
        let looted: u32 = (0..n)
            .map(|_| {
                ctx(&items, Some(&sword), &props, "")
                    .evaluate(&flesh, &mut random)
                    .iter()
                    .map(|s| s.count)
                    .sum::<u32>()
            })
            .sum();
        let base: u32 = (0..n)
            .map(|_| {
                ctx(&items, None, &props, "")
                    .evaluate(&flesh, &mut random)
                    .iter()
                    .map(|s| s.count)
                    .sum::<u32>()
            })
            .sum();
        assert!(f64::from(looted) / f64::from(n) > f64::from(base) / f64::from(n) + 1.0);
        // Table bonus uses the chance for the tool's level.
        let leaves = json!({"pools":[{"rolls":1,"conditions":[{"type":"minecraft:table_bonus","enchantment":"minecraft:fortune","chances":[0.0,0.0,0.0,1.0]}],"entries":[{"type":"minecraft:item","name":"minecraft:apple"}]}]});
        assert_eq!(
            ctx(&items, Some(&pick), &props, "minecraft:oak_leaves")
                .evaluate(&leaves, &mut random)
                .len(),
            1
        );
        assert!(
            ctx(&items, Some(&plain), &props, "minecraft:oak_leaves")
                .evaluate(&leaves, &mut random)
                .is_empty()
        );
    }

    #[test]
    fn set_potion_gives_the_potion_its_contents() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:splash_potion",
            "modifier":{"type":"minecraft:set_potion","id":"minecraft:fire_resistance"}}]}]});
        let drops = ctx(&items, None, &props, "").evaluate(&table, &mut LegacyRandom::new(1));
        assert_eq!(drops.len(), 1);
        assert_eq!(&*drops[0].item, "minecraft:splash_potion");
        assert_eq!(drops[0].potion(), Some("minecraft:fire_resistance"));
    }

    /// What `levels` answers is what `/loot ... kill`'s two readers use, with
    /// no player at all; a level left alone rolls as if nobody were asked.
    #[test]
    fn the_answered_level_drives_a_kills_count_and_chance() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let reads = std::cell::RefCell::new(Vec::new());
        let levels = |_: &mut LegacyRandom, id: &str, level: u32| {
            reads.borrow_mut().push((id.to_owned(), level));
            3
        };
        let answered = LootContext {
            killed_by_player: false,
            entity_levels: Some(&levels),
            ..ctx(&items, None, &props, "")
        };
        let count = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:bone","modifier":[{"type":"minecraft:enchanted_count_increase","count":2.0,"enchantment":"minecraft:looting"}]}]}]});
        let got = answered.evaluate(&count, &mut LegacyRandom::new(7));
        assert_eq!(got[0].count, 7);
        let chance = json!({"pools":[{"rolls":1,"conditions":[{"type":"minecraft:random_chance_with_enchanted_bonus","enchantment":"minecraft:looting","unenchanted_chance":0.0,"enchanted_chance":1.0}],"entries":[{"type":"minecraft:item","name":"minecraft:bone"}]}]});
        assert_eq!(
            answered.evaluate(&chance, &mut LegacyRandom::new(7)).len(),
            1
        );
        let looting = ("minecraft:looting".to_owned(), 0);
        assert_eq!(*reads.borrow(), [looting.clone(), looting]);

        let mut sword = ItemStack::new("minecraft:iron_sword", 1);
        sword.enchant("minecraft:looting", 2);
        let same = |_: &mut LegacyRandom, _: &str, level: u32| level;
        let table = json!({"pools":[{"rolls":1,"conditions":[{"type":"minecraft:random_chance_with_enchanted_bonus","enchantment":"minecraft:looting","unenchanted_chance":0.5,"enchanted_chance":0.5}],"entries":[{"type":"minecraft:item","name":"minecraft:bone","modifier":[{"type":"minecraft:enchanted_count_increase","count":{"type":"minecraft:uniform","min":0.0,"max":3.0},"enchantment":"minecraft:looting"}]}]}]});
        for seed in 0..16 {
            let (mut plain, mut asked) = (LegacyRandom::new(seed), LegacyRandom::new(seed));
            let expected = ctx(&items, Some(&sword), &props, "").evaluate(&table, &mut plain);
            let got = LootContext {
                entity_levels: Some(&same),
                ..ctx(&items, Some(&sword), &props, "")
            }
            .evaluate(&table, &mut asked);
            assert_eq!(
                got.iter().map(|s| s.count).collect::<Vec<_>>(),
                expected.iter().map(|s| s.count).collect::<Vec<_>>()
            );
            assert_eq!(asked.next_long(), plain.next_long());
        }
    }

    /// A draw the answer makes on the roll's random is a draw of the roll.
    #[test]
    fn a_kills_answer_draws_on_the_rolls_own_random() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let drawing = |random: &mut LegacyRandom, _: &str, level: u32| {
            random.next_int();
            level
        };
        let context = LootContext {
            entity_levels: Some(&drawing),
            ..ctx(&items, None, &props, "")
        };
        let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:bone","modifier":[{"type":"minecraft:enchanted_count_increase","count":1.0,"enchantment":"minecraft:looting"}]}]}]});
        let mut random = LegacyRandom::new(7);
        context.evaluate(&table, &mut random);
        let mut expected = LegacyRandom::new(7);
        expected.next_int();
        assert_eq!(random.next_long(), expected.next_long());
    }

    /// A mod may answer any level, and it counts as `MAX_LOOT_LEVEL`.
    #[test]
    fn a_kills_largest_level_counts_as_the_most_a_table_reads() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let huge = |_: &mut LegacyRandom, _: &str, _: u32| u32::MAX;
        let context = LootContext {
            entity_levels: Some(&huge),
            ..ctx(&items, None, &props, "")
        };
        let count = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:bone","modifier":[{"type":"minecraft:enchanted_count_increase","count":2.0,"enchantment":"minecraft:looting"}]}]}]});
        let got = context.evaluate(&count, &mut LegacyRandom::new(7));
        assert_eq!(got[0].count, 1 + 2 * MAX_LOOT_LEVEL as u32);
        let squared = json!({"pools":[{"rolls":1,"conditions":[{"type":"minecraft:random_chance_with_enchanted_bonus","enchantment":"minecraft:looting","unenchanted_chance":0.0,"enchanted_chance":{"type":"minecraft:levels_squared","added":0.0}}],"entries":[{"type":"minecraft:item","name":"minecraft:bone"}]}]});
        assert_eq!(
            context.evaluate(&squared, &mut LegacyRandom::new(7)).len(),
            1
        );
    }

    #[test]
    fn unrelated_entity_reader_does_not_ask_the_block_listener() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let reads = std::cell::Cell::new(0);
        let levels = |_: &str, _: u32| {
            reads.set(reads.get() + 1);
            3
        };
        let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:bone","modifier":[{"type":"minecraft:enchanted_count_increase","enchantment":"minecraft:looting","count":2.0}]}]}]});
        let drops = items.roll_block_table(
            &table,
            "minecraft:stone",
            &props,
            BlockLootRoll {
                levels: Some(&levels),
                ..Default::default()
            },
            &mut LegacyRandom::new(7),
        );
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].count, 1);
        assert_eq!(reads.get(), 0);
    }

    #[test]
    fn unrelated_block_reader_does_not_ask_the_entity_listener() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let reads = std::cell::Cell::new(0);
        let levels = |_: &mut LegacyRandom, _: &str, _: u32| {
            reads.set(reads.get() + 1);
            3
        };
        let context = LootContext {
            entity_levels: Some(&levels),
            ..ctx(&items, None, &props, "")
        };
        let table = json!({"pools":[{"rolls":1,"conditions":[{"type":"minecraft:table_bonus","enchantment":"minecraft:fortune","chances":[0.0,0.0,0.0,1.0]}],"entries":[{"type":"minecraft:item","name":"minecraft:bone"}]}]});
        let mut random = LegacyRandom::new(7);
        assert!(context.evaluate(&table, &mut random).is_empty());
        assert_eq!(reads.get(), 0);
        let mut expected = LegacyRandom::new(7);
        expected.next_float();
        assert_eq!(random.next_long(), expected.next_long());
    }

    /// The game's answer is the level a block table's count and condition
    /// use; the tool keeps its own, and the table's draws stay the formula's.
    #[test]
    fn a_game_level_replaces_the_tools_in_a_block_table() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let mut pick = ItemStack::new("minecraft:iron_pickaxe", 1);
        pick.enchant("minecraft:fortune", 1);
        let reads = std::cell::RefCell::new(Vec::new());
        let levels = |_: &mut LegacyRandom, id: &str, level: u32| {
            reads.borrow_mut().push((id.to_owned(), level));
            3
        };
        let answered = |pick| LootContext {
            block_levels: Some(&levels),
            target: None,
            interact_target: None,
            interact_actor: None,
            ..ctx(&items, pick, &props, "minecraft:stone")
        };
        let count = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","modifier":[{"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:uniform_bonus_count","parameters":{"bonusMultiplier":2}}]}]}]});
        let mut random = LegacyRandom::new(7);
        let got = answered(Some(&pick)).evaluate(&count, &mut random);
        let mut expected = LegacyRandom::new(7);
        let bonus = expected.next_int_bound(7).unwrap() as u32;
        assert_eq!(got[0].count, 1 + bonus);
        assert_eq!(random.next_int(), expected.next_int());
        assert_eq!(*reads.borrow(), [("minecraft:fortune".to_owned(), 1)]);
        assert_eq!(pick.enchantment_level("minecraft:fortune"), 1);

        let chance = json!({"pools":[{"rolls":1,"conditions":[{"type":"minecraft:table_bonus","enchantment":"minecraft:fortune","chances":[0.0,0.0,0.0,1.0]}],"entries":[{"type":"minecraft:item","name":"minecraft:apple"}]}]});
        assert!(
            ctx(&items, None, &props, "minecraft:stone")
                .evaluate(&chance, &mut LegacyRandom::new(7))
                .is_empty()
        );
        let got = answered(None).evaluate(&chance, &mut LegacyRandom::new(7));
        assert_eq!(&*got[0].item, "minecraft:apple");
        assert_eq!(reads.borrow()[1], ("minecraft:fortune".to_owned(), 0));
    }

    /// A mod can answer any level, and it counts as `MAX_LOOT_LEVEL`: no
    /// formula overflows, and `binomial_with_bonus_count` draws once a level
    /// up to there, so its loop stays short.
    #[test]
    fn the_largest_level_counts_as_the_most_a_table_reads() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let levels = |_: &mut LegacyRandom, _: &str, _: u32| u32::MAX;
        let context = LootContext {
            block_levels: Some(&levels),
            target: None,
            interact_target: None,
            interact_actor: None,
            ..ctx(&items, None, &props, "minecraft:stone")
        };
        for bonus in [
            json!({"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:ore_drops"}),
            json!({"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:uniform_bonus_count","parameters":{"bonusMultiplier":2}}),
        ] {
            let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","modifier":[bonus, bonus, bonus]}]}]});
            for seed in 0..32 {
                let drops = context.evaluate(&table, &mut LegacyRandom::new(seed));
                assert!(drops.iter().all(|stack| stack.count <= i32::MAX as u32));
            }
        }
        let binomial = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:wheat_seeds","modifier":[{"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:binomial_with_bonus_count","parameters":{"extra":3,"probability":1.0}}]}]}]});
        let mut random = LegacyRandom::new(7);
        let drops = context.evaluate(&binomial, &mut random);
        assert_eq!(drops[0].count, 1 + MAX_LOOT_LEVEL as u32 + 3);
        let mut expected = LegacyRandom::new(7);
        for _ in 0..MAX_LOOT_LEVEL + 3 {
            expected.next_float();
        }
        assert_eq!(random.next_long(), expected.next_long());
    }

    /// Vanilla's levels stop at 255, below the bound: such a level reads and
    /// draws in full.
    #[test]
    fn the_largest_vanilla_level_is_read_in_full() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let mut pick = ItemStack::new("minecraft:iron_pickaxe", 1);
        pick.enchant("minecraft:fortune", 255);
        let binomial = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:wheat_seeds","modifier":[{"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:binomial_with_bonus_count","parameters":{"extra":3,"probability":1.0}}]}]}]});
        let context = ctx(&items, Some(&pick), &props, "minecraft:stone");
        let drops = context.evaluate(&binomial, &mut LegacyRandom::new(7));
        assert_eq!(drops[0].count, 1 + 255 + 3);
    }
    /// `/loot give` and every other table this engine rolls: set_name and
    /// set_components reach the stack, as they do in a chest's roll.
    #[test]
    fn set_name_and_set_components_reach_the_rolled_item() {
        let mut items = Items::for_tests(HashMap::new());
        // The apple's prototype carries `food`, as the prepared game's does:
        // a removal marker survives only for a component the prototype has.
        let (food, _) = horizon_core::nbt::parse_snbt(r#"{"minecraft:food":{}}"#).unwrap();
        let horizon_core::nbt::Tag::Compound(food) = food else {
            panic!("a prototype compound");
        };
        items.component_defaults = Arc::new(HashMap::from([("minecraft:apple".to_owned(), food)]));
        let props = horizon_world::chunk::BlockProperties::new();
        let effects = json!({"custom_effects":[{"id":"minecraft:absorption","duration":2400}]});
        let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:potion",
            "modifier":[
                {"type":"minecraft:set_components","components":{"minecraft:potion_contents":effects}},
                {"type":"minecraft:set_name","target":"minecraft:item_name","name":{"text":"Potion of 1-Up","italic":false}},
                {"type":"minecraft:set_name","target":":custom_name","name":"Lucky"},
                {"type":"minecraft:set_name"}]}]}]});
        let drops = ctx(&items, None, &props, "").evaluate(&table, &mut LegacyRandom::new(1));
        let saved = crate::item_data::encode_components(&drops[0]).expect("components");
        let saved = horizon_client_core::scoreboard::tag_to_json(&saved);
        assert_eq!(saved["minecraft:custom_name"], "Lucky");
        assert_eq!(saved["minecraft:item_name"]["text"], "Potion of 1-Up");
        let effect = &saved["minecraft:potion_contents"]["custom_effects"][0];
        assert_eq!(effect["id"], "minecraft:absorption");
        assert_eq!(effect["duration"], 2400);
        // The potion's effect is where drinking reads it, not only saved.
        assert_eq!(
            drops[0].custom_potion_effects(),
            [("minecraft:absorption".to_owned(), 2400, 0)]
        );
        // `!id` takes away a component the item has by default.
        let apple = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:apple",
            "modifier":{"type":"minecraft:set_components","components":{"!:food":{}}}}]}]});
        let drops = ctx(&items, None, &props, "").evaluate(&apple, &mut LegacyRandom::new(1));
        let saved = crate::item_data::encode_components(&drops[0]).expect("components");
        assert!(saved.get("!minecraft:food").is_some());
    }

    /// `match_tool` and a tag entry read the same id spellings as
    /// `item_in_tag`/`tag_members`: a bare `#axes` predicate and a
    /// bare held id match the qualified catalog, and the tag's
    /// members roll under their qualified ids.
    #[test]
    fn match_tool_and_tag_entry_take_bare_spellings() {
        let items = Items::for_tests(HashMap::from([(
            "minecraft:axes".to_owned(),
            HashSet::from(["minecraft:iron_axe".to_owned()]),
        )]));
        let props = horizon_world::chunk::BlockProperties::new();
        let held = ItemStack::new("iron_axe", 1);
        let table = json!({"pools":[{"rolls":1,"entries":[
            {"type":"minecraft:tag","items":"#axes","expand":true,
             "condition":{"type":"minecraft:match_tool",
                          "predicate":{"items":"#axes"}}}]}]});
        let drops = ctx(&items, Some(&held), &props, "")
            .evaluate(&table, &mut LegacyRandom::new(1));
        assert_eq!(drops.len(), 1);
        assert_eq!(&*drops[0].item, "minecraft:iron_axe");
        // A bare predicate id against a qualified held stack.
        let held = ItemStack::new("minecraft:iron_axe", 1);
        let table = json!({"pools":[{"rolls":1,"entries":[
            {"type":"minecraft:item","name":"minecraft:diamond",
             "condition":{"type":"minecraft:match_tool",
                          "predicate":{"items":"iron_axe"}}}]}]});
        let drops = ctx(&items, Some(&held), &props, "")
            .evaluate(&table, &mut LegacyRandom::new(1));
        assert_eq!(drops.len(), 1);
        assert_eq!(&*drops[0].item, "minecraft:diamond");
    }

    /// `match_tool`'s `minecraft:custom_data` predicate reads the
    /// held stack's own component compound (`held_custom_data`):
    /// a matching subset passes, a different value, a stack with
    /// no custom_data, and a non-compound custom_data all fail a
    /// non-empty pattern; an empty pattern passes even on a bare
    /// stack (vanilla's `{}`).
    #[test]
    fn match_tool_custom_data_reads_the_held_stack() {
        use horizon_core::nbt::Tag;
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let drops = |held: Option<&ItemStack>, pattern: Value| {
            let table = json!({"pools":[{"rolls":1,"entries":[
                {"type":"minecraft:item","name":"minecraft:diamond",
                 "condition":{"type":"minecraft:match_tool",
                              "predicate":{"items":"minecraft:stick",
                                           "predicates":{"minecraft:custom_data":pattern}}}}]}]});
            ctx(&items, held, &props, "")
                .evaluate(&table, &mut LegacyRandom::new(1))
                .len()
        };
        let mut held = ItemStack::new("minecraft:stick", 1);
        held.data_mut().set_other(
            "minecraft:custom_data",
            Some(Tag::compound([
                ("mark", Tag::Int(7)),
                ("nested", Tag::compound([("keep", Tag::Byte(1))])),
            ])),
        );
        // SNBT pattern, typed subset of the held compound.
        assert_eq!(drops(Some(&held), json!("{mark:7}")), 1);
        assert_eq!(drops(Some(&held), json!("{nested:{keep:1b}}")), 1);
        // A different value, and a key the stack does not carry.
        assert_eq!(drops(Some(&held), json!("{mark:8}")), 0);
        assert_eq!(drops(Some(&held), json!("{absent:7}")), 0);
        // No custom_data component at all.
        let bare = ItemStack::new("minecraft:stick", 1);
        assert_eq!(drops(Some(&bare), json!("{mark:7}")), 0);
        // A non-compound custom_data value is no compound to match.
        let mut wrong = ItemStack::new("minecraft:stick", 1);
        wrong
            .data_mut()
            .set_other("minecraft:custom_data", Some(Tag::String("mark".into())));
        assert_eq!(drops(Some(&wrong), json!("{mark:7}")), 0);
        // Empty pattern: vanilla matches `{}` even without a tool
        // custom_data (but the items predicate still needs the stick,
        // so this is the bare held stack, not no held stack).
        assert_eq!(drops(Some(&bare), json!("{}")), 1);
        assert_eq!(drops(Some(&held), json!("{}")), 1);
    }

    /// `SetComponentsFunction`/`applyComponentsAndValidate`: a patch that
    /// leaves the stack strict-invalid (here a count of 64 over a lowered
    /// max stack size of 16) reverts whole — the harmless companion entry
    /// in the same patch goes with it — while a patch that stays valid
    /// lands.
    #[test]
    fn a_strict_invalid_set_components_patch_reverts_whole() {
        let items = Items::for_tests(HashMap::new());
        let props = horizon_world::chunk::BlockProperties::new();
        let roll = |patch: serde_json::Value| {
            let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:ender_pearl",
                "modifier":[
                    {"type":"minecraft:set_count","count":64,"add":false},
                    {"type":"minecraft:set_components","components":patch}]}]}]});
            ctx(&items, None, &props, "")
                .evaluate(&table, &mut LegacyRandom::new(1))
                .into_iter()
                .next()
                .expect("one drop")
        };
        let reverted = roll(json!({
            "minecraft:max_stack_size": 16,
            "minecraft:custom_data": {"kept": 1},
        }));
        assert_eq!(
            (&*reverted.item, reverted.count),
            ("minecraft:ender_pearl", 64)
        );
        let saved = crate::item_data::encode_components(&reverted);
        assert!(saved.is_none(), "the whole patch reverted: {saved:?}");
        let kept = roll(json!({
            "minecraft:max_stack_size": 99,
            "minecraft:custom_data": {"kept": 1},
        }));
        let saved = crate::item_data::encode_components(&kept).expect("components");
        assert_eq!(
            saved
                .get("minecraft:custom_data")
                .and_then(|t| t.get("kept")),
            Some(&horizon_core::nbt::Tag::Int(1))
        );
    }

    /// `/loot give` and every other table this dispatcher rolls: the two
    /// enchantment functions (`EnchantWithLevelsFunction`,
    /// `EnchantRandomlyFunction`) put their enchantments on the stack.
    #[test]
    fn loot_enchant_functions_enchant_the_rolled_item() {
        let Some(items) = super::prepared_items() else {
            return;
        };
        let props = horizon_world::chunk::BlockProperties::new();
        let mut random = LegacyRandom::new(11);
        // A sword at levels 20..39 comes out enchanted, as in an End city.
        let levels = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item",
            "name":"minecraft:diamond_sword","modifier":[
            {"type":"minecraft:enchant_with_levels","levels":{"type":"minecraft:uniform","min":20.0,"max":39.0}}]}]}]});
        let mut enchanted = 0;
        for _ in 0..40 {
            let drops = ctx(&items, None, &props, "").evaluate(&levels, &mut random);
            if drops[0].enchantments().is_empty() {
                continue;
            }
            enchanted += 1;
            assert_eq!(&*drops[0].item, "minecraft:diamond_sword");
            // Levels stay within the enchantment's range.
            for (id, level) in drops[0].enchantments() {
                let max = items
                    .enchantments
                    .get(id)
                    .expect("a known enchantment")
                    .max_level;
                assert!((1..=max).contains(level), "{id} at {level}");
            }
        }
        assert!(
            enchanted > 30,
            "only {enchanted} of 40 rolls were enchanted"
        );
        // `enchant_randomly` on a book makes one enchanted book, its levels
        // stored; the pool is the enchantment tag it names.
        let book = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item",
            "name":"minecraft:book","modifier":[
            {"type":"minecraft:enchant_randomly","options":"#minecraft:on_random_loot"}]}]}]});
        let drops = ctx(&items, None, &props, "").evaluate(&book, &mut random);
        assert_eq!(&*drops[0].item, "minecraft:enchanted_book");
        assert_eq!(drops[0].count, 1);
        assert!(drops[0].enchantments().is_empty());
        let stored = drops[0].stored_enchantments();
        assert_eq!(stored.len(), 1, "{stored:?}");
        assert!(
            items
                .enchantments
                .in_tag("minecraft:on_random_loot", &stored[0].0)
        );
        // An item no enchantment accepts keeps none of them.
        let dirt = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item",
            "name":"minecraft:dirt","modifier":[
            {"type":"minecraft:enchant_with_levels","levels":{"type":"minecraft:constant","value":30.0}}]}]}]});
        let drops = ctx(&items, None, &props, "").evaluate(&dirt, &mut random);
        assert!(drops[0].enchantments().is_empty());
    }

    /// `Mth.nextInt(random, 1, max)` returns `1` without drawing when the
    /// enchantment has one level (`EnchantRandomlyFunction.enchantItem`), so
    /// the rolls after it must not shift. Vanilla with `LegacyRandom(11)`: a
    /// Mending book, then `set_count` uniform 1..64, is 46.
    #[test]
    fn a_single_level_enchantment_draws_no_level() {
        let Some(items) = super::prepared_items() else {
            return;
        };
        let props = horizon_world::chunk::BlockProperties::new();
        let table = json!({"pools":[{"rolls":1,"entries":[{"type":"minecraft:item",
            "name":"minecraft:book","modifier":[
            {"type":"minecraft:enchant_randomly","options":"minecraft:mending"},
            {"type":"minecraft:set_count","count":{"type":"minecraft:uniform","min":1.0,"max":64.0}}]}]}]});
        let drops = ctx(&items, None, &props, "").evaluate(&table, &mut LegacyRandom::new(11));
        assert_eq!(drops.len(), 1);
        assert_eq!(&*drops[0].item, "minecraft:enchanted_book");
        assert_eq!(
            drops[0].stored_enchantments(),
            [("minecraft:mending".to_owned().into(), 1)],
            "the book keeps its single-level enchantment"
        );
        // 46 is vanilla's count for this seed; an extra level draw gives 28.
        assert_eq!(drops[0].count, 46);
    }

    #[test]
    fn loot_evaluation_never_emits_positive_air_stacks() {
        let items = Items::for_tests(HashMap::new());
        let empty_with_pool_count = json!({
            "pools": [{
                "rolls": 1,
                "modifier": {"type": "minecraft:set_count", "count": 1},
                "entries": [{
                    "type": "minecraft:empty"
                }]
            }]
        });
        let air_item = json!({
            "pools": [{
                "rolls": 1,
                "entries": [{
                    "type": "minecraft:item",
                    "name": "minecraft:air"
                }]
            }]
        });
        let missing_name = json!({
            "pools": [{
                "rolls": 1,
                "entries": [{
                    "type": "minecraft:item"
                }]
            }]
        });
        let empty_name = json!({
            "pools": [{
                "rolls": 1,
                "entries": [{
                    "type": "minecraft:item",
                    "name": ""
                }]
            }]
        });
        for table in [
            &empty_with_pool_count,
            &air_item,
            &missing_name,
            &empty_name,
        ] {
            let drops =
                items.inline_loot_table_for_command(table, None, &mut LegacyRandom::new(1), false);
            assert!(drops.is_empty(), "expected no air drops, got {drops:?}");
        }
        for table in [&empty_with_pool_count, &missing_name, &empty_name] {
            let drops =
                items.inline_loot_table_for_command(table, None, &mut LegacyRandom::new(1), true);
            assert!(
                drops.is_empty(),
                "expected no emitted entries with keep_empty, got {drops:?}"
            );
        }
        // Explicit air entry with keep_empty=true normalises to count 0 so slots stay empty.
        let air_kept =
            items.inline_loot_table_for_command(&air_item, None, &mut LegacyRandom::new(1), true);
        assert_eq!(air_kept.len(), 1);
        assert_eq!(&*air_kept[0].item, "minecraft:air");
        assert_eq!(air_kept[0].count, 0);

        // Real item reduced to zero preserves its empty position before a later real item.
        let zero_then_diamond = json!({
            "pools": [
                {
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:iron_ingot",
                        "modifier": {"type": "minecraft:set_count", "count": 0}
                    }]
                },
                {
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:diamond"
                    }]
                }
            ]
        });
        let kept = items.inline_loot_table_for_command(
            &zero_then_diamond,
            None,
            &mut LegacyRandom::new(1),
            true,
        );
        assert_eq!(kept.len(), 2);
        assert_eq!((&*kept[0].item, kept[0].count), ("minecraft:iron_ingot", 0));
        assert_eq!((&*kept[1].item, kept[1].count), ("minecraft:diamond", 1));
    }

    /// `LimitCountFunction` clamps to its `IntRange` as ints: a
    /// negative min raises nothing (the raw `as u32` cast made the
    /// count `u32::MAX`), a negative max empties the stack, and a
    /// max past u32 caps nothing instead of wrapping to a small cap.
    #[test]
    fn limit_count_clamps_as_ints_not_wrapping_casts() {
        let items = Items::for_tests(HashMap::new());
        let roll = |limit: Value| {
            let table = json!({"pools":[{"rolls":1,"entries":[
                {"type":"minecraft:item","name":"minecraft:diamond",
                 "modifier":[
                    {"type":"minecraft:set_count","count":3},
                    {"type":"minecraft:limit_count","limit":limit}]}]}]});
            items
                .inline_loot_table(&table, &mut LegacyRandom::new(1))
                .iter()
                .map(|s| s.count)
                .collect::<Vec<_>>()
        };
        assert_eq!(roll(json!({"max": -1})), Vec::<u32>::new());
        assert_eq!(roll(json!({"max": 4_294_967_296_i64})), [3]);
        assert_eq!(roll(json!({"min": 5, "max": 2})), [2]);
        assert_eq!(roll(json!({"min": 5})), [5]);
        assert_eq!(roll(json!({"min": -5, "max": 10})), [3]);
        assert_eq!(roll(json!({"min": -1})), [3]);
    }

    /// A content root's remainders reach the mods' items; vanilla's stay its own.
    #[test]
    fn mod_items_take_their_crafting_remainders() {
        let root =
            std::env::temp_dir().join(format!("horizon-craft-remainders-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        let items = r#"{"minecraft:bowl": {}, "minecraft:milk_bucket": {}, "milk_bucket": {}, "stew": {}, "ruby:stew": {}}"#;
        fs::write(root.join("items.json"), items).unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let catalog = |root: &Path| Items::catalog(root, &PackOverlay::NONE, &defaults).unwrap();
        let remainder = |items: &Items, id: &str| items.items[id].crafting_remainder.clone();
        let vanilla = catalog(&root);
        assert_eq!(remainder(&vanilla, "ruby:stew"), None);
        fs::write(
            root.join(MOD_CRAFT_REMAINDERS),
            r#"{"ruby:stew": "minecraft:bowl", "minecraft:stew": "bowl"}"#,
        )
        .unwrap();
        let modded = catalog(&root);
        assert_eq!(
            remainder(&modded, "ruby:stew").as_deref(),
            Some("minecraft:bowl")
        );
        assert_eq!(
            remainder(&modded, "minecraft:milk_bucket").as_deref(),
            Some("minecraft:bucket")
        );
        assert_eq!(remainder(&modded, "minecraft:bowl"), None);
        // A bare defaults entry is the same vanilla item the live
        // caller resolves, and a mod remainder keyed qualified
        // reaches its bare entry (its bare remainder id qualified).
        assert_eq!(
            remainder(&modded, "milk_bucket").as_deref(),
            Some("minecraft:bucket")
        );
        assert_eq!(
            remainder(&modded, "stew").as_deref(),
            Some("minecraft:bowl")
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// A content root's templates make the mods' items what they copy (`ItemInfo::is`).
    #[test]
    fn mod_items_are_their_templates() {
        let root =
            std::env::temp_dir().join(format!("horizon-item-templates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        let items = r#"{"minecraft:fishing_rod": {}, "minecraft:stick": {}, "ruby:rod": {}}"#;
        fs::write(root.join("items.json"), items).unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let catalog = |root: &Path| Items::catalog(root, &PackOverlay::NONE, &defaults).unwrap();
        let vanilla = catalog(&root);
        assert!(!vanilla.items["ruby:rod"].is("minecraft:fishing_rod"));
        fs::write(
            root.join(MOD_ITEM_TEMPLATES),
            r#"{"ruby:rod": "minecraft:fishing_rod"}"#,
        )
        .unwrap();
        let modded = catalog(&root);
        let rod = &modded.items["ruby:rod"];
        assert_eq!(rod.template.as_deref(), Some("minecraft:fishing_rod"));
        assert!(rod.is("minecraft:fishing_rod"));
        assert!(rod.is("ruby:rod"));
        assert!(!rod.is("minecraft:stick"));
        assert!(modded.items["minecraft:fishing_rod"].is("minecraft:fishing_rod"));
        assert!(!modded.items["minecraft:stick"].is("minecraft:fishing_rod"));
        assert_eq!(modded.items["minecraft:fishing_rod"].template, None);
        fs::remove_dir_all(&root).unwrap();
    }
}

/// How many of a slot's stack a drop actually throws: nothing for a
/// spectator, an empty slot or a non-positive request, else the
/// request clamped to what the slot holds and to `cap`. This is the
/// count decision inside `Minecraft.handleKeybinds`' drop (one, or
/// the whole stack with the drop-all modifier; spectators cannot
/// drop from the selected slot), factored out so the Bedrock
/// harmonization below shares it instead of restating the clamps.
fn drop_take_count(
    available: i32,
    requested: i32,
    cap: i32,
    spectator: bool,
) -> Option<i32> {
    if spectator || available <= 0 || requested <= 0 || cap <= 0 {
        return None;
    }
    Some(requested.min(available).min(cap))
}

/// Bedrock harmonization of the handleKeybinds drop: a Bedrock
/// client does not send one/all, its item-stack request names an
/// explicit drop `requested` count for a slot holding `available`,
/// and the server caps it (`cap`: the slot's own count normally,
/// one vanilla stack and the staged-creative budget for a creative
/// created-output drop). The thrown count is Horizon's decision
/// above; the wire stack itself (name/meta/NBT/stack id) stays the
/// caller's, as it is not this crate's `ItemStack`. Live caller:
/// `src/inventory.rs` stack-request `Drop` arm, whose inline
/// `count.min(...)` clamps this replaces.
pub fn bedrock_drop_count(
    available: i32,
    requested: i32,
    cap: i32,
    spectator: bool,
) -> Option<i32> {
    drop_take_count(available, requested, cap, spectator)
}

/// Minecraft.handleKeybinds: spectators cannot drop from the selected slot.
#[cfg_attr(not(test), allow(dead_code))] // no production caller (see header)
pub(crate) fn take_held_drop(
    slot: &mut Option<ItemStack>,
    all: bool,
    spectator: bool,
) -> Option<ItemStack> {
    let available = i32::try_from(slot.as_ref()?.count).unwrap_or(i32::MAX);
    let requested = if all { available } else { 1 };
    let count = drop_take_count(available, requested, available, spectator)? as u32;
    let stack = slot.as_mut()?;
    let thrown = ItemStack {
        count,
        ..stack.clone()
    };
    stack.count -= count;
    if stack.count == 0 {
        *slot = None;
    }
    Some(thrown)
}
#[cfg(test)]
#[path = "blocks_attacks_tests.rs"]
mod blocks_attacks_tests;

#[cfg(test)]
mod held_drop_tests {
    use super::*;
    #[test]
    fn one_all_and_empty_drop() {
        let mut slot = Some(ItemStack::new("minecraft:stone", 4));
        assert_eq!(take_held_drop(&mut slot, false, false).unwrap().count, 1);
        assert_eq!(slot.as_ref().unwrap().count, 3);
        assert_eq!(take_held_drop(&mut slot, true, false).unwrap().count, 3);
        assert!(slot.is_none());
        assert!(take_held_drop(&mut slot, false, false).is_none());
    }
    #[test]
    fn spectator_keeps_selected_stack_for_single_and_whole_stack_drops() {
        for all in [false, true] {
            let mut slot = Some(ItemStack::new("minecraft:stone", 4));
            assert!(take_held_drop(&mut slot, all, true).is_none());
            assert_eq!(slot.as_ref().unwrap().count, 4);
            // Leaving spectator allows dropping the same selected stack again.
            assert_eq!(
                take_held_drop(&mut slot, all, false).unwrap().count,
                if all { 4 } else { 1 }
            );
        }
    }
    #[test]
    fn bedrock_drop_count_clamps_request_to_slot_and_cap() {
        // Explicit Bedrock request inside the slot: thrown as asked.
        assert_eq!(bedrock_drop_count(10, 3, 10, false), Some(3));
        // Request past the slot (raw u8 count): only what it holds.
        assert_eq!(bedrock_drop_count(10, 255, 10, false), Some(10));
        // Creative created-output cap (one stack / staged budget)
        // binds below both the request and the staged count.
        assert_eq!(bedrock_drop_count(255, 255, 64, false), Some(64));
        assert_eq!(bedrock_drop_count(64, 64, 20, false), Some(20));
        // Nothing thrown: spectator, empty slot, empty request,
        // exhausted budget.
        assert_eq!(bedrock_drop_count(10, 1, 10, true), None);
        assert_eq!(bedrock_drop_count(0, 1, 10, false), None);
        assert_eq!(bedrock_drop_count(10, 0, 10, false), None);
        assert_eq!(bedrock_drop_count(10, 1, 0, false), None);
    }
}

#[cfg(test)]
mod craft_remainder_tests {
    use super::*;

    #[test]
    fn bedrock_craft_remainder_is_the_exact_horizon_table() {
        for (item, remainder) in CRAFT_REMAINDERS {
            assert_eq!(bedrock_craft_remainder(item), Some(remainder), "{item}");
            let bare = item.strip_prefix("minecraft:").unwrap();
            assert_eq!(bedrock_craft_remainder(bare), Some(remainder), "{bare}");
        }
        // The row the deleted crafting suffix matcher missed.
        assert_eq!(
            bedrock_craft_remainder("minecraft:dragon_breath"),
            Some("minecraft:glass_bottle")
        );
        // `[state]` suffix dropped, as the weapon/tool tables do.
        assert_eq!(
            bedrock_craft_remainder("minecraft:milk_bucket[foo=bar]"),
            Some("minecraft:bucket")
        );
        // No container, foreign namespace, and suffix lookalikes
        // the old matcher wrongly accepted leave nothing.
        for name in [
            "minecraft:bucket",
            "minecraft:powder_snow_bucket",
            "minecraft:stone",
            "foo:water_bucket",
            "foo_milk_bucket",
            "minecraft:",
            "custom:milk_bucket",
            "xwater_bucket",
            "",
        ] {
            assert_eq!(bedrock_craft_remainder(name), None, "{name}");
        }
    }
}

#[cfg(test)]
mod villager_food_tests {
    use super::*;

    /// A villager's food is the item's `villager_food` component, read from the registry:
    /// vanilla's four (bread 4, the rest 1) and nothing else.
    #[test]
    fn the_registry_tells_a_villagers_food() {
        let Some(items) = prepared_items() else {
            return;
        };
        let food: Vec<(&str, Option<i32>)> = [
            "minecraft:bread",
            "minecraft:carrot",
            "minecraft:potato",
            "minecraft:beetroot",
            "minecraft:apple",
        ]
        .map(|i| (i, items.get(i).and_then(|i| i.villager_food)))
        .into();
        assert_eq!(
            food,
            [
                ("minecraft:bread", Some(4)),
                ("minecraft:carrot", Some(1)),
                ("minecraft:potato", Some(1)),
                ("minecraft:beetroot", Some(1)),
                ("minecraft:apple", None),
            ]
        );
        // The registry hands its villagers the same table.
        assert_eq!(items.villager_food("minecraft:bread"), Some(4));
        assert_eq!(items.villager_food("minecraft:apple"), Some(0));
    }

    /// A catalog over a content root of its own (`name`) whose bread feeds a villager `bread`
    /// points and whose apple feeds none.
    fn bread_catalog(name: &str, bread: i32) -> Items {
        let root = std::env::temp_dir().join(format!(
            "horizon-villager-food-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        let items = format!(
            r#"{{"minecraft:bread": {{"minecraft:villager_food": {{"nutrition": {bread}}}}}, "minecraft:apple": {{}}}}"#
        );
        fs::write(root.join("items.json"), items).unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let catalog = Items::catalog(&root, &PackOverlay::NONE, &defaults).unwrap();
        fs::remove_dir_all(&root).unwrap();
        catalog
    }

    /// Each registry answers from its own table: catalogs built after it, or while it is read
    /// on another thread, never change its answers (the last catalog built used to replace the
    /// table every villager read).
    #[test]
    fn other_catalogs_never_change_a_registrys_villager_food() {
        let vanilla = bread_catalog("vanilla", 4);
        let starved = bread_catalog("starved", 0);
        let answers = |items: &Items| {
            [
                items.villager_food("minecraft:bread"),
                items.villager_food("minecraft:apple"),
                items.villager_food("minecraft:carrot"),
            ]
        };
        assert_eq!(answers(&vanilla), [Some(4), Some(0), None]);
        assert_eq!(answers(&starved), [Some(0), Some(0), None]);
        std::thread::scope(|s| {
            for i in 0..4 {
                s.spawn(move || bread_catalog(&format!("fixture-{i}"), 9 + i));
            }
            for _ in 0..200 {
                assert_eq!(answers(&vanilla), [Some(4), Some(0), None]);
                assert_eq!(answers(&starved), [Some(0), Some(0), None]);
            }
        });
        assert_eq!(answers(&vanilla), [Some(4), Some(0), None]);
        assert_eq!(answers(&starved), [Some(0), Some(0), None]);
        // Points form: component value, else 0 (no component and
        // unknown item alike), from this registry only.
        assert_eq!(vanilla.villager_food_points("minecraft:bread"), 4);
        assert_eq!(vanilla.villager_food_points("minecraft:apple"), 0);
        assert_eq!(vanilla.villager_food_points("minecraft:carrot"), 0);
        assert_eq!(starved.villager_food_points("minecraft:bread"), 0);
    }
}

#[cfg(test)]
mod id_spelling_tests {
    use super::*;

    #[test]
    fn bare_bedrock_ids_resolve_like_qualified_ones() {
        let mut items = Items::empty();
        Arc::make_mut(&mut items.items).insert(
            Arc::from("minecraft:bread"),
            ItemInfo {
                villager_food: Some(4),
                ..Default::default()
            },
        );
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([(
                "minecraft:axes".to_owned(),
                vec!["minecraft:iron_axe".to_owned()],
            )]),
        );
        items.insert_mob_visibility_component(
            "minecraft:skeleton_skull",
            &serde_json::json!({
                "minecraft:equippable": {"slot": "head"},
                "minecraft:mob_visibility": {
                    "targeting_entity_types": "minecraft:skeleton",
                    "visibility": 0.5,
                },
            }),
        );
        // Bare and `:path` spellings hit the qualified entry;
        // a foreign namespace never falls back.
        assert_eq!(items.villager_food("bread"), Some(4));
        assert_eq!(items.villager_food(":bread"), Some(4));
        assert_eq!(items.villager_food("custom:bread"), None);
        assert!(items.item_in_tag("#axes", "iron_axe"));
        assert!(items.item_in_tag("minecraft:axes", "minecraft:iron_axe"));
        assert!(!items.item_in_tag("#axes", "custom:iron_axe"));
        assert_eq!(
            items.tag_members(TagRegistry::Item, "#axes").map(<[String]>::len),
            Some(1)
        );
        assert_eq!(
            items.worn_visibility("skeleton_skull", "head", "skeleton"),
            Some(0.5)
        );
        assert_eq!(
            items.worn_visibility("custom:skeleton_skull", "head", "skeleton"),
            None
        );
        // A bare goat-horn stack resolves its default instrument.
        items.insert_goat_horn_instruments();
        assert!(items.instrument(&ItemStack::new("goat_horn", 1)).is_some());
        assert!(items
            .instrument(&ItemStack::new("custom:goat_horn", 1))
            .is_none());
        // An empty horn stack plays nothing.
        assert!(items
            .instrument(&ItemStack::new("minecraft:goat_horn", 0))
            .is_none());
        // A removal patch beats an inline instrument compound
        // still present in the stack data, as it beats the
        // registry id (`instrument_id`).
        let mut horn = ItemStack::new("minecraft:goat_horn", 1);
        horn.data_mut().set_other(
            "minecraft:instrument",
            Some(horizon_core::nbt::Tag::compound([(
                "sound_event",
                horizon_core::nbt::Tag::String(
                    "minecraft:item.goat_horn.sound.1".into(),
                ),
            )])),
        );
        assert!(items.instrument(&horn).is_some());
        horn.data_mut().set_other(
            "!minecraft:instrument",
            Some(horizon_core::nbt::Tag::compound(
                [] as [(&str, horizon_core::nbt::Tag); 0],
            )),
        );
        assert!(inline_instrument(&horn).is_none());
        assert!(items.instrument(&horn).is_none());
    }

    #[test]
    fn changed_only_normalization_matches_identifier_id() {
        // The allocation-free helpers must answer exactly as
        // comparing/looking up `identifier_id` spellings did,
        // including the empty and bare-colon edges.
        let ids = [
            "",
            ":",
            "axes",
            ":axes",
            "minecraft:axes",
            "custom:axes",
            "#axes",
            ":#axes",
            "minecraft:#axes",
            "stone",
        ];
        for id in ids {
            assert_eq!(
                identifier_id_changed(id).unwrap_or_else(|| id.to_owned()),
                identifier_id(id),
                "{id:?}"
            );
            for other in ids {
                assert_eq!(
                    same_identifier_id(id, other),
                    identifier_id(id) == identifier_id(other),
                    "{id:?} vs {other:?}"
                );
            }
        }
        // `#`-prefixed tag lookups still reach the stripped key,
        // and a qualified miss stays a miss.
        let tags: HashMap<String, i32> =
            HashMap::from([("minecraft:axes".to_owned(), 1), (String::new(), 2)]);
        assert_eq!(tag_lookup(&tags, "#minecraft:axes"), Some(&1));
        assert_eq!(tag_lookup(&tags, "#axes"), Some(&1));
        assert_eq!(tag_lookup(&tags, "#"), Some(&2));
        assert_eq!(tag_lookup(&tags, "minecraft:missing"), None);
        assert_eq!(tag_lookup(&tags, "custom:axes"), None);
    }
}

/// A stack's components are shared with its clones until one is written, and stacks compare as they did before they
/// were shared.
#[cfg(test)]
mod shared_extra_tests {
    use super::*;
    use horizon_core::nbt::Tag;

    fn enchanted(item: &str, level: u32) -> ItemStack {
        let mut stack = ItemStack::new(item, 1);
        stack
            .data_mut()
            .enchantments
            .push((Arc::from("minecraft:protection"), level));
        stack.data_mut().set_other(
            "minecraft:death_protection",
            Some(Tag::Compound(Default::default())),
        );
        stack
    }

    /// The answer of the field-by-field comparison the stacks had before their components were shared.
    fn by_fields(a: &ItemStack, b: &ItemStack) -> bool {
        a.item == b.item && a.count == b.count && a.damage == b.damage && a.data() == b.data()
    }

    #[test]
    fn a_clone_shares_its_components_until_one_of_them_is_written() {
        let stack = enchanted("minecraft:diamond_chestplate", 4);
        let mut clone = stack.clone();
        assert!(Arc::ptr_eq(
            stack.extra.as_ref().unwrap(),
            clone.extra.as_ref().unwrap()
        ));
        assert_eq!(stack, clone);
        // Wear and count are outside the components: still shared, still the same components.
        clone.damage = 12;
        clone.count = 2;
        assert!(Arc::ptr_eq(
            stack.extra.as_ref().unwrap(),
            clone.extra.as_ref().unwrap()
        ));
        assert!(stack.same_extra(&clone));
        assert!(stack.matches_ignoring_damage(&{
            let mut worn = stack.clone();
            worn.damage = 9;
            worn
        }));
        // A write to the clone copies: the stack keeps what it had.
        clone.data_mut().enchantments[0].1 = 3;
        assert!(!Arc::ptr_eq(
            stack.extra.as_ref().unwrap(),
            clone.extra.as_ref().unwrap()
        ));
        assert_eq!(stack.data().unwrap().enchantments[0].1, 4);
        assert_eq!(clone.data().unwrap().enchantments[0].1, 3);
        assert_ne!(stack, clone);
    }

    #[test]
    fn stacks_compare_as_field_by_field() {
        let base = enchanted("minecraft:diamond_chestplate", 4);
        let mut worn = base.clone();
        worn.damage = 30;
        let mut bigger = base.clone();
        bigger.count = 2;
        let mut rewritten = base.clone();
        rewritten.data_mut().enchantments[0].1 = 5;
        // Equal components that are not the same allocation.
        let twin = enchanted("minecraft:diamond_chestplate", 4);
        let plain = ItemStack::new("minecraft:diamond_chestplate", 1);
        let other_item = enchanted("minecraft:iron_chestplate", 4);
        let stacks = [
            &base,
            &worn,
            &bigger,
            &rewritten,
            &twin,
            &plain,
            &other_item,
        ];
        for a in stacks {
            for b in stacks {
                assert_eq!(a == b, by_fields(a, b));
                assert_eq!(
                    a.matches_ignoring_damage(b),
                    a.count == b.count && a.item == b.item && a.data() == b.data()
                );
            }
        }
        assert!(!Arc::ptr_eq(
            base.extra.as_ref().unwrap(),
            twin.extra.as_ref().unwrap()
        ));
        assert_eq!(base, twin);
    }
}

#[cfg(test)]
mod id_storage_harmonization_tests {
    use super::*;

    #[test]
    fn bare_tag_storage_answers_qualified_lookups() {
        let mut items = Items::empty();
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([("axes".to_owned(), vec!["iron_axe".to_owned()])]),
        );
        assert!(items.item_in_tag("minecraft:axes", "minecraft:iron_axe"));
        assert!(items.item_in_tag("#axes", "iron_axe"));
        assert_eq!(
            items.tag_members(TagRegistry::Item, "minecraft:axes"),
            Some(["minecraft:iron_axe".to_owned()].as_slice())
        );
        // A foreign namespace is stored (and answered) whole.
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([("c:axes".to_owned(), vec!["custom:axe".to_owned()])]),
        );
        assert!(items.item_in_tag("c:axes", "custom:axe"));
        assert!(!items.item_in_tag("minecraft:axes", "custom:axe"));
    }

    #[test]
    fn bare_mob_visibility_insert_answers_qualified_query() {
        let mut items = Items::empty();
        items.insert_mob_visibility_component(
            "skeleton_skull",
            &serde_json::json!({
                "minecraft:equippable": {"slot": "head"},
                "minecraft:mob_visibility": {
                    "targeting_entity_types": "skeleton",
                    "visibility": 0.5,
                },
            }),
        );
        assert_eq!(
            items.worn_visibility("minecraft:skeleton_skull", "head", "minecraft:skeleton"),
            Some(0.5)
        );
    }

    #[test]
    fn holder_set_expands_mixed_and_bare_entries() {
        let mut items = Items::empty();
        items.set_tags(
            TagRegistry::Block,
            HashMap::from([("logs".to_owned(), vec!["oak_log".to_owned()])]),
        );
        assert_eq!(
            items.holder_set(
                "block",
                &serde_json::json!(["#logs", "stone", "custom:rock"])
            ),
            ["minecraft:oak_log", "minecraft:stone", "custom:rock"]
        );
        assert!(entity_spec(&HashMap::new(), "").is_empty());
        assert_eq!(
            entity_spec(&HashMap::new(), ":skeleton"),
            HashSet::from(["minecraft:skeleton".to_owned()])
        );
    }
}

/// Single owner of Bedrock block-drop selection (moved from the local
/// `src/server.rs::block_drops` duplicate, deleted there; server now
/// delegates with its rng/tool/registry facts). When a vanilla
/// datapack loot root is present beside the server the loaded
/// `blocks/<name>` table owns selection (see header); the hand
/// table in `bedrock_block_drops_fallback` is the no-data
/// fallback only, not a second live selection.
pub trait DropRng {
    fn chance(&mut self, p: f64) -> bool;
    fn randint(&mut self, lo: i32, hi: i32) -> i32;
}

/// Plain/stained glass and panes: silk-only, no bare drop. Tinted
/// glass and the hard-glass family are not: their registry drop is
/// themselves, so they fall through to the registry arm below (the
/// blanket `_glass` suffix test this replaces also swallowed them).
fn plain_or_stained_glass(block_name: &str) -> bool {
    let Some(short) = bedrock_vanilla_short(block_name) else {
        return false;
    };
    if short == "tinted_glass" || short.starts_with("hard_") {
        return false;
    }
    short == "glass"
        || short == "glass_pane"
        || short.ends_with("_stained_glass")
        || short.ends_with("_stained_glass_pane")
}

/// One row per item: duplicate stacks (a loot roll's separate
/// pools, or the fallback's repeated rows) merge by summing
/// counts, first-seen order kept, non-positive rows dropped.
/// Rows are keyed by the canonical id (`identifier_id`), so
/// the bare/`:path`/qualified spellings of one item -- the
/// loot path's qualified rows beside a bare registry/fallback
/// row -- merge into one instead of spawning as two stacks;
/// a foreign namespace keeps its whole id. An embedded
/// `[state]` suffix is dropped first, so a state-carrying
/// registry row merges with its plain row (and state-carrying
/// air still never spawns). Empty, empty-path
/// (`minecraft:`/`custom:`/`:`) and air rows never spawn,
/// whatever their count. This is the single dedup owner
/// for both drop paths. A duplicate row allocates
/// nothing: it is matched against the canonical rows
/// already kept (bare/`:path` by their `minecraft:` path,
/// qualified by whole id) instead of building its
/// canonical `String` only to drop it, and a first-seen
/// qualified row keeps its own allocation.
fn merge_duplicate_drops(drops: Vec<(String, i32)>) -> Vec<(String, i32)> {
    let mut out: Vec<(String, i32)> = Vec::with_capacity(drops.len());
    for (name, count) in drops {
        if count <= 0 {
            continue;
        }
        let bare = id_without_state(&name);
        if bare.is_empty() || bare.ends_with(':') || is_air_id(bare) {
            continue;
        }
        let duplicate = out.iter_mut().find(|(kept, _)| match bare.split_once(':') {
            Some(("", path)) => kept.strip_prefix("minecraft:") == Some(path),
            Some(_) => kept == bare,
            None => kept.strip_prefix("minecraft:") == Some(bare),
        });
        match duplicate {
            Some((_, total)) => *total = total.saturating_add(count),
            None => {
                let reuse = bare.len() == name.len()
                    && bare
                        .split_once(':')
                        .is_some_and(|(namespace, _)| !namespace.is_empty());
                let canonical = if reuse {
                    name
                } else {
                    identifier_id(id_without_state(&name))
                };
                out.push((canonical, count));
            }
        }
    }
    out
}

/// Bedrock block name -> the Java name its loot table is filed
/// under, for the names that differ; identity otherwise.
fn loot_table_block_name(block_name: &str) -> String {
    // Bedrock registry names (`data/block_registry.txt`) whose
    // Java loot table is filed under another name; a miss here
    // silently keeps the hand fallback even with a datapack
    // loaded, so the table never owns these blocks' drops.
    match block_name {
        "minecraft:grass_path" => "minecraft:dirt_path".into(),
        "minecraft:melon_block" => "minecraft:melon".into(),
        "minecraft:snow_layer" => "minecraft:snow".into(),
        "minecraft:snow" => "minecraft:snow_block".into(),
        "minecraft:web" => "minecraft:cobweb".into(),
        "minecraft:nether_brick" => "minecraft:nether_bricks".into(),
        "minecraft:quartz_ore" => "minecraft:nether_quartz_ore".into(),
        "minecraft:dirt_with_roots" => "minecraft:rooted_dirt".into(),
        "minecraft:azalea_leaves_flowered" => {
            "minecraft:flowering_azalea_leaves".into()
        }
        "minecraft:reeds" => "minecraft:sugar_cane".into(),
        "minecraft:beetroot" => "minecraft:beetroots".into(),
        "minecraft:cave_vines_head_with_berries" => "minecraft:cave_vines".into(),
        "minecraft:cave_vines_body_with_berries" => {
            "minecraft:cave_vines_plant".into()
        }
        "minecraft:lit_redstone_ore" => "minecraft:redstone_ore".into(),
        "minecraft:lit_deepslate_redstone_ore" => {
            "minecraft:deepslate_redstone_ore".into()
        }
        "minecraft:lit_furnace" => "minecraft:furnace".into(),
        "minecraft:lit_blast_furnace" => "minecraft:blast_furnace".into(),
        "minecraft:lit_smoker" => "minecraft:smoker".into(),
        "minecraft:lit_pumpkin" => "minecraft:jack_o_lantern".into(),
        "minecraft:lit_redstone_lamp" => "minecraft:redstone_lamp".into(),
        "minecraft:unlit_redstone_torch" => "minecraft:redstone_torch".into(),
        "minecraft:powered_repeater" | "minecraft:unpowered_repeater" => {
            "minecraft:repeater".into()
        }
        "minecraft:powered_comparator" | "minecraft:unpowered_comparator" => {
            "minecraft:comparator".into()
        }
        other => other.to_owned(),
    }
}

/// A rolled Java item name -> the Bedrock name the server
/// resolves/spawns, for the names that differ; identity else.
/// Bare/`:path` spellings take the default namespace first (a
/// bare `cobweb` entry dropped `minecraft:cobweb`, a name
/// Bedrock does not have, instead of `minecraft:web`), an
/// embedded `[state]` suffix is dropped, and a foreign
/// namespace keeps its whole id (`custom:cobweb` is not web).
fn bedrock_drop_item_name(item: &str) -> String {
    let normalized = identifier_id(id_without_state(item));
    match normalized.as_str() {
        "minecraft:dirt_path" => "minecraft:grass_path".into(),
        "minecraft:melon" => "minecraft:melon_block".into(),
        "minecraft:snow_block" => "minecraft:snow".into(),
        "minecraft:cobweb" => "minecraft:web".into(),
        // Reverse of `loot_table_block_name` where the rolled
        // block item itself carries the Java name (Bedrock item
        // ids per `data/item_table.txt`); without these the
        // server resolves/spawns a name Bedrock does not have.
        "minecraft:nether_bricks" => "minecraft:nether_brick".into(),
        "minecraft:nether_quartz_ore" => "minecraft:quartz_ore".into(),
        "minecraft:rooted_dirt" => "minecraft:dirt_with_roots".into(),
        "minecraft:flowering_azalea_leaves" => {
            "minecraft:azalea_leaves_flowered".into()
        }
        "minecraft:jack_o_lantern" => "minecraft:lit_pumpkin".into(),
        _ => normalized,
    }
}

/// Load one datapack root (`<root>/data/minecraft/loot_table/`)
/// into a loot catalog: tables, predicates and item/block tags
/// from the same root, so `match_tool`/`#tag`/named conditions
/// read real data. `None` when the root holds no loot tables
/// or any leg fails -- never fabricated tables.
fn load_loot_items_from(root: &Path) -> Option<Items> {
    // `shared_tables` loads every namespace under `data/`, so
    // the gate must too: a datapack carrying only a non-vanilla
    // namespace's tables was rejected before loading, and the
    // caller silently kept the hand fallback.
    let has_loot_dir = fs::read_dir(root.join("data"))
        .map(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().join("loot_table").is_dir())
        })
        .unwrap_or(false);
    if !has_loot_dir {
        return None;
    }
    // A root that carries a loot tree but fails a leg is a
    // broken datapack, not an absent one: name the leg in
    // the log instead of silently keeping the hand fallback
    // (or a later candidate's tables), which hid the error
    // behind vanilla-looking drops.
    let overlay = PackOverlay::NONE;
    let tables = match horizon_world::loot::shared_tables(root, &overlay) {
        Ok(tables) => tables,
        Err(e) => {
            log::warn!(
                "velors loot: tables under {} failed to load: {e}",
                root.display()
            );
            return None;
        }
    };
    if tables.is_empty() {
        log::warn!(
            "velors loot: {} carries a loot_table tree but no tables loaded",
            root.display()
        );
        return None;
    }
    let mut items = Items::empty();
    items.set_loot_tables(tables);
    items.predicates = Arc::new(
        match horizon_world::loot::load_predicates(root, &overlay) {
            Ok(predicates) => predicates,
            Err(e) => {
                log::warn!(
                    "velors loot: predicates under {} failed to load: {e}",
                    root.display()
                );
                return None;
            }
        },
    );
    items.item_tags = match load_tags(root, "item", &overlay) {
        Ok(tags) => tags,
        Err(e) => {
            log::warn!(
                "velors loot: item tags under {} failed to load: {e}",
                root.display()
            );
            return None;
        }
    };
    items.block_tags = match load_tags(root, "block", &overlay) {
        Ok(tags) => tags,
        Err(e) => {
            log::warn!(
                "velors loot: block tags under {} failed to load: {e}",
                root.display()
            );
            return None;
        }
    };
    Some(items)
}

/// Candidate datapack roots beside the server, in order:
/// `BH_LOOT_ROOT`, then `datapack/` / `.local-bundle/datapack/`
/// beside the working dir, the exe, and the bundle env dirs
/// (`BH_WORLGEN_BUNDLE`/`BH_HORIZON_RESOURCES` parents).
#[cfg_attr(test, allow(dead_code))] // production loader only; tests load roots directly
fn loot_root_candidates() -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Some(root) = std::env::var_os("BH_LOOT_ROOT") {
        // The datapack root itself, or a dir holding it under
        // `datapack/` / `.local-bundle/datapack/` like the
        // beside-the-server layout below.
        let root = std::path::PathBuf::from(root);
        roots.push(root.clone());
        roots.push(root.join("datapack"));
        roots.push(root.join(".local-bundle/datapack"));
    }
    let mut bases = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        bases.push(dir.to_owned());
    }
    for var in ["BH_WORLGEN_BUNDLE", "BH_HORIZON_RESOURCES"] {
        if let Some(dir) = std::env::var_os(var).map(std::path::PathBuf::from) {
            // The bundle dir itself may be the datapack root
            // (`<bundle>/data/minecraft/loot_table/`); only its
            // parent was tried before, so that layout never
            // loaded. Parent stays for the beside-it layout.
            if let Some(parent) = dir.parent() {
                bases.push(parent.to_owned());
            }
            bases.push(dir);
        }
    }
    for base in bases {
        roots.push(base.join("datapack"));
        roots.push(base.join(".local-bundle/datapack"));
        roots.push(base);
    }
    dedup_loot_roots(roots)
}

/// One candidate per physical root, first spelling wins so
/// candidate priority is unchanged. cwd, the exe dir and
/// the bundle env dirs routinely name the same base, and
/// not always in the same spelling: a relative
/// `BH_LOOT_ROOT`, a symlinked exe/bundle dir, or a `..`
/// segment names the root another candidate already named,
/// and exact-spelling dedup alone re-parsed a root that
/// fails to load (broken tags/predicates) once per such
/// duplicate on the first block break -- `shared_tables`'
/// cache key hashes the root spelling, so it missed too.
/// A root that does not exist keeps its spelling as its
/// key: it holds no tables to re-parse, only the cheap
/// `has_loot_dir` probe repeats.
fn dedup_loot_roots(roots: Vec<std::path::PathBuf>) -> Vec<std::path::PathBuf> {
    let mut seen = HashSet::new();
    let mut kept = Vec::with_capacity(roots.len());
    for root in roots {
        let key = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if seen.insert(key) {
            kept.push(root);
        }
    }
    kept
}

/// The production loot catalog, loaded once on first block
/// break. `None` (no datapack beside the server) keeps the
/// hand-table fallback; that is the no-bundle mode, logged
/// once, never fatal. Disabled under `cfg(test)` so unit
/// tests of the fallback stay hermetic; the loader/roll are
/// tested directly below.
fn production_loot_items() -> Option<&'static Items> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        static LOOT: OnceLock<Option<Items>> = OnceLock::new();
        LOOT.get_or_init(|| {
            for root in loot_root_candidates() {
                if let Some(items) = load_loot_items_from(&root) {
                    log::info!(
                        "velors loot: {} tables loaded from {}",
                        items.loot_table_count(),
                        root.display()
                    );
                    return Some(items);
                }
            }
            log::info!(
                "velors loot: no datapack loot_table root beside                  server; block drops use the built-in fallback"
            );
            None
        })
        .as_ref()
    }
}

/// What a block break rolls its table with, beside the tool
/// code: the held tool's silk/fortune and the broken block's
/// state properties under their Java names/values
/// (`age`/`7`, `half`/`upper`, ...), as the loaded table's
/// `block_state_property` conditions spell them. The caller
/// (integrator) translates Bedrock state keys to these; this
/// file binds them, it does not guess the translation.
#[derive(Clone, Copy, Default)]
pub struct BedrockBlockDropContext<'a> {
    pub silk_touch: bool,
    pub fortune: i32,
    pub state_properties: &'a [(&'a str, &'a str)],
}

/// Roll `blocks/<name>` from a loaded catalog. `None` when the
/// catalog has no such table (caller keeps its fallback);
/// `Some(vec![])` is a real empty roll. The TOOL stack is
/// synthesised from the caller's held-tool code
/// (`bedrock_held_tool`: 1 pickaxe, 2 axe, 3 shovel, 4 hoe,
/// 5 shears, 6 sword) carrying the context's silk/fortune,
/// and the roll binds the Java block id + state properties,
/// so silk alternatives, fortune bonuses and state-gated
/// pools read the break that actually happened.
fn loot_block_drops_with(
    items: &Items,
    block_name: &str,
    held_tool: i32,
    context: BedrockBlockDropContext<'_>,
    rng: &mut dyn DropRng,
) -> Option<Vec<(String, i32)>> {
    // The spellings the fallback already answers -- bare,
    // `:path`, and an embedded `[state]` suffix -- take the
    // default namespace / drop the state before the Java-name
    // map, so they roll their table instead of silently
    // keeping the hand fallback. A foreign namespace rolls
    // its own loaded `blocks/<path>` table (the loader reads
    // every namespace under `data/`; those tables were loaded
    // but unreachable here), never a vanilla one, and keeps
    // the fallback when it has no such table. An empty
    // namespace/path or a second `:` names no table.
    let java = loot_table_block_name(&identifier_id(id_without_state(block_name)));
    let (namespace, short) = java.split_once(':')?;
    if namespace.is_empty() || short.is_empty() || short.contains(':') {
        return None;
    }
    let table_id = format!("{namespace}:blocks/{short}");
    if !items.has_loot_table(&table_id) {
        return None;
    }
    let mut held = match held_tool {
        1 => Some(ItemStack::new("minecraft:iron_pickaxe", 1)),
        2 => Some(ItemStack::new("minecraft:iron_axe", 1)),
        3 => Some(ItemStack::new("minecraft:iron_shovel", 1)),
        4 => Some(ItemStack::new("minecraft:iron_hoe", 1)),
        5 => Some(ItemStack::new("minecraft:shears", 1)),
        6 => Some(ItemStack::new("minecraft:iron_sword", 1)),
        _ => None,
    };
    if let Some(tool) = &mut held {
        if context.silk_touch {
            tool.enchant("minecraft:silk_touch", 1);
        }
        if context.fortune > 0 {
            tool.enchant("minecraft:fortune", context.fortune as u32);
        }
    }
    let mut properties = horizon_world::chunk::BlockProperties::new();
    for (key, value) in context.state_properties {
        properties.insert((*key).to_owned(), (*value).to_owned());
    }
    // Seed the loot RNG from the caller's stream so one break
    // draws from the server rng, not a fixed sequence.
    let seed = i64::from(rng.randint(0, i32::MAX - 1)) << 16
        | i64::from(rng.randint(0, 0xffff));
    let mut random = horizon_core::random::LegacyRandom::new(seed);
    let stacks = items.roll_block_loot_table(
        &table_id,
        &java,
        &properties,
        held.as_ref(),
        &mut random,
    )?;
    Some(
        stacks
            .into_iter()
            .filter(|s| s.count > 0)
            .map(|s| (bedrock_drop_item_name(&s.item), s.count as i32))
            .collect(),
    )
}

/// Live block drops: the loaded loot table owns selection for
/// a correct-tool break when a datapack root is present;
/// otherwise (no root, no table, wrong tool, gated/no-drop
/// block) the hand-table fallback answers exactly as before.
/// Either way duplicate rows merge into one per item. This
/// context-free entry is what the live caller uses today; it
/// rolls unenchanted with no state properties.
pub fn bedrock_block_drops(
    block_name: &str,
    tool_compatible: bool,
    held_tool: i32,
    tool_gate_blocks: bool,
    registry_drop: Option<Option<String>>,
    rng: &mut dyn DropRng,
) -> Vec<(String, i32)> {
    bedrock_block_drops_with_context(
        block_name,
        tool_compatible,
        held_tool,
        tool_gate_blocks,
        registry_drop,
        BedrockBlockDropContext::default(),
        rng,
    )
}

/// [`bedrock_block_drops`] with the break's silk/fortune and
/// state properties bound into the loaded table's roll (see
/// [`BedrockBlockDropContext`]). Plain/stained glass is
/// silk-only, so under silk it rolls its table (which drops
/// the glass) instead of being gated out before the roll as
/// the context-free path must; without a loaded table (or
/// without that block's table) the fallback answers the
/// full silk/fortune/growth selection, so the local
/// enchanted duplicate can be deleted by the integrator.
#[allow(clippy::too_many_arguments)]
pub fn bedrock_block_drops_with_context(
    block_name: &str,
    tool_compatible: bool,
    held_tool: i32,
    tool_gate_blocks: bool,
    registry_drop: Option<Option<String>>,
    context: BedrockBlockDropContext<'_>,
    rng: &mut dyn DropRng,
) -> Vec<(String, i32)> {
    if tool_compatible && !tool_gate_blocks
        && (!plain_or_stained_glass(block_name) || context.silk_touch)
        && let Some(items) = production_loot_items()
        && let Some(drops) =
            loot_block_drops_with(items, block_name, held_tool, context, rng)
    {
        return merge_duplicate_drops(drops);
    }
    merge_duplicate_drops(bedrock_block_drops_fallback(
        block_name,
        tool_compatible,
        held_tool,
        tool_gate_blocks,
        registry_drop,
        context,
        rng,
    ))
}

/// Crop growth for the fallback: the caller's verbatim
/// Bedrock `growth` state, else its Java `age` alias (the
/// server passes both; `growth` wins, as it is the state
/// the duplicate read). A missing/unparseable `growth`
/// falls through to `age`; neither readable is 0, immature.
fn fallback_growth(context: BedrockBlockDropContext<'_>) -> i32 {
    for key in ["growth", "age"] {
        if let Some((_, value)) = context
            .state_properties
            .iter()
            .find(|(k, _)| *k == key)
            && let Ok(growth) = value.parse::<i32>()
        {
            return growth;
        }
    }
    0
}

/// Silk Touch drop for a vanilla short id, `None` = silk
/// changes nothing (plain/fortune/growth rows below decide).
/// The full table the local duplicate owned, Bedrock
/// spellings preserved (`melon_block`/`web`/`frog_spawn`/
/// `dirt_with_roots`/`azalea_leaves_flowered`/`deadbush`
/// drop themselves, never the Java name), Java spellings
/// beside them, lit redstone ore unlit, a live coral wall
/// fan as the fan item. Budding amethyst stays unobtainable.
fn fallback_silk_drop(short: &str) -> Option<String> {
    if short == "budding_amethyst" {
        return None;
    }
    match short {
        "lit_redstone_ore" => {
            return Some("minecraft:redstone_ore".into());
        }
        "lit_deepslate_redstone_ore" => {
            return Some("minecraft:deepslate_redstone_ore".into());
        }
        _ => {}
    }
    if short.starts_with("infested_") {
        return Some(format!("minecraft:{short}"));
    }
    if !short.starts_with("dead_")
        && (short.ends_with("_coral")
            || short.ends_with("_coral_fan")
            || short.ends_with("_coral_wall_fan")
            || short.ends_with("_coral_block"))
    {
        let item = short
            .strip_suffix("_wall_fan")
            .map_or_else(|| short.to_string(), |stem| format!("{stem}_fan"));
        return Some(format!("minecraft:{item}"));
    }
    let self_drop = matches!(
        short,
        "melon_block"
            | "melon"
            | "deadbush"
            | "dead_bush"
            | "web"
            | "cobweb"
            | "dirt_with_roots"
            | "rooted_dirt"
            | "frog_spawn"
            | "frogspawn"
            | "azalea_leaves_flowered"
            | "flowering_azalea_leaves"
            | "grass_block"
            | "mycelium"
            | "podzol"
            | "grass_path"
            | "dirt_path"
            | "stone"
            | "deepslate"
            | "glass"
            | "tinted_glass"
            | "glass_pane"
            | "hard_glass"
            | "hard_glass_pane"
            | "ice"
            | "packed_ice"
            | "blue_ice"
            | "snow_layer"
            | "snow"
            | "snow_block"
            | "sculk_vein"
            | "glow_lichen"
            | "vine"
            | "hanging_roots"
            | "pale_hanging_moss"
            | "tall_seagrass"
            | "seagrass"
            | "glowstone"
            | "sea_lantern"
            | "bookshelf"
            | "campfire"
            | "soul_campfire"
            | "bee_nest"
            | "beehive"
            | "ender_chest"
            | "gilded_blackstone"
            | "creaking_heart"
            | "crimson_nylium"
            | "warped_nylium"
            | "sculk"
            | "sculk_catalyst"
            | "sculk_sensor"
            | "calibrated_sculk_sensor"
            | "sculk_shrieker"
            | "amethyst_cluster"
            | "small_amethyst_bud"
            | "medium_amethyst_bud"
            | "large_amethyst_bud"
            | "turtle_egg"
            | "sniffer_egg"
            | "grass"
            | "short_grass"
            | "tall_grass"
            | "tallgrass"
            | "fern"
            | "large_fern"
            | "ancient_debris"
            | "clay"
            | "gravel"
            | "mushroom_stem"
            | "brown_mushroom_block"
            | "red_mushroom_block"
            | "end_stone"
    ) || short.ends_with("_stained_glass")
        || short.ends_with("_stained_glass_pane")
        || short.ends_with("_leaves")
        || short.ends_with("_ore");
    self_drop.then(|| format!("minecraft:{short}"))
}

/// Vanilla ore Fortune multiplier (`ore_drops`): a uniform
/// `0..=fortune + 1` draw clamped to at least 1 -- Fortune
/// III is 1/1/2/3/4 with equal weight, command levels keep
/// scaling. No draw at Fortune 0, so unenchanted rng use
/// is unchanged from the old fallback.
fn fallback_fortune_multiplier(rng: &mut dyn DropRng, fortune: i32) -> i32 {
    if fortune <= 0 {
        return 1;
    }
    rng.randint(0, fortune + 1).max(1)
}

/// Uniform-bonus count with a cap (glowstone/sea-lantern/
/// melon/redstone/creaking/cocoa/berry/dead-bush family):
/// uniform over `lo..=min(cap, hi + fortune)`, the exact
/// minimum, maximum and cap the duplicate answered.
fn fallback_uniform_bonus(
    rng: &mut dyn DropRng,
    lo: i32,
    hi: i32,
    fortune: i32,
    cap: i32,
) -> i32 {
    let top = (hi + fortune.max(0)).min(cap).max(lo);
    rng.randint(lo, top)
}

/// No-data fallback selection (see `bedrock_block_drops`):
/// the full silk/fortune/growth table, at parity with the
/// local `src/items.rs` `block_drops_enchanted` duplicate
/// so the integrator can delete it -- every silk row
/// beyond glass/ice, ore/uniform-bonus fortune, crop
/// growth (`growth`/`age` state), and the duplicate's
/// plain rows (double slabs, dead coral, campfires, ender
/// chest, bee nest/hive, chiseled bookshelf, small
/// dripleaf, mushroom blocks, silk-only plants, stems).
/// Two deliberate non-parities, both vanilla: silk/fortune
/// rows respect the harvest gate (the duplicate answered
/// silk even on a too-low/wrong tool), and leaves keep
/// the bundle/registry pools -- independent sapling/
/// apple/stick (1..=2) rolls and mangrove stick-only --
/// with the duplicate's exact fortune chance tables,
/// instead of its single-roll mutually-exclusive bands.
/// Counts likewise draw independently (base, then
/// multiplier) where the duplicate reused one roll; every
/// range, chance and cap is the duplicate's. A foreign
/// namespace never inherits a vanilla row.
fn bedrock_block_drops_fallback(
    block_name: &str,
    tool_compatible: bool,
    held_tool: i32,
    tool_gate_blocks: bool,
    registry_drop: Option<Option<String>>,
    context: BedrockBlockDropContext<'_>,
    rng: &mut dyn DropRng,
) -> Vec<(String, i32)> {
    let short = bedrock_vanilla_short(block_name);
    // Command-level Fortune keeps scaling; clamp only far
    // past any defined level so counts cannot overflow.
    let fortune = context.fortune.clamp(0, 1024);
    let growth = fallback_growth(context);
    let one = |n: &str| vec![(n.to_string(), 1)];
    // Silk first, as the duplicate answered it -- but only
    // on a harvestable break: a silk row on a too-low or
    // wrong tool drops nothing, never the plain drop.
    if context.silk_touch
        && let Some(short) = short
        && let Some(item) = fallback_silk_drop(short)
    {
        return if tool_compatible && !tool_gate_blocks {
            vec![(item, 1)]
        } else {
            Vec::new()
        };
    }
    if matches!(
        short,
        Some(
            "air"
                | "bedrock"
                | "barrier"
                | "command_block"
                | "structure_block"
                | "end_portal_frame"
                | "reinforced_deepslate"
                | "fire"
                | "soul_fire"
                | "water"
                | "lava"
                | "ice"
                | "budding_amethyst"
        )
    ) || plain_or_stained_glass(block_name)
    {
        return Vec::new();
    }
    // Double slabs drop two single slabs, silk or not (no
    // double-slab item exists); the registry drop column
    // names the single slab (petrified oak included), the
    // name transform is the no-registry answer.
    if let Some(s) = short
        && s.contains("double_")
        && s.ends_with("_slab")
    {
        if tool_gate_blocks {
            return Vec::new();
        }
        let single = match &registry_drop {
            Some(Some(drop)) => drop.clone(),
            _ if s == "petrified_oak_double_slab" => {
                "minecraft:oak_slab".into()
            }
            _ => format!("minecraft:{}", s.replacen("double_", "", 1)),
        };
        return vec![(single, 2)];
    }
    // Dead coral drops itself (a wall fan drops the fan
    // item); its registry drop is empty. Live coral is
    // silk-only above / dead-variant below.
    if let Some(s) = short
        && s.starts_with("dead_")
        && (s.ends_with("_coral")
            || s.ends_with("_coral_fan")
            || s.ends_with("_coral_block")
            || s.ends_with("_coral_wall_fan"))
    {
        if tool_gate_blocks {
            return Vec::new();
        }
        let item = s
            .strip_suffix("_wall_fan")
            .map_or_else(|| s.to_string(), |stem| format!("{stem}_fan"));
        return vec![(format!("minecraft:{item}"), 1)];
    }
    match short {
        Some(
            "grass_block" | "mycelium" | "podzol" | "grass_path"
            | "dirt_path",
        ) => return one("minecraft:dirt"),
        Some("stone") => {
            return if tool_compatible {
                one("minecraft:cobblestone")
            } else {
                Vec::new()
            }
        }
        Some("deepslate") => {
            return if tool_compatible {
                one("minecraft:cobbled_deepslate")
            } else {
                Vec::new()
            }
        }
        // Packed/blue ice drop themselves with a pickaxe, no
        // silk touch needed -- only plain `ice` above is
        // silk-only. They sat in that no-drop list, and the
        // registry drop column is empty for both, so they
        // could never drop.
        Some(s @ ("packed_ice" | "blue_ice")) => {
            return if tool_compatible {
                vec![(format!("minecraft:{s}"), 1)]
            } else {
                Vec::new()
            }
        }
        Some("gravel") => {
            // Flint chance 10%, Fortune raises it
            // (14/25/100%); command-level Fortune past III
            // stays at 100%, never back to 10%.
            let chance = match fortune {
                1 => 0.14,
                2 => 0.25,
                f if f >= 3 => 1.0,
                _ => 0.10,
            };
            return if rng.chance(chance) {
                one("minecraft:flint")
            } else {
                one("minecraft:gravel")
            };
        }
        Some("glowstone") => {
            return vec![(
                "minecraft:glowstone_dust".into(),
                fallback_uniform_bonus(rng, 2, 4, fortune, 4),
            )]
        }
        Some("clay") => return vec![("minecraft:clay_ball".into(), 4)],
        Some("bookshelf") => return vec![("minecraft:book".into(), 3)],
        Some("melon_block" | "melon") => {
            return vec![(
                "minecraft:melon_slice".into(),
                fallback_uniform_bonus(rng, 3, 7, fortune, 9),
            )]
        }
        // Bedrock names are swapped vs Horizon's Java ones:
        // the full block is `minecraft:snow` (Java
        // `snow_block`, kept as an alias) and drops 4
        // snowballs; the layer is `minecraft:snow_layer`
        // (Java `snow`). Layer count beyond one is not
        // passed by the caller, so a layer drops its
        // single-layer snowball. Both need a shovel
        // (registry tool 3, level 1), hence the
        // compatible-tool check on these arms.
        Some("snow_layer") => {
            return if tool_compatible {
                one("minecraft:snowball")
            } else {
                Vec::new()
            }
        }
        Some("snow" | "snow_block") => {
            return if tool_compatible {
                vec![("minecraft:snowball".into(), 4)]
            } else {
                Vec::new()
            }
        }
        _ => {}
    }
    // Leaves, by Bedrock registry name: every leaf block
    // ends `_leaves` except `azalea_leaves_flowered` (Java
    // `flowering_azalea_leaves`), which the suffix test
    // alone missed. The sapling-class drop is not always
    // `{wood}_sapling`: `azalea_leaves` drop `azalea`, the
    // flowered block `flowering_azalea`, and
    // `mangrove_leaves` no sapling (stick only;
    // `mangrove_propagule` is not a leaf drop). Oak and
    // dark oak leaves both carry the apple roll. Fortune
    // bonus chances are the exact loot tables (sapling
    // 5/6.25/8.33/10%, jungle 2.5/2.78/3.125/4.17%, apple
    // 0.5/0.55/0.625/0.833%, stick 2/2.2/2.5/3.33% for
    // Fortune 0/I/II/III; past III keeps the III row), as
    // independent pools. Shears take the leaf block itself.
    if let Some(short) = short
        && (short.ends_with("_leaves") || short == "azalea_leaves_flowered")
    {
        if held_tool == 5 {
            return one(&format!("minecraft:{short}"));
        }
        let wood = short.strip_suffix("_leaves").unwrap_or(short);
        let sapling: Option<String> = match short {
            "azalea_leaves" => Some("minecraft:azalea".into()),
            "azalea_leaves_flowered" | "flowering_azalea_leaves" => {
                Some("minecraft:flowering_azalea".into())
            }
            "mangrove_leaves" => None,
            _ => Some(format!("minecraft:{wood}_sapling")),
        };
        let f = fortune.clamp(0, 3) as usize;
        let sapling_chance = if wood == "jungle" {
            [0.025, 0.0278, 0.03125, 0.0417][f]
        } else {
            [0.05, 0.0625, 0.0833, 0.10][f]
        };
        let mut drops = Vec::new();
        if let Some(sapling) = sapling
            && rng.chance(sapling_chance)
        {
            drops.push((sapling, 1));
        }
        if matches!(wood, "oak" | "dark_oak")
            && rng.chance([0.005, 0.0055, 0.00625, 0.00833][f])
        {
            drops.push(("minecraft:apple".into(), 1));
        }
        if rng.chance([0.02, 0.022, 0.025, 0.0333][f]) {
            drops.push(("minecraft:stick".into(), rng.randint(1, 2)));
        }
        return drops;
    }
    // Ores: (item, base lo, base hi, mode) -- mode 0 is
    // base x ore multiplier, 1 uniform base x multiplier,
    // 2 uniform-bonus (redstone: 4..=5 + 0..=fortune,
    // never the multiplier), 3 the gilded-blackstone
    // gamble, 4 fixed (ancient debris). Bedrock
    // `quartz_ore` and lit redstone ore are rows here;
    // they used to fall through to a bare registry x1.
    let ore: Option<(&str, i32, i32, u8)> = match short {
        Some("coal_ore" | "deepslate_coal_ore") => {
            Some(("minecraft:coal", 1, 1, 0))
        }
        Some("diamond_ore" | "deepslate_diamond_ore") => {
            Some(("minecraft:diamond", 1, 1, 0))
        }
        Some("emerald_ore" | "deepslate_emerald_ore") => {
            Some(("minecraft:emerald", 1, 1, 0))
        }
        Some("lapis_ore" | "deepslate_lapis_ore") => {
            Some(("minecraft:lapis_lazuli", 4, 9, 1))
        }
        Some(
            "redstone_ore" | "deepslate_redstone_ore"
            | "lit_redstone_ore" | "lit_deepslate_redstone_ore",
        ) => Some(("minecraft:redstone", 4, 5, 2)),
        Some("amethyst_cluster") => {
            Some(("minecraft:amethyst_shard", 4, 4, 0))
        }
        Some("quartz_ore" | "nether_quartz_ore") => {
            Some(("minecraft:quartz", 1, 1, 0))
        }
        Some("nether_gold_ore") => {
            Some(("minecraft:gold_nugget", 2, 6, 1))
        }
        Some("iron_ore" | "deepslate_iron_ore") => {
            Some(("minecraft:raw_iron", 1, 1, 0))
        }
        Some("gold_ore" | "deepslate_gold_ore") => {
            Some(("minecraft:raw_gold", 1, 1, 0))
        }
        Some("copper_ore" | "deepslate_copper_ore") => {
            Some(("minecraft:raw_copper", 2, 5, 1))
        }
        Some("ancient_debris") => {
            Some(("minecraft:ancient_debris", 1, 1, 4))
        }
        Some("gilded_blackstone") => {
            Some(("minecraft:gold_nugget", 2, 5, 3))
        }
        _ => None,
    };
    if let Some((item, lo, hi, mode)) = ore {
        if !tool_compatible {
            return Vec::new();
        }
        if mode == 3 && !rng.chance(0.1) {
            // Itself, not plain blackstone: the registry
            // drop column is `gilded_blackstone,gold_nugget`.
            return one("minecraft:gilded_blackstone");
        }
        let count = match mode {
            0 => lo * fallback_fortune_multiplier(rng, fortune),
            1 => {
                rng.randint(lo, hi)
                    * fallback_fortune_multiplier(rng, fortune)
            }
            2 => fallback_uniform_bonus(rng, lo, hi, fortune, i32::MAX),
            3 => rng.randint(lo, hi),
            _ => lo,
        };
        return vec![(item.to_string(), count)];
    }
    if tool_gate_blocks {
        return Vec::new();
    }
    // Infested blocks and live coral/fans drop nothing
    // bare (silk above); a live coral block drops its dead
    // variant, the registry column's row.
    if let Some(s) = short
        && s.starts_with("infested_")
    {
        return Vec::new();
    }
    if let Some(s) = short
        && !s.starts_with("dead_")
        && (s.ends_with("_coral")
            || s.ends_with("_coral_fan")
            || s.ends_with("_coral_wall_fan")
            || s.ends_with("_coral_block"))
    {
        return if s.ends_with("_coral_block") {
            vec![(format!("minecraft:dead_{s}"), 1)]
        } else {
            Vec::new()
        };
    }
    match short {
        // Tinted/hard glass drop themselves bare-handed,
        // unlike plain/stained glass (silk-only, empty
        // above); the registry drop is themselves.
        Some(s @ ("tinted_glass" | "hard_glass" | "hard_glass_pane")) => {
            return vec![(format!("minecraft:{s}"), 1)];
        }
        Some(s)
            if s.starts_with("hard_")
                && (s.ends_with("_stained_glass")
                    || s.ends_with("_stained_glass_pane")) =>
        {
            return vec![(format!("minecraft:{s}"), 1)];
        }
        // Silk/shears-only plants and the sculk/amethyst-bud
        // family drop nothing bare; suspicious sand/gravel
        // drop nothing even with silk. Returning the
        // registry row here handed the plant itself out.
        Some(
            "sculk_vein" | "glow_lichen" | "vine" | "hanging_roots"
            | "pale_hanging_moss" | "seagrass" | "tall_seagrass"
            | "sculk" | "sculk_catalyst" | "sculk_sensor"
            | "calibrated_sculk_sensor" | "sculk_shrieker"
            | "small_amethyst_bud" | "medium_amethyst_bud"
            | "large_amethyst_bud" | "turtle_egg" | "mushroom_stem"
            | "suspicious_sand" | "suspicious_gravel"
            | "frog_spawn" | "frogspawn" | "beehive" | "bee_nest",
        ) => return Vec::new(),
        Some("sea_lantern") => {
            return vec![(
                "minecraft:prismarine_crystals".into(),
                fallback_uniform_bonus(rng, 2, 3, fortune, 5),
            )]
        }
        // Soul campfire drops soul soil, not charcoal;
        // plain campfire 2 charcoal.
        Some("campfire") => {
            return vec![("minecraft:charcoal".into(), 2)];
        }
        Some("soul_campfire") => return one("minecraft:soul_soil"),
        // Ender chest: 8 obsidian bare (silk above); the
        // registry fallback gave a single obsidian.
        Some("ender_chest") => {
            return vec![("minecraft:obsidian".into(), 8)];
        }
        // Empty registry drop, but vanilla drops the block
        // itself; the Bedrock dripleaf item keeps the
        // `_block` suffix.
        Some("chiseled_bookshelf") => {
            return one("minecraft:chiseled_bookshelf");
        }
        Some("small_dripleaf" | "small_dripleaf_block") => {
            return one("minecraft:small_dripleaf_block");
        }
        Some("crimson_nylium" | "warped_nylium") => {
            return one("minecraft:netherrack");
        }
        // Pitcher crop by growth: immature breaks back into
        // the pod that was planted, mature into the plant;
        // the registry fallback always gave the mature
        // plant, even at growth 0.
        Some("pitcher_crop") => {
            return one(if growth >= 4 {
                "minecraft:pitcher_plant"
            } else {
                "minecraft:pitcher_pod"
            });
        }
        // Mushroom blocks drop 0..=2 mushrooms bare (silk
        // keeps the block, above); the registry fallback
        // gave exactly one every time.
        Some("brown_mushroom_block" | "red_mushroom_block") => {
            let item = if short == Some("brown_mushroom_block") {
                "minecraft:brown_mushroom"
            } else {
                "minecraft:red_mushroom"
            };
            let count = rng.randint(0, 2);
            return if count > 0 {
                vec![(item.into(), count)]
            } else {
                Vec::new()
            };
        }
        // Creaking heart: 1..=3 resin clumps bare, Fortune
        // raises the maximum by 1 per level; silk keeps the
        // heart itself (above).
        Some("creaking_heart") => {
            return vec![(
                "minecraft:resin_clump".into(),
                fallback_uniform_bonus(rng, 1, 3, fortune, i32::MAX),
            )]
        }
        // Crops by growth stage. Mature ranges: wheat
        // 1 + 0..=3 seeds, carrots/potatoes 1..=4,
        // beetroot 1 + 0..=3 seeds, nether wart 2..=4;
        // Fortune raises each maximum by its level.
        Some("wheat") => {
            if growth < 7 {
                return one("minecraft:wheat_seeds");
            }
            let mut drops = one("minecraft:wheat");
            let seeds = rng.randint(0, 3 + fortune);
            if seeds > 0 {
                drops.push(("minecraft:wheat_seeds".into(), seeds));
            }
            return drops;
        }
        Some("carrots") => {
            return vec![(
                "minecraft:carrot".into(),
                if growth >= 7 {
                    1 + rng.randint(0, 3 + fortune)
                } else {
                    1
                },
            )];
        }
        Some("potatoes") => {
            let mut drops = vec![(
                "minecraft:potato".into(),
                if growth >= 7 {
                    1 + rng.randint(0, 3 + fortune)
                } else {
                    1
                },
            )];
            if growth >= 7 && rng.chance(0.02) {
                drops.push(("minecraft:poisonous_potato".into(), 1));
            }
            return drops;
        }
        Some("beetroots" | "beetroot") => {
            if growth < 3 {
                return one("minecraft:beetroot_seeds");
            }
            let mut drops = one("minecraft:beetroot");
            let seeds = rng.randint(0, 3 + fortune);
            if seeds > 0 {
                drops.push(("minecraft:beetroot_seeds".into(), seeds));
            }
            return drops;
        }
        Some("nether_wart") => {
            return vec![(
                "minecraft:nether_wart".into(),
                if growth >= 3 {
                    2 + rng.randint(0, 2 + fortune)
                } else {
                    1
                },
            )];
        }
        // Fortune adds 0..=level beans/berries on the
        // mature base (uniform bonus, like the crops).
        Some("cocoa") => {
            return vec![(
                "minecraft:cocoa_beans".into(),
                if growth >= 2 {
                    fallback_uniform_bonus(rng, 3, 3, fortune, i32::MAX)
                } else {
                    1
                },
            )];
        }
        Some("sweet_berry_bush") => {
            return match growth {
                3 => vec![(
                    "minecraft:sweet_berries".into(),
                    fallback_uniform_bonus(rng, 2, 3, fortune, i32::MAX),
                )],
                2 => vec![(
                    "minecraft:sweet_berries".into(),
                    fallback_uniform_bonus(rng, 1, 2, fortune, i32::MAX),
                )],
                _ => Vec::new(),
            };
        }
        // Dead bush: sticks 0..=2 (+0..=fortune), nothing
        // else; silk takes the bush itself (above).
        Some("dead_bush" | "deadbush") => {
            let count =
                fallback_uniform_bonus(rng, 0, 2, fortune, i32::MAX);
            return if count > 0 {
                vec![("minecraft:stick".into(), count)]
            } else {
                Vec::new()
            };
        }
        // Cobweb without silk drops string (the harvest
        // gate above already refused a bare hand).
        Some("cobweb" | "web") => return one("minecraft:string"),
        Some("melon_stem") => return one("minecraft:melon_seeds"),
        Some("pumpkin_stem") => return one("minecraft:pumpkin_seeds"),
        Some(
            "tall_grass" | "large_fern" | "grass" | "short_grass"
            | "tallgrass" | "fern",
        ) => {
            // Command-level Fortune keeps scaling the
            // chance, but a probability past 1 is not one:
            // clamp instead of handing `chance` p > 1.
            return if rng.chance((0.125 + 0.03 * fortune as f64).min(1.0)) {
                one("minecraft:wheat_seeds")
            } else {
                Vec::new()
            };
        }
        _ => {}
    }
    match registry_drop {
        Some(Some(drop)) => vec![(drop, 1)],
        Some(None) => Vec::new(),
        None => one(block_name),
    }
}

#[cfg(test)]
mod bedrock_block_drops_tests {
    use super::*;

    struct NoRng;
    impl DropRng for NoRng {
        fn chance(&mut self, _p: f64) -> bool {
            false
        }
        fn randint(&mut self, lo: i32, _hi: i32) -> i32 {
            lo
        }
    }

    struct AllRng;
    impl DropRng for AllRng {
        fn chance(&mut self, _p: f64) -> bool {
            true
        }
        fn randint(&mut self, lo: i32, _hi: i32) -> i32 {
            lo
        }
    }

    /// Every chance hits, every count rolls its maximum:
    /// pins fortune/crop maxima and caps exactly.
    struct MaxRng;
    impl DropRng for MaxRng {
        fn chance(&mut self, _p: f64) -> bool {
            true
        }
        fn randint(&mut self, _lo: i32, hi: i32) -> i32 {
            hi
        }
    }

    /// Records the exact chance probabilities asked for.
    struct ChanceLog(Vec<f64>);
    impl DropRng for ChanceLog {
        fn chance(&mut self, p: f64) -> bool {
            self.0.push(p);
            false
        }
        fn randint(&mut self, lo: i32, _hi: i32) -> i32 {
            lo
        }
    }

    #[test]
    fn bedrock_leaf_names_drop_their_registry_sapling_class() {
        let drop = |name: &str, held_tool: i32| {
            bedrock_block_drops(name, true, held_tool, false, None, &mut AllRng)
        };
        // Azalea leaves drop the plant, never an invented
        // `azalea_sapling`; the flowered block (no `_leaves`
        // suffix) drops `flowering_azalea`, and without shears
        // never itself.
        assert_eq!(
            drop("minecraft:azalea_leaves", 0),
            vec![
                ("minecraft:azalea".to_string(), 1),
                ("minecraft:stick".to_string(), 1)
            ]
        );
        assert_eq!(
            drop("minecraft:azalea_leaves_flowered", 0),
            vec![
                ("minecraft:flowering_azalea".to_string(), 1),
                ("minecraft:stick".to_string(), 1)
            ]
        );
        assert!(bedrock_block_drops(
            "minecraft:azalea_leaves_flowered",
            true,
            0,
            false,
            None,
            &mut NoRng
        )
        .is_empty());
        // Shears (held tool 5) take the leaf block itself.
        assert_eq!(
            drop("minecraft:azalea_leaves_flowered", 5),
            vec![("minecraft:azalea_leaves_flowered".to_string(), 1)]
        );
        // Mangrove leaves have no sapling drop, stick only.
        assert_eq!(
            drop("minecraft:mangrove_leaves", 0),
            vec![("minecraft:stick".to_string(), 1)]
        );
        // Dark oak carries the apple roll like oak.
        assert_eq!(
            drop("minecraft:dark_oak_leaves", 0),
            vec![
                ("minecraft:dark_oak_sapling".to_string(), 1),
                ("minecraft:apple".to_string(), 1),
                ("minecraft:stick".to_string(), 1)
            ]
        );
        // A bare Bedrock name resolves (and does not slice past
        // its end); a foreign namespace keeps its identity.
        assert_eq!(
            drop("oak_leaves", 0),
            vec![
                ("minecraft:oak_sapling".to_string(), 1),
                ("minecraft:apple".to_string(), 1),
                ("minecraft:stick".to_string(), 1)
            ]
        );
        assert_eq!(
            drop("custom:oak_leaves", 0),
            vec![("custom:oak_leaves".to_string(), 1)]
        );
    }

    #[test]
    fn tinted_and_hard_glass_self_drop_plain_and_stained_do_not() {
        // Registry drop is themselves; the blanket `_glass`
        // early return used to swallow them.
        for name in [
            "minecraft:tinted_glass",
            "minecraft:hard_glass",
            "minecraft:hard_glass_pane",
            "minecraft:hard_black_stained_glass",
            "minecraft:hard_black_stained_glass_pane",
        ] {
            let registry = Some(Some(name.to_string()));
            assert_eq!(
                bedrock_block_drops(name, true, 0, false, registry, &mut NoRng),
                vec![(name.to_string(), 1)],
                "{name}"
            );
        }
        // Plain/stained glass stays silk-only (no bare drop),
        // even with a registry row naming itself.
        for name in [
            "minecraft:glass",
            "minecraft:glass_pane",
            "minecraft:black_stained_glass",
            "minecraft:black_stained_glass_pane",
        ] {
            let registry = Some(Some(name.to_string()));
            assert!(
                bedrock_block_drops(name, true, 0, false, registry, &mut NoRng)
                    .is_empty(),
                "{name}"
            );
        }
        // Gilded blackstone's 90% arm is itself, never plain
        // blackstone; the 10% arm is 2..=5 gold nuggets.
        assert_eq!(
            bedrock_block_drops(
                "minecraft:gilded_blackstone",
                true,
                0,
                false,
                None,
                &mut NoRng
            ),
            vec![("minecraft:gilded_blackstone".to_string(), 1)]
        );
        assert_eq!(
            bedrock_block_drops(
                "minecraft:gilded_blackstone",
                true,
                0,
                false,
                None,
                &mut AllRng
            ),
            vec![("minecraft:gold_nugget".to_string(), 2)]
        );
    }

    #[test]
    fn packed_and_blue_ice_drop_themselves_with_a_pickaxe_plain_ice_does_not() {
        // Registry rows carry no drop column entry for any ice
        // (`packed_ice|...|||`), so the caller passes
        // `Some(None)`; packed/blue must still self-drop when the
        // pickaxe gate passes, and drop nothing by hand.
        for name in ["minecraft:packed_ice", "minecraft:blue_ice"] {
            assert_eq!(
                bedrock_block_drops(name, true, 1, false, Some(None), &mut NoRng),
                vec![(name.to_string(), 1)],
                "{name}"
            );
            assert!(
                bedrock_block_drops(name, false, 0, true, Some(None), &mut NoRng)
                    .is_empty(),
                "{name} by hand"
            );
        }
        // Plain ice stays silk-only: no bare drop even with a
        // pickaxe (silk is handled by the caller, not here).
        assert!(bedrock_block_drops(
            "minecraft:ice",
            true,
            1,
            false,
            Some(None),
            &mut NoRng
        )
        .is_empty());
    }

    #[test]
    fn bedrock_snow_names_drop_snowballs_not_java_counts() {
        // Full Bedrock snow block: 4 snowballs (Java `snow_block`),
        // with a shovel (held tool 3, the compatible gate).
        assert_eq!(
            bedrock_block_drops("minecraft:snow", true, 3, false, None, &mut NoRng),
            vec![("minecraft:snowball".to_string(), 4)]
        );
        // Bedrock snow layer: 1 snowball, never the layer item
        // itself via the registry/identity fallback.
        assert_eq!(
            bedrock_block_drops(
                "minecraft:snow_layer",
                true,
                3,
                false,
                None,
                &mut NoRng
            ),
            vec![("minecraft:snowball".to_string(), 1)]
        );
        // Without a shovel neither drops anything: the caller
        // passes `tool_gate_blocks` for exactly this, but these
        // arms used to return before that check.
        for name in ["minecraft:snow", "minecraft:snow_layer"] {
            assert!(
                bedrock_block_drops(name, false, 0, true, None, &mut NoRng).is_empty(),
                "{name} by hand"
            );
            assert!(
                bedrock_block_drops(name, false, 1, true, None, &mut NoRng).is_empty(),
                "{name} with a pickaxe"
            );
        }
    }

    // No-bundle parity with the local duplicate: every
    // test below passes an empty registry drop
    // (`Some(None)`) unless stated, so the fallback table
    // itself -- not the registry -- answers.
    fn ctx_drop(
        name: &str,
        compat: bool,
        held_tool: i32,
        gate: bool,
        registry: Option<Option<String>>,
        context: BedrockBlockDropContext<'_>,
        rng: &mut dyn DropRng,
    ) -> Vec<(String, i32)> {
        bedrock_block_drops_with_context(
            name, compat, held_tool, gate, registry, context, rng,
        )
    }

    #[test]
    fn silk_fallback_covers_every_row_beyond_glass_and_ice() {
        let silk = BedrockBlockDropContext {
            silk_touch: true,
            ..Default::default()
        };
        for (name, item) in [
            ("minecraft:stone", "minecraft:stone"),
            ("minecraft:deepslate", "minecraft:deepslate"),
            ("minecraft:grass_block", "minecraft:grass_block"),
            ("minecraft:mycelium", "minecraft:mycelium"),
            ("minecraft:podzol", "minecraft:podzol"),
            ("minecraft:grass_path", "minecraft:grass_path"),
            ("minecraft:diamond_ore", "minecraft:diamond_ore"),
            ("minecraft:deepslate_lapis_ore", "minecraft:deepslate_lapis_ore"),
            ("minecraft:quartz_ore", "minecraft:quartz_ore"),
            ("minecraft:lit_redstone_ore", "minecraft:redstone_ore"),
            (
                "minecraft:lit_deepslate_redstone_ore",
                "minecraft:deepslate_redstone_ore",
            ),
            ("minecraft:ancient_debris", "minecraft:ancient_debris"),
            ("minecraft:packed_ice", "minecraft:packed_ice"),
            ("minecraft:blue_ice", "minecraft:blue_ice"),
            ("minecraft:snow", "minecraft:snow"),
            ("minecraft:snow_layer", "minecraft:snow_layer"),
            ("minecraft:glowstone", "minecraft:glowstone"),
            ("minecraft:sea_lantern", "minecraft:sea_lantern"),
            ("minecraft:melon_block", "minecraft:melon_block"),
            ("minecraft:bookshelf", "minecraft:bookshelf"),
            ("minecraft:campfire", "minecraft:campfire"),
            ("minecraft:soul_campfire", "minecraft:soul_campfire"),
            ("minecraft:bee_nest", "minecraft:bee_nest"),
            ("minecraft:beehive", "minecraft:beehive"),
            ("minecraft:ender_chest", "minecraft:ender_chest"),
            ("minecraft:gilded_blackstone", "minecraft:gilded_blackstone"),
            ("minecraft:creaking_heart", "minecraft:creaking_heart"),
            ("minecraft:crimson_nylium", "minecraft:crimson_nylium"),
            ("minecraft:warped_nylium", "minecraft:warped_nylium"),
            ("minecraft:sculk", "minecraft:sculk"),
            ("minecraft:sculk_catalyst", "minecraft:sculk_catalyst"),
            ("minecraft:sculk_sensor", "minecraft:sculk_sensor"),
            (
                "minecraft:calibrated_sculk_sensor",
                "minecraft:calibrated_sculk_sensor",
            ),
            ("minecraft:sculk_shrieker", "minecraft:sculk_shrieker"),
            ("minecraft:sculk_vein", "minecraft:sculk_vein"),
            ("minecraft:glow_lichen", "minecraft:glow_lichen"),
            ("minecraft:vine", "minecraft:vine"),
            ("minecraft:hanging_roots", "minecraft:hanging_roots"),
            ("minecraft:pale_hanging_moss", "minecraft:pale_hanging_moss"),
            ("minecraft:seagrass", "minecraft:seagrass"),
            ("minecraft:tall_seagrass", "minecraft:tall_seagrass"),
            ("minecraft:grass", "minecraft:grass"),
            ("minecraft:fern", "minecraft:fern"),
            ("minecraft:amethyst_cluster", "minecraft:amethyst_cluster"),
            ("minecraft:small_amethyst_bud", "minecraft:small_amethyst_bud"),
            (
                "minecraft:medium_amethyst_bud",
                "minecraft:medium_amethyst_bud",
            ),
            ("minecraft:large_amethyst_bud", "minecraft:large_amethyst_bud"),
            ("minecraft:turtle_egg", "minecraft:turtle_egg"),
            ("minecraft:sniffer_egg", "minecraft:sniffer_egg"),
            ("minecraft:web", "minecraft:web"),
            ("minecraft:frog_spawn", "minecraft:frog_spawn"),
            ("minecraft:deadbush", "minecraft:deadbush"),
            ("minecraft:dirt_with_roots", "minecraft:dirt_with_roots"),
            (
                "minecraft:azalea_leaves_flowered",
                "minecraft:azalea_leaves_flowered",
            ),
            ("minecraft:oak_leaves", "minecraft:oak_leaves"),
            ("minecraft:clay", "minecraft:clay"),
            ("minecraft:gravel", "minecraft:gravel"),
            ("minecraft:mushroom_stem", "minecraft:mushroom_stem"),
            (
                "minecraft:brown_mushroom_block",
                "minecraft:brown_mushroom_block",
            ),
            (
                "minecraft:red_mushroom_block",
                "minecraft:red_mushroom_block",
            ),
            ("minecraft:end_stone", "minecraft:end_stone"),
            ("minecraft:infested_stone", "minecraft:infested_stone"),
            ("minecraft:brain_coral", "minecraft:brain_coral"),
            (
                "minecraft:brain_coral_wall_fan",
                "minecraft:brain_coral_fan",
            ),
            (
                "minecraft:brain_coral_block",
                "minecraft:brain_coral_block",
            ),
            ("minecraft:tinted_glass", "minecraft:tinted_glass"),
            (
                "minecraft:hard_black_stained_glass",
                "minecraft:hard_black_stained_glass",
            ),
        ] {
            assert_eq!(
                ctx_drop(name, true, 1, false, Some(None), silk, &mut NoRng),
                vec![(item.to_string(), 1)],
                "{name} with silk"
            );
        }
        // Harvest gate still decides: silk on a too-low or
        // wrong tool drops nothing, never the plain drop;
        // budding amethyst is unobtainable even with silk.
        for name in ["minecraft:stone", "minecraft:diamond_ore"] {
            assert!(
                ctx_drop(name, false, 1, true, Some(None), silk, &mut NoRng)
                    .is_empty(),
                "{name} silk below harvest level"
            );
        }
        assert!(ctx_drop(
            "minecraft:budding_amethyst",
            true,
            1,
            false,
            Some(None),
            silk,
            &mut NoRng
        )
        .is_empty());
    }

    #[test]
    fn fortune_fallback_ore_multiplier_and_uniform_bonus_caps() {
        let f3 = BedrockBlockDropContext {
            fortune: 3,
            ..Default::default()
        };
        let max = |name: &str| {
            ctx_drop(name, true, 1, false, Some(None), f3, &mut MaxRng)
        };
        // Ore multiplier at its maximum (x4 at Fortune III),
        // incl. the Bedrock `quartz_ore` spelling.
        for (name, item, count) in [
            ("minecraft:diamond_ore", "minecraft:diamond", 4),
            ("minecraft:coal_ore", "minecraft:coal", 4),
            ("minecraft:emerald_ore", "minecraft:emerald", 4),
            ("minecraft:iron_ore", "minecraft:raw_iron", 4),
            ("minecraft:gold_ore", "minecraft:raw_gold", 4),
            ("minecraft:quartz_ore", "minecraft:quartz", 4),
            ("minecraft:lapis_ore", "minecraft:lapis_lazuli", 36),
            ("minecraft:copper_ore", "minecraft:raw_copper", 20),
            ("minecraft:nether_gold_ore", "minecraft:gold_nugget", 24),
            ("minecraft:amethyst_cluster", "minecraft:amethyst_shard", 16),
        ] {
            assert_eq!(max(name), vec![(item.to_string(), count)], "{name}");
        }
        // Uniform-bonus family: exact caps, never multiplied.
        for (name, item, count) in [
            ("minecraft:redstone_ore", "minecraft:redstone", 8),
            ("minecraft:lit_redstone_ore", "minecraft:redstone", 8),
            ("minecraft:glowstone", "minecraft:glowstone_dust", 4),
            ("minecraft:sea_lantern", "minecraft:prismarine_crystals", 5),
            ("minecraft:melon_block", "minecraft:melon_slice", 9),
            ("minecraft:creaking_heart", "minecraft:resin_clump", 6),
        ] {
            assert_eq!(max(name), vec![(item.to_string(), count)], "{name}");
        }
        // Minimum rolls stay vanilla; ancient debris is
        // fixed; gravel flint is certain at Fortune III.
        assert_eq!(
            ctx_drop(
                "minecraft:diamond_ore",
                true,
                1,
                false,
                Some(None),
                f3,
                &mut NoRng
            ),
            vec![("minecraft:diamond".to_string(), 1)]
        );
        assert_eq!(
            max("minecraft:ancient_debris"),
            vec![("minecraft:ancient_debris".to_string(), 1)]
        );
        assert_eq!(
            max("minecraft:gravel"),
            vec![("minecraft:flint".to_string(), 1)]
        );
        assert_eq!(
            ctx_drop(
                "minecraft:gravel",
                true,
                3,
                false,
                Some(None),
                BedrockBlockDropContext::default(),
                &mut NoRng
            ),
            vec![("minecraft:gravel".to_string(), 1)]
        );
        // Below harvest level an ore drops nothing, fortune
        // or not.
        assert!(ctx_drop(
            "minecraft:diamond_ore",
            false,
            1,
            true,
            Some(None),
            f3,
            &mut MaxRng
        )
        .is_empty());
    }

    #[test]
    fn crop_fallback_reads_growth_and_age_with_fortune() {
        let at = |name: &str, growth: &str, fortune: i32| {
            ctx_drop(
                name,
                true,
                0,
                false,
                Some(None),
                BedrockBlockDropContext {
                    fortune,
                    state_properties: &[("growth", growth)],
                    ..Default::default()
                },
                &mut MaxRng,
            )
        };
        // Mature wheat: wheat + 0..=3 seeds, Fortune III
        // raises the seed maximum to 6; immature is seeds.
        assert_eq!(
            at("minecraft:wheat", "7", 3),
            vec![
                ("minecraft:wheat".to_string(), 1),
                ("minecraft:wheat_seeds".to_string(), 6),
            ]
        );
        assert_eq!(
            at("minecraft:wheat", "3", 3),
            vec![("minecraft:wheat_seeds".to_string(), 1)]
        );
        // The Java `age` alias alone also decides growth.
        assert_eq!(
            ctx_drop(
                "minecraft:wheat",
                true,
                0,
                false,
                Some(None),
                BedrockBlockDropContext {
                    state_properties: &[("age", "7")],
                    ..Default::default()
                },
                &mut MaxRng
            ),
            vec![
                ("minecraft:wheat".to_string(), 1),
                ("minecraft:wheat_seeds".to_string(), 3),
            ]
        );
        assert_eq!(
            at("minecraft:carrots", "7", 3),
            vec![("minecraft:carrot".to_string(), 7)]
        );
        assert_eq!(
            at("minecraft:carrots", "0", 3),
            vec![("minecraft:carrot".to_string(), 1)]
        );
        // Mature potatoes carry the poisonous roll.
        assert_eq!(
            at("minecraft:potatoes", "7", 0),
            vec![
                ("minecraft:potato".to_string(), 4),
                ("minecraft:poisonous_potato".to_string(), 1),
            ]
        );
        assert_eq!(
            at("minecraft:beetroot", "3", 0),
            vec![
                ("minecraft:beetroot".to_string(), 1),
                ("minecraft:beetroot_seeds".to_string(), 3),
            ]
        );
        assert_eq!(
            at("minecraft:beetroot", "2", 0),
            vec![("minecraft:beetroot_seeds".to_string(), 1)]
        );
        assert_eq!(
            at("minecraft:nether_wart", "3", 3),
            vec![("minecraft:nether_wart".to_string(), 7)]
        );
        assert_eq!(
            at("minecraft:nether_wart", "2", 3),
            vec![("minecraft:nether_wart".to_string(), 1)]
        );
        assert_eq!(
            at("minecraft:cocoa", "2", 3),
            vec![("minecraft:cocoa_beans".to_string(), 6)]
        );
        assert_eq!(
            at("minecraft:cocoa", "1", 3),
            vec![("minecraft:cocoa_beans".to_string(), 1)]
        );
        assert_eq!(
            at("minecraft:sweet_berry_bush", "3", 3),
            vec![("minecraft:sweet_berries".to_string(), 6)]
        );
        assert_eq!(
            at("minecraft:sweet_berry_bush", "2", 0),
            vec![("minecraft:sweet_berries".to_string(), 2)]
        );
        assert!(at("minecraft:sweet_berry_bush", "1", 3).is_empty());
        assert_eq!(
            at("minecraft:pitcher_crop", "4", 0),
            vec![("minecraft:pitcher_plant".to_string(), 1)]
        );
        assert_eq!(
            at("minecraft:pitcher_crop", "3", 0),
            vec![("minecraft:pitcher_pod".to_string(), 1)]
        );
        assert_eq!(
            at("minecraft:deadbush", "0", 3),
            vec![("minecraft:stick".to_string(), 5)]
        );
    }

    #[test]
    fn plain_fallback_rows_the_duplicate_owned() {
        let plain = BedrockBlockDropContext::default();
        let drop = |name: &str, registry: Option<Option<String>>| {
            ctx_drop(name, true, 1, false, registry, plain, &mut MaxRng)
        };
        // Double slabs x2: registry single, else transform
        // (petrified oak drops oak slabs).
        assert_eq!(
            drop(
                "minecraft:stone_brick_double_slab",
                Some(Some("minecraft:stone_brick_slab".into()))
            ),
            vec![("minecraft:stone_brick_slab".to_string(), 2)]
        );
        assert_eq!(
            drop("minecraft:petrified_oak_double_slab", Some(None)),
            vec![("minecraft:oak_slab".to_string(), 2)]
        );
        assert_eq!(
            drop("minecraft:double_cut_copper_slab", Some(None)),
            vec![("minecraft:cut_copper_slab".to_string(), 2)]
        );
        // Dead coral itself / fan item; live coral block its
        // dead variant, live coral/fan and infested nothing.
        assert_eq!(
            drop("minecraft:dead_brain_coral_wall_fan", Some(None)),
            vec![("minecraft:dead_brain_coral_fan".to_string(), 1)]
        );
        assert_eq!(
            drop("minecraft:brain_coral_block", Some(None)),
            vec![("minecraft:dead_brain_coral_block".to_string(), 1)]
        );
        for name in [
            "minecraft:brain_coral",
            "minecraft:brain_coral_fan",
            "minecraft:infested_stone",
            "minecraft:sculk",
            "minecraft:small_amethyst_bud",
            "minecraft:turtle_egg",
            "minecraft:mushroom_stem",
            "minecraft:suspicious_gravel",
            "minecraft:frog_spawn",
            "minecraft:sculk_vein",
            "minecraft:glow_lichen",
            "minecraft:vine",
            "minecraft:seagrass",
            "minecraft:tall_seagrass",
        ] {
            assert!(drop(name, Some(None)).is_empty(), "{name} bare");
        }
        // Bee nest/hive empty bare even though the registry
        // column names the hive itself.
        for name in ["minecraft:bee_nest", "minecraft:beehive"] {
            assert!(
                drop(name, Some(Some(name.into()))).is_empty(),
                "{name} bare"
            );
        }
        for (name, item, count) in [
            ("minecraft:campfire", "minecraft:charcoal", 2),
            ("minecraft:soul_campfire", "minecraft:soul_soil", 1),
            ("minecraft:ender_chest", "minecraft:obsidian", 8),
            (
                "minecraft:chiseled_bookshelf",
                "minecraft:chiseled_bookshelf",
                1,
            ),
            (
                "minecraft:small_dripleaf_block",
                "minecraft:small_dripleaf_block",
                1,
            ),
            ("minecraft:crimson_nylium", "minecraft:netherrack", 1),
            (
                "minecraft:brown_mushroom_block",
                "minecraft:brown_mushroom",
                2,
            ),
            ("minecraft:web", "minecraft:string", 1),
            ("minecraft:melon_stem", "minecraft:melon_seeds", 1),
            ("minecraft:pumpkin_stem", "minecraft:pumpkin_seeds", 1),
            ("minecraft:tallgrass", "minecraft:wheat_seeds", 1),
            ("minecraft:fern", "minecraft:wheat_seeds", 1),
        ] {
            assert_eq!(
                drop(name, Some(None)),
                vec![(item.to_string(), count)],
                "{name}"
            );
        }
        // Mushroom blocks can drop nothing; grass seed
        // chance can miss.
        assert!(ctx_drop(
            "minecraft:red_mushroom_block",
            true,
            2,
            false,
            Some(None),
            plain,
            &mut NoRng
        )
        .is_empty());
        assert!(ctx_drop(
            "minecraft:grass",
            true,
            0,
            false,
            Some(None),
            plain,
            &mut NoRng
        )
        .is_empty());
        // Harvest gate: ender chest / cobweb / double slab
        // by hand drop nothing.
        for name in [
            "minecraft:ender_chest",
            "minecraft:web",
            "minecraft:stone_brick_double_slab",
        ] {
            assert!(
                ctx_drop(name, false, 0, true, Some(None), plain, &mut MaxRng)
                    .is_empty(),
                "{name} by hand"
            );
        }
    }

    #[test]
    fn leaf_fallback_fortune_chances_are_the_loot_tables() {
        let chances = |name: &str, fortune: i32| {
            let mut rng = ChanceLog(Vec::new());
            let drops = ctx_drop(
                name,
                true,
                0,
                false,
                Some(None),
                BedrockBlockDropContext {
                    fortune,
                    ..Default::default()
                },
                &mut rng,
            );
            assert!(drops.is_empty(), "{name} all chances miss");
            rng.0
        };
        // Oak: sapling, apple, stick pools at Fortune III.
        assert_eq!(
            chances("minecraft:oak_leaves", 3),
            vec![0.10, 0.00833, 0.0333]
        );
        assert_eq!(
            chances("minecraft:oak_leaves", 0),
            vec![0.05, 0.005, 0.02]
        );
        // Jungle sapling table, no apple pool.
        assert_eq!(
            chances("minecraft:jungle_leaves", 3),
            vec![0.0417, 0.0333]
        );
        // Mangrove: stick pool only, never a propagule.
        assert_eq!(chances("minecraft:mangrove_leaves", 3), vec![0.0333]);
        assert_eq!(
            ctx_drop(
                "minecraft:mangrove_leaves",
                true,
                0,
                false,
                Some(None),
                BedrockBlockDropContext {
                    fortune: 3,
                    ..Default::default()
                },
                &mut MaxRng
            ),
            vec![("minecraft:stick".to_string(), 2)]
        );
    }

    #[test]
    fn grass_seed_chance_scales_with_fortune_but_never_past_one() {
        let asked = |fortune: i32| {
            let mut rng = ChanceLog(Vec::new());
            let drops = ctx_drop(
                "minecraft:tallgrass",
                true,
                0,
                false,
                Some(None),
                BedrockBlockDropContext {
                    fortune,
                    ..Default::default()
                },
                &mut rng,
            );
            assert!(drops.is_empty(), "chance misses");
            rng.0
        };
        // 12.5% base, +3% per Fortune level.
        assert_eq!(asked(0), vec![0.125]);
        let f3 = asked(3);
        assert_eq!(f3.len(), 1);
        assert!((f3[0] - 0.215).abs() < 1e-12, "{f3:?}");
        // Command-level Fortune saturates at certainty,
        // never a probability above 1.
        assert_eq!(asked(100), vec![1.0]);
    }

    #[test]
    fn fallback_exact_chances_and_plain_count_minima() {
        // Gravel flint probability is the duplicate's exact
        // table, saturating at Fortune III and past it.
        for (fortune, chance) in
            [(0, 0.10), (1, 0.14), (2, 0.25), (3, 1.0), (4, 1.0)]
        {
            let mut rng = ChanceLog(Vec::new());
            let drops = ctx_drop(
                "minecraft:gravel",
                true,
                3,
                false,
                Some(None),
                BedrockBlockDropContext {
                    fortune,
                    ..Default::default()
                },
                &mut rng,
            );
            assert_eq!(rng.0, vec![chance], "fortune {fortune}");
            assert_eq!(drops, vec![("minecraft:gravel".to_string(), 1)]);
        }
        // Plain duplicate-owned counts and uniform-bonus
        // minima at the lowest roll; silk-only glass/ice
        // stay empty bare.
        let plain = BedrockBlockDropContext::default();
        for (name, item, count) in [
            ("minecraft:clay", "minecraft:clay_ball", 4),
            ("minecraft:bookshelf", "minecraft:book", 3),
            ("minecraft:stone", "minecraft:cobblestone", 1),
            ("minecraft:deepslate", "minecraft:cobbled_deepslate", 1),
            ("minecraft:grass_block", "minecraft:dirt", 1),
            ("minecraft:snow", "minecraft:snowball", 4),
            ("minecraft:snow_layer", "minecraft:snowball", 1),
            ("minecraft:glowstone", "minecraft:glowstone_dust", 2),
            ("minecraft:sea_lantern", "minecraft:prismarine_crystals", 2),
            ("minecraft:melon_block", "minecraft:melon_slice", 3),
            ("minecraft:redstone_ore", "minecraft:redstone", 4),
        ] {
            assert_eq!(
                ctx_drop(name, true, 1, false, Some(None), plain, &mut NoRng),
                vec![(item.to_string(), count)],
                "{name} minimum"
            );
        }
        for name in [
            "minecraft:glass",
            "minecraft:glass_pane",
            "minecraft:black_stained_glass",
            "minecraft:ice",
        ] {
            assert!(
                ctx_drop(name, true, 1, false, Some(None), plain, &mut NoRng)
                    .is_empty(),
                "{name} bare"
            );
        }
        // Crop minima at maturity: wheat can drop no seeds,
        // carrots/wart/cocoa/berries keep their base counts.
        for (name, growth, item, count) in [
            ("minecraft:wheat", "7", "minecraft:wheat", 1),
            ("minecraft:carrots", "7", "minecraft:carrot", 1),
            ("minecraft:nether_wart", "3", "minecraft:nether_wart", 2),
            ("minecraft:cocoa", "2", "minecraft:cocoa_beans", 3),
            (
                "minecraft:sweet_berry_bush",
                "3",
                "minecraft:sweet_berries",
                2,
            ),
        ] {
            assert_eq!(
                ctx_drop(
                    name,
                    true,
                    0,
                    false,
                    Some(None),
                    BedrockBlockDropContext {
                        state_properties: &[("growth", growth)],
                        ..Default::default()
                    },
                    &mut NoRng
                ),
                vec![(item.to_string(), count)],
                "{name} mature minimum"
            );
        }
    }

    #[test]
    fn fallback_vanilla_rows_never_claim_foreign_or_bare_miss() {
        // A foreign namespace keeps its registry/identity
        // drop: no vanilla silk/fortune row is theirs.
        assert_eq!(
            ctx_drop(
                "custom:diamond_ore",
                true,
                1,
                false,
                Some(Some("custom:gem".into())),
                BedrockBlockDropContext {
                    fortune: 3,
                    ..Default::default()
                },
                &mut MaxRng
            ),
            vec![("custom:gem".to_string(), 1)]
        );
        assert_eq!(
            ctx_drop(
                "custom:grass_block",
                true,
                3,
                false,
                None,
                BedrockBlockDropContext {
                    silk_touch: true,
                    ..Default::default()
                },
                &mut NoRng
            ),
            vec![("custom:grass_block".to_string(), 1)]
        );
        // Bare vanilla spellings resolve like qualified ones.
        assert_eq!(
            ctx_drop(
                "diamond_ore",
                true,
                1,
                false,
                Some(None),
                BedrockBlockDropContext {
                    fortune: 3,
                    ..Default::default()
                },
                &mut MaxRng
            ),
            vec![("minecraft:diamond".to_string(), 4)]
        );
        assert_eq!(
            ctx_drop(
                "stone",
                true,
                1,
                false,
                Some(None),
                BedrockBlockDropContext {
                    silk_touch: true,
                    ..Default::default()
                },
                &mut NoRng
            ),
            vec![("minecraft:stone".to_string(), 1)]
        );
    }
}

#[cfg(test)]
mod production_loot_tests {
    use super::*;

    struct SeqRng(i32);
    impl DropRng for SeqRng {
        fn chance(&mut self, _p: f64) -> bool {
            false
        }
        fn randint(&mut self, lo: i32, _hi: i32) -> i32 {
            self.0 += 1;
            lo + self.0
        }
    }

    #[test]
    fn duplicate_drops_merge_into_one_row_per_item() {
        assert_eq!(
            merge_duplicate_drops(vec![
                ("stick".into(), 1),
                ("minecraft:apple".into(), 1),
                ("minecraft:stick".into(), 2),
                (":stick".into(), 1),
                ("custom:stick".into(), 5),
                ("minecraft:stick[foo=bar]".into(), 1),
                ("minecraft:air".into(), 3),
                ("air[foo=bar]".into(), 3),
                ("".into(), 2),
                // Empty-path ids name no item, whatever the
                // namespace spelling.
                ("minecraft:".into(), 2),
                ("custom:".into(), 2),
                (":".into(), 2),
            ]),
            vec![
                ("minecraft:stick".to_string(), 5),
                ("minecraft:apple".to_string(), 1),
                ("custom:stick".to_string(), 5),
            ]
        );
    }

    #[test]
    fn loot_root_candidates_dedup_by_physical_root() {
        let base = std::env::temp_dir().join(format!(
            "velors-loot-dedup-test-{}",
            std::process::id()
        ));
        let root = base.join("datapack");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(base.join("other")).unwrap();
        let mut candidates = vec![
            root.clone(),
            // Same root through a `..` segment and through an
            // exact repeat: one candidate, first spelling kept.
            base.join("other/../datapack"),
            root.clone(),
            // A different existing root stays, and a missing
            // root stays (its probe is cheap; nothing parses).
            base.clone(),
            base.join("missing"),
            base.join("missing"),
        ];
        #[cfg(unix)]
        {
            // The same root through a symlink (a symlinked
            // exe/bundle dir beside the real cwd) also dedups.
            let link = base.join("link");
            std::os::unix::fs::symlink(&root, &link).unwrap();
            candidates.insert(1, link);
        }
        assert_eq!(
            dedup_loot_roots(candidates),
            vec![root, base.clone(), base.join("missing")]
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn loot_root_loads_and_rolls_block_table() {
        let root = std::env::temp_dir().join(format!(
            "velors-loot-test-{}",
            std::process::id()
        ));
        let blocks = root.join("data/minecraft/loot_table/blocks");
        std::fs::create_dir_all(&blocks).unwrap();
        std::fs::write(
            blocks.join("stone.json"),
            r#"{"pools":[
                {"rolls":1,"entries":[
                    {"type":"minecraft:item","name":"minecraft:cobblestone"}]},
                {"rolls":1,"entries":[
                    {"type":"minecraft:item","name":"minecraft:cobblestone"}]}
            ]}"#,
        )
        .unwrap();
        // Tables filed under the Java name of a Bedrock block
        // whose registry name differs, dropping the Java block
        // item back.
        for (file, item) in [
            ("nether_bricks.json", "minecraft:nether_bricks"),
            ("nether_quartz_ore.json", "minecraft:quartz"),
        ] {
            std::fs::write(
                blocks.join(file),
                format!(
                    r#"{{"pools":[{{"rolls":1,"entries":[
                        {{"type":"minecraft:item","name":"{item}"}}]}}]}}"#
                ),
            )
            .unwrap();
        }
        // A non-vanilla namespace's tables load too
        // (`shared_tables` reads every namespace; the load
        // gate used to demand `data/minecraft/loot_table`).
        let custom = root.join("data/custom/loot_table/blocks");
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(
            custom.join("gem.json"),
            r#"{"pools":[{"rolls":1,"entries":[
                {"type":"minecraft:item","name":"minecraft:emerald"}]}]}"#,
        )
        .unwrap();
        let items = load_loot_items_from(&root).expect("loot root loads");
        assert_eq!(items.loot_table_count(), 4);
        assert!(items.has_loot_table("custom:blocks/gem"));
        assert!(items.has_loot_table("minecraft:blocks/stone"));
        // Both pool entries are the same item: one merged row.
        let drops = loot_block_drops_with(&items, "minecraft:stone", 1, BedrockBlockDropContext::default(), &mut SeqRng(0))
            .expect("stone table rolls");
        assert_eq!(
            merge_duplicate_drops(drops),
            vec![("minecraft:cobblestone".to_string(), 2)]
        );
        // Bedrock names resolve to their Java tables, and the
        // rolled Java block item maps back to the Bedrock id:
        // `nether_brick` rolls `blocks/nether_bricks` and drops
        // `minecraft:nether_brick`, never the Java spelling.
        assert_eq!(
            loot_block_drops_with(&items, "minecraft:nether_brick", 1, BedrockBlockDropContext::default(), &mut SeqRng(0)),
            Some(vec![("minecraft:nether_brick".to_string(), 1)])
        );
        assert_eq!(
            loot_block_drops_with(&items, "minecraft:quartz_ore", 1, BedrockBlockDropContext::default(), &mut SeqRng(0)),
            Some(vec![("minecraft:quartz".to_string(), 1)])
        );
        // The spellings the fallback answers roll the table
        // too: bare, `:path`, and `[state]`-suffixed names
        // (the state value may itself carry a `:`).
        for spelling in [
            "stone",
            ":stone",
            "minecraft:stone[foo=bar]",
            "stone[origin=minecraft:tree]",
        ] {
            assert_eq!(
                merge_duplicate_drops(
                    loot_block_drops_with(&items, spelling, 1, BedrockBlockDropContext::default(), &mut SeqRng(0))
                        .expect("stone spelling rolls its table")
                ),
                vec![("minecraft:cobblestone".to_string(), 2)],
                "{spelling}"
            );
        }
        assert_eq!(
            loot_block_drops_with(&items, "nether_brick[foo=bar]", 1, BedrockBlockDropContext::default(), &mut SeqRng(0)),
            Some(vec![("minecraft:nether_brick".to_string(), 1)])
        );
        // A foreign namespace rolls its own loaded table,
        // never a vanilla one; without one it keeps the
        // fallback (`None`), as do empty/second-colon ids.
        assert_eq!(
            loot_block_drops_with(&items, "custom:gem", 1, BedrockBlockDropContext::default(), &mut SeqRng(0)),
            Some(vec![("minecraft:emerald".to_string(), 1)])
        );
        for no_table in ["custom:stone", "custom:", "", ":", "a:b:c"] {
            assert!(
                loot_block_drops_with(&items, no_table, 1, BedrockBlockDropContext::default(), &mut SeqRng(0)).is_none(),
                "{no_table}"
            );
        }
        for (bedrock, java) in [
            ("minecraft:dirt_with_roots", "minecraft:rooted_dirt"),
            (
                "minecraft:azalea_leaves_flowered",
                "minecraft:flowering_azalea_leaves",
            ),
            ("minecraft:reeds", "minecraft:sugar_cane"),
            ("minecraft:beetroot", "minecraft:beetroots"),
            ("minecraft:lit_furnace", "minecraft:furnace"),
            ("minecraft:lit_pumpkin", "minecraft:jack_o_lantern"),
            ("minecraft:powered_repeater", "minecraft:repeater"),
        ] {
            assert_eq!(loot_table_block_name(bedrock), java, "{bedrock}");
        }
        assert_eq!(
            bedrock_drop_item_name("minecraft:jack_o_lantern"),
            "minecraft:lit_pumpkin"
        );
        // Bare/`:path`/`[state]` rolled names map like the
        // qualified spelling; a foreign namespace never does.
        assert_eq!(bedrock_drop_item_name("cobweb"), "minecraft:web");
        assert_eq!(
            bedrock_drop_item_name(":jack_o_lantern[foo=bar]"),
            "minecraft:lit_pumpkin"
        );
        assert_eq!(
            bedrock_drop_item_name("custom:cobweb"),
            "custom:cobweb"
        );
        // No table: None, so the caller keeps its fallback.
        assert!(
            loot_block_drops_with(&items, "minecraft:dirt", 3, BedrockBlockDropContext::default(), &mut SeqRng(0)).is_none()
        );
        // A root without loot tables loads nothing, never invents.
        assert!(load_loot_items_from(&root.join("nope")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn loot_roll_binds_silk_fortune_and_state_properties() {
        let root = std::env::temp_dir().join(format!(
            "velors-loot-context-test-{}",
            std::process::id()
        ));
        let blocks = root.join("data/minecraft/loot_table/blocks");
        std::fs::create_dir_all(&blocks).unwrap();
        // Silk alternative first, fortune bonus on the plain arm
        // (binomial p=1: fortune III adds exactly 3).
        std::fs::write(
            blocks.join("diamond_ore.json"),
            r#"{"pools":[{"rolls":1,"entries":[
                {"type":"minecraft:alternatives","children":[
                    {"type":"minecraft:item","name":"minecraft:diamond_ore",
                     "condition":{"type":"minecraft:match_tool","predicate":{
                        "predicates":{"minecraft:enchantments":[
                            {"enchantments":"minecraft:silk_touch",
                             "levels":{"min":1}}]}}}},
                    {"type":"minecraft:item","name":"minecraft:diamond",
                     "modifier":[{"type":"minecraft:apply_bonus",
                        "enchantment":"minecraft:fortune",
                        "formula":"minecraft:binomial_with_bonus_count",
                        "parameters":{"extra":0,"probability":1.0}}]}]}]}]}"#,
        )
        .unwrap();
        // State-gated pool: only mature wheat drops wheat.
        std::fs::write(
            blocks.join("wheat.json"),
            r#"{"pools":[{"rolls":1,
                "condition":{"type":"minecraft:block_state_property",
                    "block":"minecraft:wheat","properties":{"age":"7"}},
                "entries":[{"type":"minecraft:item","name":"minecraft:wheat"}]}]}"#,
        )
        .unwrap();
        let items = load_loot_items_from(&root).expect("loot root loads");
        let roll = |block: &str, context: BedrockBlockDropContext<'_>| {
            loot_block_drops_with(&items, block, 1, context, &mut SeqRng(0))
        };
        // Unenchanted: one diamond, as before.
        assert_eq!(
            roll("minecraft:diamond_ore", BedrockBlockDropContext::default()),
            Some(vec![("minecraft:diamond".to_string(), 1)])
        );
        // Silk reaches the TOOL: the ore itself, not the diamond.
        assert_eq!(
            roll(
                "minecraft:diamond_ore",
                BedrockBlockDropContext { silk_touch: true, ..Default::default() }
            ),
            Some(vec![("minecraft:diamond_ore".to_string(), 1)])
        );
        // Fortune reaches apply_bonus: 1 + 3.
        assert_eq!(
            roll(
                "minecraft:diamond_ore",
                BedrockBlockDropContext { fortune: 3, ..Default::default() }
            ),
            Some(vec![("minecraft:diamond".to_string(), 4)])
        );
        // State properties reach the pool condition.
        assert_eq!(
            roll(
                "minecraft:wheat",
                BedrockBlockDropContext {
                    state_properties: &[("age", "7")],
                    ..Default::default()
                }
            ),
            Some(vec![("minecraft:wheat".to_string(), 1)])
        );
        assert_eq!(
            roll(
                "minecraft:wheat",
                BedrockBlockDropContext {
                    state_properties: &[("age", "3")],
                    ..Default::default()
                }
            ),
            Some(vec![])
        );
        assert_eq!(
            roll("minecraft:wheat", BedrockBlockDropContext::default()),
            Some(vec![])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn silk_fallback_drops_glass_and_ice_themselves() {
        // No datapack under cfg(test): the fallback answers silk
        // for its silk-only rows instead of the bare no-drop.
        let silk = BedrockBlockDropContext { silk_touch: true, ..Default::default() };
        for name in ["minecraft:glass", "minecraft:black_stained_glass_pane", "minecraft:ice"] {
            assert_eq!(
                bedrock_block_drops_with_context(
                    name, true, 1, false, Some(None), silk, &mut SeqRng(0)
                ),
                vec![(name.to_string(), 1)],
                "{name} with silk"
            );
            assert!(
                bedrock_block_drops_with_context(
                    name,
                    true,
                    1,
                    false,
                    Some(None),
                    BedrockBlockDropContext::default(),
                    &mut SeqRng(0)
                )
                .is_empty(),
                "{name} without silk"
            );
        }
    }
}

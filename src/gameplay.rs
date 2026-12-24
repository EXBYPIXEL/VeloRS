//! 0.5.5 gameplay logic: vanilla item-use classification, spawn eggs,
//! entity-placing items (armor stand / boats / minecarts / frames),
//! enchantments, armor + toughness + EPF damage math, PvP/knockback,
//! creative-menu ordering and multiplayer attack validation.
//!
//! Pure logic only (no network, no world state): `server.rs` hooks are
//! documented in PARALLEL_NOTES.md. Included from `inventory.rs` as
//! `inventory::gameplay` so parallel workers do not fight over lib.rs.
//!
//! Velors wiring (real path, not snapshots; no `velors_adapter`
//! hop left in this file): the live `damage_after_armor` (server
//! damage + inventory armor path) runs
//! `velors_world::damage_reduction::{after_armor,after_magic}`
//! directly; food helpers call `velors_world::food::FoodData` /
//! `player_food::{can_eat,cause_exhaustion,enough_food_for_manoeuvres}`
//! directly, and vehicle pure rules (boat yaw clamp, cart
//! seat/push/destroy/ignition/fuel/ride) call
//! `velors_gameplay::{boats,minecarts}` directly -- but those
//! helpers in THIS file are NOT LIVE (zero qualified external
//! callers; `player.rs`/`entities.rs` call the same Velors code
//! on their own state). See the wiring audit below; do not read
//! this paragraph as a live-path claim for them. The live
//! `velors_gameplay` calls here are boat/raft and minecart
//! item parsing: `entity_place_item` (server use-item
//! dispatch) reads per-wood boat ids through
//! `velors_gameplay::boats::any_boat_wood` and cart variants
//! through `velors_gameplay::minecarts::CartKind::from_id`
//! (entity id from Velors's `CartKind::id`), with the legacy
//! aux-carrying generic boat ids kept as explicit
//! Bedrock-boundary arms (Velors reads them as no-wood) and
//! the Java-only furnace / item-less spawner carts rejected
//! at that boundary.
//! Enchants run on a real `velors_items::enchant::Enchantments`
//! registry built once from the Bedrock tables below (see
//! `velors_enchants`): costs, weights, compatibility, curse /
//! table tags and table slot costs are Velors calls, and so are
//! the live combat magnitudes -- protection EPF
//! (`minecraft:damage_protection`), sharpness/smite/bane melee
//! bonus (`minecraft:damage`) and Fire Aspect ignite seconds
//! (`minecraft:post_attack`) are evaluated by Velors
//! `modify_value_with` / `ignite_seconds` over effect definitions
//! fed to that registry; only the Bedrock boundary gates (damage
//! kind, mob target class) stay local. Wave 2 extends that to the
//! remaining combat/looting/efficiency magnitudes, same pattern
//! (vanilla-shaped effect definitions in the registry, Velors
//! evaluates, Bedrock conversion stays at the boundary):
//! Efficiency (`minecraft:attributes` mining_efficiency,
//! levels_squared+1, via `Enchantments::attribute_add`), Knockback
//! (`minecraft:attributes` attack_knockback level count, Bedrock
//! 0.4+0.5/level velocity conversion local), Looting rare/equipment
//! chance (`minecraft:equipment_drops` +0.01/level, via Velors
//! `apply_value_effect`; the common-drop count keeps Bedrock's
//! uniform 0..=level roll -- Java's `enchanted_count_increase`
//! round(level*U(0,1)) distribution differs -- consumed through
//! Velors's `RandomSource` interface), Unbreaking
//! (`minecraft:item_damage` remove_binomial fraction, via Velors
//! `level_value`; armor's 60% floor is the Bedrock boundary),
//! Thorns (`minecraft:post_attack` damage_entity bounds + random-
//! chance requirement, via `level_value`), and Strength/Weakness
//! melee modifiers (Velors `effect_attribute_modifiers::Template`
//! amplifier scaling of the vanilla +3/-4 amounts). Wave 3 extends
//! the same pattern to the remaining enchant magnitudes that were
//! still local formulas: Respiration (`minecraft:oxygen_bonus`
//! attribute; the 300-tick Bedrock air base and the 1/(1+bonus)
//! drown chance are the boundary conversion), Soul Speed
//! (`minecraft:movement_speed` attribute, Bedrock 0.04+0.01/level
//! values in the registry definition, plus its 4% boot-durability
//! random-chance requirement), Swift Sneak
//! (`minecraft:sneaking_speed`), Depth Strider
//! (`minecraft:water_movement_efficiency`, fraction level/3),
//! Aqua Affinity (`minecraft:submerged_mining_speed` add over the
//! 0.2 submerged default), Frost Walker (`minecraft:location_changed`
//! replace-disk radius), Bane of Arthropods slowness
//! (`minecraft:post_attack` apply-mob-effect duration bounds),
//! Mending (`minecraft:repair_with_xp` ratio), and the curses
//! (Velors `prevents_armor_change` / `has_component` over
//! `prevent_armor_change` / `prevent_equipment_drop` registry
//! effects, not name checks). `feather_falling_distance` is
//! DELETED: it duplicated the live Feather Falling EPF path
//! (`protection_epf`) with a second, incompatible fall model and
//! had zero callers. Weapon base
//! damage / armor toughness stay local tables on purpose: the
//! Velors item catalog carries Java values, Bedrock's differ
//! (axe/trident/hoe), so swapping would change live semantics.
//! Gamemode identity is
//! `velors_core::game_mode::GameMode` (the rule matrix values are
//! the Bedrock boundary: Velors-core carries no ability matrix).
//! Starvation runs Velors's `FoodData::tick` itself. Shield
//! arithmetic below is Velors `blocking_rules` over the single
//! canonical preset in `inventory::items::shield_rules` (the
//! live player/items path reads the same preset through its
//! own same-named copies; this file's `shield_rules` /
//! `shield_hit_plan` entry points are NOT LIVE, still owed --
//! see audit). Selection
//! itself is the Bedrock algorithm (min-cost only, uniform
//! modified level, 4/5 extra-enchant decay, books keep every
//! pick), which Velors's Java `select_with_value` does not
//! implement -- owner `Enchantments::bedrock_select` in
//! `crates/velors-items/src/enchant.rs`, reached through
//! `bedrock_select_enchants` below.
//! Velors is f32 (vanilla), so damage results differ from the old
//! f64 formula by <1e-5 -- health is f32 on the wire anyway.
//!
//! WIRING AUDIT (re-verified 2026-12-16 wave-8 by QUALIFIED
//! grep -- `gameplay::<name>` / `gm::<name>` outside this file,
//! multiline calls included, comments and `#[cfg(test)]` hits
//! excluded, plus in-file production reachability from the
//! externally-live roots; bare-token grep is NOT evidence:
//! `items.rs`/`velors_adapter.rs`/`entities.rs` define
//! same-named shield/vehicle/looting functions, so a token hit
//! there says nothing about this file. Line numbers omitted --
//! parallel lanes move them, function names are the stable
//! call sites. Supervisor verification:
//! docs/SUPERVISOR_C2_GAMEPLAY_LANE_VERIFY.md. Nothing below
//! is phone-proven by this audit):
//! COUNTS: 163 `pub fn` in this file; 57 have >=1 qualified
//! external production caller, 12 more are zero-external but
//! reachable from a live root (true funnel, below) -- so
//! 69/163 are on a live path. The other 94/163 (58%) are
//! unreachable from any live root (dead cluster, however well
//! tested). Any "% gameplay wired" claim for this lane must
//! use that denominator, and none of it is phone-proven.
//! SURVIVAL AUDIT (2026-12-16, hunger/drowning/fall/shield/
//! sleep; qualified callers re-grepped, production only):
//! hunger -- LIVE from this file: `starvation_floor` /
//! `starvation_damage` (player tick), `gamemode_rules`
//! hunger_drains; the drain loop, eat gate, exhaustion
//! charges, sprint gate and regen/starve/peaceful timers
//! are player-owned direct Velors calls / inline timers,
//! so `can_eat` / `food_after_eat` / `exhaustion_after` /
//! `enough_food_for_manoeuvres` here are NOT LIVE; they now
//! funnel through `eat_plan` / `exhaustion_charge_plan` /
//! `can_sprint_plan` / `vitals_timer_plan` (the last also
//! funnels the timer half around the already-live
//! `starvation_damage`), and `exhaustion_drain_plan` is the
//! behaviour-preserving funnel for the player drain loop --
//! none adopted yet, owed sites on each plan.
//! drowning -- no qualified caller from this file; live
//! model is player inline air_debt drain + -20 cadence,
//! funnelled unchanged as `air_tick_plan` (owed player;
//! its drain fraction now routes through
//! `respiration_air_ticks` inverted, with the old level
//! formula as the missing-registry fallback, so the
//! capacity helper is funnelled here as well as through
//! `worn_enchant_factors`);
//! `respiration_drown_due` is the conflicting Java roll,
//! never stack it on that cadence. fall -- LIVE:
//! `damage_after_armor` + `can_take_damage_cause`; raw
//! landing amount is player `fall_damage_amount` (Velors),
//! EPF is `armor_epf_total` via inventory delegation;
//! `fall_damage_plan` itself is not yet adopted by the
//! server fall arm.
//! shield -- no qualified caller from this file; live split
//! is player `shield_blocks_attack` + server durability /
//! PvP axe-disable over the items preset;
//! `shield_hit_plan_for_cause` adds the missing cause/mode/
//! disabled gates (owed player+server, axe-disable model
//! conflict documented on it); `shield_disable_ticks` here
//! now delegates to items (the local `_axe` suffix copy let
//! `fake_axe` disable -- fixed). sleep -- LIVE from this
//! file: `gamemode_rules.can_sleep` (server bed arm +
//! player `begin_sleep`); time/monster/skip rules are
//! player-owned (`can_sleep_at_time` called, second check;
//! `monster_blocks_sleep` called by nobody -- server probes
//! inline and disagrees at the edges, see
//! `sleep_attempt_plan`, owed server bed arm; spectator
//! bed-explode ordering gap documented there). None of the
//! nine survival plans is live or phone-proven until its
//! owed site calls it and deletes the inline copy.
//! LIVE from this file (57; qualified external caller exists):
//! damage/armor (`damage_after_armor`, `armor_toughness`,
//! `mob_target_class`, `projectile_can_hit_player`,
//! `explosion_can_damage_player`), gamemode guards
//! (`gamemode_rules`, `can_attack_mob`,
//! `can_break/place/modify/interact/use/pickup_*` incl.
//! `can_pickup_xp`, `can_take_damage_cause`,
//! `can_attack_player`, `flight_allowed`,
//! `movement_flight_tolerance`, `block_reach_tolerance`,
//! `normalize_gamemode`, `velors_game_mode`), melee
//! (`melee_attack`, `weapon_damage`), spawn-egg/entity-place
//! (`spawn_egg_entity`, `entity_place_item`,
//! `armor_stand_placement`), looting (entities),
//! `efficiency_bonus`, `durability_consume_chance` (the ONLY
//! live member of the durability trio -- `durability_cost`
//! and `durability_bar` are NOT LIVE, see below), soul speed
//! + frost walker (player), `thorns_retaliation` (both server
//! damage paths; `thorns_trigger`/`thorns_cause_eligible`
//! are reached only through it), curses/mending
//! (`death_item_fate`, `can_unequip_armor`, `mending_repair`,
//! `mending_pick` + `mending_candidate_of` -- server XpPickup
//! arm, adopted 2026-12-16, not phone-proven),
//! `apply_enchantment`, `enchant_level`, `enchant_id`,
//! `short_name`, starvation (`starvation_floor` /
//! `starvation_damage` via `gm::` in player; `can_eat` in
//! this file is NOT LIVE -- the live gates are
//! `player::can_eat` / `items::can_eat` calling Velors
//! `player_food::can_eat` directly), table
//! costs/selection/slot gate+charge (server
//! `generate_enchant_options` + take handler),
//! `combine_enchants` + `anvil_rename_plan` +
//! `anvil_material_repair` (server `anvil_output`, items),
//! `grindstone_result` (server `grindstone_output`).
//! `creative_sort_key` is likewise NOT LIVE (doc-comment hit
//! only; `inventory::creative_content_list_sorted` does not
//! re-sort, so neither creative-ordering half is called).
//! INTERNALLY FUNNELLED (12), zero external caller by design
//! (the live path reaches them through another function here,
//! so no adoption is owed for the helper itself):
//! `enchant_applicable`/`enchants_conflict`/`enchant_primary`
//! /`enchant_max_level`/`enchant_min_cost`/`enchantability`
//! (registry build + selection + combine),
//! `enchant_melee_bonus` (melee), `thorns_trigger` /
//! `thorns_cause_eligible` (thorns_retaliation),
//! `prevents_armor_change` (can_unequip), `is_creative`
//! (guards), `anvil_normalize_name` (rename plan). Helpers
//! whose only in-file caller is itself dead are NOT funnelled
//! -- they are listed under NOT LIVE with their parent
//! cluster below.
//! NOT LIVE -- zero qualified external callers. Each cluster
//! now funnels through ONE in-file production surface (the
//! `*_plan` / `*_rows` / `*_lines` functions at the end of
//! the production code, plus the wave-3 surfaces), so the
//! owed change is a single call site per subsystem; the
//! exact site, what it still approximates inline, and the
//! model conflicts are documented on each surface. Do not
//! claim any of these work in-game until that site calls it:
//!   * worn enchants / bane / drown roll:
//!     `worn_enchant_factors`, `worn_movement_speed_plan`
//!     (the Swift Sneak / Depth Strider speed surface;
//!     player `physics_step` still uses fixed SNEAK_SPEED /
//!     swim targets, so both enchants are dead in-game),
//!     `bane_slowness_effect`, `respiration_drown_due`, and
//!     their unreachable sub-helpers `bane_slowness_ticks` /
//!     `bane_slowness_merge` / `slowness_speed_factor`,
//!     `respiration_air_ticks` / `respiration_drown_damage`,
//!     `swift_sneak_factor`, `underwater_dig_factor`,
//!     `depth_strider_swim_factor` (wave-3/5 notes on those
//!     functions stand: player inline drain / dig / sneak /
//!     swim, Bane amplifier storage missing -- do not wire
//!     Bane through the amplifier-less `apply_mob_effect`).
//!     Mending left this cluster: `mending_pick` /
//!     `mending_candidate_of` are LIVE (above); the duplicate
//!     standalone index helper `mending_candidate` was
//!     deleted, its roll inlined into the plan.
//!   * furnace XP: `furnace_xp_plan` -> server result-take
//!     path (today pays nothing: containers `take_result_xp`
//!     has zero callers) + the three duplicated break sites
//!     (`xp_stored >= 1.0` truncation, fraction lost), which
//!     adoption deletes in favour of the one plan call.
//!     Hopper extraction must not pay (see plan docs).
//!   * enchant table: `count_enchant_bookshelves` (with its
//!     unreachable helpers `enchant_shelf_offsets` /
//!     `enchant_shelf_gap_offset`) -> server `bookshelf_power`
//!     (still Java-shaped: same-height gap cell at
//!     (dx/2,dz/2) only; Bedrock both-heights, next-to-shelf
//!     gap rule is in the helper), and
//!     `enchant_table_take_plan` -> the take handler (slot
//!     gate/charge already live there;
//!     `enchant_table_can_enchant` is not checked there yet).
//!   * anvil: `anvil_station_plan` (the one-call surface over
//!     `anvil_combine_plan` / `anvil_material_plan`, incl. the
//!     same-item durability merge) -> server `anvil_output`
//!     (still plain `combine_enchants` + level-sum/halving,
//!     inline floor-25% material repair, NO prior-work uses
//!     state and no creative flag threaded: adoption needs
//!     those two inputs, then deletes the inline math; see
//!     the plan's OWED note). Until that server adoption
//!     lands, the live anvil cost is NOT the Bedrock
//!     increase-only cost `combine_enchants_costed` computes
//!     (see its ADOPTION note). Unreachable
//!     sub-helpers of this cluster: `anvil_prior_work_cost`,
//!     `anvil_next_penalty`, `anvil_total_cost`,
//!     `anvil_enchant_cost`, `anvil_rename_only_cost`,
//!     `anvil_next_uses`, `combine_enchants_costed`, and
//!     `anvil_rename_valid` (test-only; the live
//!     `anvil_rename_plan` does not call it).
//!   * grindstone: `grindstone_single_plan` /
//!     `grindstone_pair_plan` -> server `grindstone_output`
//!     (result XP/curses live; output name verbatim, single
//!     gate by `curse_` prefix + damage, durability merged
//!     inline, no prior-work reset). Unreachable
//!     sub-helpers: `grindstone_next_uses`,
//!     `grindstone_output_item`,
//!     `grindstone_single_has_output`,
//!     `grindstone_repaired_damage`.
//!   * armor EPF: `armor_epf_total`/`protection_epf` LIVE via
//!     inventory `protection_epf_total` delegation (inline
//!     per-level factor duplicate deleted; Velors-evaluated,
//!     fireball fire+projectile arm, cap 20).
//!   * shield: `shield_hit_plan` -> player
//!     `shield_blocks_attack` + server shield damage/disable
//!     (split across player/items/adapter today, same
//!     preset; adoption must DELETE or delegate those
//!     same-named copies, never stack a fourth).
//!     Unreachable sub-helpers: `shield_rules`,
//!     `shield_raise_delay_ticks`, `shield_blocked_damage`,
//!     `shield_blocks_hit`, `shield_disable_ticks`,
//!     `shield_durability_damage`.
//!   * knockback velocity: `melee_knockback_velocity` and
//!     its unreachable helper `knockback_velocity` ->
//!     entities/server knockback application (inline
//!     resistance scaling there today).
//!   * thorns identity: `thorns_retaliation_resolved` and
//!     its unreachable helper `thorns_resolve_attacker` ->
//!     server damage paths, once projectile-owner identity
//!     is threaded (today they resolve by hand / not at all).
//!   * durability/elytra: `durability_use_plan` /
//!     `elytra_glide_plan` -> inventory `damage_ref` callers
//!     and server glide-start/`tick_glide` (elytra damage
//!     unchecked there; per-point Unbreaking rolls are the
//!     plan's contract, matching inventory;
//!     `durability_bar` is funnelled through the plan's
//!     `bar_after` field, still not live -- items.rs has
//!     its own `item_durability_bar` copy to delete or
//!     delegate at adoption). Also NOT LIVE here:
//!     `durability_cost`, `apply_durability_damage`,
//!     `elytra_usable` (all funnelled through the plans).
//!   * survival food/vitals: `eat_plan` (funnels `can_eat`
//!     + `food_after_eat`, peaceful bypass included) ->
//!     server food arm/completion + player
//!     `can_eat_difficulty`/`eat_food`;
//!     `exhaustion_charge_plan` (funnels `exhaustion_after`,
//!     amounts read from player `EXHAUSTION_*`) -> player
//!     `add_exhaustion`/`note_*` + distance charges;
//!     `can_sprint_plan` (funnels
//!     `enough_food_for_manoeuvres`) -> player `can_sprint`;
//!     `vitals_timer_plan` -> player `tick_survival` hunger
//!     branch timers. Adoption deletes the player direct
//!     Velors copies, never stacks beside them.
//!   * creative ordering / classify helpers:
//!     `creative_sort_key` (see LIVE note above -- neither
//!     creative half is called), `is_spawn_egg` (only caller
//!     is the dead `classify_item_use`). Adoption or
//!     deletion is owed for each with its parent cluster;
//!     none is funnelled live. (`is_spectator` left this
//!     list: the live `flight_allowed` now routes forced
//!     flight through it, equivalence test-pinned for every
//!     clamped mode.)
//!   * enchant metadata/lore: `enchant_candidate_rows`
//!     and `enchant_lore_lines` -> table UI / item lore
//!     generation, neither exists yet. Unreachable
//!     sub-helpers: `available_enchants`, `enchant_weight`,
//!     `enchant_is_treasure`, `enchant_max_cost`,
//!     `enchant_is_curse`, `enchant_level_roman`,
//!     `enchant_display_name`.
//!   * provider: `enchant_from_provider`/`select_provider_
//!     enchants` -> loot/trade enchant generation (entities
//!     `trade_table` sell side / structure loot), currently
//!     none; books arrive plain.
//! DOCUMENTED-OWED, deliberately no new surface (a plan here
//! would be a duplicate copy, not wiring):
//!   * `classify_item_use`/`audit_item_classes`: server
//!     use-item dispatch re-implements classification by
//!     item name; owed is dispatch delegation or a startup
//!     audit log line (Unknown must stay 0), not a wrapper.
//!   * `ability_flags`: packets `update_abilities_packet`
//!     already encodes the matrix; owed is delegation so
//!     the two cannot drift (test pins this copy meanwhile).
//!   * `sorted_creative_names`: packets creative list owed
//!     delegation; `creative_sort_key` is NOT the live half
//!     -- neither half is called (see NOT LIVE above).
//!   * `can_attack_mob_at`/`mob_can_target`: entities
//!     `player_attack_mob` reach + `valid_target` owed
//!     delegation (gamemode half already live there).
//!   * `damage_after_armor_velors`: f32 twin of the live
//!     f64 path; owed is an f32 caller or deletion, decided
//!     by the entities damage lane -- do not add callers
//!     just to make it non-zero.
//!   * vehicle pure helpers (the boat/cart rules
//!     `boat_rider_yaw_clamp`, `cart_seat`, `cart_push_from`,
//!     `vehicle_hit_destroys`,
//!     `tnt_cart_ignites_by_collision`,
//!     `furnace_cart_fuel_after`, `can_ride_cart`):
//!     player/entities already call the same Velors code
//!     directly on owned state; owed is delegate-or-delete
//!     per helper, never a second copy stacked on the live
//!     one. (The food helpers left this list: they funnel
//!     through the survival plans above.)
//! REGISTRY FAILURE VISIBILITY: the registry build in
//! `velors_enchants` is a single point of failure -- one
//! malformed definition makes `with_entries` fail and every
//! Velors magnitude then reads 0. That path logs ONCE to
//! stderr with the reason (build error / empty result, entry
//! count) and validates every expected effect definition
//! against the built registry, logging each missing
//! enchant/component pair once; it still degrades to the
//! empty/partial registry rather than failing hard, so the
//! log is the only runtime signal -- grep stderr for
//! `gameplay: enchant registry`. Per-effect, a missing
//! definition no longer masks silently either:
//! `velors_effect_entry`, `velors_enchant_value` and
//! `velors_attribute_add` log once per (enchant, component /
//! attribute) with the reason (enchant absent vs component
//! absent/empty vs attribute definition absent) before the
//! caller-side `unwrap_or(0.0)` degradation, and mending's
//! ratio floor logs once instead of quietly reading ratio 1.
//! The exact-value wave-3 tests remain the pre-runtime guard.
//! Deleted in this pass as exact duplicates of live server code
//! (tautologies, not adoption candidates): `anvil_degrades`,
//! `anvil_next_stage`, `anvil_repair_material` -- server
//! `degrade_anvil`/`repair_material` already own those tables.
//! ENCHANT IDENTITY (2026-12-16): enchant names are bare or
//! namespaced on every surface here (`enchant_level`/`enchant_id`/
//! `enchant_applicable`/`enchants_conflict`/`apply_enchantment`/
//! `combine_enchants`); stored lists are canonical bare. Before
//! this, only the dead worn/bane surfaces read namespaced
//! (NBT-sourced) lists, while the live level/id/applicable paths
//! exact-matched and read them as absent. Sweeping Edge is the
//! one Java-only enchant in the table: it stays in the Velors
//! registry (identity/cost, so a grandfathered stack still
//! grindstones for XP) but is applicable to nothing on Bedrock
//! -- no sword, no book, no provider/anvil/apply path may mint
//! it, as it has no Bedrock id and the NBT writer would drop it
//! silently after the player paid for it. Duplicate entries
//! inside one anvil sacrifice list are likewise one enchant
//! (`collapsed_sacrifice`, max level): before this, IV + IV in
//! a single book self-bumped to V and duplicates charged per
//! copy in both combine forms; the grindstone's merged
//! two-input list keeps its per-copy XP on purpose.
//! ROLL/CHANCE SANITIZATION (2026-12-16): every caller roll
//! in this file goes through `sanitize_roll` (finite clamps
//! to [0,1), non-finite reads as 0.5 -- the convention
//! selection/grindstone already used). Before this, bare
//! `roll.clamp(..)` let NaN through as NaN (bane/mending/
//! furnace/provider/looting read it as the low end, soul/
//! respiration as never), thorns took a NEGATIVE roll as a
//! proc with negative damage, and `looting_rare_chance`
//! read a NaN base as a guaranteed drop (`NaN.min(1.0)`
//! is 1.0). Looting chances now clamp their RESULT to
//! [0,1] (finite negative bases still offset by the bonus
//! first); a NaN chance classifies rare so it routes into
//! that clamp and pays 0, never the raw NaN. None of this
//! is phone-proven; sane finite inputs are unchanged.

use crate::registry::registry;

// ---------------------------------------------------------------------------
// Item-use classification (audit: every registered item gets a class)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemUse {
    Block,
    Food,
    SpawnEgg,
    /// Places an entity, not a block (armor stand, boat, minecart...).
    EntityPlace,
    Projectile,
    Bucket,
    Potion,
    Tool,
    Weapon,
    Armor,
    /// Right-click has a real effect (bone meal, flint & steel, ...).
    Usable,
    /// Crafting ingredient / material with no direct use.
    Material,
    Unknown,
}

pub fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Entity short name spawned by a spawn-egg item, if it is one.
/// Bedrock 1.21.50 has 84 `*_spawn_egg` items; the generic
/// `minecraft:spawn_egg` carries the entity in item NBT/meta and is
/// deliberately not guessed here.
pub fn spawn_egg_entity(item_name: &str) -> Option<String> {
    let short = short_name(item_name);
    let entity = short.strip_suffix("_spawn_egg")?;
    if entity.is_empty() {
        return None;
    }
    Some(
        match entity {
            "zombie_pigman" => "zombified_piglin",
            other => other,
        }
        .to_string(),
    )
}

pub fn is_spawn_egg(item_name: &str) -> bool {
    // Allocation-free form of `spawn_egg_entity(..).is_some()`:
    // that returns Some exactly when the short name carries a
    // non-empty `*_spawn_egg` entity part (the zombie_pigman
    // rename never changes Some-ness), so the boolean needs no
    // owned entity String. `classify_item_use` asks this of
    // every item it classifies.
    matches!(
        short_name(item_name).strip_suffix("_spawn_egg"),
        Some(entity) if !entity.is_empty()
    )
}

/// Entity short name placed by an entity-placing item (armor stand is
/// the reported bug: it is not a block, so `item_to_block_name`
/// returns None and placement silently resyncs).
pub fn entity_place_item(item_name: &str) -> Option<String> {
    let short = short_name(item_name);
    let entity = match short {
        "armor_stand" => "armor_stand",
        "painting" => "painting",
        "item_frame" => "item_frame",
        "glow_item_frame" => "glow_item_frame",
        "end_crystal" => "end_crystal",
        // Minecart variants are parsed by Velors's
        // `minecarts::CartKind::from_id` in the fallback arm
        // below (same pattern as boats); the Bedrock boundary
        // there rejects the Java-only furnace cart and the
        // item-less spawner cart, neither of which exists as
        // a Bedrock 1.21.50 item/entity (BDS vanilla pack
        // ships only minecart/chest/hopper/tnt/command_block).
        // Chest boats/rafts keep their chest (entity chest_boat);
        // plain boats/rafts -> boat. Wood variant rides in
        // Mob::motive for the drop item. Per-wood ids are parsed
        // by Velors's `boats::any_boat_wood` (wood + chest flag);
        // this file's boundary is Bedrock short names, Velors's
        // parser wants the `minecraft:` id, so re-namespace.
        // The legacy generic boat/raft/chest_boat/chest_raft
        // carry the wood in aux/meta: Velors reads them as
        // no-wood (or wood "chest"), so they stay explicit arms
        // BEFORE the Velors arm. Empty wood (`_boat`,
        // `_chest_raft`, ...) is not a boat item: Velors
        // suffix-strips to "" and would accept, so the boundary
        // rejects it (the same guard `any_boat_wood` now applies).
        "boat" | "raft" => "boat",
        "chest_boat" | "chest_raft" => "chest_boat",
        _ => {
            // Velors cart-kind parse; entity id is Velors's
            // own `CartKind::id`, short-named at the boundary.
            // Furnace (Java-only) and Spawner (no item, Velors
            // doc: only /summon makes one) stay dead here.
            // One namespaced id shared by both Velors parses:
            // when the caller already passed exactly
            // `minecraft:{short}` (the registry/server spelling)
            // borrow it instead of allocating; bare or
            // other-namespace spellings allocate once, not once
            // per parse. The string handed to Velors is
            // byte-identical either way.
            let namespaced: std::borrow::Cow<'_, str> =
                match item_name.strip_prefix("minecraft:") {
                    Some(rest) if rest == short => {
                        std::borrow::Cow::Borrowed(item_name)
                    }
                    _ => std::borrow::Cow::Owned(
                        format!("minecraft:{short}"),
                    ),
                };
            if let Some(kind) =
                velors_gameplay::minecarts::CartKind::from_id(
                    &namespaced,
                )
            {
                use velors_gameplay::minecarts::CartKind;
                return match kind {
                    CartKind::Furnace | CartKind::Spawner => None,
                    _ => Some(short_name(kind.id()).to_string()),
                };
            }
            match velors_gameplay::boats::any_boat_wood(
                &namespaced,
            ) {
                Some((wood, true)) if !wood.is_empty() => "chest_boat",
                Some((wood, false)) if !wood.is_empty() => "boat",
                _ => return None,
            }
        }
    };
    Some(entity.to_string())
}

const FOODS: &[&str] = &[
    "apple", "baked_potato", "beef", "beetroot", "beetroot_soup", "bread",
    "carrot", "chorus_fruit", "cooked_beef", "cooked_chicken", "cooked_cod",
    "cooked_mutton", "cooked_porkchop", "cooked_rabbit", "cooked_salmon",
    "cookie", "dried_kelp", "enchanted_golden_apple", "glow_berries",
    "golden_apple", "golden_carrot", "honey_bottle", "melon_slice",
    "mushroom_stew", "mutton", "poisonous_potato", "porkchop", "potato",
    "pufferfish", "pumpkin_pie", "rabbit", "rabbit_stew", "salmon",
    "spider_eye", "steak", "suspicious_stew", "sweet_berries",
    "tropical_fish", "chicken", "cod", "rotten_flesh",
];

pub fn classify_item_use(item_name: &str) -> ItemUse {
    let short = short_name(item_name);
    if is_spawn_egg(item_name) {
        return ItemUse::SpawnEgg;
    }
    if entity_place_item(item_name).is_some() {
        return ItemUse::EntityPlace;
    }
    if FOODS.contains(&short) {
        return ItemUse::Food;
    }
    if short.ends_with("_bucket") || short == "bucket" {
        return ItemUse::Bucket;
    }
    if short.contains("potion") || short == "glass_bottle" {
        return ItemUse::Potion;
    }
    if matches!(
        short,
        "ender_pearl" | "snowball" | "egg" | "experience_bottle" | "trident"
            | "wind_charge" | "fire_charge" | "arrow" | "tipped_arrow"
    ) {
        return ItemUse::Projectile;
    }
    // `armor_info` only knows the namespaced turtle shell, so
    // the bare spelling needs its own arm (as in
    // `bedrock_enchantability`) or it falls through to Unknown.
    if crate::inventory::armor_info(item_name).is_some()
        || short == "elytra" || short == "turtle_helmet"
    {
        return ItemUse::Armor;
    }
    if weapon_damage(item_name).is_some()
        || matches!(short, "bow" | "crossbow" | "shield" | "mace")
    {
        return ItemUse::Weapon;
    }
    // Tool suffix behind the same exact gear gate as
    // `enchant_applicable`: `leather_pickaxe` is not a tool.
    if (crate::inventory::items::item_max_durability(item_name) > 0
        && (short.ends_with("_pickaxe") || short.ends_with("_axe")
            || short.ends_with("_shovel")
            || short.ends_with("_hoe")))
        || matches!(
            short,
            "shears" | "flint_and_steel" | "fishing_rod" | "brush" | "spyglass"
                | "compass" | "clock" | "lead" | "name_tag" | "saddle"
                | "goat_horn" | "recovery_compass"
        )
    {
        return ItemUse::Tool;
    }
    if matches!(
        short,
        "bone_meal" | "dye" | "ink_sac" | "glow_ink_sac" | "ender_eye"
            | "totem_of_undying" | "writable_book" | "written_book"
            | "enchanted_book" | "map" | "filled_map" | "empty_map"
            | "carrot_on_a_stick" | "warped_fungus_on_a_stick"
            | "firework_rocket" | "ominous_bottle" | "trial_key"
            | "ominous_trial_key" | "bundle" | "music_disc_13"
    ) || short.ends_with("_dye") || short.ends_with("_bundle")
        || short.starts_with("music_disc_")
    {
        return ItemUse::Usable;
    }
    if crate::inventory::item_to_block_name(item_name).is_some() {
        return ItemUse::Block;
    }
    if registry().item_by_name.contains_key(item_name) {
        return ItemUse::Material;
    }
    ItemUse::Unknown
}

/// Audit helper: (total registered items, per-class counts). Unknown
/// must stay 0; Material is the honest remainder (ingredients).
pub fn audit_item_classes() -> (usize, Vec<(ItemUse, usize)>) {
    let mut counts: Vec<(ItemUse, usize)> = Vec::new();
    for (name, _, _) in &registry().items {
        let class = classify_item_use(name);
        match counts.iter_mut().find(|(c, _)| *c == class) {
            Some((_, n)) => *n += 1,
            None => counts.push((class, 1)),
        }
    }
    (registry().items.len(), counts)
}

// ---------------------------------------------------------------------------
// Weapons, armor, damage math (vanilla formulas)
// ---------------------------------------------------------------------------

/// Bedrock melee damage (total, fist = 1): Velors's
/// `velors_items::items::bedrock_weapon_damage` owns the table
/// (Bedrock-harmonized; the local table here and the subset copy in
/// `entities::weapon_damage` are deleted, so player-side and
/// mob-side damage agree, trident 9 included).
pub fn weapon_damage(item_name: &str) -> Option<f64> {
    velors_items::items::bedrock_weapon_damage(item_name)
}

pub fn armor_toughness(item_name: &str) -> f64 {
    let short = short_name(item_name);
    // Diamond 2/piece, netherite 3/piece, others 0. Same values in
    // Java and Bedrock; kept as data because no Velors item
    // catalog is loaded to read the attribute from (see
    // `weapon_damage`). The reduction math itself is Velors's
    // `damage_reduction` chain in `damage_after_armor`.
    // The material prefix alone carries no toughness: only a real
    // armor piece of that material does (same gate as
    // `bedrock_enchantability`, via the `armor_info` registry
    // table). Before this gate every diamond_/netherite_-prefixed
    // item read toughness (diamond_block 2, netherite_ingot 3,
    // diamond_horse_armor 2), so a non-armor item sitting in an
    // armor slot granted free toughness in
    // `armor_toughness_total` while contributing 0 armor points.
    if crate::inventory::armor_info(item_name).is_none() {
        return 0.0;
    }
    if short.starts_with("diamond_") {
        2.0
    } else if short.starts_with("netherite_") {
        3.0
    } else {
        0.0
    }
}

/// Vanilla armor reduction, then Resistance, then enchantment
/// protection factor (EPF, capped 20, 4%/point) -- computed by
/// Velors directly through the single plain-data owner
/// (`velors_world::damage_reduction::plain_after_reduction`,
/// running the copied `after_armor` + `after_magic`). This is the
/// live path: `server.rs` damage_player and
/// `inventory::Inventory::damage_after_armor` both call here.
/// Armor points are Bedrock-clamped to 0..=20 first (Velors's
/// protection clamp alone would let >20 points raise the floor).
/// The rest of the boundary is sanitized the same way the
/// ghost-level floor sanitizes enchants: a non-positive or NaN
/// amount deals 0 (never negative damage / NaN poison on the
/// live health path), non-finite or negative toughness reads 0,
/// and negative EPF / Resistance levels are ghosts that read 0
/// instead of amplifying the hit past its raw amount. EPF also
/// clamps at the vanilla 20 cap Velors's magic step applies,
/// so the clamp cannot change a sane hit. A finite positive
/// amount (however large, e.g. /kill) is unchanged.
pub fn damage_after_armor(
    amount: f64,
    armor_points: i32,
    toughness: f64,
    epf: i32,
    resistance_level: i32,
) -> f64 {
    if !(amount > 0.0) {
        return 0.0;
    }
    velors_world::damage_reduction::plain_after_reduction(
        amount,
        velors_world::damage_reduction::PlainDamageInputs {
            armor_points: armor_points.clamp(0, 20),
            toughness: if toughness.is_finite() {
                toughness.max(0.0)
            } else {
                0.0
            },
            epf: epf.clamp(0, 20) as f32,
            resistance_level: resistance_level.max(0),
            ..Default::default()
        },
    )
}

/// Same Velors chain in f32, for callers that already hold f32.
pub fn damage_after_armor_velors(
    amount: f32,
    armor_points: i32,
    toughness: f32,
    epf: i32,
    resistance_level: i32,
) -> f32 {
    damage_after_armor(
        f64::from(amount), armor_points, f64::from(toughness),
        epf, resistance_level,
    ) as f32
}

// ---------------------------------------------------------------------------
// Enchantments
// ---------------------------------------------------------------------------

/// (name, max level, bedrock enchant id if known)
pub const ENCHANTMENTS: &[(&str, i32, Option<i32>)] = &[
    ("protection", 4, Some(0)), ("fire_protection", 4, Some(1)),
    ("feather_falling", 4, Some(2)), ("blast_protection", 4, Some(3)),
    ("projectile_protection", 4, Some(4)), ("thorns", 3, Some(5)),
    ("respiration", 3, Some(6)), ("depth_strider", 3, Some(7)),
    ("aqua_affinity", 1, Some(8)), ("sharpness", 5, Some(9)),
    ("smite", 5, Some(10)), ("bane_of_arthropods", 5, Some(11)),
    ("knockback", 2, Some(12)), ("fire_aspect", 2, Some(13)),
    ("looting", 3, Some(14)), ("efficiency", 5, Some(15)),
    ("silk_touch", 1, Some(16)), ("unbreaking", 3, Some(17)),
    ("fortune", 3, Some(18)), ("power", 5, Some(19)),
    ("punch", 2, Some(20)), ("flame", 1, Some(21)),
    ("infinity", 1, Some(22)), ("luck_of_the_sea", 3, Some(23)),
    ("lure", 3, Some(24)), ("frost_walker", 2, Some(25)),
    ("mending", 1, Some(26)), ("curse_of_binding", 1, Some(27)),
    ("curse_of_vanishing", 1, Some(28)), ("impaling", 5, Some(29)),
    ("riptide", 3, Some(30)), ("loyalty", 3, Some(31)),
    ("channeling", 1, Some(32)), ("multishot", 1, Some(33)),
    ("piercing", 4, Some(34)), ("quick_charge", 3, Some(35)),
    ("soul_speed", 3, Some(36)), ("swift_sneak", 3, Some(37)),
    ("sweeping_edge", 3, None), // Java-only; no Bedrock id
    ("wind_burst", 3, Some(38)), ("density", 5, Some(39)),
    ("breach", 4, Some(40)),
];

/// Canonical (stored) enchant identity. The two curses are
/// the only enchants whose name differs by edition: Bedrock
/// ids are `binding` / `vanishing`, Java/Velors ids are
/// `binding_curse` / `vanishing_curse`, and this server
/// stores `curse_of_binding` / `curse_of_vanishing`. All
/// three spellings (bare or namespaced) are ONE enchant on
/// every surface below; before this, a Bedrock- or
/// Java-spelled curse read as unknown/inapplicable, and a
/// list carrying one spelling never matched the other.
/// Every other enchant name is spelled identically in both
/// editions, so it passes through as its short name.
fn canonical_enchant_name(name: &str) -> &str {
    match short_name(name) {
        "binding" | "binding_curse" => "curse_of_binding",
        "vanishing" | "vanishing_curse" => "curse_of_vanishing",
        other => other,
    }
}

pub fn enchant_max_level(name: &str) -> Option<i32> {
    velors_enchants()
        .get(&format!("minecraft:{}", canonical_enchant_name(name)))
        .map(|e| e.max_level as i32)
}

/// Is this a known enchant? Answered from the static
/// `ENCHANTMENTS` table, NOT the Velors registry: the registry
/// is seeded from exactly this table (`ENCHANT_TABLE_DATA` +
/// sweeping_edge == `ENCHANTMENTS`, set-equal), so the answer is
/// identical, and this stays safe to call from inside the
/// registry's own `OnceLock` initializer, where a registry-backed
/// query (`enchant_max_level` etc.) re-enters `get_or_init` and
/// deadlocks the thread forever (std `Once` blocks on re-entry).
fn enchant_known(name: &str) -> bool {
    ENCHANTMENTS.iter().any(|(n, _, _)| *n == canonical_enchant_name(name))
}

pub fn enchant_id(name: &str) -> Option<i32> {
    // Bare or namespaced, like every other enchant query here:
    // NBT-sourced lists may carry `minecraft:sharpness`, and the
    // server NBT writer drops entries whose id reads None, so a
    // raw-name miss silently deleted the enchant from the item.
    ENCHANTMENTS.iter()
        .find(|(n, _, _)| *n == canonical_enchant_name(name))
        .and_then(|(_, _, id)| *id)
}

/// Mutually exclusive groups (vanilla). This table only *seeds*
/// the Velors registry's `exclusive_set`s; the live check is
/// Velors's `Enchantments::compatible` (see `enchants_conflict`).
const ENCHANT_CONFLICT_GROUPS: &[&[&str]] = &[
    &["protection", "fire_protection", "blast_protection", "projectile_protection"],
    &["sharpness", "smite", "bane_of_arthropods", "density", "breach"],
    &["fortune", "silk_touch"],
    &["depth_strider", "frost_walker"],
    &["infinity", "mending"],
    &["multishot", "piercing"],
    &["loyalty", "riptide"],
    &["channeling", "riptide"],
];

/// Velors `Enchantment.areCompatible`, negated (same enchant is
/// never a conflict; unknown names conflict with nothing).
pub fn enchants_conflict(a: &str, b: &str) -> bool {
    // Identity is the short name: `minecraft:sharpness` never
    // conflicts with `sharpness` (the raw `a != b` let the same
    // enchant conflict with itself across name forms).
    canonical_enchant_name(a) != canonical_enchant_name(b)
        && !velors_enchants().compatible(
            &format!("minecraft:{}", canonical_enchant_name(a)),
            &format!("minecraft:{}", canonical_enchant_name(b)),
        )
}

/// Can this enchantment go on this item (survival rules; creative /
/// commands may bypass with `allow_any` at the call site)?
pub fn enchant_applicable(enchant: &str, item_name: &str) -> bool {
    // Sweeping Edge is Java-only (Bedrock has no sweep attack
    // and no enchant id for it): applicable to nothing here,
    // book included. It used to read sword/book-applicable, so
    // the live apply path minted a ghost enchant the Bedrock
    // NBT writer then dropped for its missing id. The registry
    // entry itself stays (max/cost/grindstone identity for a
    // grandfathered stack); only applicability is Bedrock's.
    if canonical_enchant_name(enchant) == "sweeping_edge" {
        return false;
    }
    let short = short_name(item_name);
    if short == "enchanted_book" || short == "book" {
        // Static table, not `enchant_max_level`: `velors_enchants`
        // calls this over every registered item (book included)
        // from inside its `OnceLock` initializer, so a
        // registry-backed check here deadlocked first use.
        return enchant_known(enchant);
    }
    // Exact gear gating, never suffix alone: a `_helmet` /
    // `_sword` / `_axe` shape also matches non-gear pattern
    // names (`wooden_helmet`, `leather_sword`, any invented
    // prefix), and the old suffix rules let respiration onto
    // the former and sharpness/looting onto the latter.
    // Armor pieces come from `armor_info`'s slot (its exact
    // material x piece table, turtle shell included); swords
    // and tools keep the suffix only behind the shape-gated
    // `max_durability` table, where leather/chainmail tools,
    // wooden/stone armor and invented prefixes all read 0.
    // Every real registered gear piece passes both gates, so
    // the registry's supported lists are unchanged.
    let armor = crate::inventory::armor_info(item_name);
    let is_armor = armor.is_some() || short == "turtle_helmet";
    let helmet = matches!(armor, Some((0, _)))
        || short == "turtle_helmet";
    let boots = matches!(armor, Some((3, _)));
    let leggings = matches!(armor, Some((2, _)));
    // Lock order (2026-12-17 full-suite deadlock): this fn is
    // an init-path helper -- `velors_enchants` calls it over
    // every registered item from inside its own `OnceLock`
    // initializer, so it must wait on NO other `OnceLock`.
    // `items::item_max_durability` reads the live
    // `ITEM_CATALOG` (`get_or_init`), which nested the
    // catalog build inside the enchant-registry build
    // (ENCH -> CATALOG): the first enchant toucher queued
    // behind, and with the catalog's own re-entry hung
    // with, every catalog toucher in the suite. The
    // catalog prototype's max damage is itself projected
    // from the catalog-free table (`velors_item_definition`
    // -> `item_max_durability_catalog_free`: shape-gated
    // `inventory::max_durability` plus the Bedrock-only
    // sparkler/glow_stick 100s the inventory table lacks),
    // so this boolean is identical without touching the
    // catalog. Init-path helpers stay registry- AND
    // catalog-free; do not reintroduce a catalog reader
    // (`item_max_durability`, `item_catalog`, ...) here.
    let wears = crate::inventory::max_durability(item_name) > 0
        || matches!(short, "sparkler" | "glow_stick");
    // BH-lane13: mace is NOT a sword (no sharpness/knockback/fire/looting)
    let sword = wears && short.ends_with("_sword");
    let axe = wears && short.ends_with("_axe");
    let tool = wears && (short.ends_with("_pickaxe")
        || short.ends_with("_axe") || short.ends_with("_shovel")
        || short.ends_with("_hoe"));
    // Explicit vanilla wearable heads/skulls only (same list
    // as `inventory::equip_slot`): a `_head`/`_skull` suffix
    // rule also matched technical and wall block forms in
    // the registry (`piston_head`, `cave_vines_head`,
    // `*_wall_head`, `*_wall_skull`, `wither_skull`), letting
    // binding/vanishing onto blocks that are not mob heads.
    let wearable_head = matches!(short,
        "creeper_head" | "dragon_head" | "piglin_head"
        | "player_head" | "zombie_head" | "skeleton_skull"
        | "wither_skeleton_skull");
    // Bare/namespaced, Bedrock/Java/internal curse spelling
    // (registry seeding passes bare canonical names, so its
    // supported lists are unchanged).
    match canonical_enchant_name(enchant) {
        "protection" | "fire_protection" | "blast_protection"
        | "projectile_protection" | "thorns" => is_armor,
        // BH-lane13: binding also supported on elytra / carved
        // pumpkin / mob heads (Velors supported_items). The
        // jack o'lantern takes binding too -- vanilla's only
        // binding target that cannot be equipped. Bedrock's
        // canonical item id for it is `lit_pumpkin` (item_table
        // 91; `jack_o_lantern` is the Java name, kept as an
        // alias like crafting/registry map it): with only the
        // Java spelling here, the real Bedrock stack refused
        // both curses on the live anvil path.
        "curse_of_binding" => is_armor || short == "elytra"
            || short == "carved_pumpkin" || short == "jack_o_lantern"
            || short == "lit_pumpkin"
            || wearable_head,
        "feather_falling" | "depth_strider" | "frost_walker" | "soul_speed" => boots,
        "respiration" | "aqua_affinity" => helmet,
        "swift_sneak" => leggings,
        // Damage enchants also go on axes; Bedrock additionally
        // puts smite/bane (not sharpness) and fire aspect on the
        // mace, including straight from the enchanting table.
        // Knockback/looting stay sword-only.
        "sharpness" => sword || axe,
        "smite" | "bane_of_arthropods" =>
            sword || axe || short == "mace",
        "fire_aspect" => sword || short == "mace",
        "knockback" | "looting" => sword,
        "density" | "breach" | "wind_burst" => short == "mace",
        "efficiency" | "silk_touch" => tool || short == "shears",
        "fortune" => tool,
        "power" | "punch" | "flame" | "infinity" => short == "bow",
        "multishot" | "piercing" | "quick_charge" => short == "crossbow",
        "impaling" | "riptide" | "loyalty" | "channeling" => short == "trident",
        "luck_of_the_sea" | "lure" => short == "fishing_rod",
        // Wolf armor wears (64) but vanilla refuses every
        // survival enchant on it, so durability alone must not
        // admit it here or to vanishing below (creative/commands
        // bypass via `allow_any`, as in vanilla).
        "unbreaking" | "mending" => short != "wolf_armor" && wears,
        // Vanishing's supported set is wider than durability:
        // vanilla also takes it on compasses (Bedrock splits
        // the lodestone variant into its own item id), carved
        // pumpkin, jack o'lantern and mob heads/skulls -- none
        // of which wear. Mending/unbreaking stay durability-
        // only, so a compass must not gain those through here.
        "curse_of_vanishing" => {
            (short != "wolf_armor" && wears)
                || matches!(short, "compass" | "recovery_compass"
                    | "lodestone_compass" | "carved_pumpkin"
                    | "jack_o_lantern" | "lit_pumpkin")
                || wearable_head
        }
        _ => false,
    }
}

pub type EnchantList = Vec<(String, i32)>;

/// Effective level of `name` in `list`, bare/namespaced and
/// Bedrock/Java/internal curse spelling on either side, max over duplicate entries. Stored lists are
/// bare; NBT-sourced lists may be namespaced -- the old exact
/// match read those as 0 on every live path (server silk/fortune/
/// power/flame/riptide, entities looting, melee/EPF magnitudes
/// here), while the dead worn/bane surfaces already read them
/// through a private duplicate of this logic. This is that
/// logic, on the live surface, and the only owner. The result
/// floors at 0: a level <= 0 entry is a ghost (`apply_enchantment`
/// refuses to mint one, `collapsed_sacrifice` drops one), so a
/// grandfathered/corrupt NBT list carrying only e.g. Power -2
/// must read as unenchanted, exactly like an absent enchant --
/// before this floor it read -2 and live callers that feed the
/// level straight into a magnitude (server bow Power, entities
/// Looting) got a below-unenchanted value instead of 0, while
/// other callers had to re-clamp with `.max(0)` by hand.
pub fn enchant_level(list: &EnchantList, name: &str) -> i32 {
    let want = canonical_enchant_name(name);
    list.iter()
        .filter(|(n, _)| canonical_enchant_name(n) == want)
        .map(|(_, level)| *level)
        .max()
        .unwrap_or(0)
        .max(0)
}

/// Add/raise an enchantment. Returns Err(reason) on unknown enchant,
/// inapplicable item, conflict, or level above max (when not allowed).
/// The name may be bare/namespaced in any curse spelling; it
/// is stored canonical, replacing and collapsing any
/// same-enchant entries in any form, so a stored list never carries two spellings of
/// one enchant. `allow_any` bypasses applicability/conflict/max
/// (commands/creative), never existence: level < 1 is refused
/// either way instead of storing a ghost enchant, and Sweeping
/// Edge is refused either way too -- it has no Bedrock
/// existence to bypass to (no id, no /enchant name), so storing
/// it only mints an enchant the NBT writer silently drops.
pub fn apply_enchantment(
    list: &mut EnchantList,
    item_name: &str,
    enchant: &str,
    level: i32,
    allow_any: bool,
) -> Result<(), String> {
    let canonical = canonical_enchant_name(enchant);
    if canonical == "sweeping_edge" {
        return Err(format!(
            "unknown enchantment {} (Java-only, no Bedrock id)",
            enchant));
    }
    let max = enchant_max_level(enchant)
        .ok_or_else(|| format!("unknown enchantment {}", enchant))?;
    if level < 1 {
        return Err(format!("level {} out of range 1..={}", level, max));
    }
    if !allow_any {
        if level > max {
            return Err(format!("level {} out of range 1..={}", level, max));
        }
        if !enchant_applicable(enchant, item_name) {
            return Err(format!("{} cannot go on {}", enchant, item_name));
        }
        if let Some((other, _)) = list
            .iter()
            .find(|(n, _)| enchants_conflict(n, enchant))
        {
            return Err(format!("{} conflicts with {}", enchant, other));
        }
    }
    // Replace in place (list order is lore/NBT order), dropping
    // any further same-enchant duplicates in either spelling.
    match list.iter().position(|(n, _)| canonical_enchant_name(n) == canonical) {
        Some(first) => {
            list[first] = (canonical.to_string(), level);
            let mut seen = false;
            list.retain(|(n, _)| {
                if canonical_enchant_name(n) == canonical {
                    let keep = !seen;
                    seen = true;
                    keep
                } else {
                    true
                }
            });
        }
        None => list.push((canonical.to_string(), level)),
    }
    Ok(())
}

/// One sacrifice list collapsed to one entry per enchant
/// identity (canonical name, highest positive level, first
/// position wins): the `add` side of an anvil combine is ONE
/// item, so duplicate entries in it (bare + namespaced, or
/// two curse spellings, from NBT) are one enchant -- the same
/// reading `enchant_level` (max over duplicates) and
/// `apply_enchantment` (collapses duplicates) already give a
/// stored list. Without this the combine loop treated the
/// second copy as a second sacrifice item: IV + IV inside one
/// book self-bumped to V on an empty base, differing levels
/// charged order-dependently, and every duplicate charged
/// again (plain and costed forms). Level <= 0 ghosts drop
/// here, as they did in the loop. This is NOT the grindstone
/// rule: there the list is two inputs merged, and duplicate
/// non-curse entries each count toward XP on purpose.
fn collapsed_sacrifice(add: &EnchantList) -> EnchantList {
    let mut out: EnchantList = Vec::with_capacity(add.len());
    for (name, level) in add {
        if *level <= 0 {
            continue;
        }
        let canonical = canonical_enchant_name(name);
        match out.iter_mut().find(|(n, _)| n == canonical) {
            Some((_, l)) => *l = (*l).max(*level),
            None => out.push((canonical.to_string(), *level)),
        }
    }
    out
}

/// Anvil combine of two enchant lists (book onto item etc.): same
/// enchant + same level -> level+1 (capped), conflicts dropped.
/// The sacrifice side is collapsed first (`collapsed_sacrifice`):
/// duplicates inside one sacrifice item never self-bump, never
/// charge twice, and a duplicated conflict/unknown/Sweeping
/// Edge drop is the single +1, not one per copy.
/// Returns (combined, xp level cost estimate). The plain cost
/// is the legacy level-sum estimate the live server still
/// uses (resulting level per merged enchant, +1 per drop),
/// NOT Bedrock's exact increase-only anvil cost -- that is
/// `combine_enchants_costed`, whose server adoption is still
/// owed (see its note). Names match by
/// canonical identity on both sides and merged/added entries are stored
/// canonical (bare); untouched base entries keep their spelling,
/// and when nothing actually changes the base is returned
/// verbatim, so the server anvil's `combined == base` no-output
/// check keeps its meaning. The cap only limits the +1 bump:
/// two equal over-max (command-granted) levels keep their level
/// instead of being downgraded to max. Level <= 0 add entries
/// are ghosts and are skipped; cost saturates instead of
/// overflowing on grandfathered absurd levels. A Sweeping Edge
/// or unknown add entry is dropped like a conflict (+1): neither
/// has a Bedrock id (`enchant_id` is None), so merging it would
/// charge for a ghost enchant the output stack cannot carry and
/// the NBT writer silently drops -- every other mint path
/// (`apply_enchantment` even with `allow_any`, provider Single,
/// table/provider selection, book applicability) already refuses
/// unknown names; this live anvil path was the one leak. A
/// grandfathered Sweeping Edge / unknown entry already in
/// `base` is preserved (base-verbatim principle above;
/// grindstone is its removal path), and re-adding the same name
/// neither raises it nor charges past the +1 drop.
pub fn combine_enchants(base: &EnchantList, add: &EnchantList) -> (EnchantList, i32) {
    let mut out = base.clone();
    let mut cost = 0i32;
    let mut changed = false;
    for (name, level) in &collapsed_sacrifice(add) {
        if canonical_enchant_name(name) == "sweeping_edge"
            || !enchant_known(name)
            || out.iter().any(|(n, _)| enchants_conflict(n, name))
        {
            cost = cost.saturating_add(1);
            continue;
        }
        let canonical = canonical_enchant_name(name);
        match out.iter_mut().find(|(n, _)| canonical_enchant_name(n) == canonical) {
            Some((stored, l)) => {
                let max = enchant_max_level(name).unwrap_or(*level);
                let merged = if *l == *level && *level < max {
                    level.saturating_add(1)
                } else {
                    (*l).max(*level)
                };
                if merged != *l {
                    changed = true;
                }
                *l = merged;
                *stored = canonical.to_string();
                cost = cost.saturating_add((*l).max(0));
            }
            None => {
                out.push((canonical.to_string(), *level));
                changed = true;
                cost = cost.saturating_add(*level);
            }
        }
    }
    if changed {
        // Collapse same-enchant duplicates the merge may have
        // left behind (bare + namespaced spellings in base),
        // keeping the highest level, first position wins.
        let mut deduped: EnchantList = Vec::with_capacity(out.len());
        for (name, level) in out {
            let canonical = canonical_enchant_name(&name).to_string();
            match deduped.iter_mut()
                .find(|(n, _)| *n == canonical)
            {
                Some((_, l)) => *l = (*l).max(level),
                None => deduped.push((canonical, level)),
            }
        }
        (deduped, cost)
    } else {
        (base.clone(), cost)
    }
}

/// Log a registry/effect failure to stderr ONCE per `key`, with
/// the reason. Every Velors magnitude in this file degrades to
/// 0 when its definition is missing (empty registry, renamed
/// component, malformed entry); without this, that degradation
/// is indistinguishable from a legitimate 0 at runtime. Keys
/// are `enchant/component`-shaped strings built by the caller;
/// the set is process-lifetime and tiny (one entry per broken
/// definition), and a poisoned lock still logs (never panics on
/// the damage/mining path).
fn log_registry_once(key: &str, reason: String) {
    static LOGGED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    let logged = LOGGED.get_or_init(Default::default);
    let first = match logged.lock() {
        Ok(mut set) => set.insert(key.to_string()),
        Err(poisoned) => poisoned.into_inner().insert(key.to_string()),
    };
    if first {
        crate::console::log(crate::console::Level::Warn, format!(
            "gameplay: enchant registry: {reason}; \
             the affected Velors magnitude reads 0"));
    }
}

/// Why `name`'s `component` effect cannot be evaluated, or None
/// when the definition is present and non-empty. Shared by the
/// value/effect-entry paths so both log the same reason; the
/// attribute path has its own shape (see `velors_attribute_add`).
fn missing_effect_reason(name: &str, component: &str) -> Option<String> {
    let id = format!("minecraft:{}", name);
    let Some(entry) = velors_enchants().get(&id) else {
        return Some(format!(
            "enchant {id} is absent from the registry \
             (wanted component {component})"));
    };
    let effects = &entry.effects[component];
    let present = match effects.as_array() {
        Some(list) => !list.is_empty(),
        // Object-shaped components (prevent_armor_change etc.)
        // count as present when non-null.
        None => !effects.is_null(),
    };
    if present {
        None
    } else {
        Some(format!(
            "enchant {id} has no {component} effect definition"))
    }
}

/// One enchant's value-effect magnitude, evaluated by Velors
/// (`Enchantments::modify_value_with` over the effect definitions
/// in `velors_enchants`). Level <= 0 contributes nothing (the
/// linear effect at level 0 would read base-per, not vanilla 0).
/// A missing definition reads 0 but logs once with the reason
/// (see `log_registry_once`) instead of masking as a real 0.
fn velors_enchant_value(name: &str, level: i32, component: &str) -> f64 {
    if level <= 0 {
        return 0.0;
    }
    if let Some(reason) = missing_effect_reason(name, component) {
        log_registry_once(&format!("{name}/{component}"), reason);
        return 0.0;
    }
    let ctx = velors_items::enchant::EffectContext::default();
    let mut random = velors_core::random::LegacyRandom::new(0);
    f64::from(velors_enchants().modify_value_with(
        &format!("minecraft:{}", name),
        level as u32,
        component,
        &ctx,
        &mut random,
        0.0,
    ))
}

/// EPF contributed by one armor piece's enchants for a damage kind
/// ("fire" | "blast" | "projectile" | "fall" | "fireball" |
/// other). Magnitudes are Velors `minecraft:damage_protection`
/// effects; which kind admits which enchant is the Bedrock
/// boundary gate. "fireball" admits Fire + Projectile
/// Protection on top of Protection (counted once), matching
/// inventory `protection_epf_total`'s kind table.
pub fn protection_epf(list: &EnchantList, kind: &str) -> i32 {
    let component = "minecraft:damage_protection";
    let mut epf = velors_enchant_value(
        "protection", enchant_level(list, "protection"), component);
    epf += match kind {
        "fire" | "lava" | "on_fire" | "in_fire" => velors_enchant_value(
            "fire_protection",
            enchant_level(list, "fire_protection"), component),
        "explosion" | "blast" => velors_enchant_value(
            "blast_protection",
            enchant_level(list, "blast_protection"), component),
        "projectile" | "arrow" => velors_enchant_value(
            "projectile_protection",
            enchant_level(list, "projectile_protection"), component),
        "fall" => velors_enchant_value(
            "feather_falling",
            enchant_level(list, "feather_falling"), component),
        "fireball" => velors_enchant_value(
            "fire_protection",
            enchant_level(list, "fire_protection"), component)
            + velors_enchant_value(
                "projectile_protection",
                enchant_level(list, "projectile_protection"),
                component),
        _ => 0.0,
    };
    epf.round() as i32
}

/// Total EPF over every worn piece for one damage kind, capped
/// at the vanilla 20 (the cap `damage_after_armor`'s Velors
/// magic step also applies, so capping here cannot change the
/// dealt damage; it keeps the reported total honest).
///
/// LIVE: `Inventory::protection_epf_total` delegates here over
/// the worn pieces' `enchantments_of` lists, keeping its kind
/// normalisation (`damage_profile(other).epf_kind`, empty kind
/// = 0) at the call site -- this fn takes the normalised kind
/// and treats unknown kinds as generic, like
/// `protection_epf`. The inventory inline per-level factor
/// duplicate is deleted; magnitudes are Velors
/// `minecraft:damage_protection` effects evaluated in
/// `velors_items::enchant` (`modify_value_with`).
pub fn armor_epf_total(pieces: &[EnchantList], kind: &str) -> i32 {
    // Saturating: a grandfathered absurd level saturates
    // `protection_epf`'s cast, and summing saturated pieces
    // must not overflow before the cap.
    pieces.iter()
        .map(|list| protection_epf(list, kind))
        .fold(0i32, i32::saturating_add)
        .min(20)
}

/// Smite/Bane target class for a mob short name, answered by
/// Velors's entity-type tags (`minecraft:sensitive_to_smite` /
/// `minecraft:sensitive_to_bane_of_arthropods` in the
/// `velors_enchants` registry, the same tags vanilla's
/// Smite/Bane `entity_properties` requirements name) instead of
/// a local match table. Membership is seeded Bedrock-harmonised
/// in the registry initializer (and seeded even if the enchant
/// definitions fail to build, so a broken registry cannot
/// silently turn every mob "other"); this lookup is the live
/// path -- `entities.rs` classifies the victim here for melee
/// bonus, instant-health/poison undead rules.
pub fn mob_target_class(short: &str) -> &'static str {
    let entity = format!("minecraft:{}", short_name(short));
    let reg = velors_enchants();
    if reg.entity_tags.get("minecraft:sensitive_to_smite")
        .is_some_and(|t| t.contains(&entity))
    {
        "undead"
    } else if reg.entity_tags
        .get("minecraft:sensitive_to_bane_of_arthropods")
        .is_some_and(|t| t.contains(&entity))
    {
        "arthropod"
    } else {
        "other"
    }
}

/// Extra melee damage from weapon enchants. `target_class`:
/// "undead" | "arthropod" | other. Magnitudes are Velors
/// `minecraft:damage` effects; the target-class gate is
/// `mob_target_class` (Velors sensitive-to entity tags,
/// resolved by the caller from the victim), so no entity
/// predicate is fed to Velors here.
pub fn enchant_melee_bonus(list: &EnchantList, target_class: &str) -> f64 {
    // One Velors evaluation over the gated levels
    // (`Enchantments::modify_damage`, custom nodes included);
    // the per-enchant `velors_enchant_value` loop this
    // replaced is deleted, not kept as a second owner.
    // Level <= 0 is excluded (the linear effect at level 0
    // would read base-per, not vanilla 0), and a missing
    // definition still logs once instead of reading a
    // silent legitimate 0.
    let gated: &[&str] = match target_class {
        "undead" => &["sharpness", "smite"],
        "arthropod" => &["sharpness", "bane_of_arthropods"],
        _ => &["sharpness"],
    };
    let mut levels: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
    for name in gated {
        let level = enchant_level(list, name);
        if level <= 0 {
            continue;
        }
        if let Some(reason) =
            missing_effect_reason(name, "minecraft:damage")
        {
            log_registry_once(
                &format!("{name}/minecraft:damage"), reason);
            continue;
        }
        levels.push((
            std::sync::Arc::from(format!("minecraft:{name}")),
            level as u32,
        ));
    }
    let ctx = velors_items::enchant::EffectContext::default();
    let mut random = velors_core::random::LegacyRandom::new(0);
    f64::from(velors_enchants().modify_damage(
        &levels, &ctx, &mut random, 0.0,
        // No production seam registers custom damage effects
        // (`register_damage_effects` is test-only), so a
        // custom node cannot exist on this registry; keep
        // the value unchanged rather than inventing one.
        &mut |_slot, _config, _level, value| value,
    ))
}

/// Fire Aspect ignite ticks for a weapon's enchants, Velors
/// `Enchantments::ignite_seconds` over the `minecraft:post_attack`
/// ignite effect in the registry (4 s per level), in ticks.
fn fire_aspect_ticks(enchants: &EnchantList) -> i64 {
    let level = enchant_level(enchants, "fire_aspect");
    if level <= 0 {
        return 0;
    }
    let held = [(std::sync::Arc::from("minecraft:fire_aspect"),
        level as u32)];
    let ctx = velors_items::enchant::EffectContext::default();
    let mut random = velors_core::random::LegacyRandom::new(0);
    let seconds = velors_enchants().ignite_seconds(
        &held, &ctx, &mut random);
    (f64::from(seconds) * 20.0).round() as i64
}

/// One registry effect's raw JSON (`effects[component][0]`), for
/// the wave-2 magnitudes Velors evaluates from the definition
/// itself (`level_value` / `apply_value_effect`) rather than from
/// a value-effect component loop. None (missing enchant /
/// component / empty list) logs once with the reason before the
/// caller's `unwrap_or(0.0)` degradation -- unbreaking, looting,
/// frost radius, soul durability, thorns and bane all funnel
/// through here, so none of them can mask a broken registry as
/// a legitimate 0 any more.
///
/// Borrowed, never cloned: the registry is `&'static`
/// (`velors_enchants`' `OnceLock`) and every caller only
/// reads fields out of the entry, so the old `.cloned()`
/// deep-copied the whole effect JSON (nested maps/strings)
/// on every call -- including the live durability, thorns,
/// frost-walker and looting paths -- for a value that was
/// dropped at the end of the same expression.
fn velors_effect_entry(
    name: &str,
    component: &str,
) -> Option<&'static serde_json::Value> {
    let entry = velors_enchants()
        .get(&format!("minecraft:{}", name))
        .and_then(|e| e.effects[component].as_array())
        .and_then(|list| list.first());
    if entry.is_none() {
        let reason = missing_effect_reason(name, component)
            .unwrap_or_else(|| format!(
                "enchant minecraft:{name} component {component} \
                 is not an effect list"));
        log_registry_once(&format!("{name}/{component}"), reason);
    }
    entry
}

/// `minecraft:attributes` add_value total one enchant level
/// contributes to `attribute`, evaluated by Velors
/// (`Enchantments::attribute_add` over a stack carrying just that
/// enchant; the carrier item only needs to be a real stack).
fn velors_attribute_add(
    name: &str,
    level: i32,
    attribute: &str,
) -> f64 {
    if level <= 0 {
        return 0.0;
    }
    // A missing attribute definition evaluates to 0 in Velors,
    // indistinguishable from a real 0 addition; log once with
    // the reason (enchant absent vs no minecraft:attributes
    // entry for this attribute) before degrading.
    let id = format!("minecraft:{}", name);
    let defined = velors_enchants().get(&id).is_some_and(|e| {
        e.effects["minecraft:attributes"].as_array()
            .is_some_and(|list| list.iter().any(|effect| {
                effect["attribute"].as_str() == Some(attribute)
            }))
    });
    if !defined {
        let reason = if velors_enchants().get(&id).is_none() {
            format!(
                "enchant {id} is absent from the registry \
                 (wanted attribute {attribute})")
        } else {
            format!(
                "enchant {id} has no minecraft:attributes \
                 definition for {attribute}")
        };
        log_registry_once(&format!("{name}/attributes/{attribute}"), reason);
        return 0.0;
    }
    let mut stack = velors_items::items::ItemStack::new(
        "minecraft:diamond_pickaxe", 1);
    stack.enchant(&format!("minecraft:{}", name), level as u32);
    // Velors evaluates in f32 (vanilla); snap to micro-units at
    // the Bedrock boundary so decimal magnitudes (Soul Speed
    // 0.06, Aqua Affinity 0.8) read exact instead of f32 residue.
    // Integer magnitudes (Efficiency, Knockback) are unaffected.
    // Fraction magnitudes are NOT exact under this snap (Depth
    // Strider level/3 reads 0.333333 at I); those go through
    // `velors_attribute_add_f64` instead.
    let total = velors_enchants()
        .attribute_add(Some(&stack), attribute);
    (total * 1e6).round() / 1e6
}

/// `velors_attribute_add` with the registry amount evaluated
/// in f64 by the enchantment owner
/// (`Enchantments::attribute_add_f64`): sum of the `add_value`
/// amounts one enchant level contributes to `attribute`.
/// None when the enchant/attribute definition is absent or an
/// amount shape is unsupported -- the caller falls back to
/// `velors_attribute_add`, which logs the missing definition.
fn velors_attribute_add_f64(
    name: &str,
    level: i32,
    attribute: &str,
) -> Option<f64> {
    if level <= 0 {
        return Some(0.0);
    }
    let mut stack = velors_items::items::ItemStack::new(
        "minecraft:diamond_pickaxe", 1);
    stack.enchant(
        &format!("minecraft:{}", canonical_enchant_name(name)),
        level as u32);
    velors_enchants().attribute_add_f64(Some(&stack), attribute)
}

/// A carrier stack carrying exactly `list`'s enchants (namespaced
/// or bare names, level <= 0 dropped), for Velors component
/// queries (`prevents_armor_change`, `has_component`) over the
/// registry effect definitions.
fn enchant_stack(
    list: &EnchantList,
) -> velors_items::items::ItemStack {
    let mut stack = velors_items::items::ItemStack::new(
        "minecraft:diamond_chestplate", 1);
    for (name, level) in list {
        if *level > 0 {
            stack.enchant(
                &format!("minecraft:{}", canonical_enchant_name(name)),
                *level as u32);
        }
    }
    stack
}

/// Unbreaking: probability a durability point is actually consumed.
/// The remove chance is Velors's `level_value` over the registry's
/// vanilla `minecraft:item_damage` remove_binomial fraction
/// (level/(level+1)); consume = 1 - remove. Armor keeps the
/// Bedrock 60% floor: 0.6 + 0.4 * tool consume chance. Cached
/// for levels 0..=16, tool and armor rows -- this is on the
/// live per-durability-point path, and the uncached form paid
/// a registry lookup plus a `format!` key allocation on every
/// point. The registry is a process-lifetime `OnceLock`, so a
/// cached value cannot go stale (a missing definition caches
/// the same degraded 1.0 the uncached form would keep
/// returning, and its once-log still fires while the cache
/// fills); higher (command-granted) levels evaluate directly,
/// as in `efficiency_bonus` below. The armor row is derived
/// from the tool row with the same 0.6 + 0.4 * tool formula,
/// so filling the cache costs 16 Velors evaluations, not 32,
/// and both rows stay bit-identical to the uncached form.
pub fn durability_consume_chance(unbreaking_level: i32, is_armor: bool) -> f64 {
    if unbreaking_level <= 0 {
        return 1.0;
    }
    static CACHE: std::sync::OnceLock<[[f64; 17]; 2]> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        let mut table = [[1.0; 17]; 2];
        for lvl in 1..17 {
            table[0][lvl] =
                durability_consume_chance_uncached(lvl as i32, false);
            table[1][lvl] = 0.6 + 0.4 * table[0][lvl];
        }
        table
    });
    match cache[is_armor as usize].get(unbreaking_level as usize) {
        Some(&chance) => chance,
        None => durability_consume_chance_uncached(
            unbreaking_level, is_armor),
    }
}

fn durability_consume_chance_uncached(
    unbreaking_level: i32,
    is_armor: bool,
) -> f64 {
    if unbreaking_level <= 0 {
        return 1.0;
    }
    let remove = velors_effect_entry("unbreaking", "minecraft:item_damage")
        .map(|e| f64::from(velors_items::enchant::level_value(
            &e["effect"]["chance"], unbreaking_level as u32)))
        .unwrap_or(0.0);
    let tool = 1.0 - remove;
    if is_armor {
        0.6 + 0.4 * tool
    } else {
        tool
    }
}

/// Efficiency dig-speed bonus: Velors `attribute_add` of the
/// registry's vanilla `minecraft:mining_efficiency` attribute
/// effect (levels_squared + 1; level 0 contributes nothing, the
/// squared form would read 1). Cached for levels 0..=16 -- this
/// is on the mining path -- computed by Velors once; higher
/// (command-granted) levels evaluate directly.
pub fn efficiency_bonus(level: i32) -> f64 {
    if level <= 0 {
        return 0.0;
    }
    static CACHE: std::sync::OnceLock<[f64; 17]> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        let mut table = [0.0; 17];
        for (lvl, slot) in table.iter_mut().enumerate().skip(1) {
            *slot = velors_attribute_add(
                "efficiency", lvl as i32,
                "minecraft:mining_efficiency");
        }
        table
    });
    match cache.get(level as usize) {
        Some(&bonus) => bonus,
        None => velors_attribute_add(
            "efficiency", level, "minecraft:mining_efficiency"),
    }
}

// ---------------------------------------------------------------------------
// Attack / PvP / knockback
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackResult {
    pub damage: f64,
    /// Velorstal knockback strength (velocity magnitude).
    pub knockback: f64,
    pub fire_ticks: i64,
    pub critical: bool,
}

/// Strength (+3/level) / Weakness (-4/level) attack-damage
/// modifier (`level` is the effect level, 0 = absent), evaluated
/// by Velors's stored effect-attribute dispatch.
fn effect_attack_modifier(level: i32, strength: bool) -> f64 {
    // Single owner: stored_effect_attributes' Bedrock dispatch table.
    if strength {
        velors_world::stored_effect_attributes::bedrock_attack_damage_modifier(level, 0)
    } else {
        velors_world::stored_effect_attributes::bedrock_attack_damage_modifier(0, level)
    }
}

/// Vanilla melee: weapon (Bedrock table above) + enchant bonus
/// + strength/weakness (Velors-evaluated), crit x1.5 (falling,
/// not sprinting), damage floor 0.5, knockback 0.4 base + 0.5 per
/// Knockback level (Velors attribute total; the velocity scale
/// is the Bedrock boundary), sprint adds one level. Fire Aspect
/// ignite is Velors-evaluated in `fire_aspect_ticks`.
#[allow(clippy::too_many_arguments)]
pub fn melee_attack(
    held_item: Option<&str>,
    enchants: &EnchantList,
    critical: bool,
    sprinting: bool,
    strength: i32,
    weakness: i32,
    target_class: &str,
) -> AttackResult {
    let mut damage = held_item.and_then(weapon_damage).unwrap_or(1.0);
    damage += enchant_melee_bonus(enchants, target_class);
    damage += effect_attack_modifier(strength, true)
        + effect_attack_modifier(weakness, false);
    let critical = critical && !sprinting;
    if critical {
        damage *= 1.5;
    }
    // Knockback enchant magnitude is Velors's attribute total
    // (attack_knockback, +1/level in the registry definition);
    // sprint adds one level and the 0.4 + 0.5/level velocity
    // scale is the Bedrock boundary conversion.
    let kb_levels = velors_attribute_add(
        "knockback", enchant_level(enchants, "knockback"),
        "minecraft:attack_knockback")
        + sprinting as i32 as f64;
    AttackResult {
        damage: damage.max(0.5),
        // Vanilla composition: the base hurt knockback (0.4)
        // lands first, then the sprint/enchant extra
        // (0.5/level) halves the motion again before adding.
        // From rest that is 0.4 plain, 0.2 + 0.5/level with
        // extra levels (sprint 0.7, Knockback II 1.2,
        // sprint+KB II 1.7) -- not a single 0.4 + 0.5/level
        // impulse, which flung victims measurably farther.
        knockback: if kb_levels > 0.0 {
            0.2 + 0.5 * kb_levels
        } else {
            0.4
        },
        fire_ticks: fire_aspect_ticks(enchants),
        critical,
    }
}

/// Knockback velocity away from attacker, with resistance scaling.
/// Vertical component is the vanilla 0.4 pop (only when it raises the
/// target above its current vertical velocity; server clamps).
/// Corrupt inputs fail closed to no velocity, the same boundary
/// `damage_after_armor` applies to a NaN amount: a non-finite or
/// negative strength, a NaN resistance (`clamp` passes NaN
/// through, so `kept` and every component read NaN), or a
/// non-finite direction (NaN/infinite positions, or a finite
/// difference overflowing to infinity -- `normalize` divides
/// inf by inf) must never hand the caller a NaN velocity to
/// integrate into entity position. Sane inputs are unchanged,
/// strength 0's pop and the resistance clamp included.
pub fn knockback_velocity(
    from: [f64; 3],
    target: [f64; 3],
    strength: f64,
    knockback_resistance: f64,
) -> [f64; 3] {
    if !strength.is_finite()
        || strength <= 0.0
        || knockback_resistance.is_nan()
    {
        return [0.0; 3];
    }
    // Direction is Velors-core geometry (`Vec3::velorstal` +
    // `normalize`, zero-safe like vanilla); strength/resistance
    // scaling is the Bedrock boundary.
    let dir = velors_core::geometry::Vec3::new(
        target[0] - from[0], target[1] - from[1], target[2] - from[2],
    ).velorstal().normalize();
    if !dir.x.is_finite() || !dir.z.is_finite() {
        return [0.0; 3];
    }
    let kept = 1.0 - knockback_resistance.clamp(0.0, 1.0);
    let scale = strength * kept;
    [dir.x * scale, 0.4 * kept, dir.z * scale]
}

/// Vanilla knockback applied to a living entity's current
/// velocity (PocketMine `Living::knockBack`, same shape as
/// Java `LivingEntity.knockback`): existing motion is halved,
/// then the horizontal impulse `dir * strength` is added;
/// vertical becomes `min(0.4, vy / 2 + strength)` after
/// resistance scaling, so a grounded target pops at the
/// strength (0.4 for a plain hit) while a fast-falling target
/// is only slowed, never launched upward. Strength 0 (or a
/// corrupt strength/resistance/direction) leaves velocity
/// untouched -- the old absolute-set path launched targets
/// at vy 0.4 even for zero-strength hits.
pub fn apply_knockback(
    current: [f64; 3],
    from: [f64; 3],
    target: [f64; 3],
    strength: f64,
    knockback_resistance: f64,
) -> [f64; 3] {
    if !strength.is_finite()
        || strength <= 0.0
        || knockback_resistance.is_nan()
        || current.iter().any(|v| !v.is_finite())
    {
        return current;
    }
    let dir = velors_core::geometry::Vec3::new(
        target[0] - from[0], target[1] - from[1], target[2] - from[2],
    ).velorstal().normalize();
    if !dir.x.is_finite() || !dir.z.is_finite()
        || (dir.x == 0.0 && dir.z == 0.0)
    {
        return current;
    }
    let kept = 1.0 - knockback_resistance.clamp(0.0, 1.0);
    let scale = strength * kept;
    [
        current[0] / 2.0 + dir.x * scale,
        // Vanilla vertical limit is a fixed 0.4
        // (PocketMine DEFAULT_KNOCKBACK_VERTICAL_LIMIT, Java
        // LivingEntity.knockback min(0.4, ...)), never the
        // strength itself: capping at strength launched
        // sprint hits at vy 0.9 and Knockback II at vy 1.4.
        (current[1] / 2.0 + scale).min(0.4),
        current[2] / 2.0 + dir.z * scale,
    ]
}

/// Vanilla explosion/wind-burst impulse: velocity gains the
/// full 3D direction from the blast centre to the victim
/// centre times impact (no halving, no fixed vertical pop),
/// so a blast below launches up and a blast above pushes
/// down. Corrupt inputs leave velocity untouched.
pub fn apply_blast_impulse(
    current: [f64; 3],
    centre: [f64; 3],
    target_centre: [f64; 3],
    impact: f64,
    knockback_resistance: f64,
) -> [f64; 3] {
    if !impact.is_finite()
        || impact <= 0.0
        || knockback_resistance.is_nan()
        || current.iter().any(|v| !v.is_finite())
    {
        return current;
    }
    let d = [
        target_centre[0] - centre[0],
        target_centre[1] - centre[1],
        target_centre[2] - centre[2],
    ];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !len.is_finite() || len < 1e-9 {
        return current;
    }
    let kept = 1.0 - knockback_resistance.clamp(0.0, 1.0);
    let scale = impact * kept / len;
    [
        current[0] + d[0] * scale,
        current[1] + d[1] * scale,
        current[2] + d[2] * scale,
    ]
}

/// Multiplayer attack validation the PvP branch was missing: same
/// dimension, both alive, attacker not spectator, target not
/// creative/spectator, reach within tolerance (Bedrock entity reach
/// ~3, server tolerance for latency).
pub fn can_attack_player(
    attacker_pos: [f64; 3],
    attacker_dim: i32,
    attacker_gamemode: i32,
    attacker_dead: bool,
    target_pos: [f64; 3],
    target_dim: i32,
    target_gamemode: i32,
    target_dead: bool,
    pvp_enabled: bool,
) -> bool {
    // PvP dispatch itself is Velors player_hurt's; reach and
    // gamemode validation below are the Bedrock boundary.
    if !velors_world::player_hurt::bedrock_pvp_allows(
        true, false, pvp_enabled)
        || attacker_dead || target_dead
    {
        return false;
    }
    if attacker_dim != target_dim {
        return false;
    }
    // 072: single source of truth (see gamemode_rules below):
    // spectator cannot attack anyone; creative/spectator targets
    // take no player damage. Adventure/creative attackers may hit.
    if !gamemode_rules(attacker_gamemode).attack_player
        || !gamemode_rules(target_gamemode).takes_damage
    {
        return false;
    }
    let d = velors_core::geometry::Vec3::new(
        attacker_pos[0], attacker_pos[1], attacker_pos[2],
    ).distance(velors_core::geometry::Vec3::new(
        target_pos[0], target_pos[1], target_pos[2],
    ));
    d <= 4.5
}

// ---------------------------------------------------------------------------
// Creative menu ordering (vanilla tabs: construction, nature,
// equipment, items; grouped families together instead of registry
// alphabetical order)
// ---------------------------------------------------------------------------

/// Sort key for the creative list. `packets::creative_items` must sort
/// by this (see PARALLEL_NOTES.md); entry ids then follow tab order.
pub fn creative_sort_key(item_name: &str) -> (i32, i32, String) {
    // 072-creative: exact vanilla menu rank (catalog order);
    // non-catalog items sink below the menu.
    let rank = crate::inventory::creative_order_rank(item_name);
    (0, rank.min(i32::MAX as usize) as i32, item_name.to_string())
}

pub fn sorted_creative_names() -> Vec<String> {
    // Catalog names in menu order (072-creative).
    crate::inventory::creative_catalog()
        .iter()
        .map(|e| e.name.to_string())
        .collect()
}

// ---------------------------------------------------------------------------
// Armor stand placement
// ---------------------------------------------------------------------------

/// Bedrock armor stands snap rotation to 16 steps (22.5 degrees) and
/// stand at the clicked cell centre. A non-finite client yaw
/// (NaN / infinite rotation packet) reads as 0: the snap and
/// `rem_euclid` both pass NaN through, so the placed stand
/// otherwise stored a NaN rotation that poisons every later
/// comparison and packet carrying it -- the same boundary
/// `knockback_velocity` applies to corrupt positions.
pub fn armor_stand_placement(
    clicked: [i32; 3],
    face: i64,
    yaw_degrees: f32,
) -> ([f64; 3], f32) {
    let off = match face {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    };
    let pos = [
        clicked[0] as f64 + off[0] as f64 + 0.5,
        clicked[1] as f64 + off[1] as f64,
        clicked[2] as f64 + off[2] as f64 + 0.5,
    ];
    let yaw = if yaw_degrees.is_finite() {
        ((yaw_degrees / 22.5).round() * 22.5).rem_euclid(360.0)
    } else {
        0.0
    };
    // `+ 0.0` also folds the -0.0 a small negative yaw snaps
    // to into plain 0.0, so the stored rotation never carries
    // a sign bit on zero.
    (pos, yaw + 0.0)
}


// ---------------------------------------------------------------------------
// 0.7.1: enchanting table / anvil / grindstone. Slot costs are
// Velors's `enchantment_cost_with` (velors-rust @ 350c892,
// LGPL-3.0-or-later; same formula both editions). Selection is
// NOT Velors's Java `select_with_value`/`available_results`:
// Bedrock differs (uniform modified level, min-cost only,
// incompatible draws skipped, 4/5 decay, books keep all picks,
// axe damage enchants + thorns on any armor + mace
// smite/bane/fire-aspect are table-primary) -- implemented by
// `Enchantments::bedrock_select`/`bedrock_available_results` in
// `crates/velors-items/src/enchant.rs` (single owner; the local
// candidate/selection duplicate is deleted), reached through the
// thin `bedrock_select_enchants`/`available_enchants` wrappers
// below. The
// constants are the vanilla values both editions share,
// harmonised for Bedrock 1.21.50 (treasure enchants never come
// from the table; sweeping_edge is Java-only and excluded).
//
// LIVE: server `generate_enchant_options` calls
// `enchant_table_costs` + `select_table_enchants` per slot.
// Shelf counting is LIVE: server `bookshelf_power` calls
// `count_enchant_bookshelves` (Bedrock both-heights,
// next-to-shelf gap) with shelf identity from Velors's
// `Items::default_enchant_power`. Take handler: slot
// gate/charge (`enchant_slot_allowed`/`enchant_slot_charge`)
// are LIVE there; the input gate is not -- adopt
// `enchant_table_take_plan`, which funnels all three plus
// selection (option.cost is only the requirement; deduct
// slot+1 lapis/levels).
// ---------------------------------------------------------------------------

/// (name, weight, min_cost_base, min_cost_per_level, max_cost_offset,
///  treasure_only). min_cost(l) = base + per*(l-1); max = min + offset.
pub const ENCHANT_TABLE_DATA: &[(&str, i32, i32, i32, i32, bool)] = &[
    ("protection",10,1,11,20,false),("fire_protection",5,10,8,12,false),
    ("feather_falling",5,5,6,10,false),("blast_protection",2,5,8,12,false),
    ("projectile_protection",5,3,6,9,false),("thorns",1,10,20,50,false),
    ("respiration",2,10,10,30,false),("depth_strider",2,10,10,20,false),
    ("aqua_affinity",2,1,0,40,false),("sharpness",10,1,11,20,false),
    ("smite",5,5,8,20,false),("bane_of_arthropods",5,5,8,20,false),
    ("knockback",5,5,20,50,false),("fire_aspect",2,10,20,50,false),
    ("looting",2,15,9,50,false),("efficiency",10,1,10,50,false),
    ("silk_touch",1,15,0,50,false),("unbreaking",5,5,8,50,false),
    ("fortune",2,15,9,50,false),("power",10,1,10,15,false),
    ("punch",2,12,20,25,false),("flame",2,20,0,50,false),
    ("infinity",1,20,0,50,false),("luck_of_the_sea",2,15,9,50,false),
    ("lure",2,15,9,50,false),("impaling",2,1,8,20,false),
    ("riptide",2,17,7,50,false),("loyalty",5,12,7,50,false),
    ("channeling",1,25,0,50,false),("multishot",2,20,0,50,false),
    ("piercing",10,1,10,50,false),("quick_charge",5,12,20,50,false),
    ("frost_walker",2,10,10,25,true),("mending",2,25,25,75,true),
    ("curse_of_binding",1,25,25,75,true),
    ("curse_of_vanishing",1,25,25,75,true),
    ("soul_speed",1,10,10,25,true),("swift_sneak",1,25,25,75,true),
    // Bedrock 1.21.50: density/breach ARE table enchants (mace);
    // only wind_burst is treasure-only (ominous vault book).
    ("wind_burst",2,15,9,50,true),("density",5,5,8,20,false),
    ("breach",2,15,9,50,false),
];


// ---------------------------------------------------------------------------
// Velors enchant registry, built once from the Bedrock tables
// above. No Java datapack ships in this repo, so the registry is
// fed through Velors's own `Enchantments::with_entries` (the
// registry-sync entry point) with vanilla/Bedrock definitions:
// weight, min/max cost, anvil cost, exclusive sets, and explicit
// supported/primary item lists derived from the Bedrock
// `enchant_applicable` / `enchant_primary` rules over every
// registered item. Tags/props are Velors's public fields. Every
// enchant query below is then a direct Velors call on this
// registry; the tables are data, not re-implemented logic.
// ---------------------------------------------------------------------------

/// WARNING: the initializer below must never call a
/// registry-backed query (`enchant_max_level`, `enchants_conflict`,
/// `enchant_weight`, ... -- anything that calls this fn). It runs
/// inside `OnceLock::get_or_init`; re-entering it on the same
/// thread deadlocks forever and every other thread then blocks on
/// the lock too (this was the enchant-test hang: building the
/// supported list reached `minecraft:book`, whose
/// `enchant_applicable` arm asked the registry for the max level).
/// Init-path helpers (`enchant_applicable`, `enchant_primary`,
/// `bedrock_enchantability`) must stay registry-free AND
/// catalog-free: nesting another `OnceLock` build (the
/// `ITEM_CATALOG` via `items::item_max_durability`, the
/// 2026-12-17 full-suite deadlock's ENCH -> CATALOG edge)
/// inside this initializer makes every enchant toucher
/// queue behind that build while holding this lock.
fn velors_enchants() -> &'static velors_items::enchant::Enchantments {
    static REGISTRY: std::sync::OnceLock<
        velors_items::enchant::Enchantments,
    > = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| {
        let items: Vec<&str> = registry()
            .items.iter().map(|(n, _, _)| n.as_str()).collect();
        let mut entries: Vec<(String, serde_json::Value)> = Vec::new();
        // (name, weight, min base, min per, max offset) rows, plus
        // sweeping_edge (Java-only, in ENCHANTMENTS but never in
        // the Bedrock table pool below; its supported/primary
        // lists derive empty via `enchant_applicable`, so the
        // entry carries identity/cost only, never applicability).
        let mut rows: Vec<(&str, i32, i32, i32, i32)> = ENCHANT_TABLE_DATA
            .iter().map(|e| (e.0, e.1, e.2, e.3, e.4)).collect();
        rows.push(("sweeping_edge", 2, 5, 9, 15));
        // Supported/primary lists in ONE pass over the items:
        // one `enchant_applicable` evaluation per (enchant, item)
        // pair (42 x ~1789), primary derived from it via
        // `enchant_primary_filter`. The old form rescanned all
        // items twice per enchant and `enchant_primary` re-ran
        // `enchant_applicable`, i.e. 3 evaluations per pair.
        // Per-enchant list order is unchanged (registry order).
        let mut supported: Vec<Vec<&str>> =
            vec![Vec::new(); rows.len()];
        let mut primary: Vec<Vec<&str>> =
            vec![Vec::new(); rows.len()];
        for &item in &items {
            let short = short_name(item);
            for (idx, row) in rows.iter().enumerate() {
                if enchant_applicable(row.0, item) {
                    supported[idx].push(item);
                    if enchant_primary_filter(row.0, short) {
                        primary[idx].push(item);
                    }
                }
            }
        }
        for (idx, (name, weight, min_base, min_per, max_off))
            in rows.into_iter().enumerate()
        {
            let max_level = ENCHANTMENTS.iter()
                .find(|(n, _, _)| *n == name).map(|(_, m, _)| *m)
                .unwrap_or(1);
            let exclusive: Vec<String> = ENCHANT_CONFLICT_GROUPS
                .iter().filter(|g| g.contains(&name))
                .flat_map(|g| g.iter().copied())
                .filter(|other| *other != name)
                .map(|other| format!("minecraft:{}", other)).collect();
            // Vanilla anvil rarity multiplier by weight.
            let anvil_cost = match weight { 10 => 1, 5 => 2, 2 => 4, _ => 8 };
            let mut def = serde_json::json!({
                "weight": weight,
                "max_level": max_level,
                "anvil_cost": anvil_cost,
                "min_cost": {"base": min_base,
                             "per_level_above_first": min_per},
                "max_cost": {"base": min_base + max_off,
                             "per_level_above_first": min_per},
                "supported_items": std::mem::take(&mut supported[idx]),
                "primary_items": std::mem::take(&mut primary[idx]),
                "exclusive_set": exclusive,
            });
            // Live combat effect definitions (vanilla values, both
            // editions): evaluated by Velors in protection_epf /
            // enchant_melee_bonus / fire_aspect_ticks above and in
            // the wave-2 efficiency/knockback/looting/unbreaking/
            // thorns magnitudes. The kind/target-class gates stay
            // at the Bedrock boundary, so these carry no
            // requirements predicates (thorns' random-chance
            // requirement is the exception: it IS the magnitude).
            let linear = |base: f64, per: f64| serde_json::json!([{
                "effect": {"type": "minecraft:add", "value": {
                    "type": "minecraft:linear", "base": base,
                    "per_level_above_first": per}}}]);
            // One `minecraft:attributes` add_value effect.
            let attribute = |attribute: &str, id: &str,
                             amount: serde_json::Value| {
                serde_json::json!({"minecraft:attributes": [{
                    "attribute": attribute, "id": id,
                    "amount": amount, "operation": "add_value"}]})
            };
            let linear_amount = |base: f64, per: f64| {
                serde_json::json!({"type": "minecraft:linear",
                    "base": base, "per_level_above_first": per})
            };
            match name {
                "protection" => def["effects"] = serde_json::json!(
                    {"minecraft:damage_protection": linear(1.0, 1.0)}),
                "fire_protection" | "blast_protection"
                | "projectile_protection" => def["effects"] =
                    serde_json::json!(
                        {"minecraft:damage_protection":
                            linear(2.0, 2.0)}),
                "feather_falling" => def["effects"] = serde_json::json!(
                    {"minecraft:damage_protection": linear(3.0, 3.0)}),
                "sharpness" => def["effects"] = serde_json::json!(
                    {"minecraft:damage": linear(1.0, 0.5)}),
                "smite" => def["effects"] = serde_json::json!(
                    {"minecraft:damage": linear(2.5, 2.5)}),
                // Bane also applies Slowness IV for 1.0-1.5 s to
                // arthropods; the target-class gate stays at the
                // Bedrock boundary (`bane_slowness_ticks`), so no
                // entity predicate is fed to Velors.
                "bane_of_arthropods" => def["effects"] =
                    serde_json::json!({
                        "minecraft:damage": linear(2.5, 2.5),
                        "minecraft:post_attack": [{
                            "effect": {
                                "type": "minecraft:apply_mob_effect",
                                "to_apply": "minecraft:slowness",
                                "min_duration": 1.0,
                                "max_duration": 1.5,
                                "min_amplifier": 3,
                                "max_amplifier": 3},
                            "enchanted": "attacker",
                            "affected": "victim"}]}),
                "fire_aspect" => def["effects"] = serde_json::json!(
                    {"minecraft:post_attack": [{
                        "effect": {"type": "minecraft:ignite",
                            "duration": {"type": "minecraft:linear",
                                "base": 4.0,
                                "per_level_above_first": 4.0}},
                        "enchanted": "attacker",
                        "affected": "victim"}]}),
                "curse_of_binding" => def["effects"] =
                    serde_json::json!(
                        {"minecraft:prevent_armor_change": {}}),
                // Wave 2: remaining combat/looting/efficiency
                // magnitudes, vanilla-shaped definitions Velors
                // evaluates in efficiency_bonus / melee_attack /
                // looting_* / durability_consume_chance /
                // thorns_trigger.
                "efficiency" => def["effects"] = attribute(
                    "minecraft:mining_efficiency",
                    "minecraft:enchantment.efficiency",
                    serde_json::json!(
                        {"type": "minecraft:levels_squared",
                         "added": 1.0})),
                "knockback" => def["effects"] = attribute(
                    "minecraft:attack_knockback",
                    "minecraft:enchantment.knockback",
                    linear_amount(1.0, 1.0)),
                "looting" => def["effects"] = serde_json::json!(
                    {"minecraft:equipment_drops": [{
                        "effect": {"type": "minecraft:add",
                            "value": {"type": "minecraft:linear",
                                      "base": 0.01,
                                      "per_level_above_first": 0.01}},
                        "enchanted": "attacker",
                        "affected": "victim"}]}),
                "unbreaking" => def["effects"] = serde_json::json!(
                    {"minecraft:item_damage": [{
                        "effect": {
                            "type": "minecraft:remove_binomial",
                            "chance": {
                                "type": "minecraft:fraction",
                                "numerator": {
                                    "type": "minecraft:linear",
                                    "base": 1.0,
                                    "per_level_above_first": 1.0},
                                "denominator": {
                                    "type": "minecraft:linear",
                                    "base": 2.0,
                                    "per_level_above_first": 1.0}}}}]}),
                "thorns" => def["effects"] = serde_json::json!(
                    {"minecraft:post_attack": [{
                        "effect": {
                            "type": "minecraft:damage_entity",
                            "damage_type": "minecraft:thorns",
                            "min_damage": {
                                "type": "minecraft:linear",
                                "base": 1.0,
                                "per_level_above_first": 0.0},
                            "max_damage": {
                                "type": "minecraft:linear",
                                "base": 4.0,
                                "per_level_above_first": 0.0}},
                        "enchanted": "victim",
                        "affected": "attacker",
                        "requirements": {
                            "condition": "minecraft:random_chance",
                            "chance": {
                                "type": "minecraft:linear",
                                "base": 0.15,
                                "per_level_above_first": 0.15}}}]}),
                // Wave 3: remaining enchant magnitudes (see the
                // module header). Values are the Bedrock/live
                // ones where editions differ (Soul Speed
                // 0.04+0.01/level is what player movement already
                // consumed); Velors evaluates, conversions stay
                // at the boundary functions below.
                "respiration" => def["effects"] = attribute(
                    "minecraft:oxygen_bonus",
                    "minecraft:enchantment.respiration",
                    linear_amount(1.0, 1.0)),
                "aqua_affinity" => def["effects"] = attribute(
                    "minecraft:submerged_mining_speed",
                    "minecraft:enchantment.aqua_affinity",
                    linear_amount(0.8, 0.0)),
                "depth_strider" => def["effects"] = attribute(
                    "minecraft:water_movement_efficiency",
                    "minecraft:enchantment.depth_strider",
                    serde_json::json!({
                        "type": "minecraft:fraction",
                        "numerator": linear_amount(1.0, 1.0),
                        "denominator": 3.0})),
                "swift_sneak" => def["effects"] = attribute(
                    "minecraft:sneaking_speed",
                    "minecraft:enchantment.swift_sneak",
                    linear_amount(0.15, 0.15)),
                "soul_speed" => def["effects"] = serde_json::json!({
                    "minecraft:attributes": [{
                        "attribute": "minecraft:movement_speed",
                        "id": "minecraft:enchantment.soul_speed",
                        "amount": linear_amount(0.04, 0.01),
                        "operation": "add_value"}],
                    "minecraft:location_changed": [{
                        "effect": {
                            "type": "minecraft:change_item_damage",
                            "amount": 1.0},
                        "requirements": {
                            "condition": "minecraft:random_chance",
                            "chance": 0.04}}]}),
                "frost_walker" => def["effects"] = serde_json::json!(
                    {"minecraft:location_changed": [{
                        "effect": {
                            "type": "minecraft:replace_disk",
                            "radius": linear_amount(3.0, 1.0)}}]}),
                "mending" => def["effects"] = serde_json::json!(
                    {"minecraft:repair_with_xp": linear(2.0, 0.0)}),
                "curse_of_vanishing" => def["effects"] =
                    serde_json::json!(
                        {"minecraft:prevent_equipment_drop": {}}),
                _ => {}
            }
            entries.push((format!("minecraft:{}", name), def));
        }
        let refs: Vec<(&str, &serde_json::Value)> = entries.iter()
            .map(|(id, v)| (id.as_str(), v)).collect();
        // One malformed definition fails the whole registry and
        // every Velors magnitude then reads 0; log it ONCE with
        // the reason instead of degrading silently (behaviour
        // unchanged: empty default). The initializer runs once
        // (OnceLock), so each branch below is already once-only;
        // the old code double-logged Ok(None) + empty-list.
        let entry_count = refs.len();
        let mut reg = match velors_items::enchant::Enchantments::default()
            .with_entries(refs)
        {
            Ok(Some(reg)) if !reg.list.is_empty() => reg,
            Ok(Some(_)) => {
                crate::console::log(crate::console::Level::Warn, format!(
                    "gameplay: enchant registry: with_entries \
                     accepted {entry_count} definitions but \
                     built an empty registry; all Velors \
                     enchant magnitudes will read 0"));
                velors_items::enchant::Enchantments::default()
            }
            Ok(None) => {
                crate::console::log(crate::console::Level::Warn, format!(
                    "gameplay: enchant registry: with_entries \
                     returned None for {entry_count} definitions; \
                     all Velors enchant magnitudes will read 0"));
                velors_items::enchant::Enchantments::default()
            }
            Err(error) => {
                crate::console::log(crate::console::Level::Warn, format!(
                    "gameplay: enchant registry: build failed \
                     for {entry_count} definitions: {error}; \
                     all Velors enchant magnitudes will read 0"));
                velors_items::enchant::Enchantments::default()
            }
        };
        // Validate every effect definition the magnitude paths
        // in this file evaluate, against the BUILT registry
        // (local `reg`, never `velors_enchants()` -- re-entering
        // the OnceLock initializer deadlocks). A definition that
        // was dropped/renamed in the match above is named here
        // once at startup instead of surfacing as a silent 0 in
        // combat/mining/movement; the per-call log-once in
        // `velors_effect_entry` / `velors_enchant_value` /
        // `velors_attribute_add` is the second lock.
        const EXPECTED_EFFECTS: &[(&str, &str)] = &[
            ("protection", "minecraft:damage_protection"),
            ("fire_protection", "minecraft:damage_protection"),
            ("blast_protection", "minecraft:damage_protection"),
            ("projectile_protection", "minecraft:damage_protection"),
            ("feather_falling", "minecraft:damage_protection"),
            ("sharpness", "minecraft:damage"),
            ("smite", "minecraft:damage"),
            ("bane_of_arthropods", "minecraft:damage"),
            ("bane_of_arthropods", "minecraft:post_attack"),
            ("fire_aspect", "minecraft:post_attack"),
            ("thorns", "minecraft:post_attack"),
            ("efficiency", "minecraft:attributes"),
            ("knockback", "minecraft:attributes"),
            ("respiration", "minecraft:attributes"),
            ("aqua_affinity", "minecraft:attributes"),
            ("depth_strider", "minecraft:attributes"),
            ("swift_sneak", "minecraft:attributes"),
            ("soul_speed", "minecraft:attributes"),
            ("soul_speed", "minecraft:location_changed"),
            ("frost_walker", "minecraft:location_changed"),
            ("looting", "minecraft:equipment_drops"),
            ("unbreaking", "minecraft:item_damage"),
            ("mending", "minecraft:repair_with_xp"),
            ("curse_of_binding", "minecraft:prevent_armor_change"),
            ("curse_of_vanishing",
             "minecraft:prevent_equipment_drop"),
        ];
        if !reg.list.is_empty() {
            for (name, component) in EXPECTED_EFFECTS {
                let present = reg
                    .get(&format!("minecraft:{name}"))
                    .is_some_and(|e| {
                        let effects = &e.effects[*component];
                        match effects.as_array() {
                            Some(list) => !list.is_empty(),
                            None => !effects.is_null(),
                        }
                    });
                if !present {
                    crate::console::log(crate::console::Level::Warn, format!(
                        "gameplay: enchant registry: \
                         minecraft:{name} is missing its \
                         {component} effect definition; that \
                         Velors magnitude will read 0"));
                }
            }
        }
        let arc = |n: &str| std::sync::Arc::from(n);
        reg.tags.insert("minecraft:curse".to_string(), vec![
            arc("minecraft:curse_of_binding"),
            arc("minecraft:curse_of_vanishing"),
        ]);
        reg.tags.insert(
            "minecraft:in_enchanting_table".to_string(),
            ENCHANT_TABLE_DATA.iter().filter(|e| !e.5)
                .map(|e| arc(&format!("minecraft:{}", e.0))).collect(),
        );
        // Vanilla entity-type tags behind Smite/Bane, read live
        // by `mob_target_class`. Seeded unconditionally (even
        // when `with_entries` failed above) so classification
        // never degrades to all-"other" with the magnitudes.
        // Members are the Bedrock 1.21.50 undead/arthropod sets.
        let entity_tag = |members: &[&str]| {
            members.iter()
                .map(|m| format!("minecraft:{m}"))
                .collect::<std::collections::HashSet<String>>()
        };
        reg.entity_tags.insert(
            "minecraft:sensitive_to_smite".to_string(),
            entity_tag(&[
                "zombie", "zombie_villager", "husk", "drowned",
                "skeleton", "stray", "wither_skeleton", "phantom",
                "wither", "zombified_piglin", "skeleton_horse",
                "zombie_horse", "bogged",
            ]),
        );
        reg.entity_tags.insert(
            "minecraft:sensitive_to_bane_of_arthropods".to_string(),
            entity_tag(&[
                "spider", "cave_spider", "silverfish",
                "endermite", "bee",
            ]),
        );
        for item in items {
            let value = bedrock_enchantability(item);
            if value > 0 {
                reg.props.insert(arc(item),
                    velors_items::enchant::ItemProps {
                        enchantable: value as u32,
                        ..Default::default()
                    });
            }
        }
        reg
    })
}

/// The one roll contract for this file: a caller roll is
/// uniform [0,1); finite out-of-range values clamp to the
/// ends, non-finite (NaN/inf -- corrupt RNG state, never a
/// real draw) reads as the midpoint 0.5, exactly as
/// `bedrock_select_enchants`/`grindstone_result` already
/// treated it. Bare `f64::clamp` does NOT do this: it
/// passes NaN through, and each consumer then improvised
/// (low end, never, or -- thorns -- negative damage).
fn sanitize_roll(roll: f64) -> f64 {
    if roll.is_finite() {
        roll.clamp(0.0, 0.999_999)
    } else {
        0.5
    }
}

/// Caller-supplied uniform rolls as a Velors `RandomSource`, so
/// Velors's own selection/cost code consumes exactly the rolls
/// the caller seeded (missing rolls read as 0.5, as before).
struct RollRandom {
    rolls: Vec<f64>,
    idx: usize,
}
impl RollRandom {
    fn new(rolls: &[f64]) -> Self {
        Self { rolls: rolls.to_vec(), idx: 0 }
    }
    fn roll(&mut self) -> f64 {
        let r = self.rolls.get(self.idx).copied().unwrap_or(0.5);
        self.idx += 1;
        sanitize_roll(r)
    }
}
struct RollPositional;
impl velors_core::random::PositionalRandom for RollPositional {
    type Source = RollRandom;
    fn at(&self, _pos: velors_core::position::BlockPos)
        -> RollRandom { RollRandom::new(&[]) }
    fn from_seed(&self, _seed: i64) -> RollRandom {
        RollRandom::new(&[])
    }
    fn from_hash_of(&self, _name: &str) -> RollRandom {
        RollRandom::new(&[])
    }
    fn from_hash_of_utf16(&self, _name: &[u16]) -> RollRandom {
        RollRandom::new(&[])
    }
}
impl velors_core::random::RandomSource for RollRandom {
    type Positional = RollPositional;
    fn set_seed(&mut self, _seed: i64) { self.idx = 0; }
    fn next_int(&mut self) -> i32 {
        (self.roll() * f64::from(i32::MAX)) as i32
    }
    fn next_int_bound(&mut self, bound: i32)
        -> Result<i32, velors_core::random::InvalidBound>
    {
        if bound <= 0 {
            return Err(velors_core::random::InvalidBound);
        }
        // Epsilon: exact fractions (r2/(shelves+1)) must floor to
        // r2, not r2-1, after the f64 round-trip.
        let v = (self.roll() * f64::from(bound) + 1e-9) as i32;
        Ok(v.min(bound - 1))
    }
    fn next_long(&mut self) -> i64 {
        (self.roll() * i64::MAX as f64) as i64
    }
    fn next_boolean(&mut self) -> bool { self.roll() < 0.5 }
    fn next_float(&mut self) -> f32 { self.roll() as f32 }
    fn next_double(&mut self) -> f64 { self.roll() }
    fn next_gaussian(&mut self) -> f64 { 0.0 }
    fn fork_positional(&mut self) -> RollPositional { RollPositional }
    fn fork(&mut self) -> Self {
        Self { rolls: self.rolls.clone(), idx: self.idx }
    }
}

/// Item id in the shape Velors checks (`minecraft:book` gate in
/// registry); bare names gain the namespace.
fn velors_item_id(item_name: &str) -> String {
    velors_items::recipe_sources::qualified(item_name)
}

pub fn enchant_weight(name: &str) -> Option<i32> {
    velors_enchants()
        .get(&format!("minecraft:{}", canonical_enchant_name(name)))
        .map(|e| e.weight as i32)
}
/// Treasure = known enchant outside Velors's
/// `#minecraft:in_enchanting_table` tag. Sweeping Edge is
/// outside that tag because it is Java-only and excluded from
/// the Bedrock pool, not because it is treasure -- it must not
/// read as a Bedrock treasure enchant.
pub fn enchant_is_treasure(name: &str) -> bool {
    if canonical_enchant_name(name) == "sweeping_edge" {
        return false;
    }
    let id = format!("minecraft:{}", canonical_enchant_name(name));
    velors_enchants().get(&id).is_some()
        && !velors_enchants().in_tag("minecraft:in_enchanting_table", &id)
}
pub fn enchant_min_cost(name: &str, level: i32) -> Option<i32> {
    velors_enchants()
        .get(&format!("minecraft:{}", canonical_enchant_name(name)))
        .map(|e| e.min_cost.calculate(level.max(1) as u32))
}
pub fn enchant_max_cost(name: &str, level: i32) -> Option<i32> {
    velors_enchants()
        .get(&format!("minecraft:{}", canonical_enchant_name(name)))
        .map(|e| e.max_cost.calculate(level.max(1) as u32))
}

/// Item enchantability: Velors registry props (seeded from the
/// Bedrock material table); unregistered names fall back to that
/// table so pattern names for real armor/tool kinds keep working.
pub fn enchantability(item_name: &str) -> i32 {
    let value = velors_enchants().enchantable(&velors_item_id(item_name));
    if value > 0 {
        value as i32
    } else {
        bedrock_enchantability(item_name)
    }
}

/// Item enchantability (vanilla material table). 0 = table refuses it.
/// The material prefix alone is NOT enchantable: only a real armor
/// piece or tool/weapon kind of that material carries the value.
/// Before this gate every material-prefixed item read enchantable
/// (golden_apple 22, iron_ingot 14, diamond_block 10, turtle_egg 9),
/// the Velors props were seeded with those values for every
/// registered item, and `enchant_table_can_enchant` accepted them.
fn bedrock_enchantability(item_name: &str) -> i32 {
    let s = short_name(item_name);
    if s == "book" { return 1; }
    if matches!(s, "bow" | "fishing_rod" | "trident" | "crossbow") {
        return 1;
    }
    if s == "mace" { return 15; }
    let (mat, kind) = match s.split_once('_') { Some(v) => v, None => return 0 };
    let armor = crate::inventory::armor_info(item_name).is_some()
        || s == "turtle_helmet";
    let tool = matches!(kind, "sword" | "pickaxe" | "axe" | "shovel" | "hoe");
    match (mat, armor, tool) {
        ("wooden", _, true) => 15, ("stone", _, true) => 5,
        ("iron", true, _) => 9, ("iron", _, true) => 14,
        ("golden", true, _) => 25, ("golden", _, true) => 22,
        ("diamond", true, _) | ("diamond", _, true) => 10,
        ("netherite", true, _) | ("netherite", _, true) => 15,
        ("leather", true, _) => 15, ("chainmail", true, _) => 12,
        ("turtle", true, _) => 9,
        _ => 0,
    }
}

/// Velors `EnchantmentHelper.getEnchantmentCost` for the 3 table
/// slots. `r1` in 0..8, `r2` in 0..=bookshelves (caller rolls,
/// seeded): each slot replays the same two rolls through Velors,
/// exactly as vanilla reseeds per slot.
pub fn enchant_table_costs(bookshelves: i32, item_name: &str,
                           r1: i32, r2: i32) -> [i32; 3] {
    let shelves = bookshelves.clamp(0, 15);
    let rolls = [
        f64::from(r1.clamp(0, 7)) / 8.0,
        f64::from(r2.clamp(0, shelves)) / f64::from(shelves + 1),
    ];
    let item = velors_item_id(item_name);
    let mut costs = [0; 3];
    for (slot, cost) in costs.iter_mut().enumerate() {
        *cost = velors_enchants().enchantment_cost(
            &mut RollRandom::new(&rolls), slot, shelves, &item);
    }
    costs
}

/// Bedrock table candidates at a modified level: highest level
/// of each primary, non-treasure enchant whose MINIMUM cost is
/// <= `modified_level` (any enchant for a book). Bedrock ignores
/// the maximum-cost bound Java/Velors check, so e.g. Feather
/// Falling IV (window 23..=29) is still offered at modified 50.
/// Single owner: `velors_items::enchant::Enchantments::
/// bedrock_available_results` over the seeded registry; this
/// wrapper only converts ids back to the bare static names the
/// Bedrock boundary stores (the former local candidate duplicate
/// over `ENCHANT_TABLE_DATA` is deleted).
pub fn available_enchants(item_name: &str, modified_level: i32)
    -> Vec<(&'static str, i32)>
{
    velors_enchants()
        .bedrock_available_results(
            crate::inventory::items::item_catalog(),
            &velors_item_id(item_name),
            modified_level,
            &[],
            false,
        )
        .into_iter()
        .filter_map(|(id, level)| {
            let bare = id.strip_prefix("minecraft:")?;
            ENCHANT_TABLE_DATA
                .iter()
                .find(|e| e.0 == bare)
                .map(|e| (e.0, level as i32))
        })
        .collect()
}

/// Bedrock enchantment selection (table, loot/trade generation,
/// mob gear) over the seeded Velors registry: single owner
/// `Enchantments::bedrock_select` (uniform modified level,
/// min-cost-only candidates, incompatible draws skipped, 4/5
/// extra-enchant decay, books keep every pick); this wrapper
/// supplies the Bedrock enchantability (registry props plus the
/// material-table fallback) and converts ids to bare names. The
/// former local selection duplicate is deleted.
fn bedrock_select_enchants(
    item_name: &str,
    slot_cost: i32,
    pool: &[&str],
    allow_treasure: bool,
    rolls: &[f64],
) -> EnchantList {
    velors_enchants()
        .bedrock_select(
            crate::inventory::items::item_catalog(),
            &velors_item_id(item_name),
            enchantability(item_name),
            slot_cost,
            pool,
            allow_treasure,
            rolls,
        )
        .into_iter()
        .map(|(id, level)| {
            (
                id.strip_prefix("minecraft:")
                    .unwrap_or(&id)
                    .to_string(),
                level as i32,
            )
        })
        .collect()
}

/// Enchanting-table selection for one slot (non-treasure pool).
/// Only unenchanted items may be table-enchanted; gate the input
/// with `enchant_table_can_enchant` (this fn sees no existing
/// enchants, so it cannot enforce that itself).
pub fn select_table_enchants(item_name: &str, slot_cost: i32,
                             rolls: &[f64]) -> EnchantList {
    bedrock_select_enchants(item_name, slot_cost, &[], false, rolls)
}

/// May this stack go in the enchanting table at all? Vanilla:
/// enchantable item (enchantability > 0; plain book yes,
/// enchanted book / shears / shield / elytra no) with NO existing
/// enchantments. A curse-only item is still enchanted, so it is
/// refused too -- grindstone it first (curses survive that, so
/// it stays refused; that is vanilla).
pub fn enchant_table_can_enchant(
    item_name: &str,
    existing: &EnchantList,
) -> bool {
    enchantability(item_name) > 0
        && existing.iter().all(|(_, level)| *level <= 0)
}

/// ADOPTION (not live): server `anvil_output` tracks no
/// prior-work uses (its own comment says so) and the take handler
/// only refuses xp_cost >= 40. Wiring needs a `uses` field on the
/// stack side data (+ persistence/NBT; a stack renamed while at
/// 0 uses must still persist uses=0 as "has penalty tag" so it
/// only stacks with renamed items, even after the name is
/// cleared), then, in `anvil_output` order:
///   1. rename: `anvil_rename_plan(current_name, requested)`
///      (None = over the 30-char Bedrock cap, refuse/truncate
///      never; live code truncates to 50) gives the name to
///      write (inner None = clear to default) and whether the
///      +1 rename level is charged (unchanged name = no charge,
///      and a rename-only op with no charge produces no output).
///   2. cost = `anvil_total_cost(uses_a, uses_b, work, charged,
///      creative)` (None = Too Expensive; Bedrock refuses a
///      rename-only op over 39 too, unlike Java's 39 cap --
///      `anvil_rename_only_cost` is that special case), work
///      cost from `combine_enchants_costed`/
///      `anvil_material_repair` instead of the level-sum/halving
///      approximation. Stack size never multiplies the rename
///      charge: renaming a whole stack costs the same +1.
///   3. output uses = `anvil_next_uses(uses_a, uses_b,
///      rename_only)` -- rename-only does not accumulate, any
///      other op is max(a,b)+1 even when a rename rides along.
///      If the stack instead stores the evaluated penalty
///      (Java `repair_cost` shape), `anvil_next_penalty` is the
///      same rule in that form; store one form, not both.
/// Anvil prior-work penalty: 2^uses - 1 levels (vanilla:
/// 0,1,3,7,15,31,63 for 0..=6 uses). Saturates at i32::MAX --
/// at that penalty further renames are impossible in vanilla,
/// and the saturating total below keeps that a clean
/// Too Expensive / huge creative cost instead of an overflow.
pub fn anvil_prior_work_cost(uses: i32) -> i32 {
    match uses {
        i32::MIN..=0 => 0,
        31..=i32::MAX => i32::MAX,
        _ => (1i32 << uses) - 1,
    }
}
/// Prior-work penalty written to the output, stored-penalty
/// form: 2*max(a,b)+1, except rename-only keeps the target's
/// penalty (`penalty_a`) unchanged. Negative inputs clamp to 0.
pub fn anvil_next_penalty(penalty_a: i32, penalty_b: i32,
                          rename_only: bool) -> i32 {
    if rename_only {
        penalty_a.max(0)
    } else {
        penalty_a.max(penalty_b).max(0)
            .saturating_mul(2).saturating_add(1)
    }
}
/// Total anvil level cost; `None` = "Too Expensive!" (>39,
/// survival/adventure; creative always allowed). Both inputs'
/// prior-work penalties are charged, plus the work cost, plus
/// exactly 1 if a rename is actually charged (see
/// `anvil_rename_plan` -- pass its charge flag, not merely
/// "the name box was edited").
pub fn anvil_total_cost(prior_uses_a: i32, prior_uses_b: i32,
                        work_cost: i32, rename: bool,
                        creative: bool) -> Option<i32> {
    let total = anvil_prior_work_cost(prior_uses_a)
        .saturating_add(anvil_prior_work_cost(prior_uses_b))
        .saturating_add(work_cost.max(0))
        .saturating_add(if rename { 1 } else { 0 });
    if total > 39 && !creative { None } else { Some(total) }
}
/// Enchant cost on the anvil: level (or, from
/// `combine_enchants_costed`, level increase) times the rarity
/// multiplier (1/2/4/8 by weight 10/5/2/1). A book halves
/// the MULTIPLIER (floor, minimum 1), never the total:
/// Sharpness/Efficiency/Protection/Power/Piercing stay x1
/// from a book, so Sharpness V costs 5, not (5/2)=2.
/// Impaling is the one Bedrock multiplier exception:
/// x2 from an item / x1 from a book (Java x4/x2, which is
/// what the weight-derived registry value carries).
pub fn anvil_enchant_cost(name: &str, level: i32, from_book: bool) -> i32 {
    let canonical = canonical_enchant_name(name);
    let mut mult = velors_enchants()
        .get(&format!("minecraft:{canonical}"))
        .map(|e| e.anvil_cost as i32).unwrap_or(1);
    if canonical == "impaling" {
        mult = 2;
    }
    if from_book {
        mult = (mult / 2).max(1);
    }
    mult.saturating_mul(level.max(1))
}

/// LIVE: server `grindstone_output` calls this over the merged
/// enchants of both inputs. ADOPTION for the helpers below
/// (funnelled through `grindstone_single_plan` /
/// `grindstone_pair_plan`): it still outputs `first.name`
/// verbatim (an enchanted book stays an enchanted book),
/// merges durability inline, and tracks no prior-work uses
/// (output uses are always `grindstone_next_uses()` = 0 once
/// that state exists).
/// Grindstone: the two curses stay (once each, highest level --
/// merging two cursed inputs must not duplicate a curse),
/// everything else is stripped. Any curse spelling works; an
/// unknown `curse_of_*` is not a vanilla curse and is stripped
/// for no XP, as are level <= 0 entries. Non-curse duplicates
/// DO each count toward XP: both inputs are disenchanted.
/// Vanilla XP: base = sum of min-costs of removed enchants
/// (over-max command levels count at their actual level); XP
/// is uniform in `ceil(base/2) ..= 2*ceil(base/2)-1`
/// (`roll` in [0,1) picks it, non-finite reads as 0.5).
pub fn grindstone_result(list: &EnchantList, roll: f64)
    -> (EnchantList, i32)
{
    let mut kept: EnchantList = Vec::new();
    let mut base: i64 = 0;
    for (name, level) in list {
        if *level <= 0 { continue; }
        let short = canonical_enchant_name(name);
        if short == "curse_of_binding" || short == "curse_of_vanishing" {
            match kept.iter_mut().find(|(n, _)| n == short) {
                Some((_, l)) => *l = (*l).max(*level),
                None => kept.push((short.to_string(), *level)),
            }
        } else if let Some(cost) = enchant_min_cost(short, *level) {
            base += i64::from(cost.max(0));
        }
    }
    if base <= 0 { return (kept, 0); }
    let lo = (base + 1) / 2; // ceil(base/2)
    let r = sanitize_roll(roll);
    let xp = lo + (r * lo as f64) as i64;
    (kept, xp.min(2 * lo - 1).min(i64::from(i32::MAX)) as i32)
}

/// Prior-work uses on a grindstone output: always 0. The
/// grindstone resets the repair-cost penalty completely, even
/// when a curse survives (wiki Grindstone).
pub fn grindstone_next_uses() -> i32 { 0 }

/// Item id a grindstone outputs for `item_name` given the kept
/// curses from `grindstone_result`: an enchanted book becomes a
/// plain book unless a curse remains on it; anything else is
/// itself (custom name/durability are the caller's to carry).
pub fn grindstone_output_item<'a>(
    item_name: &'a str,
    kept: &EnchantList,
) -> &'a str {
    if short_name(item_name) == "enchanted_book" && kept.is_empty() {
        if item_name.contains(':') {
            "minecraft:book"
        } else {
            "book"
        }
    } else {
        item_name
    }
}

/// Does a SINGLE grindstone input produce output (Bedrock)?
/// Yes iff it loses a non-curse enchantment or carries a
/// prior-work penalty to reset. Curse-only with no penalty,
/// unenchanted (damaged or not), and level-0-only inputs show
/// the red cross: no output. (Two same-type inputs instead
/// always repair-merge; different types never combine.)
pub fn grindstone_single_has_output(
    list: &EnchantList,
    prior_uses: i32,
) -> bool {
    prior_uses > 0 || list.iter().any(|(name, level)| {
        *level > 0
            && !matches!(canonical_enchant_name(name),
                "curse_of_binding" | "curse_of_vanishing")
            && enchant_known(name)
    })
}

/// Damage on a two-item grindstone repair: remaining
/// durabilities sum plus a floor(5% of max) bonus, capped at
/// max. None for a non-damageable item (max <= 0) -- two books
/// do not repair-merge. Inputs clamp to 0..=max damage.
pub fn grindstone_repaired_damage(
    max_durability: i32,
    damage_a: i32,
    damage_b: i32,
) -> Option<i32> {
    if max_durability <= 0 { return None; }
    // i64 throughout (same overflow class already fixed in
    // `anvil_material_repair`): near i32::MAX the i32 form
    // overflowed in `max_durability * 5` and in summing both
    // remaining durabilities, panicking in debug / wrapping
    // in release instead of capping at full repair.
    let max = i64::from(max_durability);
    let remaining = (max - i64::from(damage_a.clamp(0, max_durability)))
        + (max - i64::from(damage_b.clamp(0, max_durability)))
        + max * 5 / 100;
    Some((max - remaining.min(max)).max(0) as i32)
}

/// Thorns: chance level*15%, damage 1..4 (caller rolls damage 0..4).
/// One roll couples trigger and damage here; vanilla rolls them
/// independently, so treat damage as approximate until the
/// signature takes two rolls. Identity/eligibility lives in
/// `thorns_retaliation` below -- call that, not this, from server.
pub fn thorns_trigger(level: i32, roll: f64) -> Option<i32> {
    if level <= 0 {
        return None;
    }
    // Sanitized BEFORE the proc test: a negative roll used
    // to proc and then deal negative damage
    // (`(-1.0/0.15*4) as i32 % 4 == -2`), NaN never procced.
    let roll = sanitize_roll(roll);
    // Chance and damage bounds are Velors's `level_value` over
    // the registry's vanilla post_attack definition (15%/level,
    // damage 1..=4). f32 evaluation is snapped to permille so the
    // exact-decimal boundary (roll == 0.15 at level I) still
    // reads as not-under, as before.
    let entry = velors_effect_entry("thorns", "minecraft:post_attack")?;
    let lvl = level as u32;
    let chance = f64::from(velors_items::enchant::level_value(
        &entry["requirements"]["chance"], lvl));
    let chance = (chance * 1000.0).round() / 1000.0;
    if !(roll < chance) {
        return None;
    }
    let min = velors_items::enchant::level_value(
        &entry["effect"]["min_damage"], lvl) as i32;
    let max = velors_items::enchant::level_value(
        &entry["effect"]["max_damage"], lvl) as i32;
    let span = (max - min + 1).max(1);
    Some(min + ((roll / chance) * span as f64) as i32 % span)
}

/// Who struck a thorns wearer (or who wears the thorns: same type,
/// so self-hits compare directly). Runtime ids only -- this file
/// is pure logic and must not learn `SocketAddr`/`Mob`. Mirrors
/// entities `TargetRef::{Player,Mob}` 1:1; the server maps between
/// them at the call site. The variant is part of the identity:
/// `Player(5)` is never `Mob(5)`, even if id spaces ever overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThornsAttacker {
    Player(i64),
    Mob(i64),
}

impl ThornsAttacker {
    pub fn runtime_id(self) -> i64 {
        match self { Self::Player(id) | Self::Mob(id) => id }
    }
    pub fn is_player(self) -> bool {
        matches!(self, Self::Player(_))
    }
}

/// Resolve the living attacker to blame for a hit. Melee: `direct`
/// is the striker, `projectile_owner` is None. Projectile (arrow/
/// trident/fireball...): the projectile itself is not living and
/// has no `ThornsAttacker`, so pass `direct = None` and the
/// shooter/thrower as `projectile_owner` -- thorns hits the owner,
/// never the projectile. Ownerless projectile (dispenser, spawn
/// egg, command) = both None = nobody to retaliate against.
/// If both are set (caller bug) the direct striker wins.
pub fn thorns_resolve_attacker(
    direct: Option<ThornsAttacker>,
    projectile_owner: Option<ThornsAttacker>,
) -> Option<ThornsAttacker> {
    direct.or(projectile_owner)
}

/// Causes that can never trigger thorns, however the caller
/// labelled the attacker: thorns itself (no recursion -- two
/// thorns wearers must not ping-pong), environmental/DoT damage,
/// and indirect damage with no living striker. This is a denylist
/// on purpose: live mob-melee causes are mob short names
/// (`"zombie"`, `"iron_golem"`, ... from entities `PlayerDamage`),
/// so an allowlist would silently miss every new mob. The real
/// gate is identity: the server must only pass `Some(attacker)`
/// for a direct living striker / projectile owner (see hook doc
/// on `thorns_retaliation`); this list is the second lock.
pub fn thorns_cause_eligible(cause: &str) -> bool {
    !matches!(cause,
        "thorns" | "fall" | "fire" | "lava" | "on_fire" | "in_fire"
        | "drown" | "drowning" | "starve" | "void" | "magic"
        | "wither" | "poison" | "freeze" | "freezing"
        | "suffocation" | "explosion" | "worldborder"
        | "ender_pearl" | "plugin")
}

/// LIVE: both server damage paths call this (player armor and
/// mob armor). This is the pure decision they share. Returns
/// `(attacker_to_damage, damage)` iff ALL hold: an attacker was
/// resolved, it is not the wearer themself, it is still alive,
/// the cause is eligible, the hit actually dealt damage
/// (`dealt > 0` -- shield-blocked / i-framed hits return 0 from
/// `damage_player_from`/`damage_mob` and must not proc), and
/// `thorns_trigger(level, roll)` fires. `level`
/// is the wearer's effective thorns level (server sums
/// `armor_enchant_level(slot, "thorns")` over worn slots 0..4).
///
/// SERVER HOOK (exact sites; grep-verified 2026-12-15, names not
/// line numbers -- parallel lanes move lines):
/// 1. PvP -- server `player_attack_mob`, PvP arm: identity is
///    already there (`addr` attacker, `target` wearer). After
///    `let dealt = self.damage_player_from(target, .., "player",
///    Some(apos3))`, if `dealt > 0.0` call this with
///    wearer `Player(target runtime_id)`, attacker
///    `Player(attacker runtime_id)`, `attacker_alive = !adead`,
///    cause `"player"`. On `Some((_, dmg))`:
///    `self.damage_player_from(addr, dmg as f64, "thorns", None)`
///    (no attacker_pos, no knockback; cause + `None` attacker
///    stop recursion).
/// 2. Mob/projectile -> player -- THE GAP: entities
///    `EntityEvent::PlayerDamage { player_id, amount, cause,
///    knockback_from, .. }` carries no attacker identity, and
///    server `damage_player_from` only receives `attacker_pos`
///    (shield arc). Add `attacker: Option<TargetRef>` to
///    `PlayerDamage`, populate it at the mob-melee/projectile
///    producers (the `cause: e.short.clone()` / `"arrow"` /
///    `"trident"` sites: `Some(Mob(e.runtime_id))`, projectile
///    owner if known else `None`), thread it through server
///    `apply_entity_event` into a new `damage_player_from`
///    parameter, and retaliate after the dealt>0 branch (collect
///    wearer runtime id + thorns level before, so no player
///    borrow is held). Mob attacker: find it in
///    `self.dims[dim].mobs` by runtime id and call entities
///    `damage_mob(mob, dmg, Some(TargetRef::Player(wearer)),
///    "thorns", None, &ctx, world)`, applying returned events;
///    player attacker: as in (1) via `addr_by_runtime`.
/// 3. Player -> thorns-wearing mob -- entities
///    `player_attack_mob` already passes
///    `Some(TargetRef::Player(player.runtime_id))` to
///    `damage_mob`; after `dealt > 0.0` there (mob thorns level
///    from its equipped armor enchants, 0 if none tracked yet)
///    emit the retaliation as `EntityEvent::PlayerDamage` on the
///    attacker with cause `"thorns"` and attacker `None`.
/// In every arm, on a proc also apply armor durability to the
/// wearer: triggering piece 2, other thorns pieces 1 (before the
/// Unbreaking roll). The hook text above is the adoption
/// record; the identity-threading gap in arm 2 (projectile
/// owner) is what `thorns_retaliation_resolved` below is owed
/// for -- until it is threaded, projectile procs blame nobody
/// rather than the projectile, which is the safe direction.
/// Phone test still owes the visible attacker-hurt check.
pub fn thorns_retaliation(
    wearer: ThornsAttacker,
    attacker: Option<ThornsAttacker>,
    attacker_alive: bool,
    cause: &str,
    dealt: f64,
    level: i32,
    roll: f64,
) -> Option<(ThornsAttacker, i32)> {
    let attacker = attacker?;
    if attacker == wearer || !attacker_alive {
        return None;
    }
    // `!(dealt > 0.0)` also rejects NaN dealt.
    if !(dealt > 0.0) || !thorns_cause_eligible(cause) {
        return None;
    }
    thorns_trigger(level, roll).map(|dmg| (attacker, dmg))
}
/// `thorns_retaliation` with attacker identity resolved here:
/// pass the direct striker for melee, the projectile OWNER
/// (never the projectile) for arrows/tridents, both None for
/// ownerless/environmental damage. Funnels
/// `thorns_resolve_attacker` so no call site can blame a
/// projectile or forget the owner arm.
///
/// OWED (server.rs; not live until adopted): the two live
/// `thorns_retaliation` sites resolve identity by hand today.
/// Switch them to this surface when entities
/// `EntityEvent::PlayerDamage` gains the attacker identity
/// (arm 2 of the hook doc above); semantics are identical for
/// the melee arms that exist now.
#[allow(clippy::too_many_arguments)]
pub fn thorns_retaliation_resolved(
    wearer: ThornsAttacker,
    direct: Option<ThornsAttacker>,
    projectile_owner: Option<ThornsAttacker>,
    attacker_alive: bool,
    cause: &str,
    dealt: f64,
    level: i32,
    roll: f64,
) -> Option<(ThornsAttacker, i32)> {
    thorns_retaliation(
        wearer,
        thorns_resolve_attacker(direct, projectile_owner),
        attacker_alive, cause, dealt, level, roll)
}
/// Respiration: effective air ticks before first drowning
/// damage. The oxygen bonus (+1/level) is Velors's
/// `minecraft:oxygen_bonus` attribute evaluation; Bedrock's
/// 300-tick (15 s) base air, extended by that bonus, is the
/// boundary conversion: 300 * (1 + bonus).
pub fn respiration_air_ticks(level: i32) -> i64 {
    let bonus = velors_attribute_add(
        "respiration", level, "minecraft:oxygen_bonus");
    (RESPIRATION_BASE_AIR_TICKS as f64 * (1.0 + bonus)).round() as i64
}
/// LIVE: player movement adds this on soul_sand/soul_soil
/// (`soul_speed_attribute_value`) and server rolls
/// `soul_speed_durability` per whole block travelled. This is a
/// movement-speed ATTRIBUTE addition, not a multiplier.
/// Soul Speed bonus on soul sand/soil: movement-speed attribute
/// addition, Velors-evaluated from the registry definition
/// (Bedrock/live values 0.04/0.05/0.06 for I/II/III).
pub fn soul_speed_bonus(level: i32) -> f64 {
    velors_attribute_add(
        "soul_speed", level, "minecraft:movement_speed")
}
/// Swift Sneak sneak-speed factor: 0.3 base sneak fraction plus
/// Velors's `minecraft:sneaking_speed` attribute addition
/// (+0.15/level), capped at 0.85. Levels clamp to the
/// vanilla 0..=3 range before evaluation, as before.
pub fn swift_sneak_factor(level: i32) -> f64 {
    (SWIFT_SNEAK_BASE_FACTOR + velors_attribute_add(
        "swift_sneak", level.clamp(0, 3),
        "minecraft:sneaking_speed")).min(0.85)
}
/// LIVE: player/server frost-walker step forms frosted_ice in
/// this radius where `frost_walker_can_form` holds (caller
/// probes water source / air above / biome freeze; sneaking
/// suppression is caller-side).
/// Frost Walker ice radius: Velors's `level_value` over the
/// registry `minecraft:location_changed` replace-disk radius
/// (3 at I, +1/level); no enchant, no disc.
pub fn frost_walker_radius(level: i32) -> i32 {
    if level <= 0 {
        return 0;
    }
    velors_effect_entry("frost_walker", "minecraft:location_changed")
        .map(|e| velors_items::enchant::level_value(
            &e["effect"]["radius"], level as u32).round() as i32)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 072: Looting (vanilla loot-table semantics, harmonized to velors
// DropDef tables). Wave 2: the +1%/level magnitude is Velors's
// `apply_value_effect` over the registry's vanilla
// `minecraft:equipment_drops` definition (the same effect Java
// loot tables' random_chance_with_enchanted_bonus encodes as
// base+0.01/level); the common-drop count keeps Bedrock's uniform
// 0..=level distribution, NOT Java's enchanted_count_increase
// round(level*U(0,1)) -- the caller roll is consumed through
// Velors's `RandomSource` interface instead.
// ---------------------------------------------------------------------------

/// Looting's chance bonus at `level`, Velors-evaluated from the
/// registry `equipment_drops` add effect (0 at level <= 0: the
/// linear form would still read its base).
fn looting_chance_bonus(level: i32) -> f64 {
    if level <= 0 {
        return 0.0;
    }
    let mut random = velors_core::random::LegacyRandom::new(0);
    velors_effect_entry("looting", "minecraft:equipment_drops")
        .map(|e| f64::from(velors_items::enchant::apply_value_effect(
            &e["effect"], level as u32, &mut random, 0.0)))
        .unwrap_or(0.0)
}

/// Extra count a common drop gains from Looting: uniform 0..=level
/// (`roll` in [0,1), consumed as a Velors `RandomSource` bounded
/// draw). Bedrock loot adds `randint(0, looting)` to most
/// common-drop counts.
pub fn looting_bonus_count(level: i32, roll: f64) -> i32 {
    use velors_core::random::RandomSource as _;
    if level <= 0 { return 0; }
    // Saturating: `level + 1` overflowed (panic in debug,
    // wrap to a refused bound in release) at i32::MAX.
    RollRandom::new(&[roll])
        .next_int_bound(level.saturating_add(1))
        .unwrap_or(0)
}

/// Rare-drop chance with Looting: +1% per level (wither skeleton
/// skull 2.5% -> 5.5% at Looting III, vanilla). The RESULT
/// clamps to [0,1]: a finite negative base is offset by the
/// bonus first (not pre-clamped), an over-1 result is the
/// guaranteed drop it already was, and a NaN base pays 0 --
/// the old `(base + bonus).min(1.0)` read NaN as 1.0, a
/// guaranteed rare drop from corrupt table data.
pub fn looting_rare_chance(base: f64, level: i32) -> f64 {
    let chance = base + looting_chance_bonus(level);
    if chance.is_nan() {
        0.0
    } else {
        chance.clamp(0.0, 1.0)
    }
}

/// Naturally-spawned equipment drop chance: 8.5% + 1%/Looting
/// level, clamped to a probability (an absurd command level
/// is a guaranteed drop, not a chance above 1).
pub fn equipment_drop_chance(looting_level: i32) -> f64 {
    (0.085 + looting_chance_bonus(looting_level)).clamp(0.0, 1.0)
}

/// Is a DropDef-style entry "rare" (chance-scaled by Looting)
/// rather than common (count-scaled)? Vanilla tables mark this
/// per-entry; velors tables encode rare drops as low chance.
/// NaN classifies rare on purpose: the caller then routes it
/// through `looting_rare_chance`, which pays 0, instead of
/// handing the raw NaN chance to its RNG.
pub fn looting_is_rare(chance: f64) -> bool { !(chance >= 0.5) }

// ---------------------------------------------------------------------------
// 072: Gamemode interaction rules (survival 0 / creative 1 /
// adventure 2 / spectator 3) — pure guards, single source of truth.
//
// Vanilla Bedrock matrix (EXBY report: spectator could damage mobs
// because server::player_attack_mob had no gamemode guard at all;
// only the PvP branch checked, via can_attack_player):
//
//   action            survival creative adventure spectator
//   attack mob        yes      yes      yes       NO
//   attack player     yes      yes      yes       NO
//   break block       yes      instant  CanDestroy only  NO
//   place block       yes      yes      CanPlaceOn only  NO
//   interact block    yes      yes      yes*      NO
//   interact entity   yes      yes      yes       NO
//   use item (air)    yes      yes      yes       NO
//   pickup item/XP    yes      yes      yes       NO
//   takes damage      yes      void/kill only     yes  void/kill only
//   hunger drains     yes      no       yes       no
//   fly               no       yes      no        always (+noclip)
//   block collision   yes      yes      yes       NO (noclip)
//   mob targeting     yes      no       yes       no
//   invisible         no       no       no        yes
//   consumes item /
//   durability        yes      no       yes       n/a (cannot use)
//   * adventure: doors/buttons/levers/containers/beds yes; tools
//     that modify blocks (hoe/shovel/axe-strip/flint) no — those
//     are break/place-class edits, see can_modify_block_with_item.
//
// ItemStack has no CanPlaceOn/CanDestroy NBT yet, so adventure
// break/place currently deny everything (the lists are always
// empty) — that is the vanilla default for a plain item anyway.
// When stack NBT lands, pass the parsed lists to can_break_block /
// can_place_block; no other call site changes.
//
// server.rs hooks: PARALLEL_NOTES.md "072-gamemode" (exact lines).
// ---------------------------------------------------------------------------

pub const GAMEMODE_SURVIVAL: i32 =
    velors_core::game_mode::GameMode::Survival.id();
pub const GAMEMODE_CREATIVE: i32 =
    velors_core::game_mode::GameMode::Creative.id();
pub const GAMEMODE_ADVENTURE: i32 =
    velors_core::game_mode::GameMode::Adventure.id();
pub const GAMEMODE_SPECTATOR: i32 =
    velors_core::game_mode::GameMode::Spectator.id();

/// Clamp an untrusted/persisted mode into 0..=3 (config/persistence
/// already clamp the same way; guards below also normalise, so an
/// out-of-range value can never unlock spectator/creative powers
/// by accident — e.g. mode 99 behaves as spectator for *denials*
/// only via clamp, never as a new privileged mode).
pub fn normalize_gamemode(mode: i32) -> i32 {
    // Single owner of the clamp: velors-core's Bedrock boundary
    // helper over its mode set.
    velors_core::game_mode::GameMode::from_id_clamped(mode).id()
}

/// Normalized Velors game mode for a Bedrock gamemode id
/// (clamping, unlike strict [`velors_game_mode`]).
fn normalized_game_mode(
    mode: i32,
) -> velors_core::game_mode::GameMode {
    velors_core::game_mode::GameMode::from_id_clamped(mode)
}

/// Strict Velors game mode for a Bedrock gamemode id, direct call
/// (`velors_core::game_mode::GameMode::from_id`): out-of-range ids
/// are `None` here, unlike the clamping [`normalize_gamemode`] whose
/// semantics existing callers rely on.
pub fn velors_game_mode(mode: i32) -> Option<velors_core::game_mode::GameMode> {
    velors_core::game_mode::GameMode::from_id(mode)
}

/// The per-mode rule matrix, owned by velors-core
/// `game_mode` (derived there from the copied `GameType`
/// predicates/abilities); this alias keeps the existing
/// Bedrock call sites (`player::rules`, server/inventory
/// gates) on the single owner instead of a local matrix.
pub type GamemodeRules = velors_core::game_mode::GameModeRules;

pub fn gamemode_rules(mode: i32) -> GamemodeRules {
    normalized_game_mode(mode).rules()
}

pub fn is_spectator(mode: i32) -> bool {
    normalized_game_mode(mode).is_spectator()
}
pub fn is_creative(mode: i32) -> bool {
    normalized_game_mode(mode).is_creative()
}

/// THE reported bug, as a guard: may this player melee a mob (or a
/// vehicle/painting/frame pop-off, which rides the same packet)?
/// Dead players and spectators never may; reach/dimension are the
/// caller's existing checks (entities::player_attack_mob: 7.0
/// server tolerance, same dimension).
pub fn can_attack_mob(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).attack_mob
}

/// Same, with the reach/dimension validation the mob path needs
/// (mirrors can_attack_player's shape; 7.0 = existing mob tolerance
/// in entities::player_attack_mob, kept so latency behaviour does
/// not change under this fix).
#[allow(clippy::too_many_arguments)]
pub fn can_attack_mob_at(
    attacker_pos: [f64; 3],
    attacker_dim: i32,
    attacker_gamemode: i32,
    attacker_dead: bool,
    mob_pos: [f64; 3],
    mob_dim: i32,
    mob_dead: bool,
) -> bool {
    if mob_dead || attacker_dim != mob_dim
        || !can_attack_mob(attacker_gamemode, attacker_dead)
    {
        return false;
    }
    let d = ((attacker_pos[0] - mob_pos[0]).powi(2)
        + (attacker_pos[1] - mob_pos[1]).powi(2)
        + (attacker_pos[2] - mob_pos[2]).powi(2))
    .sqrt();
    // No held-stack component in this shape: the Bedrock fallback
    // reach, owned by velors-items' attack_range (the local 7.0
    // duplicate is deleted; entities::player_attack_mob passes
    // the real component).
    velors_items::properties::attack_range::allows_attack(
        None, d, attacker_gamemode == 1)
}

/// Adventure break: only blocks named in the held item's
/// CanDestroy list. `can_destroy` is that list (empty until stack
/// NBT lands). Creative breaks anything incl. bedrock (hardness
/// gate stays at the call site); spectator breaks nothing.
pub fn can_break_block(
    mode: i32,
    dead: bool,
    block_name: &str,
    can_destroy: &[&str],
) -> bool {
    if dead {
        return false;
    }
    let rules = gamemode_rules(mode);
    if rules.break_block {
        return true;
    }
    normalized_game_mode(mode)
        == velors_core::game_mode::GameMode::Adventure
        && can_destroy.iter().any(|b| *b == block_name)
}

/// Adventure place: only onto blocks named in the held item's
/// CanPlaceOn list (`clicked_name` is the block clicked against).
pub fn can_place_block(
    mode: i32,
    dead: bool,
    clicked_name: &str,
    can_place_on: &[&str],
) -> bool {
    if dead {
        return false;
    }
    let rules = gamemode_rules(mode);
    if rules.place_block {
        return true;
    }
    normalized_game_mode(mode)
        == velors_core::game_mode::GameMode::Adventure
        && can_place_on.iter().any(|b| *b == clicked_name)
}

/// Item-on-block edits that rewrite a block (till/path/strip/
/// scrape/carve/bone-meal/bucket place+pickup/flint ignite/spawn
/// egg/entity-place): break/place-class, so adventure needs the
/// same CanPlaceOn/CanDestroy permission as placing — with no NBT
/// lists yet that means adventure cannot do them (vanilla: a plain
/// hoe in adventure cannot till). Hand interact (door/lever/
/// container/bed) is NOT this; see interact_block rule.
pub fn can_modify_block_with_item(
    mode: i32,
    dead: bool,
    clicked_name: &str,
    can_place_on: &[&str],
) -> bool {
    can_place_block(mode, dead, clicked_name, can_place_on)
}

pub fn can_interact_block(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).interact_block
}
pub fn can_interact_entity(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).interact_entity
}
pub fn can_use_item(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).use_item
}
pub fn can_pickup_item(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).pickup_item
}
pub fn can_pickup_xp(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).pickup_xp
}

/// Damage by cause. Survival/adventure: everything. Creative/
/// spectator: only void and /kill ("kill"/"generic_kill" command
/// causes) — fall/fire/mob/player/explosion/starve/... never land.
/// This is why tick_survival must still emit void damage for
/// creative/spectator (player.rs does) and damage_player must not
/// blanket-block modes 1|3 (server hook in PARALLEL_NOTES).
pub fn can_take_damage_cause(mode: i32, cause: &str) -> bool {
    // Velors `damage_immunity::server_player_immunity` ordering
    // (via the adapter's plain-data inputs): creative/spectator
    // carry abilities.invulnerable, which Bedrock harmonizes to
    // permanent invulnerability, and only void / /kill causes
    // bypass invulnerability. Spawned/dead stay gated by the
    // caller (`player::can_take_damage`); the fall/fire/drowning/
    // freeze gamerule toggles stay in the server damage gate, so
    // the inputs keep their loaded/rules-on defaults here.
    let mut inputs = crate::velors_adapter::ImmunityInputs {
        permanently_invulnerable: !gamemode_rules(mode).takes_damage,
        bypasses_invulnerability: matches!(
            cause, "void" | "kill" | "generic_kill"),
        ..Default::default()
    };
    !crate::velors_adapter::player_damage_immune(&mut inputs)
}

/// Mob AI may acquire/keep this player as a target (hostile
/// nearest-player, enderman stare, valid_target). Creative and
/// spectator are never targeted; a mob that was targeting a player
/// who switches to creative/spectator must drop them (valid_target
/// already re-checks this every tick in entities.rs).
pub fn mob_can_target(mode: i32, dead: bool, spawned: bool) -> bool {
    spawned && !dead && gamemode_rules(mode).mob_targetable
}

/// Projectiles/explosions may hit this player at all (damage then
/// still routes through can_take_damage_cause). Spectator is
/// passed through; creative is not hit by mob projectiles and
/// takes no explosion damage. Player-thrown projectiles follow
/// PvP rules instead (can_attack_player + pvp toggle at the site).
pub fn projectile_can_hit_player(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).takes_damage
}
pub fn explosion_can_damage_player(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).takes_damage
}

/// Eating gate (use_item_air): spectator never; creative always
/// (hunger bar is decorative); survival AND adventure need
/// hunger < 20 unless always-edible. The old server check only
/// gated mode 0, so adventure ate at full hunger and spectator
/// ate at all.
pub fn can_eat(mode: i32, dead: bool, hunger: f32, always_edible: bool) -> bool {
    if !can_use_item(mode, dead) {
        return false;
    }
    // Velors `player_food::bedrock_can_eat` owns the projection:
    // invulnerable (creative) or always-edible or actually hungry.
    velors_world::player_food::bedrock_can_eat(
        hunger, always_edible, is_creative(mode))
}

// ---------------------------------------------------------------------------
// BH lane10: food state helpers (direct velors-world calls).
// NOT LIVE: player/items make the same Velors calls directly
// on owned state (see header SURVIVAL AUDIT); each helper
// now funnels through a survival plan below (`eat_plan` /
// `exhaustion_charge_plan` / `can_sprint_plan` /
// `vitals_timer_plan`), whose owed site must delete the
// direct copy -- never stack a second owner.
// Bedrock hunger is integer points: f32 hunger truncates, exactly as
// `can_eat` above already behaved.
// ---------------------------------------------------------------------------

/// Hunger/saturation after eating `nutrition` points worth
/// `saturation` saturation, Velors `FoodData::eat_properties`
/// (hunger capped 20, saturation capped at the new hunger
/// level), with the exact invariant clamps live player
/// `eat_food` applies around the same call: input hunger
/// clamped 0..=20 (its `velors_food_data`), output hunger
/// clamped 0..=20 and saturation finite-clamped
/// 0..=hunger (non-finite reads 0), so negative nutrition /
/// saturation from a command or corrupt restore cannot push
/// either bar below 0 or saturation above hunger.
pub fn food_after_eat(
    hunger: f32,
    saturation: f32,
    nutrition: i32,
    saturation_gain: f32,
) -> (f32, f32) {
    let mut food = velors_world::food::FoodData {
        food: (hunger as i32).clamp(0, 20),
        saturation,
        ..Default::default()
    };
    food.eat_properties(nutrition, saturation_gain);
    let hunger = (food.food as f32).clamp(0.0, 20.0);
    let saturation = if food.saturation.is_finite() {
        food.saturation.clamp(0.0, hunger)
    } else {
        0.0
    };
    (hunger, saturation)
}

/// Exhaustion after adding `amount`, Velors
/// `player_food::cause_exhaustion` (invulnerable players gain none;
/// `FoodData::add_exhaustion` caps at 40). Non-positive amounts are
/// a no-op here: Bedrock callers only ever charge exhaustion. NaN
/// is a no-op too (`!(amount > 0.0)`, same gate as
/// `Player::add_exhaustion`): Velors's `add_exhaustion` would
/// otherwise poison the stored value with NaN.
pub fn exhaustion_after(current: f32, amount: f32, invulnerable: bool) -> f32 {
    velors_world::player_food::bedrock_exhaustion_after(
        current, amount, invulnerable)
}

/// Sprint/swim manoeuvre gate, Velors
/// `player_food::enough_food_for_manoeuvres` (`FoodData::
/// has_enough_food`: hunger > 6, or flight ability).
pub fn enough_food_for_manoeuvres(hunger: f32, may_fly: bool) -> bool {
    velors_world::player_food::bedrock_enough_food_for_manoeuvres(
        hunger, may_fly)
}

/// Health floor starvation stops at, by Bedrock difficulty id
/// (0 peaceful, 1 easy, 2 normal, 3 hard), via Velors's
/// `food::Difficulty`. Peaceful never starves (floor 0 is moot:
/// `starvation_damage` returns None there).
fn velors_difficulty(
    difficulty: i32,
) -> Option<velors_world::food::Difficulty> {
    use velors_world::food::Difficulty;
    Some(match difficulty {
        0 => Difficulty::Peaceful,
        1 => Difficulty::Easy,
        2 => Difficulty::Normal,
        3 => Difficulty::Hard,
        _ => return None,
    })
}

pub fn starvation_floor(difficulty: i32) -> f32 {
    match velors_difficulty(difficulty) {
        Some(velors_world::food::Difficulty::Easy) => 10.0,
        Some(velors_world::food::Difficulty::Normal) => 1.0,
        _ => 0.0,
    }
}

/// One starvation hit at `health`, decided by Velors's own
/// `FoodData::tick` (food 0, timer primed to the 80-tick cadence:
/// easy hurts above 10 hp, normal above 1, hard always), with the
/// Bedrock clamp that the hit never drops health below the
/// difficulty floor (easy 10.5 hp takes 0.5, not Velors's
/// unclamped 1.0). Peaceful/unknown difficulty and dead players
/// never starve -- Bedrock boundary, checked before the tick
/// (Velors's tick alone would hurt a peaceful player above
/// 10 hp whose food somehow reached 0). `None` = no hit.
pub fn starvation_damage(health: f32, difficulty: i32) -> Option<f64> {
    use velors_world::food::Difficulty;
    let difficulty_h = velors_difficulty(difficulty)?;
    if difficulty_h == Difficulty::Peaceful || !(health > 0.0) {
        return None;
    }
    struct StarvationWorld {
        health: f32,
        difficulty: Difficulty,
        hurt: Option<f32>,
    }
    impl velors_world::food::FoodWorld for StarvationWorld {
        type Error = std::convert::Infallible;
        type Level = ();
        fn level(
            &mut self, _food: &mut velors_world::food::FoodData,
        ) -> Result<(), Self::Error> { Ok(()) }
        fn difficulty(
            &mut self, _level: (),
            _food: &mut velors_world::food::FoodData,
        ) -> Result<Difficulty, Self::Error> {
            Ok(self.difficulty)
        }
        fn natural_regeneration(
            &mut self, _level: (),
            _food: &mut velors_world::food::FoodData,
        ) -> Result<bool, Self::Error> { Ok(true) }
        fn is_hurt(
            &mut self, _food: &mut velors_world::food::FoodData,
        ) -> Result<bool, Self::Error> { Ok(self.health < 20.0) }
        fn heal(
            &mut self, _food: &mut velors_world::food::FoodData,
            _amount: f32,
        ) -> Result<(), Self::Error> { Ok(()) }
        fn health(
            &mut self, _food: &mut velors_world::food::FoodData,
        ) -> Result<f32, Self::Error> { Ok(self.health) }
        fn hurt_starvation(
            &mut self, _level: (),
            _food: &mut velors_world::food::FoodData,
            amount: f32,
        ) -> Result<(), Self::Error> {
            self.hurt = Some(amount);
            Ok(())
        }
    }
    let mut food = velors_world::food::FoodData {
        food: 0,
        saturation: 0.0,
        exhaustion: 0.0,
        timer: 79,
    };
    let mut world = StarvationWorld {
        health, difficulty: difficulty_h, hurt: None,
    };
    food.tick(&mut world).ok()?;
    let amount = world.hurt?;
    Some(f64::from(
        amount.min(health - starvation_floor(difficulty))))
}

// ---------------------------------------------------------------------------
// BH lane10: vehicle pure rules, direct `velors_gameplay::{boats,
// minecarts}` calls (root deps present). `can_ride_cart` maps the
// Bedrock short name to `velors_client_lib::mobs::Species` (the
// same crate velors-gameplay aliases as `velors_client`, so the
// type is identical) and calls Velors directly.
// ---------------------------------------------------------------------------

/// Clamp a boat rider's yaw to +/-105 degrees of the boat heading,
/// direct `velors_gameplay::boats::clamp_rider_yaw`. Returns
/// (new_yaw, yaw_delta_applied_to_previous).
pub fn boat_rider_yaw_clamp(yaw: f32, boat_yaw: f32) -> (f32, f32) {
    let mut y = yaw;
    let delta = velors_gameplay::boats::clamp_rider_yaw(&mut y, boat_yaw);
    (y, delta)
}

/// Rider seat position on a minecart, direct
/// `velors_gameplay::minecarts::cart_seat`.
pub fn cart_seat(cart: [f64; 3], seat_offset: f64) -> [f64; 3] {
    let seat = velors_gameplay::minecarts::cart_seat(
        velors_core::geometry::Vec3::new(cart[0], cart[1], cart[2]),
        seat_offset,
    );
    [seat.x, seat.y, seat.z]
}

/// Push a non-cart entity at `feet` exerts on a cart at `cart`,
/// direct `velors_gameplay::minecarts::cart_push_from` (the entity
/// takes a quarter of this back, caller's rule).
pub fn cart_push_from(feet: [f64; 3], cart: [f64; 3]) -> Option<(f64, f64)> {
    velors_gameplay::minecarts::cart_push_from(
        velors_core::geometry::Vec3::new(feet[0], feet[1], feet[2]),
        velors_core::geometry::Vec3::new(cart[0], cart[1], cart[2]),
    )
}

/// Would this hit destroy a minecart/boat vehicle, direct
/// `velors_gameplay::minecarts::cart_is_destroyed` (creative,
/// damage past 40, or igniting a TNT cart)?
pub fn vehicle_hit_destroys(creative: bool, damage: f32, ignites_tnt: bool) -> bool {
    velors_gameplay::minecarts::cart_is_destroyed(
        creative, damage, ignites_tnt)
}

/// TNT cart ignites on a hard velorstal collision, direct
/// `velors_gameplay::minecarts::tnt_ignites_by_collision`.
pub fn tnt_cart_ignites_by_collision(
    velorstal_collision: bool,
    speed_sqr: f64,
) -> bool {
    velors_gameplay::minecarts::tnt_ignites_by_collision(
        velorstal_collision, speed_sqr)
}

/// Furnace-cart fuel after adding one coal, `None` past the cap,
/// direct `velors_gameplay::minecarts::furnace_fuel_after`.
pub fn furnace_cart_fuel_after(fuel: i32) -> Option<i32> {
    velors_gameplay::minecarts::furnace_fuel_after(fuel)
}

/// May this entity ride a cart (boarding cooldown; warden/wither
/// never ride)? Direct `velors_gameplay::minecarts::can_ride_cart`.
/// Takes the Bedrock short name; only warden/wither change the
/// answer, so every other name maps to a rideable species for this
/// predicate (same mapping as `entities.rs`).
pub fn can_ride_cart(short: &str, boarding_cooldown: i32) -> bool {
    use velors_client_lib::mobs::Species;
    let species = match short {
        "warden" => Species::Warden,
        "wither" => Species::Wither,
        _ => Species::Zombie,
    };
    velors_gameplay::minecarts::can_ride_cart(
        species, boarding_cooldown)
}

// ---------------------------------------------------------------------------
// Shield (BH71/BH69): Velors `blocking_rules` arithmetic over the
// single canonical preset owned by `inventory::items::shield_rules`
// (0.25 s raise delay, 90-degree frontal full reduction, item
// damage floor(1+blocked) from 3 blocked, axe disable 5 s at 1:1
// scale). That preset is already the live path (player raise
// delay + frontal check, items axe-disable, inventory shield
// durability); these are the gameplay-boundary entry points over
// the same owner, funnelled through `shield_hit_plan` --
// ADOPTION: no caller wired yet, do not claim in-game effect
// from these alone. Preset values are never restated here.
// ---------------------------------------------------------------------------

/// The canonical shield preset (delegates; single owner in items).
pub fn shield_rules(
) -> velors_world::blocking_rules::BlockingRules<()> {
    crate::inventory::items::shield_rules()
}

/// Ticks a shield must be raised before it blocks, Velors
/// `BlockingRules::delay_ticks` (0.25 s = 5).
pub fn shield_raise_delay_ticks() -> i64 {
    i64::from(shield_rules().delay_ticks())
}

/// Damage a raised shield blocks for a hit arriving
/// `angle_degrees` from the blocker's facing (0 = head-on),
/// Velors `BlockingRules::resolve`. Piercing projectiles bypass
/// in Bedrock and are the caller's check (`shield_blocks_hit`).
///
/// Same fail-closed wide arm as the live adapter copy
/// (`velors_adapter::shield_blocked_damage`): non-finite /
/// non-positive damage and a non-finite angle block nothing,
/// the angle is read as a magnitude (`-180` is behind, not
/// head-on), the result clamps to `0.0..=damage`, and past
/// `f32::MAX` the preset's reduction fields resolve in `f64`
/// instead of handing Velors's `f32` resolve the `inf` cast
/// of a finite damage like `1e300` (which it fail-closes to
/// 0 blocked, however head-on).
pub fn shield_blocked_damage(damage: f64, angle_degrees: f64) -> f64 {
    struct NoTypeMatch;
    impl velors_world::blocking_rules::TypeMatchWorld for NoTypeMatch {
        type Error = std::convert::Infallible;
        type Set = ();
        fn source_in_set(
            &mut self, _set: (),
        ) -> Result<bool, Self::Error> { Ok(true) }
    }
    if !damage.is_finite() || damage <= 0.0 || !angle_degrees.is_finite() {
        return 0.0;
    }
    let rules = shield_rules();
    let angle = angle_degrees.abs().to_radians();
    if damage <= f64::from(f32::MAX) {
        return rules
            .resolve(&mut NoTypeMatch, damage as f32, angle)
            .map(f64::from)
            .unwrap_or(0.0)
            .clamp(0.0, damage);
    }
    // Wide arm: resolve the preset's own reduction fields in
    // `f64` with the owner's exact angle fold, threshold
    // spelling and per-reduction clamp (`base + factor *
    // damage` clamped to `0..=damage`, summed, clamped
    // again). `types` needs no gate: this world always
    // matches, as on the normal arm. A non-finite angle
    // (degrees near `f64::MAX` overflowing `to_radians`)
    // blocks nothing, exactly as the owner answers it.
    if !angle.is_finite() {
        return 0.0;
    }
    let angle = if (0.0..=std::f64::consts::PI).contains(&angle) {
        angle
    } else {
        let folded = angle.rem_euclid(std::f64::consts::TAU);
        if folded > std::f64::consts::PI {
            std::f64::consts::TAU - folded
        } else {
            folded
        }
    };
    let mut blocked = 0.0;
    for reduction in &rules.reductions {
        if !reduction.velorstal_angle.is_finite()
            || reduction.velorstal_angle <= 0.0
            || !reduction.base.is_finite()
            || !reduction.factor.is_finite()
            || angle > f64::from(0.017_453_292_f32 * reduction.velorstal_angle)
        {
            continue;
        }
        let term = f64::from(reduction.base) + f64::from(reduction.factor) * damage;
        blocked += term.clamp(0.0, damage);
    }
    blocked.clamp(0.0, damage)
}

/// Does a raised shield block this hit at all (frontal arc,
/// not piercing)? Velors resolve over a unit hit.
pub fn shield_blocks_hit(angle_degrees: f64, piercing: bool) -> bool {
    !piercing && shield_blocked_damage(1.0, angle_degrees) > 0.0
}

/// Ticks an axe hit disables a raised shield (5 s). Delegates
/// to the live owner, `inventory::items::shield_disable_ticks`
/// (Velors catalog `weapon_disable_blocking` seconds through
/// `BlockingRules::disable_ticks`, gated on a real axe in the
/// tool table). The old local copy suffix-matched `_axe`, so a
/// renamed/unknown `fake_axe` disabled for 100 ticks here while
/// the live items path correctly returned 0 -- one owner now.
pub fn shield_disable_ticks(attacker_item: &str) -> i64 {
    crate::inventory::items::shield_disable_ticks(attacker_item)
}

/// Shield durability loss for a blocked hit, Velors
/// `ItemDamageFunction::apply` (floor(1+blocked) at >= 3, else 0).
pub fn shield_durability_damage(blocked_damage: f64) -> i32 {
    shield_rules().item_damage.apply(blocked_damage as f32)
}

/// Flight the server should honour: creative toggle, spectator
/// forced. Survival/adventure requests are refused even if the
/// client claims flying (set_flying / FLAG_START_FLYING /
/// RequestAbility). Elytra gliding is separate (not flight).
pub fn flight_allowed(mode: i32, requested: bool) -> bool {
    // Spectator is the only forced-fly mode in the matrix
    // (`gamemode_rules(..).forced_fly`); routing through
    // `is_spectator` keeps that identity single-owned and
    // makes the guard reachable from this live path instead
    // of test-only. Equivalence for every clamped mode is
    // pinned in `damage_hunger_fly_collision_targeting`.
    is_spectator(mode)
        || (gamemode_rules(mode).can_fly && requested)
}

/// Movement-correction leniency should follow real flight, not
/// "gamemode != survival" (the old auth-input check gave adventure
/// the 3.0-block flying tolerance).
pub fn movement_flight_tolerance(mode: i32, flying: bool, gliding: bool) -> bool {
    gliding || flight_allowed(mode, flying)
}

/// Server block-interact reach tolerance (existing values, kept):
/// creative 13, everyone else 7. Spectator reach is moot (no
/// interact) but returns 7 so a stray check cannot widen.
pub fn block_reach_tolerance(mode: i32) -> f64 {
    if is_creative(mode) { 13.0 } else { 7.0 }
}

/// Bedrock UpdateAbilities bool layer as a pure function, matching
/// packets::update_abilities_packet (build/mine: survival+creative
/// only — adventure false is vanilla; doors/containers/attack:
/// everyone but spectator; invulnerable+allow_flight:
/// creative+spectator; infinite resources: creative; no-clip:
/// spectator). Packets hook is optional (already correct there);
/// this pins the matrix in a test so it cannot drift silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityFlags {
    pub build: bool,
    pub mine: bool,
    pub doors: bool,
    pub containers: bool,
    pub attack_players: bool,
    pub attack_mobs: bool,
    pub invulnerable: bool,
    pub flying: bool,
    pub allow_flight: bool,
    pub infinite_resources: bool,
    pub no_clip: bool,
}

pub fn ability_flags(mode: i32, flying: bool) -> AbilityFlags {
    let mode = normalize_gamemode(mode);
    let rules = gamemode_rules(mode);
    AbilityFlags {
        build: rules.break_block && rules.place_block
            || mode == GAMEMODE_CREATIVE,
        mine: mode == GAMEMODE_SURVIVAL || mode == GAMEMODE_CREATIVE,
        doors: rules.interact_block,
        containers: rules.open_container,
        attack_players: rules.attack_player,
        attack_mobs: rules.attack_mob,
        invulnerable: !rules.takes_damage,
        flying: flight_allowed(mode, flying),
        allow_flight: rules.can_fly,
        infinite_resources: mode == GAMEMODE_CREATIVE,
        no_clip: rules.noclip,
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_gamemode {
    use super::*;

    #[test]
    fn spectator_cannot_attack_anything() {
        // The EXBY report, pinned.
        assert!(!can_attack_mob(3, false));
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 3, false, [1.0, 64.0, 0.0], 0, false));
        assert!(!can_attack_player(
            [0.0, 64.0, 0.0], 0, 3, false, [1.0, 64.0, 0.0], 0, 0,
            false, true));
        // Everyone else may hit mobs; dead players may not.
        for mode in [0, 1, 2] {
            assert!(can_attack_mob(mode, false), "mode {}", mode);
            assert!(can_attack_mob_at(
                [0.0, 64.0, 0.0], 0, mode, false,
                [2.0, 64.0, 0.0], 0, false));
            assert!(!can_attack_mob(mode, true));
        }
        // Reach / dimension / dead mob still validated.
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 0, false, [20.0, 64.0, 0.0], 0, false));
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 0, false, [1.0, 64.0, 0.0], 1, false));
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 0, false, [1.0, 64.0, 0.0], 0, true));
        // Creative/adventure attackers may PvP a survival target;
        // creative/spectator targets take no PvP.
        for atk in [0, 1, 2] {
            assert!(can_attack_player(
                [0.0, 64.0, 0.0], 0, atk, false,
                [1.0, 64.0, 0.0], 0, 0, false, true));
            assert!(can_attack_player(
                [0.0, 64.0, 0.0], 0, atk, false,
                [1.0, 64.0, 0.0], 0, 2, false, true));
        }
        for tgt in [1, 3] {
            assert!(!can_attack_player(
                [0.0, 64.0, 0.0], 0, 0, false,
                [1.0, 64.0, 0.0], 0, tgt, false, true));
        }
    }

    #[test]
    fn break_place_adventure_lists() {
        for mode in [0, 1] {
            assert!(can_break_block(mode, false, "minecraft:stone", &[]));
            assert!(can_place_block(mode, false, "minecraft:stone", &[]));
        }
        assert!(gamemode_rules(1).instant_break);
        assert!(!gamemode_rules(0).instant_break);
        // Adventure: plain item breaks/places nothing; listed
        // CanDestroy/CanPlaceOn entries work, others do not.
        assert!(!can_break_block(2, false, "minecraft:stone", &[]));
        assert!(can_break_block(
            2, false, "minecraft:stone", &["minecraft:stone"]));
        assert!(!can_break_block(
            2, false, "minecraft:dirt", &["minecraft:stone"]));
        assert!(!can_place_block(2, false, "minecraft:grass_block", &[]));
        assert!(can_place_block(
            2, false, "minecraft:grass_block",
            &["minecraft:grass_block"]));
        // Spectator: nothing, even with lists. Dead: nothing.
        assert!(!can_break_block(
            3, false, "minecraft:stone", &["minecraft:stone"]));
        assert!(!can_place_block(
            3, false, "minecraft:stone", &["minecraft:stone"]));
        assert!(!can_break_block(0, true, "minecraft:stone", &[]));
        // Item-on-block edits follow place rules (adventure hoe).
        assert!(!can_modify_block_with_item(
            2, false, "minecraft:dirt", &[]));
        assert!(can_modify_block_with_item(
            0, false, "minecraft:dirt", &[]));
        assert!(!can_modify_block_with_item(
            3, false, "minecraft:dirt", &["minecraft:dirt"]));
    }

    #[test]
    fn interact_pickup_use_matrix() {
        for mode in [0, 1, 2] {
            assert!(can_interact_block(mode, false), "mode {}", mode);
            assert!(can_interact_entity(mode, false));
            assert!(can_use_item(mode, false));
            assert!(can_pickup_item(mode, false));
            assert!(can_pickup_xp(mode, false));
            assert!(gamemode_rules(mode).open_container);
            assert!(gamemode_rules(mode).can_sleep);
            assert!(gamemode_rules(mode).can_drop_item);
            assert!(gamemode_rules(mode).can_modify_inventory);
            assert!(gamemode_rules(mode).can_pick_block);
        }
        let spec = gamemode_rules(3);
        assert!(!can_interact_block(3, false));
        assert!(!can_interact_entity(3, false));
        assert!(!can_use_item(3, false));
        assert!(!can_pickup_item(3, false));
        assert!(!can_pickup_xp(3, false));
        assert!(!spec.open_container && !spec.can_sleep);
        assert!(!spec.can_drop_item && !spec.can_modify_inventory);
        assert!(!spec.can_pick_block);
        // Eating: adventure gated like survival, creative free,
        // spectator never.
        assert!(!can_eat(0, false, 20.0, false));
        assert!(!can_eat(2, false, 20.0, false));
        assert!(can_eat(2, false, 19.0, false));
        assert!(can_eat(0, false, 20.0, true));
        assert!(can_eat(1, false, 20.0, false));
        assert!(!can_eat(3, false, 0.0, true));
    }

    #[test]
    fn damage_hunger_fly_collision_targeting() {
        for mode in [0, 2] {
            assert!(can_take_damage_cause(mode, "fall"));
            assert!(can_take_damage_cause(mode, "player"));
            assert!(can_take_damage_cause(mode, "void"));
            assert!(gamemode_rules(mode).hunger_drains);
            assert!(gamemode_rules(mode).consumes_items);
            assert!(mob_can_target(mode, false, true));
            assert!(projectile_can_hit_player(mode, false));
            assert!(explosion_can_damage_player(mode, false));
            assert!(!flight_allowed(mode, true));
            assert!(gamemode_rules(mode).collides_with_blocks);
            assert!(!gamemode_rules(mode).noclip);
            assert!(!gamemode_rules(mode).invisible);
        }
        for mode in [1, 3] {
            assert!(!can_take_damage_cause(mode, "fall"));
            assert!(!can_take_damage_cause(mode, "player"));
            assert!(!can_take_damage_cause(mode, "starve"));
            assert!(can_take_damage_cause(mode, "void"));
            assert!(can_take_damage_cause(mode, "kill"));
            assert!(!gamemode_rules(mode).hunger_drains);
            assert!(!gamemode_rules(mode).consumes_items);
            assert!(!mob_can_target(mode, false, true));
            assert!(!projectile_can_hit_player(mode, false));
            assert!(!explosion_can_damage_player(mode, false));
            assert!(flight_allowed(mode, true));
        }
        // Spectator flight is forced; creative toggles.
        assert!(flight_allowed(3, false));
        assert!(!flight_allowed(1, false));
        assert!(gamemode_rules(3).noclip);
        assert!(!gamemode_rules(3).collides_with_blocks);
        assert!(gamemode_rules(3).invisible);
        assert!(gamemode_rules(1).collides_with_blocks);
        // Adventure gets no flying movement tolerance.
        assert!(!movement_flight_tolerance(2, true, false));
        assert!(movement_flight_tolerance(2, false, true)); // elytra
        assert!(movement_flight_tolerance(3, false, false));
        assert_eq!(block_reach_tolerance(1), 13.0);
        assert_eq!(block_reach_tolerance(3), 7.0);
        // Out-of-range modes clamp, never invent powers.
        assert_eq!(normalize_gamemode(99), 3);
        assert_eq!(normalize_gamemode(-5), 0);
        assert!(!can_attack_mob(99, false));
        // flight_allowed routes forced flight through
        // is_spectator: identical to the old forced_fly
        // formula for every clamped mode, requested or not.
        for mode in -2..=6 {
            for requested in [false, true] {
                let rules = gamemode_rules(mode);
                assert_eq!(
                    flight_allowed(mode, requested),
                    rules.forced_fly
                        || (rules.can_fly && requested),
                    "mode {mode} requested {requested}");
                assert_eq!(is_spectator(mode), rules.forced_fly);
            }
        }
    }

    #[test]
    fn ability_flags_match_packets_matrix() {
        let surv = ability_flags(0, false);
        assert!(surv.build && surv.mine && surv.doors && surv.containers);
        assert!(surv.attack_players && surv.attack_mobs);
        assert!(!surv.invulnerable && !surv.allow_flight && !surv.no_clip);
        let adv = ability_flags(2, false);
        assert!(!adv.build && !adv.mine);
        assert!(adv.doors && adv.containers && adv.attack_mobs);
        assert!(!adv.allow_flight && !adv.infinite_resources);
        let crea = ability_flags(1, true);
        assert!(crea.build && crea.mine && crea.invulnerable);
        assert!(crea.flying && crea.allow_flight);
        assert!(crea.infinite_resources && !crea.no_clip);
        let spec = ability_flags(3, false);
        assert!(!spec.build && !spec.mine && !spec.doors);
        assert!(!spec.containers && !spec.attack_players);
        assert!(!spec.attack_mobs && spec.invulnerable);
        assert!(spec.flying && spec.allow_flight && spec.no_clip);
        assert!(!spec.infinite_resources);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_071_enchant {
    use super::*;
    #[test]
    fn table_costs_and_selection() {
        // 15 shelves, max rolls: selected = 7+1+7+15 = 30.
        assert_eq!(enchant_table_costs(15, "minecraft:diamond_sword", 7, 15),
                   [10, 21, 30]);
        assert_eq!(enchant_table_costs(15, "minecraft:dirt", 7, 15), [0; 3]);
        assert_eq!(enchantability("minecraft:golden_pickaxe"), 22);
        assert_eq!(enchantability("minecraft:iron_chestplate"), 9);
        assert_eq!(enchant_id("wind_burst"), Some(38));
        assert_eq!(enchant_id("density"), Some(39));
        assert_eq!(enchant_id("breach"), Some(40));
        assert_eq!(enchant_id("sweeping_edge"), None);
        // Sharpness V window is 45..=65; never treasure from table.
        let avail = available_enchants("minecraft:diamond_sword", 50);
        assert!(avail.contains(&("sharpness", 5)));
        assert!(!avail.iter().any(|(n, _)| enchant_is_treasure(n)));
        let picks = select_table_enchants(
            "minecraft:diamond_sword", 30,
            &[0.9, 0.9, 0.9, 0.9, 0.1, 0.99]);
        assert!(!picks.is_empty());
        for (n, l) in &picks {
            assert!(enchant_applicable(n, "minecraft:diamond_sword"));
            assert!(*l >= 1 && *l <= enchant_max_level(n).unwrap());
        }
        // Axe takes sharpness via book; shears take silk touch.
        assert!(enchant_applicable("sharpness", "minecraft:diamond_axe"));
        assert!(!enchant_applicable("looting", "minecraft:diamond_axe"));
        assert!(enchant_applicable("silk_touch", "minecraft:shears"));
        assert!(!enchant_applicable("fortune", "minecraft:shears"));
    }
    #[test]
    fn anvil_and_grindstone() {
        assert_eq!(anvil_prior_work_cost(0), 0);
        assert_eq!(anvil_prior_work_cost(3), 7);
        assert_eq!(anvil_total_cost(5, 0, 10, false, false), None);
        assert_eq!(anvil_total_cost(5, 0, 10, false, true), Some(41));
        assert_eq!(anvil_enchant_cost("sharpness", 5, false), 5);
        assert_eq!(anvil_enchant_cost("mending", 1, true), 2); // weight2->x4, book half
        let list = vec![("sharpness".into(), 5),
                        ("curse_of_vanishing".into(), 1)];
        let (kept, xp) = grindstone_result(&list, 1.0);
        assert_eq!(kept, vec![("curse_of_vanishing".to_string(), 1)]);
        // min_cost(sharp V)=45; vanilla XP uniform 23..=45, roll 1 = top.
        assert_eq!(xp, 45);
        assert_eq!(grindstone_result(&list, 0.0).1, 23);
        assert!(thorns_trigger(3, 0.1).is_some());
        assert!(thorns_trigger(1, 0.5).is_none());
        assert_eq!(frost_walker_radius(2), 4);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn spawn_eggs_all_map() {
        assert_eq!(spawn_egg_entity("minecraft:zombie_spawn_egg").as_deref(), Some("zombie"));
        assert_eq!(
            spawn_egg_entity("minecraft:zombie_pigman_spawn_egg").as_deref(),
            Some("zombified_piglin")
        );
        assert_eq!(spawn_egg_entity("minecraft:spawn_egg"), None);
        assert_eq!(spawn_egg_entity("minecraft:egg"), None);
        let eggs = registry()
            .items
            .iter()
            .filter(|(n, _, _)| is_spawn_egg(n))
            .count();
        assert!(eggs >= 80, "spawn eggs: {}", eggs);
    }

    #[test]
    fn armor_stand_is_entity_place() {
        assert_eq!(classify_item_use("minecraft:armor_stand"), ItemUse::EntityPlace);
        assert_eq!(entity_place_item("minecraft:armor_stand").as_deref(), Some("armor_stand"));
        assert_eq!(entity_place_item("minecraft:oak_boat").as_deref(), Some("boat"));
        assert_eq!(entity_place_item("minecraft:oak_chest_boat").as_deref(), Some("chest_boat"));
        assert_eq!(entity_place_item("minecraft:bamboo_chest_raft").as_deref(), Some("chest_boat"));
        assert_eq!(entity_place_item("minecraft:boat").as_deref(), Some("boat"));
        assert_eq!(mob_target_class("zombie"), "undead");
        assert_eq!(mob_target_class("spider"), "arthropod");
        // Velors entity-tag membership == the old local table,
        // every member plus negatives (incl. legacy pigman name
        // and namespaced input).
        for undead in [
            "zombie_villager", "husk", "drowned", "skeleton",
            "stray", "wither_skeleton", "phantom", "wither",
            "zombified_piglin", "skeleton_horse", "zombie_horse",
            "bogged",
        ] {
            assert_eq!(mob_target_class(undead), "undead", "{undead}");
        }
        for arthropod in [
            "cave_spider", "silverfish", "endermite", "bee",
        ] {
            assert_eq!(
                mob_target_class(arthropod), "arthropod",
                "{arthropod}");
        }
        assert_eq!(mob_target_class("minecraft:zombie"), "undead");
        for other in ["pig", "creeper", "zombie_pigman", ""] {
            assert_eq!(mob_target_class(other), "other", "{other}");
        }
        let (pos, yaw) = armor_stand_placement([10, 64, 10], 1, 100.0);
        assert_eq!(pos, [10.5, 65.0, 10.5]);
        assert_eq!(yaw, 90.0);
    }

    #[test]
    fn boat_items_parse_through_velors_any_boat_wood() {
        // Every per-wood boat id (closed vanilla wood set, same
        // list velors_adapter::boat_wood accepts) plus the
        // bamboo raft, plain and chest: Velors parses wood +
        // chest flag, this file only maps flag -> entity name.
        for wood in [
            "oak", "spruce", "birch", "jungle", "acacia",
            "dark_oak", "mangrove", "cherry", "pale_oak",
        ] {
            assert_eq!(
                entity_place_item(&format!("minecraft:{wood}_boat"))
                    .as_deref(),
                Some("boat"), "{wood}_boat");
            assert_eq!(
                entity_place_item(
                    &format!("minecraft:{wood}_chest_boat"))
                    .as_deref(),
                Some("chest_boat"), "{wood}_chest_boat");
        }
        assert_eq!(
            entity_place_item("minecraft:bamboo_raft").as_deref(),
            Some("boat"));
        assert_eq!(
            entity_place_item("minecraft:bamboo_chest_raft")
                .as_deref(),
            Some("chest_boat"));
        // Legacy generic ids carry the wood in aux/meta and stay
        // explicit Bedrock arms: Velors any_boat_wood reads
        // boat/raft as no-wood and chest_boat/chest_raft as wood
        // "chest" (plain), neither of which may leak through.
        for (item, entity) in [
            ("minecraft:boat", "boat"),
            ("minecraft:raft", "boat"),
            ("minecraft:chest_boat", "chest_boat"),
            ("minecraft:chest_raft", "chest_boat"),
        ] {
            assert_eq!(
                entity_place_item(item).as_deref(), Some(entity),
                "{item}");
        }
        // Bare short names are this file's boundary input shape
        // and keep working through the re-namespaced Velors call.
        assert_eq!(
            entity_place_item("oak_boat").as_deref(), Some("boat"));
        assert_eq!(
            entity_place_item("spruce_chest_boat").as_deref(),
            Some("chest_boat"));
        // Empty wood is not a boat item (the old suffix match and
        // Velors's strip both accepted it); non-boats stay None.
        for item in [
            "minecraft:_boat", "minecraft:_raft",
            "minecraft:_chest_boat", "minecraft:_chest_raft",
            "minecraft:apple", "minecraft:oak_chest",
            "minecraft:oak_planks", "",
        ] {
            assert_eq!(entity_place_item(item), None, "{item}");
        }
    }

    #[test]
    fn item_audit_no_unknown() {
        let (total, counts) = audit_item_classes();
        assert!(total > 1700);
        let unknown = counts
            .iter()
            .find(|(c, _)| *c == ItemUse::Unknown)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        assert_eq!(unknown, 0);
    }

    #[test]
    fn armor_math_vanilla() {
        // Full diamond (20 pts, toughness 8) vs 10 dmg:
        // eff = min(20, max(4, 20 - 10/4)) = 17.5 -> 10*(1-0.7)=3.0
        assert!((damage_after_armor(10.0, 20, 8.0, 0, 0) - 3.0).abs() < 1e-5);
        // No armor, protection IV x4 = EPF 16 -> 36% remains.
        assert!((damage_after_armor(10.0, 0, 0.0, 16, 0) - 3.6).abs() < 1e-5);
        assert_eq!(armor_toughness("minecraft:netherite_chestplate"), 3.0);
        // Every real diamond/netherite piece keeps its value,
        // namespaced or bare; other materials stay 0.
        for piece in ["helmet", "chestplate", "leggings", "boots"] {
            assert_eq!(
                armor_toughness(&format!("minecraft:diamond_{piece}")),
                2.0, "diamond_{piece}");
            assert_eq!(
                armor_toughness(&format!("netherite_{piece}")),
                3.0, "netherite_{piece}");
            assert_eq!(
                armor_toughness(&format!("minecraft:iron_{piece}")),
                0.0, "iron_{piece}");
        }
        assert_eq!(armor_toughness("minecraft:turtle_helmet"), 0.0);
        // Material prefix alone is not toughness (the old prefix
        // check granted it): blocks, ingots, tools and horse
        // armor of an armor material read 0.
        for item in [
            "minecraft:diamond_block", "minecraft:diamond",
            "minecraft:diamond_sword", "minecraft:diamond_horse_armor",
            "minecraft:netherite_ingot", "minecraft:netherite_block",
            "minecraft:netherite_pickaxe", "minecraft:dirt",
        ] {
            assert_eq!(armor_toughness(item), 0.0, "{item}");
        }
    }

    #[test]
    fn enchant_rules() {
        let mut list = Vec::new();
        apply_enchantment(&mut list, "minecraft:diamond_sword", "sharpness", 5, false).unwrap();
        assert!(apply_enchantment(&mut list, "minecraft:diamond_sword", "smite", 5, false).is_err());
        assert!(apply_enchantment(&mut list, "minecraft:diamond_sword", "protection", 4, false).is_err());
        assert!(apply_enchantment(&mut list, "minecraft:diamond_sword", "sharpness", 6, false).is_err());
        let (combined, _) = combine_enchants(
            &vec![("sharpness".into(), 4)],
            &vec![("sharpness".into(), 4), ("looting".into(), 3)],
        );
        assert_eq!(enchant_level(&combined, "sharpness"), 5);
        assert_eq!(enchant_level(&combined, "looting"), 3);
    }

    #[test]
    fn pvp_attack_and_knockback() {
        let ench = vec![("sharpness".into(), 5), ("knockback".into(), 2)];
        let hit = melee_attack(Some("minecraft:diamond_sword"), &ench, false, true, 0, 0, "player");
        // 7 + 3.0 sharpness = 10; kb vanilla-composed:
        // 0.2 + 0.5*(2+1 sprint) = 1.7
        assert!((hit.damage - 10.0).abs() < 1e-9);
        assert!((hit.knockback - 1.7).abs() < 1e-9);
        let crit = melee_attack(Some("minecraft:diamond_sword"), &ench, true, false, 0, 0, "player");
        assert!(crit.critical && (crit.damage - 15.0).abs() < 1e-9);
        let v = knockback_velocity([0.0, 64.0, 0.0], [1.0, 64.0, 0.0], 0.4, 0.0);
        assert!((v[0] - 0.4).abs() < 1e-9 && (v[1] - 0.4).abs() < 1e-9);
        // Zero strength: no impulse, no vertical pop.
        assert_eq!(
            knockback_velocity([0.0, 64.0, 0.0], [1.0, 64.0, 0.0], 0.0, 0.0),
            [0.0; 3]);
        // Vanilla apply: motion halved + impulse, vy capped
        // at the fixed 0.4 vertical limit; a falling target
        // is slowed, not
        // launched; resistance scales the impulse.
        let grounded = apply_knockback(
            [0.2, 0.0, 0.0], [0.0, 64.0, 0.0], [1.0, 64.0, 0.0],
            0.4, 0.0);
        assert!((grounded[0] - 0.5).abs() < 1e-9);
        assert!((grounded[1] - 0.4).abs() < 1e-9);
        // Sprint-strength hit: horizontal 0.7, vy still
        // capped at 0.4 (was vy 0.9, the fling bug).
        let sprint = apply_knockback(
            [0.0, 0.0, 0.0], [0.0, 64.0, 0.0], [1.0, 64.0, 0.0],
            0.7, 0.0);
        assert!((sprint[0] - 0.7).abs() < 1e-9);
        assert!((sprint[1] - 0.4).abs() < 1e-9);
        let falling = apply_knockback(
            [0.0, -2.0, 0.0], [0.0, 64.0, 0.0], [1.0, 64.0, 0.0],
            0.4, 0.0);
        assert!((falling[1] - (-0.6)).abs() < 1e-9);
        let resisted = apply_knockback(
            [0.0, 0.0, 0.0], [0.0, 64.0, 0.0], [1.0, 64.0, 0.0],
            0.4, 0.4);
        assert!((resisted[0] - 0.24).abs() < 1e-9);
        assert!((resisted[1] - 0.24).abs() < 1e-9);
        assert_eq!(
            apply_knockback(
                [0.1, -0.5, 0.2], [0.0, 64.0, 0.0],
                [1.0, 64.0, 0.0], 0.0, 0.0),
            [0.1, -0.5, 0.2]);
        // Blast: full 3D impulse, no halving, blast below
        // launches up, blast above pushes down.
        let up = apply_blast_impulse(
            [0.0; 3], [0.0, 63.0, 0.0], [0.0, 64.9, 0.0], 1.0, 0.0);
        assert!((up[1] - 1.0).abs() < 1e-9);
        let down = apply_blast_impulse(
            [0.0; 3], [0.0, 66.0, 0.0], [0.0, 64.9, 0.0], 1.0, 0.0);
        assert!((down[1] + 1.0).abs() < 1e-9);
        // Cross-dimension / out-of-reach PvP rejected.
        assert!(!can_attack_player([0.0, 64.0, 0.0], 0, 0, false, [1.0, 64.0, 0.0], 1, 0, false, true));
        assert!(!can_attack_player([0.0, 64.0, 0.0], 0, 0, false, [10.0, 64.0, 0.0], 0, 0, false, true));
        assert!(can_attack_player([0.0, 64.0, 0.0], 0, 0, false, [2.0, 64.0, 0.0], 0, 0, false, true));
    }

    #[test]
    fn creative_order_grouped() {
        let names = sorted_creative_names();
        assert!(names.len() > 1000);
        let cats: Vec<i32> = names.iter()
            .map(|n| crate::inventory::creative_category(n)).collect();
        assert!(cats.windows(2).all(|w| w[0] <= w[1]), "categories grouped");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_looting {
    use super::*;
    #[test]
    fn looting_formulas() {
        assert_eq!(looting_bonus_count(0, 0.99), 0);
        assert_eq!(looting_bonus_count(3, 0.0), 0);
        assert_eq!(looting_bonus_count(3, 0.99), 3);
        assert_eq!(looting_bonus_count(3, 0.5), 2);
        assert!((looting_rare_chance(0.025, 3) - 0.055).abs() < 1e-9);
        assert!((equipment_drop_chance(0) - 0.085).abs() < 1e-9);
        assert!((equipment_drop_chance(3) - 0.115).abs() < 1e-9);
        assert!(looting_is_rare(0.025));
        assert!(!looting_is_rare(1.0));
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: enchanting-table shelf geometry, slot charge, anvil
// rename/material-repair/degrade rules (wiki W97/W98, checklist
// #91/#92). Pure logic; server.rs wiring in PARALLEL_NOTES
// "072-wave2-A". Values are Bedrock 1.21.50 (rename cap 30 chars and
// rename-only >39 refused, unlike Java's 39 cap).
// ADOPTION (not live): shelf helpers -> server
// `bookshelf_power`, take gate -> `enchant_table_take_plan`
// (slot gate/charge already live in the take handler); anvil
// helpers -> `anvil_combine_plan`/`anvil_material_plan` in
// server `anvil_output` (see `anvil_prior_work_cost`). The three former
// helpers `anvil_repair_material`/`anvil_degrades`/
// `anvil_next_stage` were deleted here: server `repair_material`
// and `degrade_anvil` already contain those exact tables live.
// ---------------------------------------------------------------------------

/// Bookshelf offsets that can power an enchanting table: the ring
/// two blocks away (dx,dz on the 5x5 perimeter), dy 0 or 1.
pub fn enchant_shelf_offsets() -> Vec<(i32, i32, i32)> {
    let mut out = Vec::new();
    for dy in 0..=1 {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs() == 2 || dz.abs() == 2 {
                    out.push((dx, dy, dz));
                }
            }
        }
    }
    out
}

/// Bedrock gap cell for a shelf at (dx,dz): velorstally between
/// table and shelf, right NEXT TO THE SHELF (Java checks the
/// cell next to the table, (dx/2,dz/2) -- they differ for
/// offset shelves: (2,1) -> Bedrock (1,1), Java (1,0)).
pub fn enchant_shelf_gap_offset(dx: i32, dz: i32) -> (i32, i32) {
    (dx.clamp(-1, 1), dz.clamp(-1, 1))
}

/// Count powering bookshelves (capped at 15), Bedrock rule:
/// `probe(dx,dy,dz)` returns (is_bookshelf at that ring cell,
/// gap cell at height dy is AIR -- the cell from
/// `enchant_shelf_gap_offset(dx,dz)`, any block at all there,
/// torch/carpet/snow included, blocks). A shelf counts only if
/// the gap is air at BOTH heights (table level and one above),
/// whichever height the shelf itself stands at; Java checks
/// only the shelf's own height. LIVE: server `bookshelf_power`
/// calls this on every enchanting-table sync, and its probe is
/// two world `block_name` lookups plus a catalog query, so
/// each ring cell is probed at most once: the old form probed
/// a shelf cell, discarded the gap answer it had just paid
/// for, then re-probed both heights of the column (up to 96
/// probes for a full ring, plus a fresh offsets `Vec`). A
/// blocked lower gap disqualifies the whole column, so the
/// upper cell is not probed at all then, and the count stops
/// at the 15 cap instead of scanning the rest of the ring.
/// `probe` must stay a pure query for this to hold.
pub fn count_enchant_bookshelves(
    probe: &dyn Fn(i32, i32, i32) -> (bool, bool),
) -> i32 {
    let mut n = 0;
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            if dx.abs() != 2 && dz.abs() != 2 {
                continue;
            }
            let (shelf_lo, gap_lo) = probe(dx, 0, dz);
            if !gap_lo {
                continue;
            }
            let (shelf_hi, gap_hi) = probe(dx, 1, dz);
            if gap_hi {
                n += i32::from(shelf_lo) + i32::from(shelf_hi);
                if n >= 15 {
                    return 15;
                }
            }
        }
    }
    n
}

/// Table slot charge: slot 0/1/2 costs 1/2/3 lapis AND 1/2/3
/// levels (the displayed requirement is separate). None = bad slot.
pub fn enchant_slot_charge(slot: i32) -> Option<(i32, i32)> {
    match slot {
        0 => Some((1, 1)),
        1 => Some((2, 2)),
        2 => Some((3, 3)),
        _ => None,
    }
}

/// May the player take table slot `slot` whose requirement (the
/// displayed number) is `requirement`? Survival needs level >=
/// requirement and enough lapis; creative needs neither. On success
/// the integrator deducts `enchant_slot_charge(slot)` and rerolls
/// the enchant seed.
pub fn enchant_slot_allowed(
    slot: i32,
    requirement: i32,
    player_level: i32,
    lapis: i32,
    creative: bool,
) -> bool {
    if requirement <= 0 {
        return false;
    }
    match enchant_slot_charge(slot) {
        None => false,
        Some((lapis_cost, _)) => {
            creative
                || (player_level >= requirement && lapis >= lapis_cost)
        }
    }
}

/// Name an anvil rename actually writes: blank or Java-whitespace-only
/// input clears the custom name (no-break spaces are not Java
/// whitespace, so a name made only of them is kept, as in Velors)
/// (inner None = default name); anything else is kept verbatim
/// (leading/trailing spaces and Bedrock `§` formatting codes
/// included -- they count toward the cap below).
pub fn anvil_normalize_name(name: &str) -> Option<&str> {
    // Single owner: Velors `StringUtil.isBlank` in velors-core
    // (`Character.isWhitespace` alone; U+001C..U+001F blank,
    // U+0085 and the no-break spaces not).
    if velors_core::java_character::is_blank(name) {
        None
    } else {
        Some(name)
    }
}

/// Bedrock anvil rename cap: a written name is 1..=30 characters
/// (Java allows 50); blank/whitespace-only is a valid clear.
pub fn anvil_rename_valid(name: &str) -> bool {
    match anvil_normalize_name(name) {
        None => true,
        Some(n) => n.chars().count() <= 30,
    }
}

/// Rename decision for server `anvil_output`: given the stack's
/// current custom name (`None` = default) and the requested
/// name-box text, returns `(name_to_write, charge_rename_level)`,
/// or None if the written name exceeds the 30-char Bedrock cap.
/// The +1 level is charged only when the written name differs
/// from the current one -- re-typing the same name, or clearing
/// an already-unnamed item, is free (and, rename-only, yields
/// no output at all: see `anvil_rename_only_cost`). Clearing a
/// real custom name is a change and does charge. Charge is
/// per operation, never per item in the stack.
pub fn anvil_rename_plan(
    current: Option<&str>,
    requested: &str,
) -> Option<(Option<String>, bool)> {
    let written = anvil_normalize_name(requested);
    if let Some(n) = written {
        if n.chars().count() > 30 {
            return None;
        }
    }
    let charged = written != current;
    Some((written.map(str::to_string), charged))
}

/// Cost of a rename-only anvil operation (no second input, no
/// repair/enchant work): 1 + the target's prior-work penalty.
/// None = no operation (name unchanged, or over the 30-char
/// cap) or, in survival, "Too Expensive!" -- Bedrock refuses a
/// rename-only op over 39 levels where Java caps it at 39.
/// A successful rename-only op does not raise the penalty:
/// pair with `anvil_next_uses(uses, 0, true)` for the output.
pub fn anvil_rename_only_cost(
    uses: i32,
    current: Option<&str>,
    requested: &str,
    creative: bool,
) -> Option<i32> {
    let (_, charged) = anvil_rename_plan(current, requested)?;
    if !charged {
        return None;
    }
    anvil_total_cost(uses, 0, 0, true, creative)
}

/// Prior-work uses written to the anvil output: max(a,b)+1, except
/// a rename-only operation does not accumulate penalty (the
/// target's uses carry over; a rename bundled with other work
/// still gets the +1 from that work, never a second one).
pub fn anvil_next_uses(uses_a: i32, uses_b: i32, rename_only: bool) -> i32 {
    if rename_only {
        uses_a.max(0)
    } else {
        uses_a.max(uses_b).max(0).saturating_add(1)
    }
}

/// Material repair on the anvil: each unit restores 25% of max
/// durability. Returns (units_consumed, new_remaining, level_cost)
/// for `units_available` units; cost is 1 level per unit. None when
/// nothing to repair / no material.
pub fn anvil_material_repair(
    max_durability: i32,
    remaining: i32,
    units_available: i32,
) -> Option<(i32, i32, i32)> {
    if max_durability <= 0 || remaining >= max_durability
        || units_available <= 0
    {
        return None;
    }
    // i64 throughout: at max_durability near i32::MAX the i32
    // form overflowed in `missing + per_unit - 1` (and in
    // `per_unit * used`), panicking in debug / wrapping in
    // release instead of repairing to full in 4 units.
    let max = i64::from(max_durability);
    let per_unit = (max + 3) / 4; // ceil(25% of max)
    let remaining = i64::from(remaining.max(0));
    let missing = max - remaining;
    let needed = (missing + per_unit - 1) / per_unit;
    let used = needed.min(i64::from(units_available));
    let restored = (remaining + per_unit * used).min(max);
    Some((used as i32, restored as i32, used as i32))
}




#[cfg(all(test, feature = "core-tests"))]
mod tests_072_wave2_enchant_anvil {
    use super::*;

    #[test]
    fn shelf_ring_and_gap_rule() {
        // 5x5 perimeter = 16 cells per layer, two layers.
        assert_eq!(enchant_shelf_offsets().len(), 32);
        // All shelves, all gaps air -> capped at 15.
        assert_eq!(count_enchant_bookshelves(&|_, _, _| (true, true)), 15);
        // A torch in every gap blocks every shelf.
        assert_eq!(count_enchant_bookshelves(&|_, _, _| (true, false)), 0);
        // Only the lower layer shelved -> 15 cap still (16 cells).
        assert_eq!(
            count_enchant_bookshelves(&|_, dy, _| (dy == 0, true)),
            15
        );
        // Three valid shelves.
        let three = |dx: i32, dy: i32, dz: i32| {
            (dy == 0 && dz == -2 && dx.abs() <= 1, true)
        };
        assert_eq!(count_enchant_bookshelves(&three), 3);
        // Bedrock: a torch in the UPPER gap blocks a lower shelf
        // (Java would count it); gap cell sits next to the shelf.
        assert_eq!(enchant_shelf_gap_offset(2, 1), (1, 1));
        assert_eq!(enchant_shelf_gap_offset(-2, 0), (-1, 0));
        assert_eq!(enchant_shelf_gap_offset(2, 2), (1, 1));
        let upper_blocked = |_: i32, dy: i32, _: i32| (dy == 0, dy == 0);
        assert_eq!(count_enchant_bookshelves(&upper_blocked), 0);
        let lower_blocked = |_: i32, dy: i32, _: i32| (dy == 1, dy == 1);
        assert_eq!(count_enchant_bookshelves(&lower_blocked), 0);
    }

    #[test]
    fn slot_charge_and_gate() {
        assert_eq!(enchant_slot_charge(0), Some((1, 1)));
        assert_eq!(enchant_slot_charge(2), Some((3, 3)));
        assert_eq!(enchant_slot_charge(3), None);
        assert!(enchant_slot_allowed(2, 30, 30, 3, false));
        assert!(!enchant_slot_allowed(2, 30, 29, 3, false));
        assert!(!enchant_slot_allowed(2, 30, 30, 2, false));
        assert!(enchant_slot_allowed(2, 30, 0, 0, true));
        assert!(!enchant_slot_allowed(0, 0, 99, 99, true));
        // Density/breach come from the table; wind burst does not.
        assert!(!enchant_is_treasure("density"));
        assert!(!enchant_is_treasure("breach"));
        assert!(enchant_is_treasure("wind_burst"));
        let mace = available_enchants("minecraft:mace", 30);
        assert!(mace.iter().any(|(n, _)| *n == "density"));
        assert!(!mace.iter().any(|(n, _)| *n == "wind_burst"));
    }

    #[test]
    fn anvil_bedrock_rules() {
        assert!(anvil_rename_valid(&"x".repeat(30)));
        assert!(!anvil_rename_valid(&"x".repeat(31)));
        // Bedrock: rename-only over 39 is refused (Java caps at 39).
        assert_eq!(anvil_total_cost(6, 0, 0, true, false), None);
        assert_eq!(anvil_next_uses(2, 5, false), 6);
        assert_eq!(anvil_next_uses(2, 5, true), 2);
        // Diamond pickaxe 1561: 25% = 391/unit (ceil).
        assert_eq!(
            anvil_material_repair(1561, 100, 64),
            Some((4, 1561, 4))
        );
        assert_eq!(
            anvil_material_repair(1561, 1500, 64),
            Some((1, 1561, 1))
        );
        assert_eq!(anvil_material_repair(1561, 1561, 64), None);
        // Extreme max durability must not overflow the
        // needed/restored arithmetic: 4 units (25% each,
        // rounded up) still repair to full, 1 unit restores
        // exactly ceil(i32::MAX / 4).
        assert_eq!(
            anvil_material_repair(i32::MAX, 0, 64),
            Some((4, i32::MAX, 4))
        );
        assert_eq!(
            anvil_material_repair(i32::MAX, 0, 1),
            Some((1, 536_870_912, 1))
        );
        // anvil_repair_material/anvil_degrades/anvil_next_stage
        // deleted: live duplicates in server repair_material /
        // degrade_anvil (see header audit).
    }

    #[test]
    fn anvil_prior_work_and_rename_cost() {
        // Penalty table 2^uses-1, both inputs charged.
        let table = [0, 1, 3, 7, 15, 31, 63];
        for (uses, penalty) in table.iter().enumerate() {
            assert_eq!(anvil_prior_work_cost(uses as i32), *penalty);
        }
        assert_eq!(anvil_prior_work_cost(-2), 0);
        assert_eq!(anvil_total_cost(2, 3, 5, false, false), Some(15));
        // Exactly 39 is allowed; 40 is Too Expensive in survival.
        assert_eq!(anvil_total_cost(5, 0, 8, false, false), Some(39));
        assert_eq!(anvil_total_cost(5, 0, 9, false, false), None);
        assert_eq!(anvil_total_cost(5, 0, 9, false, true), Some(40));
        // Saturation, never overflow: huge uses / work costs.
        assert_eq!(anvil_prior_work_cost(31), i32::MAX);
        assert_eq!(anvil_prior_work_cost(i32::MAX), i32::MAX);
        assert_eq!(anvil_total_cost(31, 31, i32::MAX, true, false), None);
        assert_eq!(
            anvil_total_cost(31, 31, i32::MAX, true, true),
            Some(i32::MAX)
        );
        assert_eq!(anvil_next_uses(i32::MAX, 0, false), i32::MAX);
        // Stored-penalty form of the same accumulation rule.
        assert_eq!(anvil_next_penalty(0, 0, false), 1);
        assert_eq!(anvil_next_penalty(3, 7, false), 15);
        assert_eq!(anvil_next_penalty(7, 3, true), 7);
        assert_eq!(anvil_next_penalty(i32::MAX, 0, false), i32::MAX);
        assert_eq!(anvil_next_penalty(-1, -5, false), 1);

        // Rename charge: only an actual name change costs +1.
        assert_eq!(
            anvil_rename_plan(None, "Excalibur"),
            Some((Some("Excalibur".to_string()), true))
        );
        assert_eq!(
            anvil_rename_plan(Some("Excalibur"), "Excalibur"),
            Some((Some("Excalibur".to_string()), false))
        );
        // Blank / Java-whitespace-only clears to the default name;
        // clearing a real name charges, clearing nothing does not.
        // A long run of spaces is still just a clear. NBSP is a space
        // char but not Java whitespace, so Velors keeps such a name.
        assert_eq!(anvil_normalize_name(" \t"), None);
        assert_eq!(anvil_normalize_name(" \u{a0}\t"), Some(" \u{a0}\t"));
        assert!(anvil_rename_valid(&" ".repeat(31)));
        assert_eq!(
            anvil_rename_plan(Some("Excalibur"), "  "),
            Some((None, true))
        );
        assert_eq!(anvil_rename_plan(None, ""), Some((None, false)));
        // Over the 30-char Bedrock cap: refused, not truncated.
        // (§ formatting codes count as characters.)
        assert_eq!(anvil_rename_plan(None, &"x".repeat(31)), None);
        assert!(anvil_rename_plan(None, &"§a".repeat(15)).is_some());
        assert_eq!(anvil_rename_plan(None, &"§a".repeat(16)), None);

        // Rename-only: 1 + penalty, no accumulation, Bedrock
        // refuses over 39 (Java would cap at 39); creative pays.
        assert_eq!(anvil_rename_only_cost(0, None, "A", false), Some(1));
        assert_eq!(anvil_rename_only_cost(3, None, "A", false), Some(8));
        assert_eq!(anvil_rename_only_cost(5, None, "A", false), Some(32));
        assert_eq!(anvil_rename_only_cost(6, None, "A", false), None);
        assert_eq!(anvil_rename_only_cost(6, None, "A", true), Some(64));
        // Unchanged name = no operation, even in creative.
        assert_eq!(anvil_rename_only_cost(0, Some("A"), "A", true), None);
        assert_eq!(anvil_rename_only_cost(0, None, " ", false), None);
        // Bundled rename adds exactly 1 on top of work+penalties.
        assert_eq!(anvil_total_cost(1, 1, 10, true, false), Some(13));
    }
}

// ---------------------------------------------------------------------------
// BH-lane13 (velors lane 13 retry): Velors items/enchants,
// adapted to Bedrock 1.21.50. Source: velors-rust (LGPL-3.0-or-later)
// crates/velors-items/src/enchant.rs (3071 lines: can_enchant =
// supported_items, is_primary = supported + primary_items,
// compatible = exclusive_set, prevents_armor_change, providers) and
// primary_items.rs (133). Velors is Java-shaped/datapack-driven;
// tables below are the vanilla values harmonised for Bedrock —
// NOT a verbatim transplant. Pure logic; server hooks in
// PARALLEL_NOTES.md "BH-lane13".
// ---------------------------------------------------------------------------

/// Table-primary: the enchanting TABLE (and loot/trade
/// selection) may offer it directly on this item. Bedrock
/// primary is wider than Java/Velors primary_items: sharpness/
/// smite/bane on axes, thorns on ANY armor piece, and smite/
/// bane/fire-aspect on the mace are all table offers in Bedrock
/// (wiki Enchantment mechanics, BE-only rows). The remaining
/// supported-but-not-primary case is efficiency/silk-touch on
/// shears (book/anvil only; shears are not table-enchantable).
pub fn enchant_primary(enchant: &str, item_name: &str) -> bool {
    enchant_applicable(enchant, item_name)
        && enchant_primary_filter(enchant, short_name(item_name))
}

/// The primary-vs-supported distinction alone, for a pair already
/// known applicable. Split out so the registry build can derive
/// both lists from ONE `enchant_applicable` evaluation per
/// (enchant, item) pair instead of re-running it via
/// `enchant_primary` (registry-free, like `enchant_applicable`:
/// safe inside the `velors_enchants` initializer).
fn enchant_primary_filter(enchant: &str, short: &str) -> bool {
    match canonical_enchant_name(enchant) {
        // Efficiency/silk touch: primary digging tools, not shears.
        "efficiency" | "silk_touch" => short != "shears",
        _ => true,
    }
}

/// Velors `is_curse` (`#minecraft:curse` tag) / red flag.
pub fn enchant_is_curse(name: &str) -> bool {
    velors_enchants()
        .is_curse(&format!("minecraft:{}", canonical_enchant_name(name)))
}

/// Velors `prevents_armor_change` (prevent_armor_change effect):
/// Curse of Binding locks worn armor/elytra/pumpkin/head in place.
/// Creative players may still remove it; death drops it unless
/// keepInventory (vanishing still deletes it, see below).
pub fn prevents_armor_change(list: &EnchantList) -> bool {
    velors_enchants().prevents_armor_change(&enchant_stack(list))
}
pub fn can_unequip_armor(list: &EnchantList, creative: bool, dead: bool) -> bool {
    creative || dead || !prevents_armor_change(list)
}

/// Death disposition of one stack: keep (keepInventory, no
/// vanishing), drop, or destroy (vanishing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathItemFate { Keep, Drop, Destroy }
pub fn death_item_fate(list: &EnchantList, keep_inventory: bool) -> DeathItemFate {
    // Curse of Vanishing destroys even with keepInventory;
    // binding does not save a vanishing item. Velors
    // `has_component` over the registry
    // `prevent_equipment_drop` effect, not a name check (so
    // namespaced curse names work too).
    if velors_enchants().has_component(
        &enchant_stack(list), "minecraft:prevent_equipment_drop") {
        DeathItemFate::Destroy
    } else if keep_inventory {
        DeathItemFate::Keep
    } else {
        DeathItemFate::Drop
    }
}

/// Mending: XP orbs repair instead of levelling, only damaged
/// mending items are candidates; leftover XP (item full / no
/// candidate) goes to the level bar. The durability-per-XP ratio
/// is Velors-evaluated from the registry
/// `minecraft:repair_with_xp` effect (2). Returns
/// (durability_restored, xp_consumed, xp_to_levels).
pub fn mending_repair(damage: i32, xp_orb: i32) -> (i32, i32, i32) {
    if damage <= 0 || xp_orb <= 0 {
        return (0, 0, xp_orb.max(0));
    }
    let evaluated = velors_enchant_value(
        "mending", 1, "minecraft:repair_with_xp").round() as i32;
    // Degraded fallback, NOT vanilla: a missing/broken
    // repair_with_xp definition evaluates to 0 and the floor
    // keeps repair working at ratio 1 (vanilla 2). Log once
    // with the reason instead of masking it as a real ratio.
    if evaluated < 1 {
        log_registry_once(
            "mending/repair_with_xp/ratio",
            format!(
                "minecraft:mending repair_with_xp evaluated to \
                 {evaluated}, below the vanilla ratio 2; \
                 flooring to 1"));
    }
    let ratio = evaluated.max(1);
    let restored = (xp_orb.saturating_mul(ratio)).min(damage);
    // Ceil: a partially-used XP point is still spent. i64
    // throughout: at damage = xp_orb = i32::MAX the i32 form
    // overflowed in `restored + ratio - 1` (panic in debug,
    // negative consumed XP in release on the live XpPickup
    // path), even though the true consumed count fits i32.
    let consumed = ((i64::from(restored) + i64::from(ratio) - 1)
        / i64::from(ratio)) as i32;
    (restored, consumed, xp_orb - consumed)
}
/// Velors `level_name` / full name suffix: roman numerals, omitted
/// for single-level enchants (Infinity, not Infinity I) unless
/// `numeric`. Returns e.g. "Sharpness V" / "Curse of Binding".
pub fn enchant_level_roman(level: i32) -> String {
    if level <= 0 {
        return String::new();
    }
    // Velors `level_name`: I..X, then the plain number (vanilla
    // lang has no numerals past X).
    velors_items::enchant::level_name(level as u32)
}
pub fn enchant_display_name(name: &str, level: i32) -> String {
    // One allocation for the pretty name (exact capacity:
    // `_` -> space and ASCII upper-casing keep the byte
    // length), instead of a String per word plus the Vec
    // and the join. Empty words (leading/trailing/double
    // `_`) keep their join spaces, exactly as before.
    let canonical = canonical_enchant_name(name);
    let mut pretty = String::with_capacity(canonical.len());
    for (i, word) in canonical.split('_').enumerate() {
        if i > 0 {
            pretty.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            pretty.push(first.to_ascii_uppercase());
            pretty.push_str(chars.as_str());
        }
    }
    // Ghost level: `enchant_level_roman` is empty at
    // level <= 0, so the old `format!("{} {}", ..)` left a
    // trailing space on every multi-level enchant
    // ("Sharpness " at level 0/-2). Read as the bare name,
    // like a single-level enchant at I, and skip the
    // registry max-level lookup on the way.
    if level <= 0
        || (enchant_max_level(name) == Some(1) && level <= 1)
    {
        pretty
    } else {
        pretty.push(' ');
        pretty.push_str(&enchant_level_roman(level));
        pretty
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane13_primary {
    use super::*;
    #[test]
    fn primary_vs_supported_and_mace() {
        // Bedrock: axe damage enchants ARE table-primary (Java: no).
        assert!(enchant_applicable("sharpness", "minecraft:diamond_axe"));
        assert!(enchant_primary("sharpness", "minecraft:diamond_axe"));
        assert!(enchant_primary("sharpness", "minecraft:diamond_sword"));
        assert!(available_enchants("minecraft:diamond_axe", 30)
            .iter().any(|(n, _)| *n == "sharpness"));
        // Bedrock: thorns primary on any armor (Java: chestplate).
        assert!(enchant_applicable("thorns", "minecraft:diamond_helmet"));
        assert!(enchant_primary("thorns", "minecraft:diamond_helmet"));
        assert!(available_enchants("minecraft:diamond_boots", 30)
            .iter().any(|(n, _)| *n == "thorns"));
        // Shears still not efficiency-primary.
        assert!(!enchant_primary("efficiency", "minecraft:shears"));
        assert!(enchant_applicable("silk_touch", "minecraft:shears"));
        // Mace: density/breach/wind_burst + durability pair, plus
        // Bedrock-only smite/bane/fire_aspect (table offers too);
        // sharpness/knockback/looting never.
        for e in ["sharpness", "knockback", "looting"] {
            assert!(!enchant_applicable(e, "minecraft:mace"), "{}", e);
        }
        for e in ["smite", "bane_of_arthropods", "fire_aspect"] {
            assert!(enchant_primary(e, "minecraft:mace"), "{}", e);
        }
        assert!(enchant_applicable("density", "minecraft:mace"));
        assert!(enchant_applicable("unbreaking", "minecraft:mace"));
        // Binding supported on elytra/pumpkin/head.
        assert!(enchant_applicable("curse_of_binding", "minecraft:elytra"));
        assert!(enchant_applicable("curse_of_binding", "minecraft:carved_pumpkin"));
        assert!(enchant_applicable("curse_of_binding", "minecraft:zombie_head"));
    }
    #[test]
    fn curses_mending_names() {
        let binding = vec![("curse_of_binding".into(), 1)];
        assert!(prevents_armor_change(&binding));
        assert!(!can_unequip_armor(&binding, false, false));
        assert!(can_unequip_armor(&binding, true, false));
        let both = vec![("curse_of_binding".into(), 1),
                        ("curse_of_vanishing".into(), 1)];
        assert_eq!(death_item_fate(&both, true), DeathItemFate::Destroy);
        assert_eq!(death_item_fate(&binding, true), DeathItemFate::Keep);
        assert_eq!(death_item_fate(&binding, false), DeathItemFate::Drop);
        assert_eq!(mending_repair(100, 10), (20, 10, 0));
        assert_eq!(mending_repair(5, 10), (5, 3, 7));
        assert_eq!(mending_repair(0, 10), (0, 0, 10));
        assert_eq!(enchant_display_name("sharpness", 5), "Sharpness V");
        assert_eq!(enchant_display_name("infinity", 1), "Infinity");
        assert_eq!(enchant_display_name("curse_of_binding", 1),
                   "Curse Of Binding");
        // Ghost levels read as the bare name, no trailing
        // space from the empty roman numeral.
        assert_eq!(enchant_display_name("sharpness", 0),
                   "Sharpness");
        assert_eq!(enchant_display_name("sharpness", -2),
                   "Sharpness");
        assert_eq!(enchant_display_name("infinity", 0),
                   "Infinity");
        assert!(enchant_is_curse("curse_of_vanishing"));
    }
}

// BH-lane13 part 2: Velors enchant_from_provider (loot/trade/mob
// gear) + missing enchant side-effects + costed anvil combine.
// Velors providers: Single{enchant,level}, ByCost{pool,cost},
// ByCostWithDifficulty{pool,min_cost,max_cost_span} where
// top = min + special*span, cost uniform in min..=top, then
// Bedrock selection over the pool. Treasure enchants ARE allowed
// from providers (loot books, villager trades) unlike the table.
// ADOPTION (not live): call where an enchanted_book / gear stack
// is generated without a table -- entities `trade_table`
// librarian book offers (sell side needs per-offer enchants in
// trade_ui_data/execute_trade) and structure/mob loot generation;
// no such generation exists yet, books currently arrive plain.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EnchantProvider<'a> {
    Single { enchant: &'a str, level: i32 },
    ByCost { cost: i32 },
    ByCostWithDifficulty { min_cost: i32, max_cost_span: i32, special: f64 },
}

/// Resolve a provider for `item_name`. `pool` restricts candidates
/// (empty = all); `allow_treasure` for loot/trade pools;
/// `rolls` uniform [0,1) as in select_table_enchants. Single level
/// is clamped to 1..=max (Velors clamps, never wraps).
pub fn enchant_from_provider(
    provider: EnchantProvider,
    item_name: &str,
    pool: &[&str],
    allow_treasure: bool,
    rolls: &[f64],
) -> EnchantList {
    match provider {
        EnchantProvider::Single { enchant, level } => {
            // Single owner: `Enchantments::bedrock_single_provider`
            // (applicability + clamp over the seeded registry;
            // Java-only Sweeping Edge has no supported items there,
            // so it applies to nothing, book included).
            velors_enchants()
                .bedrock_single_provider(
                    crate::inventory::items::item_catalog(),
                    &velors_item_id(item_name),
                    enchant,
                    level,
                )
                .into_iter()
                .map(|(id, level)| {
                    (
                        id.strip_prefix("minecraft:")
                            .unwrap_or(&id)
                            .to_string(),
                        level as i32,
                    )
                })
                .collect()
        }
        EnchantProvider::ByCost { cost } => {
            select_provider_enchants(item_name, cost, pool,
                                     allow_treasure, rolls)
        }
        EnchantProvider::ByCostWithDifficulty {
            min_cost, max_cost_span, special,
        } => {
            // i64 throughout: a corrupt/huge `special` (or a
            // span at i32::MAX) saturated the f64->i32 cast
            // and then overflowed `min_cost + extra` -- panic
            // in debug, a wrapped negative top (and cost) in
            // release -- and `span + 1` overflowed at a top
            // of i32::MAX. The top now saturates at i32::MAX
            // and the rolled cost stays inside min..=top;
            // sane inputs truncate and roll exactly as
            // before. A NaN `special` reads 0 via `max`, as
            // before, so the cost is exactly `min_cost`.
            let extra = (special.max(0.0)
                * f64::from(max_cost_span.max(0))) as i64;
            let top = i64::from(min_cost)
                .saturating_add(extra)
                .min(i64::from(i32::MAX));
            let roll = sanitize_roll(
                rolls.first().copied().unwrap_or(0.5));
            let span = top - i64::from(min_cost);
            let cost = (i64::from(min_cost)
                + (roll * (span + 1) as f64) as i64)
                .min(top);
            let rest = if rolls.len() > 1 { &rolls[1..] } else { &[] };
            select_provider_enchants(item_name, cost as i32, pool,
                                     allow_treasure, rest)
        }
    }
}

/// Bedrock selection over an explicit pool (primary items, or
/// any enchant for a book), treasure gated by `allow_treasure`.
/// Same algorithm as the table: Bedrock loot/trade/mob-gear
/// generation shares it (wiki Enchantment mechanics).
pub fn select_provider_enchants(
    item_name: &str,
    cost: i32,
    pool: &[&str],
    allow_treasure: bool,
    rolls: &[f64],
) -> EnchantList {
    bedrock_select_enchants(item_name, cost, pool, allow_treasure, rolls)
}

/// Anvil combine priced the Bedrock way (wiki Anvil
/// mechanics): per sacrifice enchant, rarity multiplier x
/// the LEVEL INCREASE on the target (final level minus the
/// level already on `base`), with the book multiplier
/// halved. A brand-new enchant has initial level 0, so it
/// pays its full final level; an equal-level bump pays one
/// level's worth; a lower, equal-at-max, or otherwise
/// non-raising sacrifice pays 0. An incompatible sacrifice
/// enchant is dropped for 0 -- the +1 per incompatible
/// enchant (and charging the full resulting level) is Java
/// Edition, not Bedrock. Unknown / Sweeping Edge entries
/// likewise never merge and pay 0.
///
/// ADOPTION OWED (server.rs `anvil_output`; not live until
/// adopted): the live anvil still calls plain
/// `combine_enchants` and halves its legacy level-sum for
/// books, so the in-game cost does not change with this
/// fix. Adoption is the `anvil_station_plan` call (which
/// funnels through here) replacing that inline math; see
/// the plan's OWED note for the prior-work/creative inputs
/// it still needs.
pub fn combine_enchants_costed(
    base: &EnchantList,
    add: &EnchantList,
    from_book: bool,
) -> (EnchantList, i32) {
    let (out, _) = combine_enchants(base, add);
    let mut cost = 0i32;
    // Same collapse as `combine_enchants`: duplicate entries
    // in the one sacrifice item price once, not per copy
    // (ghosts already dropped by the collapse).
    for (name, _level) in &collapsed_sacrifice(add) {
        // Increase only, read by canonical identity on both
        // sides (`enchant_level`: bare/namespaced/curse
        // spellings, max over duplicate base entries). A
        // dropped entry (incompatible, unknown, Sweeping
        // Edge) cannot raise the final level above the
        // initial one, so its increase reads 0 even when a
        // grandfathered base entry of the same name survives
        // in the output -- presence there is not a merge and
        // charges nothing on Bedrock. The known/non-Sweeping
        // guard keeps a future merge change from ever
        // charging for a ghost enchant.
        let increase = enchant_level(&out, name)
            .saturating_sub(enchant_level(base, name))
            .max(0);
        if increase > 0
            && canonical_enchant_name(name) != "sweeping_edge"
            && enchant_known(name)
        {
            cost = cost.saturating_add(
                anvil_enchant_cost(name, increase, from_book));
        }
    }
    (out, cost)
}

// Enchant side-effects, Velors-evaluated (wave 3; items.rs
// already has impaling/loyalty/channeling/power/punch/flame/
// quick-charge -- those magnitudes live outside this lane and
// still need the same treatment there).

/// Bane of Arthropods: Slowness IV on arthropods, duration from
/// Velors's `level_value` over the registry post-attack
/// apply-mob-effect bounds (1.0-1.5 s). `roll` in [0,1) picks a
/// whole tick in 20..=30; 0 = not arthropod / no enchant. The
/// target-class gate is the Bedrock boundary.
pub fn bane_slowness_ticks(level: i32, target_class: &str, roll: f64) -> i64 {
    if level <= 0 || target_class != "arthropod" { return 0; }
    let Some(entry) = velors_effect_entry(
        "bane_of_arthropods", "minecraft:post_attack") else {
        return 0;
    };
    let lvl = level as u32;
    let min_ticks = (f64::from(velors_items::enchant::level_value(
        &entry["effect"]["min_duration"], lvl)) * 20.0).round() as i64;
    let max_ticks = (f64::from(velors_items::enchant::level_value(
        &entry["effect"]["max_duration"], lvl)) * 20.0).round() as i64;
    let span = (max_ticks - min_ticks + 1).max(1);
    min_ticks + (sanitize_roll(roll) * span as f64) as i64
}
/// Thorns durability (caller-side): triggering piece loses 2
/// durability (before Unbreaking roll), other thorns pieces 1.
/// Soul Speed: boots take durability per block travelled on soul
/// sand/soil with the registry location-changed random-chance
/// requirement's probability (4%, Velors `level_value`;
/// permille-snapped so the exact boundary reads as before).
pub fn soul_speed_durability(level: i32, roll: f64) -> bool {
    if level <= 0 {
        return false;
    }
    let chance = velors_effect_entry(
        "soul_speed", "minecraft:location_changed")
        .map(|e| f64::from(velors_items::enchant::level_value(
            &e["requirements"]["chance"], level as u32)))
        .unwrap_or(0.0);
    let chance = (chance * 1000.0).round() / 1000.0;
    sanitize_roll(roll) < chance
}
/// Underwater dig factor: the 0.2 submerged default plus Aqua
/// Affinity's Velors `minecraft:submerged_mining_speed`
/// attribute addition (0.8), i.e. Aqua Affinity removes the 5x
/// penalty entirely. Dry head: no factor.
pub fn underwater_dig_factor(aqua_affinity: bool, head_in_water: bool) -> f64 {
    if !head_in_water {
        1.0
    } else {
        0.2 + velors_attribute_add(
            "aqua_affinity", i32::from(aqua_affinity),
            "minecraft:submerged_mining_speed")
    }
}
/// Respiration: once air is empty, drowning damage lands with
/// probability 1/(1 + oxygen bonus) per tick (`roll` in [0,1));
/// the bonus is Velors-evaluated, as in `respiration_air_ticks`.
pub fn respiration_drown_damage(level: i32, roll: f64) -> bool {
    let bonus = velors_attribute_add(
        "respiration", level, "minecraft:oxygen_bonus");
    sanitize_roll(roll) < 1.0 / (1.0 + bonus)
}
/// Depth Strider swim-speed factor toward land speed: base water
/// drag leaves ~51% speed (Bedrock boundary conversion); each
/// level closes the gap by Velors's
/// `minecraft:water_movement_efficiency` attribute addition
/// (level/3, levels clamp to the vanilla 0..=3 range). The
/// fraction is evaluated in f64 (`velors_attribute_add_f64`):
/// through Velors's f32 `level_value` plus the micro-unit
/// snap it read 0.333333 at level I, so the factor landed
/// ~1.6e-7 short of 0.51 + 0.49/3 instead of exact.
pub fn depth_strider_swim_factor(level: i32) -> f64 {
    let level = level.clamp(0, 3);
    let efficiency = velors_attribute_add_f64(
        "depth_strider", level,
        "minecraft:water_movement_efficiency")
        .unwrap_or_else(|| velors_attribute_add(
            "depth_strider", level,
            "minecraft:water_movement_efficiency"));
    DEPTH_STRIDER_BASE_FACTOR
        + (1.0 - DEPTH_STRIDER_BASE_FACTOR) * efficiency
}
/// Depth Strider as a multiplier on an EXISTING water speed
/// (one that already embeds water drag): `factor / 0.51`,
/// 1.0 at no enchant to ~1.96 at III. This is the form a
/// swim-target caller must use; multiplying such a target by
/// `depth_strider_swim_factor` itself would SLOW the player
/// at every level below III. Owner for
/// `worn_movement_speed_plan`; `worn_enchant_factors`
/// derives the same quotient from its already-computed
/// factor instead of re-evaluating it through here.
fn depth_strider_swim_multiplier(level: i32) -> f64 {
    depth_strider_swim_factor(level) / DEPTH_STRIDER_BASE_FACTOR
}

// ---------------------------------------------------------------------------
// Production surface for the six zero-caller wave-3 helpers
// plus the mending pick + furnace XP plans below (mending
// adopted by server XpPickup 2026-12-16; furnace XP still
// owed -- see each plan). Each subsystem gets ONE call site
// shape here, taking Bedrock boundary data only (enchant
// lists as stored, target short name, caller rolls) and
// returning plain values; magnitudes stay Velors-evaluated
// inside the helpers above, and no Java catalog value enters
// through this surface (weapon/armor tables stay
// Bedrock-local, see `weapon_damage`).
// ---------------------------------------------------------------------------

/// Bedrock base air (ticks) Respiration extends; also player.rs
/// `MAX_AIR_TICKS`. The drain model below encodes the extension
/// as slower drain, so the capacity must not be applied on top.
pub const RESPIRATION_BASE_AIR_TICKS: i64 = 300;
/// Sneak speed as a fraction of walk speed with no Swift Sneak
/// (player.rs `SNEAK_SPEED = WALK_SPEED * 0.3`).
pub const SWIFT_SNEAK_BASE_FACTOR: f64 = 0.3;
/// Swim speed as a fraction of land speed with no Depth Strider
/// (the boundary constant inside `depth_strider_swim_factor`).
pub const DEPTH_STRIDER_BASE_FACTOR: f64 = 0.51;

/// The worn-armor levels the wave-3 movement/air helpers need,
/// extracted from the CORRECT slots in one place so the caller
/// cannot read Swift Sneak off boots or Depth Strider off
/// leggings: helmet = respiration + aqua affinity, leggings =
/// swift sneak, boots = depth strider.
///
/// CALLER CONTRACT (player.rs; not live until adopted):
/// pass `inv.enchantments_of` for armor slots 0 (helmet),
/// 2 (leggings) and 3 (boots) -- the same indices the live
/// `armor_enchant_level(0, "aqua_affinity")` /
/// `armor_enchant_level(3, "frost_walker"|"soul_speed")`
/// calls already use; an empty slot is an empty list, never
/// the chestplate (slot 1) list. Bare and namespaced stored
/// names both read; duplicate entries take the max. Levels
/// are clamped to >= 0 here (a corrupt/NBT negative level
/// must not invert the air drain); over-levels are preserved
/// and clamped by the factor helpers where vanilla caps
/// (Swift Sneak / Depth Strider at III), while Respiration
/// keeps scaling, matching the live inline drain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WornEnchantLevels {
    pub respiration: i32,
    pub aqua_affinity: bool,
    pub swift_sneak: i32,
    pub depth_strider: i32,
}

impl WornEnchantLevels {
    pub fn from_armor(
        helmet: &EnchantList,
        leggings: &EnchantList,
        boots: &EnchantList,
    ) -> Self {
        Self {
            respiration: enchant_level(helmet, "respiration")
                .max(0),
            aqua_affinity:
                enchant_level(helmet, "aqua_affinity") > 0,
            swift_sneak: enchant_level(leggings, "swift_sneak")
                .max(0),
            depth_strider:
                enchant_level(boots, "depth_strider").max(0),
        }
    }
}

/// All worn-enchant magnitudes for one tick, Velors-evaluated
/// through the helpers. Field semantics are the contract; the
/// owed call sites must not re-derive or stack them:
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WornEnchantFactors {
    /// Effective air capacity at this Respiration level
    /// (300 x (1 + level)). DISPLAY / alternative-model value
    /// only: the live player model keeps capacity at 300 and
    /// drains slower (`respiration_air_drain`); applying both
    /// double-counts the extension.
    pub respiration_air_ticks: i64,
    /// Air drained per tick as a fraction of one air tick:
    /// `300 / respiration_air_ticks` = 1/(1 + level), exactly
    /// the value player.rs `tick_survival` computes inline as
    /// `air_debt += 1.0 / (respiration + 1)`. Replacing that
    /// line with this field is semantics-preserving and makes
    /// the magnitude Velors-evaluated.
    pub respiration_air_drain: f64,
    /// Submerged mining factor: 0.2 without Aqua Affinity,
    /// 1.0 with it or with a dry head. player.rs
    /// `mining_modifiers` currently encodes this as
    /// `submerged_mining_speed: (head_in_water && aqua == 0)
    /// .then_some(0.2)`; `head_in_water.then_some(factor as
    /// f32)` is identical (Velors mining multiplies by the
    /// factor when Some, and by nothing -- i.e. 1.0 -- when
    /// None).
    pub underwater_dig_factor: f64,
    /// Sneak speed as a fraction of WALK speed (0.3 base,
    /// +0.15/level, cap 0.85). Multiply `WALK_SPEED`, never
    /// `SNEAK_SPEED` (that would apply the 0.3 twice).
    pub swift_sneak_factor: f64,
    /// Swim speed as a fraction of LAND speed (0.51 base,
    /// 1.0 at Depth Strider III).
    pub depth_strider_swim_factor: f64,
    /// The same Depth Strider magnitude as a multiplier on the
    /// EXISTING water speed (`factor / 0.51`, 1.0..~1.96):
    /// player.rs `physics_step` swim targets (1.4 wade / 2.2
    /// sprint-swim) already embed water drag, so multiplying
    /// them by `depth_strider_swim_factor` would slow the
    /// player; multiplying by this field preserves the current
    /// no-enchant calibration and reaches ~walk speed at III.
    pub depth_strider_swim_multiplier: f64,
}

/// One-call worn-enchant evaluation for the player tick.
///
/// OWED (player.rs, exact sites; not live until done):
/// 1. `tick_survival` air branch: replace the inline
///    `1.0 / (respiration + 1) as f32` drain with
///    `respiration_air_drain`; keep `MAX_AIR_TICKS` at 300
///    (see the capacity warning on the field).
/// 2. `mining_modifiers`: `submerged_mining_speed =
///    head_in_water.then_some(underwater_dig_factor as f32)`.
/// 3./4. `physics_step` ground + water speed selection:
///    adopt `worn_movement_speed_plan` below in ONE call
///    (it encodes the sneaking/blocking split and the
///    water-only Depth Strider multiplier); do not hand-wire
///    `swift_sneak_factor` / `depth_strider_swim_multiplier`
///    at the site, that is how the two traps there bite.
/// Levels come from `WornEnchantLevels::from_armor` over
/// `inv.enchantments_of` of armor slots 0/2/3 (empty list for
/// an empty slot), or the existing `armor_enchant_level`
/// accessors feeding the struct fields directly.
pub fn worn_enchant_factors(
    levels: WornEnchantLevels,
    head_in_water: bool,
) -> WornEnchantFactors {
    let air_ticks = respiration_air_ticks(levels.respiration);
    let swim_factor = depth_strider_swim_factor(levels.depth_strider);
    WornEnchantFactors {
        respiration_air_ticks: air_ticks,
        respiration_air_drain:
            RESPIRATION_BASE_AIR_TICKS as f64 / air_ticks as f64,
        underwater_dig_factor: underwater_dig_factor(
            levels.aqua_affinity, head_in_water),
        swift_sneak_factor: swift_sneak_factor(levels.swift_sneak),
        depth_strider_swim_factor: swim_factor,
        // `depth_strider_swim_multiplier(level)` is by
        // definition `depth_strider_swim_factor(level) /
        // DEPTH_STRIDER_BASE_FACTOR`, and `swim_factor` is
        // that factor already: divide it instead of
        // re-evaluating the Velors attribute (carrier-stack
        // build + registry lookup) a second time per tick.
        // Bit-identical quotient, one evaluation.
        depth_strider_swim_multiplier:
            swim_factor / DEPTH_STRIDER_BASE_FACTOR,
    }
}

/// Speeds and state the worn movement plan needs, in the
/// caller's own calibration (blocks/second, BEFORE the
/// caller's per-tick `/ 20.0`): player.rs passes `WALK_SPEED`
/// / `SPRINT_SPEED` and its swim targets 1.4 (wade) / 2.2
/// (sprint-swim) / 0.9 (lava), so adopting the plan changes
/// nothing at no enchant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WornMovementSpeedInput {
    pub walk_speed: f64,
    pub sprint_speed: f64,
    pub sneaking: bool,
    pub blocking: bool,
    pub sprinting: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub wade_swim_target: f64,
    pub sprint_swim_target: f64,
    pub lava_swim_target: f64,
}

/// Ground speed and swim target for one tick, Swift Sneak /
/// Depth Strider already applied. `swim_target` is 0.0 when
/// dry (no medium, nothing to shape toward).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WornMovementSpeedPlan {
    pub ground_speed: f64,
    pub swim_target: f64,
}

/// One-call Swift Sneak + Depth Strider wiring for the player
/// tick. Both enchants are DEAD in-game today: player
/// `physics_step` selects fixed `SNEAK_SPEED` for
/// `sneaking || blocking` and fixed swim targets, never
/// reading either level. This surface reads Swift Sneak off
/// the LEGGINGS list and Depth Strider off the BOOTS list
/// only (bare/namespaced, duplicate max, clamped at III by
/// the factor helpers), so a swapped slot cannot count.
///
/// The two traps it exists to encode:
/// - Sneaking is `walk_speed * swift_sneak_factor` (0.3 base
///   already inside the factor; multiplying a sneak speed by
///   it would apply 0.3 twice). Blocking WITHOUT sneaking
///   keeps the plain 0.3 pace even at Swift Sneak III -- the
///   enchant raises the sneak pace, not the shield pace.
///   Sneaking while blocking takes the sneak pace. Sneak /
///   block beat sprint, matching the live selection order.
/// - Depth Strider scales the EXISTING water target by
///   `depth_strider_swim_multiplier` (1.0..~1.96), never by
///   the raw 0.51..1.0 factor, and in WATER only: lava keeps
///   its target untouched at any level (lava wins if both
///   medium flags are somehow set, as in the live match).
/// Non-finite or negative input speeds read as 0, never NaN
/// into the velocity shaping.
///
/// OWED (player.rs `physics_step`, not live until adopted):
/// pass `inv.enchantments_of` armor slots 2 (leggings) and
/// 3 (boots), `WALK_SPEED` / `SPRINT_SPEED`, the live state
/// flags, and targets 1.4 / 2.2 / 0.9; replace the
/// `sneaking || blocking -> SNEAK_SPEED` selection with
/// `ground_speed` and the swim-target match with
/// `swim_target`, keeping the existing `/ 20.0` and the
/// attribute / ground-factor scaling after it.
pub fn worn_movement_speed_plan(
    leggings: &EnchantList,
    boots: &EnchantList,
    input: WornMovementSpeedInput,
) -> WornMovementSpeedPlan {
    fn sane(speed: f64) -> f64 {
        if speed.is_finite() { speed.max(0.0) } else { 0.0 }
    }
    let walk = sane(input.walk_speed);
    let ground_speed = if input.sneaking {
        walk * swift_sneak_factor(
            enchant_level(leggings, "swift_sneak"))
    } else if input.blocking {
        walk * SWIFT_SNEAK_BASE_FACTOR
    } else if input.sprinting {
        sane(input.sprint_speed)
    } else {
        walk
    };
    let swim_target = if input.in_lava {
        sane(input.lava_swim_target)
    } else if input.in_water {
        let base = if input.sprinting {
            sane(input.sprint_swim_target)
        } else {
            sane(input.wade_swim_target)
        };
        base * depth_strider_swim_multiplier(
            enchant_level(boots, "depth_strider"))
    } else {
        0.0
    };
    WornMovementSpeedPlan { ground_speed, swim_target }
}

/// Drowning-damage roll for one tick at empty air, gated so a
/// caller cannot roll it with air remaining.
///
/// MODEL CONFLICT, owed decision (player.rs `tick_survival`):
/// the live model drains slower with Respiration AND damages
/// deterministically every 20 ticks below 0 air. This roll
/// (damage with probability 1/(1 + level) per empty-air tick)
/// is the other vanilla-shaped model; stacking it on the live
/// cadence double-counts Respiration. Adopt it only by
/// REPLACING the `air_ticks <= -20` cadence with a per-tick
/// roll at `air_ticks <= 0` (keeping the slower drain), or
/// keep the cadence and do not call this. Either is defensible;
/// silently doing both is not.
pub fn respiration_drown_due(
    level: i32,
    air_empty: bool,
    roll: f64,
) -> bool {
    air_empty && respiration_drown_damage(level, roll)
}

/// Bane of Arthropods slowness to apply on a landed melee hit:
/// Slowness IV (amplifier 3, read from the registry definition,
/// not hardcoded) for 20..=30 ticks. None = no Bane, or the
/// target is not an arthropod (`mob_target_class` is the
/// Bedrock boundary gate; the Velors definition carries no
/// entity predicate, so this gate is load-bearing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaneSlowness {
    pub amplifier: i32,
    pub ticks: i64,
}

/// Movement-speed multiplier for a Slowness amplifier:
/// vanilla -15% per level, `1 - 0.15 x (amplifier + 1)`,
/// floored at 0 (amplifier >= 6 immobilises; a negative
/// amplifier reads as I, never as a speed-up; a corrupt
/// `i32::MAX` amplifier immobilises too -- the `+ 1` runs
/// in f64, where the i32 form overflowed: panic in debug,
/// a wrapped negative level and a huge speed-up factor in
/// release). Amplifier 0
/// is exactly 0.85 -- the flat factor entities `move_toward`
/// applies today -- and Bane's amplifier 3 is 0.40. This is
/// the factor the owed amplifier storage must scale by;
/// until it exists, applying Bane via the amplifier-less
/// `apply_mob_effect` delivers 0.85 while claiming IV.
pub fn slowness_speed_factor(amplifier: i32) -> f64 {
    (1.0 - 0.15 * (f64::from(amplifier.max(0)) + 1.0)).max(0.0)
}

impl BaneSlowness {
    /// Speed multiplier while this effect is active
    /// (`slowness_speed_factor(self.amplifier)`).
    pub fn speed_factor(&self) -> f64 {
        slowness_speed_factor(self.amplifier)
    }
}

/// Merge an incoming Bane proc into the mob's stored
/// slowness, vanilla effect rules (same shape player.rs
/// `apply_effect` already uses): a stronger amplifier
/// replaces, an equal amplifier keeps the longer remaining
/// duration, a weaker one never downgrades the stored
/// effect. The caller stores the returned pair as ONE
/// (amplifier, ticks-left) value and decrements ticks;
/// storing ticks alone (today's brain memory) is the
/// blocker, not a valid adoption of this contract.
pub fn bane_slowness_merge(
    current: Option<BaneSlowness>,
    incoming: BaneSlowness,
) -> BaneSlowness {
    match current {
        None => incoming,
        Some(cur) if incoming.amplifier > cur.amplifier => incoming,
        Some(cur) if incoming.amplifier == cur.amplifier => {
            BaneSlowness {
                amplifier: cur.amplifier,
                ticks: cur.ticks.max(incoming.ticks),
            }
        }
        Some(cur) => cur,
    }
}

/// OWED (entities.rs / server.rs; not live until done):
/// 1. entities `player_attack_mob`: after `damage_mob` returns
///    `dealt > 0.0` (same gate as Fire Aspect there), call
///    `bane_slowness_effect(&player.held_enchants, &e.short,
///    e.rng.next_f64())` and apply on Some.
/// 2. Applying honestly needs amplifier storage that does not
///    exist yet (wave-5 re-verified): entities
///    `apply_mob_effect(e, name, ticks, ctx)` takes no
///    amplifier, the `effect_slowness` brain memory stores
///    none, and `move_toward` scales speed by a flat 0.85
///    while it is present (Slowness I), where IV is 0.40.
///    Add the amplifier to `apply_mob_effect` + the stored
///    effect, merge re-procs with `bane_slowness_merge`, and
///    scale movement by `slowness_speed_factor(amplifier)`
///    (0.85 at amplifier 0, so existing level-I sources keep
///    today's calibration); also send the mob effect packet
///    to seers with the SAME amplifier (server plugin path's
///    `mob_effect_raw` is the existing pattern -- it already
///    sends the amplifier on the wire while dropping it for
///    the brain, the exact disagreement to avoid). Until
///    that storage lands, do NOT wire Bane through today's
///    `apply_mob_effect`: it would claim IV, deliver I.
/// 3. PvP arm (server `player_attack_mob`): target class is
///    never arthropod, so no Bane there -- do not wire it.
pub fn bane_slowness_effect(
    weapon: &EnchantList,
    target_short: &str,
    roll: f64,
) -> Option<BaneSlowness> {
    let level = enchant_level(weapon, "bane_of_arthropods");
    let ticks = bane_slowness_ticks(
        level, mob_target_class(target_short), roll);
    if ticks <= 0 {
        return None;
    }
    let entry = velors_effect_entry(
        "bane_of_arthropods", "minecraft:post_attack")?;
    let amplifier = velors_items::enchant::level_value(
        &entry["effect"]["min_amplifier"], level as u32)
        .round() as i32;
    Some(BaneSlowness { amplifier, ticks })
}

/// One equipped stack as a mending candidate: plain Bedrock
/// boundary data (current damage + whether it carries Mending),
/// built by the caller from its slot tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MendingCandidate {
    pub damage: i32,
    pub has_mending: bool,
}

/// Build a candidate from a stack's damage and enchant list.
pub fn mending_candidate_of(
    damage: i32,
    enchants: &EnchantList,
) -> MendingCandidate {
    MendingCandidate {
        damage,
        has_mending: enchant_level(enchants, "mending") > 0,
    }
}

/// The stack one XP orb repairs: `index` is into the caller's
/// candidate slice (original position, not the filtered
/// position), with the repair arithmetic already applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MendingPick {
    pub index: usize,
    pub restored: i32,
    pub xp_consumed: i32,
    pub xp_to_levels: i32,
}

/// Pick uniformly among DAMAGED mending candidates (undamaged
/// or non-mending stacks are never picked, however the caller
/// built the slice) and compute the repair. None = no eligible
/// candidate or no XP: the whole orb goes to levels.
///
/// Invariants the caller may rely on (all test-pinned):
/// `index` is the ORIGINAL slice position; `restored` never
/// exceeds that candidate's damage (subtracting it cannot
/// drive damage negative); `xp_consumed + xp_to_levels`
/// equals the orb value exactly (no XP created or lost);
/// `roll` outside [0, 1) clamps instead of panicking or
/// picking out of range. The caller owns index alignment:
/// build the slice in the fixed slot order below with a
/// placeholder candidate per empty slot, or `index` will
/// point at the wrong stack.
///
/// ADOPTED (server.rs, re-verified 2026-12-16 by qualified
/// grep; not phone-proven): the `XpPickup` arm of
/// `apply_entity_event` collects candidates in the fixed slot
/// order held / offhand / armor 0..4 via
/// `mending_candidate_of` (empty slot = placeholder, indices
/// aligned with its stack-id list), calls this plan with
/// `self.rng.f64()`, subtracts `restored` from the picked
/// stack's `damage` side-table entry, adds only
/// `xp_to_levels` to `xp_total`, and syncs inventory on a
/// repair; on None (or a stale pick that no longer resolves)
/// the whole orb goes to levels. Vanilla picks among
/// equipped + held only -- backpack stacks are not
/// candidates, and the server collector honours that. The
/// old standalone uniform-index helper (`mending_candidate`)
/// was DELETED as a duplicate surface: its only caller was
/// this plan, so the uniform roll is inlined below.
pub fn mending_pick(
    candidates: &[MendingCandidate],
    xp_orb: i32,
    roll: f64,
) -> Option<MendingPick> {
    if xp_orb <= 0 {
        return None;
    }
    // Two passes over the caller's slice (count, then the
    // picked eligible entry) instead of collecting the
    // eligible indices into a fresh `Vec` on every XP orb:
    // the candidate slice is a fixed handful of slots, so
    // the allocation bought nothing. The ordinal-to-index
    // mapping is identical -- `nth(picked)` over the same
    // filter in the same order the collected list held.
    let eligible = |c: &MendingCandidate| {
        c.has_mending && c.damage > 0
    };
    let eligible_count =
        candidates.iter().filter(|c| eligible(c)).count();
    if eligible_count == 0 {
        return None;
    }
    // Uniform among eligible (vanilla); roll outside [0, 1)
    // clamps instead of picking out of range.
    let picked = ((sanitize_roll(roll)
        * eligible_count as f64) as usize)
        .min(eligible_count - 1);
    let index = candidates.iter().enumerate()
        .filter(|(_, c)| eligible(c))
        .nth(picked)
        .map(|(index, _)| index)?;
    let (restored, xp_consumed, xp_to_levels) =
        mending_repair(candidates[index].damage, xp_orb);
    Some(MendingPick {
        index,
        restored,
        xp_consumed,
        xp_to_levels,
    })
}
/// One furnace-family XP payout (furnace / blast furnace /
/// smoker share the stored-XP pool): whole XP orbs to spawn
/// now, and what stays stored afterwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FurnaceXpPlan {
    /// XP orb value to spawn at the furnace / player.
    pub xp_orbs: i32,
    /// Stored XP left after the payout (always 0.0: a payout
    /// drains the pool, fraction included -- see below).
    pub xp_remaining: f32,
}

/// Convert a furnace's stored fractional XP into an orb
/// payout, vanilla shape: `floor(stored)` orbs guaranteed,
/// plus one more with probability equal to the fractional
/// part (`roll` in [0, 1); outside clamps). The fraction is
/// NOT banked: 0.7 stored (one iron smelt) pays 1 orb 70% of
/// the time and 0 otherwise, and the pool empties either
/// way. Banking the fraction instead would make single-item
/// takes pay nothing until the pool crosses 1.0, which is
/// not vanilla. Corrupt stored values (negative / NaN /
/// infinite) pay 0 and drain to 0; absurd pools saturate at
/// `i32::MAX` orbs rather than wrapping.
///
/// OWED (containers.rs + server.rs; NOT LIVE until adopted,
/// re-verified 2026-12-16): today taking the result pays NO
/// XP at all -- `ContainerEntity::take_result_xp` drains the
/// pool but has zero callers -- and the three block-break
/// sites each duplicate `if xp_stored >= 1.0 { spawn
/// xp_stored as i32 }`, truncating the fraction away (a
/// furnace broken at 0.7 stored pays nothing, forever).
/// Adoption: (1) result-take path calls
/// `furnace_xp_plan(entity.take_result_xp(), rng roll)` and
/// spawns `xp_orbs` at the player (skip the spawn at 0);
/// (2) each break site replaces its truncated duplicate
/// with the same one call over the broken entity's
/// `xp_stored`, deleting all three copies; (3) hopper /
/// automation extraction must NOT call this -- vanilla pays
/// only on a player take or on break, the pool survives
/// hopper pulls. Per-recipe XP amounts stay owned by
/// crafting `cook_result`; this plan owns only the
/// stored-fraction -> orbs conversion.
pub fn furnace_xp_plan(stored_xp: f32, roll: f64) -> FurnaceXpPlan {
    if !stored_xp.is_finite() || stored_xp <= 0.0 {
        return FurnaceXpPlan { xp_orbs: 0, xp_remaining: 0.0 };
    }
    let whole = stored_xp.floor();
    let fraction = f64::from(stored_xp - whole);
    let bonus = i64::from(
        fraction > 0.0 && sanitize_roll(roll) < fraction);
    let xp_orbs = (whole as i64).saturating_add(bonus)
        .clamp(0, i64::from(i32::MAX)) as i32;
    FurnaceXpPlan { xp_orbs, xp_remaining: 0.0 }
}

// Feather Falling has ONE model in this file: the EPF path in
// `protection_epf` (Velors damage_protection). The old local
// fall-distance shrink duplicate was deleted in wave 3 -- do not
// re-add a second fall model beside it.
/// Frost Walker ice: forms only on still water source blocks with
/// air above, never in warm biomes where water cannot freeze, and
/// melts after a random 60-120s (age ticks supplied by caller).
pub fn frost_walker_can_form(
    level: i32,
    water_source: bool,
    air_above: bool,
    biome_can_freeze: bool,
) -> bool {
    level > 0 && water_source && air_above && biome_can_freeze
}


// ---------------------------------------------------------------------------
// Production surfaces, wave-8: one call-site shape per zero-caller
// cluster (see the header WIRING AUDIT). Plain Bedrock boundary
// data in, plain values out; every magnitude/gate below is the
// existing helper, funnelled -- no second copy of any rule.
// NOT LIVE until the owed site named on each surface calls it.
// ---------------------------------------------------------------------------

/// One enchanting-table take, fully gated and priced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnchantTableTake {
    pub slot: i32,
    /// Lapis to deduct (slot+1; creative deducts nothing --
    /// the caller skips deduction in creative, this field is
    /// still the survival price).
    pub lapis_cost: i32,
    /// Levels to deduct (slot+1, NOT the displayed
    /// requirement, which is only the gate).
    pub level_cost: i32,
    pub enchants: EnchantList,
}

/// Gate + price + select one table slot in one call:
/// `enchant_table_can_enchant` (unenchanted, enchantable
/// input), `enchant_slot_allowed` (requirement/lapis, or
/// creative), `enchant_slot_charge`, `select_table_enchants`.
/// None = refuse the take (already enchanted, unenchantable,
/// bad slot, requirement/lapis short, or selection empty).
///
/// OWED (server.rs take handler; not live until adopted):
/// slot gate/charge are already called there; the missing
/// half is the input gate -- an already-enchanted or
/// unenchantable stack must refuse. `requirement` must be
/// the displayed cost for this slot from
/// `enchant_table_costs` and `rolls` the same seeded rolls
/// option generation used, or preview and take diverge.
/// On Some: deduct lapis/levels (survival), write enchants,
/// reroll the enchant seed.
#[allow(clippy::too_many_arguments)]
pub fn enchant_table_take_plan(
    item_name: &str,
    existing: &EnchantList,
    slot: i32,
    requirement: i32,
    player_level: i32,
    lapis: i32,
    creative: bool,
    rolls: &[f64],
) -> Option<EnchantTableTake> {
    if !enchant_table_can_enchant(item_name, existing)
        || !enchant_slot_allowed(
            slot, requirement, player_level, lapis, creative)
    {
        return None;
    }
    let (lapis_cost, level_cost) = enchant_slot_charge(slot)?;
    let enchants = select_table_enchants(item_name, requirement, rolls);
    if enchants.is_empty() {
        return None;
    }
    Some(EnchantTableTake { slot, lapis_cost, level_cost, enchants })
}

/// One anvil combine (book/item onto base, optional rename),
/// priced with prior-work penalties. `rename_only` plans do
/// not accumulate penalty and must not consume a second
/// input (there is none by construction).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnvilPlan {
    pub enchants: EnchantList,
    /// Custom name to write (None = default name).
    pub name_to_write: Option<String>,
    pub level_cost: i32,
    pub next_uses: i32,
    pub rename_only: bool,
}

/// Anvil combine through the exact-cost helpers:
/// `combine_enchants_costed` (Bedrock increase-only cost:
/// rarity multipliers, book half, incompatible drops cost
/// 0 -- the +1 is Java), `anvil_rename_plan`,
/// `anvil_total_cost` / `anvil_rename_only_cost` (both
/// prior-work penalties, >39 refused in survival, rename-only
/// included), `anvil_next_uses`. None = no operation (rename
/// unchanged with no add input, combine changed nothing and
/// no rename charged, name over the 30-char cap) or Too
/// Expensive. `requested_name` None = name box untouched.
///
/// OWED (server.rs `anvil_output`; not live until adopted):
/// it still calls plain `combine_enchants` and halves the
/// level-sum for books, charges rename by hand, and tracks
/// NO prior-work uses. Adoption needs uses side-data on the
/// stack (+ persistence/NBT, rename-at-0-uses tag rule on
/// `anvil_prior_work_cost`) feeding `uses_a`/`uses_b`, then
/// this plan replaces the combine+rename+cost block; the
/// caller still owns consumed counts, the same-item
/// durability merge (+12%, not an enchant rule), and the
/// no-work preview output.
#[allow(clippy::too_many_arguments)]
pub fn anvil_combine_plan(
    base: &EnchantList,
    add: &EnchantList,
    from_book: bool,
    uses_a: i32,
    uses_b: i32,
    current_name: Option<&str>,
    requested_name: Option<&str>,
    creative: bool,
) -> Option<AnvilPlan> {
    let (name_to_write, charged) = match requested_name {
        Some(requested) => anvil_rename_plan(current_name, requested)?,
        None => (current_name.map(str::to_string), false),
    };
    if add.is_empty() {
        // Rename-only: unchanged name is no operation at all.
        let requested = requested_name?;
        let level_cost = anvil_rename_only_cost(
            uses_a, current_name, requested, creative)?;
        return Some(AnvilPlan {
            enchants: base.clone(),
            name_to_write,
            level_cost,
            next_uses: anvil_next_uses(uses_a, 0, true),
            rename_only: true,
        });
    }
    let (enchants, work_cost) =
        combine_enchants_costed(base, add, from_book);
    if enchants == *base && !charged {
        return None;
    }
    let level_cost = anvil_total_cost(
        uses_a, uses_b, work_cost, charged, creative)?;
    Some(AnvilPlan {
        enchants,
        name_to_write,
        level_cost,
        next_uses: anvil_next_uses(uses_a, uses_b, false),
        rename_only: false,
    })
}

/// One anvil material repair (units of repair material,
/// optional rename), priced with the target's prior-work
/// penalty. A material repair always accumulates penalty,
/// rename or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnvilMaterialPlan {
    pub units_consumed: i32,
    /// Remaining durability after repair (caller converts
    /// back to damage = max - remaining).
    pub remaining_after: i32,
    pub name_to_write: Option<String>,
    pub level_cost: i32,
    pub next_uses: i32,
}

/// OWED (server.rs `anvil_output` material arm; not live
/// until adopted): it repairs inline at floor(max/4) per
/// unit, while `anvil_material_repair` (items.rs already
/// delegates to it) restores ceil(25% of max) per unit --
/// adopting this plan deliberately changes per-unit repair
/// for maxima not divisible by 4 (diamond pickaxe 390 ->
/// 391); verify against vanilla/BDS before flipping, do not
/// flip silently. Needs the same uses side-data as
/// `anvil_combine_plan`. `remaining` is remaining
/// durability, not damage.
#[allow(clippy::too_many_arguments)]
pub fn anvil_material_plan(
    max_durability: i32,
    remaining: i32,
    units_available: i32,
    uses: i32,
    current_name: Option<&str>,
    requested_name: Option<&str>,
    creative: bool,
) -> Option<AnvilMaterialPlan> {
    let (units_consumed, remaining_after, work_cost) =
        anvil_material_repair(
            max_durability, remaining, units_available)?;
    let (name_to_write, charged) = match requested_name {
        Some(requested) => anvil_rename_plan(current_name, requested)?,
        None => (current_name.map(str::to_string), false),
    };
    let level_cost =
        anvil_total_cost(uses, 0, work_cost, charged, creative)?;
    Some(AnvilMaterialPlan {
        units_consumed,
        remaining_after,
        name_to_write,
        level_cost,
        next_uses: anvil_next_uses(uses, 0, false),
    })
}

/// What sits in the anvil's second slot, classified by the
/// caller (it owns item names: enchanted book vs same item vs
/// `repair_material` match). The plan owns all the math.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnvilSecond<'a> {
    /// Empty second slot: rename-only (or no operation).
    None,
    /// Enchanted book: its stored enchants.
    Book(&'a EnchantList),
    /// Same item: its enchants and its damage (server side-data
    /// shape, i64; clamped to 0..=max_durability by the plan).
    SameItem { enchants: &'a EnchantList, damage: i64 },
    /// Repair material stack: units available to consume.
    Material { units_available: i32 },
}

/// One complete anvil operation in server `anvil_output`
/// output shape: write `enchants` / `name_to_write` /
/// `damage_after` into the output side data, consume
/// `consumed_second` from the second slot (the base is always
/// consumed 1), charge `level_cost` XP levels, store
/// `next_uses` as the output's prior-work uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnvilStationPlan {
    pub enchants: EnchantList,
    /// Custom name to write (None = default name).
    pub name_to_write: Option<String>,
    pub damage_after: i64,
    pub consumed_second: i32,
    pub level_cost: i32,
    pub next_uses: i32,
    pub rename_only: bool,
}

/// THE anvil adoption surface: one call covering every
/// `anvil_output` arm -- book combine, same-item combine
/// (durability merge: remaining_a + remaining_b + 12% of max,
/// floored, capped at max; +2 work levels only when durability
/// actually increases, plus exact enchant-transfer cost),
/// material repair, and rename-only -- priced through
/// `anvil_combine_plan` / `anvil_material_plan` /
/// `combine_enchants_costed` + `anvil_total_cost`, so rarity
/// multipliers, book halving, the Bedrock increase-only
/// enchant cost (incompatible drops cost 0; Java's +1 and
/// full-resulting-level charge do not apply), both prior-work
/// penalties, the charged-rename +1, and the >39 survival
/// refusal (rename-only included) are all exact in one place.
/// None = no operation / red cross: empty book, combine that
/// changes nothing with no charged rename, same-item pair with
/// no durability gain and no enchant change, undamaged material
/// target, unchanged rename-only name, name over the 30-char
/// cap, or Too Expensive in survival. `requested_name` None =
/// name box untouched; with an empty second slot that is also
/// None here -- the no-work cost-0 preview output stays the
/// caller's (it is a UI echo, not an operation).
///
/// OWED (server.rs `anvil_output`; not live until adopted):
/// classify the second slot into `AnvilSecond`, thread the
/// player's creative flag in (the fn takes none today), and
/// feed `uses_a`/`uses_b` from new prior-work side data
/// (+ persistence/NBT, rename-at-0-uses tag rule on
/// `anvil_prior_work_cost`); until that state exists pass 0/0
/// and every other number is still exact. Adoption deletes the
/// inline level-sum/halving, `2 + combine_cost`, floor-25%
/// material repair, and hand-charged rename in favour of this
/// one call -- note the material arm then restores ceil(25%)
/// per unit (see `anvil_material_plan`: verify vs BDS, do not
/// flip silently). The take handler's `xp_cost >= 40` refusal
/// becomes redundant in survival (plan is already None) but
/// must not refuse creative plans over 39.
#[allow(clippy::too_many_arguments)]
pub fn anvil_station_plan(
    max_durability: i64,
    base_enchants: &EnchantList,
    base_damage: i64,
    second: AnvilSecond<'_>,
    uses_a: i32,
    uses_b: i32,
    current_name: Option<&str>,
    requested_name: Option<&str>,
    creative: bool,
) -> Option<AnvilStationPlan> {
    let max_dur = max_durability.max(0);
    let damage = base_damage.clamp(0, max_dur);
    match second {
        AnvilSecond::None => {
            // Rename-only; untouched name box = no operation.
            requested_name?;
            let plan = anvil_combine_plan(
                base_enchants, &Vec::new(), false,
                uses_a, 0, current_name, requested_name, creative)?;
            Some(AnvilStationPlan {
                enchants: plan.enchants,
                name_to_write: plan.name_to_write,
                damage_after: damage,
                consumed_second: 0,
                level_cost: plan.level_cost,
                next_uses: plan.next_uses,
                rename_only: true,
            })
        }
        AnvilSecond::Book(add) => {
            if add.iter().all(|(_, level)| *level <= 0) {
                return None; // empty book: no operation
            }
            let plan = anvil_combine_plan(
                base_enchants, add, true,
                uses_a, uses_b, current_name, requested_name,
                creative)?;
            Some(AnvilStationPlan {
                enchants: plan.enchants,
                name_to_write: plan.name_to_write,
                damage_after: damage,
                consumed_second: 1,
                level_cost: plan.level_cost,
                next_uses: plan.next_uses,
                rename_only: false,
            })
        }
        AnvilSecond::Material { units_available } => {
            let max32 = i32::try_from(max_dur).ok()?;
            let remaining =
                i32::try_from(max_dur - damage).ok()?;
            let plan = anvil_material_plan(
                max32, remaining, units_available,
                uses_a, current_name, requested_name, creative)?;
            Some(AnvilStationPlan {
                enchants: base_enchants.clone(),
                name_to_write: plan.name_to_write,
                damage_after: max_dur
                    - i64::from(plan.remaining_after),
                consumed_second: plan.units_consumed,
                level_cost: plan.level_cost,
                next_uses: plan.next_uses,
                rename_only: false,
            })
        }
        AnvilSecond::SameItem { enchants: add, damage: dmg_b } => {
            let (name_to_write, charged) = match requested_name {
                Some(requested) => {
                    anvil_rename_plan(current_name, requested)?
                }
                None => (current_name.map(str::to_string), false),
            };
            // Durability merge (+12% of max, floored); a
            // non-damageable pair (max 0) merges enchants only.
            // The bonus splits max into hundreds + remainder
            // before scaling: `max_dur * 12 / 100` overflowed
            // for a corrupt max near i64::MAX (panic in debug,
            // a wrapped negative bonus in release), while
            // `12 * (max / 100) + 12 * (max % 100) / 100` is
            // the same floored 12% and cannot overflow.
            let damage_after = if max_dur > 0 {
                let repair_bonus = max_dur / 100 * 12
                    + max_dur % 100 * 12 / 100;
                let remaining = (max_dur - damage)
                    .saturating_add(
                        max_dur - dmg_b.clamp(0, max_dur))
                    .saturating_add(repair_bonus)
                    .min(max_dur);
                max_dur - remaining
            } else {
                0
            };
            let repaired = damage_after < damage;
            let (enchants, enchant_cost) =
                combine_enchants_costed(base_enchants, add, false);
            if !repaired && enchants == *base_enchants && !charged {
                return None;
            }
            let work_cost = enchant_cost
                .saturating_add(if repaired { 2 } else { 0 });
            let level_cost = anvil_total_cost(
                uses_a, uses_b, work_cost, charged, creative)?;
            Some(AnvilStationPlan {
                enchants,
                name_to_write,
                damage_after,
                consumed_second: 1,
                level_cost,
                next_uses: anvil_next_uses(uses_a, uses_b, false),
                rename_only: false,
            })
        }
    }
}

/// One grindstone output. `damage_after` is Some only for
/// the pair plan (repair merge); single-input damage stays
/// the caller's to carry over unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrindstonePlan {
    pub output_item: String,
    pub kept: EnchantList,
    pub xp: i32,
    /// Always 0: the grindstone resets prior-work penalty.
    pub next_uses: i32,
    pub damage_after: Option<i32>,
    /// Units consumed from the second slot (0 single, 1 pair;
    /// the first slot is always consumed 1).
    pub consumed_second: i32,
}

/// Single-input grindstone through
/// `grindstone_single_has_output` (non-curse enchant to
/// strip, or a penalty to reset; curse-only/unenchanted =
/// red cross, None), `grindstone_result`,
/// `grindstone_output_item` (enchanted book -> plain book
/// unless a curse remains), `grindstone_next_uses`.
///
/// OWED (server.rs `grindstone_output`; not live until
/// adopted): it gates single input by `curse_` name prefix
/// + zero damage, keeps `enchanted_book` as the output
/// name, and resets no penalty. `roll` must stay the
/// preview/take-stable hash roll it already derives.
pub fn grindstone_single_plan(
    item_name: &str,
    list: &EnchantList,
    prior_uses: i32,
    roll: f64,
) -> Option<GrindstonePlan> {
    if !grindstone_single_has_output(list, prior_uses) {
        return None;
    }
    let (kept, xp) = grindstone_result(list, roll);
    Some(GrindstonePlan {
        output_item: grindstone_output_item(item_name, &kept)
            .to_string(),
        kept,
        xp,
        next_uses: grindstone_next_uses(),
        damage_after: None,
        consumed_second: 0,
    })
}

/// Two-input grindstone: caller has already checked both
/// inputs are the same item type (different types never
/// combine). `merged` is both inputs' enchants concatenated
/// (non-curse duplicates each count toward XP, curses keep
/// once at the highest level -- `grindstone_result` owns
/// that), durability repair-merges via
/// `grindstone_repaired_damage` (+5% bonus; None damage for
/// non-damageable pairs like two books).
///
/// OWED (server.rs `grindstone_output` pair arm): it merges
/// durability inline with the same +5% shape and keeps the
/// first input's name verbatim; adopt for the output-item
/// and penalty-reset halves, keep its hash roll.
pub fn grindstone_pair_plan(
    item_name: &str,
    max_durability: i32,
    damage_a: i32,
    damage_b: i32,
    merged: &EnchantList,
    roll: f64,
) -> GrindstonePlan {
    let (kept, xp) = grindstone_result(merged, roll);
    GrindstonePlan {
        output_item: grindstone_output_item(item_name, &kept)
            .to_string(),
        kept,
        xp,
        next_uses: grindstone_next_uses(),
        damage_after: grindstone_repaired_damage(
            max_durability, damage_a, damage_b),
        consumed_second: 1,
    }
}

/// THE grindstone adoption surface: one call for server
/// `grindstone_output`, taking the inputs it actually has
/// (both names/enchants/damage) so the gate cannot be
/// re-derived wrong at the call site. Single input: DAMAGE
/// ALONE NEVER CREATES OUTPUT -- an unenchanted damaged item
/// and a curse-only damaged item are both nothing-to-grind
/// (red cross, None), in every curse spelling
/// (`curse_of_binding`, `minecraft:curse_of_binding`,
/// Bedrock `binding`, Java `binding_curse`, ...: identity is
/// `canonical_enchant_name`, never a `curse_` prefix test).
/// Output exists single only to strip a known non-curse
/// enchant or reset a prior-work penalty (`prior_uses > 0`;
/// pass 0 until that state exists). An enchanted book emptied
/// by stripping becomes a plain book; one still carrying a
/// curse stays an enchanted book; an already-empty enchanted
/// book is refused (no free conversion). Pair input: a
/// different second item type is refused (bare and
/// `minecraft:`-namespaced spellings of the same item are
/// the same type, as on every other surface here; a foreign
/// namespace is a different item); a same-type pair
/// repair-merges (damage DOES matter here) and strips both
/// inputs' non-curse enchants, with the same book rule.
/// `damage_after` None on single means carry `damage`
/// unchanged. `roll` must stay the caller's preview/take-
/// stable hash roll.
///
/// OWED (server.rs `grindstone_output`; not live until
/// adopted): replace its inline gate (`curse_` prefix +
/// zero-damage test, which lets unenchanted-damaged,
/// curse-only-damaged and `minecraft:curse_of_*` inputs
/// through), verbatim `first.name` output (emptied enchanted
/// book stays enchanted) and inline durability merge with
/// this one call; write `output_item`/`kept`/`xp`, consume
/// 1 + `consumed_second`, store `next_uses` once prior-work
/// state exists.
#[allow(clippy::too_many_arguments)]
pub fn grindstone_station_plan(
    item_name: &str,
    list: &EnchantList,
    damage: i32,
    prior_uses: i32,
    second: Option<(&str, &EnchantList, i32)>,
    max_durability: i32,
    roll: f64,
) -> Option<GrindstonePlan> {
    match second {
        None => {
            // Deliberately unused: single-input damage is
            // carried over, never repaired and never a
            // reason to produce output by itself.
            let _ = damage;
            grindstone_single_plan(item_name, list, prior_uses, roll)
        }
        Some((second_name, second_list, second_damage)) => {
            // Item identity is namespace-insensitive only for
            // the vanilla namespace: stacks reach here bare
            // (`diamond_sword`, NBT/command form) and
            // namespaced (`minecraft:diamond_sword`, registry
            // form), and the raw `!=` refused that same-type
            // pair as different items. A foreign namespace
            // (`foo:diamond_sword`) stays a different item --
            // `short_name` alone would merge it.
            let vanilla_id: fn(&str) -> &str = |name| {
                name.strip_prefix("minecraft:").unwrap_or(name)
            };
            if vanilla_id(second_name) != vanilla_id(item_name) {
                return None;
            }
            let merged: EnchantList = list.iter()
                .chain(second_list.iter()).cloned().collect();
            Some(grindstone_pair_plan(
                item_name, max_durability, damage, second_damage,
                &merged, roll))
        }
    }
}

/// One hit against a raised shield, fully resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShieldHitPlan {
    pub blocked_damage: f64,
    /// Damage that still lands (damage - blocked, floored 0).
    pub remaining_damage: f64,
    /// Shield durability loss for this hit (0 unless blocked
    /// damage reached the item-damage floor).
    pub durability_damage: i32,
    /// Ticks an axe hit disables the shield (0 unless the
    /// shield actually blocked an axe hit).
    pub disable_ticks: i64,
}

/// Shield resolution through the canonical preset helpers:
/// raise delay (`shield_raise_delay_ticks`), frontal arc +
/// piercing (`shield_blocks_hit`), blocked amount
/// (`shield_blocked_damage`), durability
/// (`shield_durability_damage`), axe disable
/// (`shield_disable_ticks`). A shield raised for fewer than
/// the delay ticks blocks nothing and cannot be disabled.
///
/// OWED (player.rs `shield_blocks_attack` + server shield
/// damage/disable; not live until adopted): the same preset
/// is read today through same-named copies in items.rs /
/// velors_adapter.rs and split decisions in player/server.
/// Adoption replaces that split with this one plan and
/// deletes or delegates the copies -- stacking this beside
/// them would make four owners of one rule.
pub fn shield_hit_plan(
    damage: f64,
    angle_degrees: f64,
    piercing: bool,
    attacker_item: &str,
    raised_ticks: i64,
) -> ShieldHitPlan {
    let blocking = raised_ticks >= shield_raise_delay_ticks()
        && shield_blocks_hit(angle_degrees, piercing);
    let blocked_damage = if blocking {
        shield_blocked_damage(damage, angle_degrees)
            .clamp(0.0, damage.max(0.0))
    } else {
        0.0
    };
    ShieldHitPlan {
        blocked_damage,
        remaining_damage: (damage - blocked_damage).max(0.0),
        durability_damage: shield_durability_damage(blocked_damage),
        disable_ticks: if blocked_damage > 0.0 {
            shield_disable_ticks(attacker_item)
        } else {
            0
        },
    }
}

// ---------------------------------------------------------------------------
// Survival surfaces (hunger / eat / exhaustion / sprint /
// vitals timers / drowning / fall / shield / sleep):
// one adoption-ready call shape per system, behaviour-preserving
// against the LIVE player/server paths audited 2026-12-16 (see
// header SURVIVAL AUDIT). NOT LIVE until the owed site named on
// each surface calls it and deletes its inline copy; stacking a
// plan beside the inline copy would make two owners of one rule.
// ---------------------------------------------------------------------------

/// One tick of the LIVE Bedrock air model (player
/// `tick_survival` air branch), pure: refill +4/tick to the
/// 300-tick cap and clear the debt when breathing; otherwise
/// drain `1/(respiration+1)` of a tick per tick through
/// `air_debt` (Respiration slows the drain, it does NOT raise
/// the 300 cap -- `respiration_air_ticks` is a capacity view,
/// never write it into `air_ticks`), drown for 2.0 when air
/// reaches -20 (then reset to 0, so hits land every 20 ticks),
/// and clamp air at 0 when the drowning-damage rule is off.
/// Suffocation is reported, not timed: the caller's 10-tick
/// `env_ready("suffocation")` cadence still owns when the 1.0
/// hit lands, and it can coincide with the drown hit, exactly
/// as live. `respiration_drown_due` (Java probability roll)
/// must NOT be stacked on this cadence -- that double-counts
/// Respiration; adopting it means replacing this plan's -20
/// cadence, a deliberate model change, not wiring.
///
/// OWED (player.rs `tick_survival`): replace the inline
/// air/drowning block with this plan, feeding
/// `can_breathe` (water-breathing/conduit), head-in-water-or-
/// lava, suffocating, `rules.drowning_damage`, and the worn
/// Respiration level; keep the turtle-helmet grant and the
/// `air_changed` comparison at the site.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirTickPlan {
    pub air_ticks: i32,
    pub air_debt: f32,
    /// 2.0 on the tick air reaches -20 in water/lava with the
    /// drowning rule on, else 0.0. Cause is "drown".
    pub drown_damage: f64,
    /// Head in a suffocating block this tick (caller cadence
    /// decides the 1.0 "suffocation" hit).
    pub suffocating: bool,
}

pub fn air_tick_plan(
    air_ticks: i32,
    air_debt: f32,
    respiration_level: i32,
    can_breathe: bool,
    head_in_water_or_lava: bool,
    suffocating: bool,
    drowning_damage_enabled: bool,
) -> AirTickPlan {
    if can_breathe || (!head_in_water_or_lava && !suffocating) {
        return AirTickPlan {
            // Saturating: a corrupt i32::MAX air overflowed
            // (panic in debug, wrap below the cap in release).
            air_ticks: air_ticks.saturating_add(4).min(300),
            air_debt: 0.0,
            drown_damage: 0.0,
            suffocating: false,
        };
    }
    // A non-finite or negative debt (corrupt restore) restarts
    // the drain instead of poisoning air forever (a huge
    // negative debt granted effectively infinite air); live
    // state never has one, its debt invariant is [0, 1).
    let mut debt = if air_debt.is_finite() {
        air_debt.max(0.0)
    } else {
        0.0
    };
    let mut air = air_ticks;
    // Drain fraction is the Velors-evaluated capacity view
    // inverted (`respiration_air_ticks` = 300 x (1 + oxygen
    // bonus), so 300 / capacity = 1/(1 + level) -- the exact
    // live drain, now single-owned with
    // `worn_enchant_factors::respiration_air_drain` instead
    // of a second inline copy of the formula). The capacity
    // itself is never written into `air` (cap stays 300).
    // No-weakening fallback: if the registry definition is
    // missing, `respiration_air_ticks` degrades to the 300
    // base and would drain a Respiration helmet at the
    // unenchanted rate; the level formula then keeps the
    // previous behaviour exactly.
    let level = respiration_level.max(0);
    let capacity = respiration_air_ticks(level);
    debt += if capacity > RESPIRATION_BASE_AIR_TICKS {
        (RESPIRATION_BASE_AIR_TICKS as f64 / capacity as f64) as f32
    } else {
        // Saturating: level i32::MAX with a missing registry
        // definition (capacity stuck at base) overflowed here.
        1.0 / level.saturating_add(1) as f32
    };
    // Drain arithmetically, not one loop turn per whole debt
    // point: a corrupt finite debt (e.g. 1e30 from a bad
    // restore) made the old `while debt >= 1.0` loop spin
    // effectively forever on the tick thread, underflowing
    // `air` on the way. The saturating cast/sub keep any
    // debt magnitude landing on the -20 threshold below
    // (one drown hit, air reset), exactly where draining it
    // point by point would have ended.
    let whole = debt.floor();
    debt -= whole;
    air = air.saturating_sub(whole as i32);
    let mut drown_damage = 0.0;
    if air <= -20 {
        air = 0;
        if head_in_water_or_lava && drowning_damage_enabled {
            drown_damage = 2.0;
        }
    }
    if !drowning_damage_enabled {
        air = air.max(0);
    }
    AirTickPlan {
        air_ticks: air,
        air_debt: debt,
        drown_damage,
        suffocating,
    }
}

/// Hunger state after draining every accumulated exhaustion
/// point in one tick -- the LIVE player loop, pure: invariants
/// clamped first (hunger 0..=20, saturation 0..=hunger,
/// exhaustion 0..=40, non-finite hunger reads full), then
/// Velors's `FoodData::tick` (via adapter `BedrockFood`,
/// drain-only: natural regeneration off, timer primed 0 so no
/// heal/starve event fires) once per 4.0 exhaustion; the
/// Bedrock `>= 4` gate lives in `FoodData::tick` itself
/// (Velors drains at `> 4`), so no caller-side bump remains,
/// and sub-1e-6 float residue is zeroed. Peaceful
/// (difficulty <= 0) drains nothing and
/// clears exhaustion, as live; regen (80-tick, hunger >= 18)
/// and starvation (`starvation_damage`, already live) timers
/// stay with the caller -- this plan owns only the drain.
///
/// OWED (player.rs `tick_survival` hunger branch): replace
/// the clamp + drain loop with this plan; the peaceful
/// refill/heal and regen/starve timers funnel through
/// `vitals_timer_plan` and the sprint gate through
/// `can_sprint_plan` (both below, also not yet adopted).
/// `food_after_eat` / `exhaustion_after` /
/// `enough_food_for_manoeuvres` / `can_eat` stay NOT LIVE
/// until those plans' owed sites call them and delete the
/// direct Velors copies player/items make on owned state
/// -- never stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExhaustionDrainPlan {
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    /// Exhaustion points drained this tick (0 = no vitals change).
    pub drained_points: i32,
}

pub fn exhaustion_drain_plan(
    hunger: f32,
    saturation: f32,
    exhaustion: f32,
    difficulty: i32,
    health: f32,
    max_health: f32,
) -> ExhaustionDrainPlan {
    let hunger = if hunger.is_finite() {
        hunger.clamp(0.0, 20.0)
    } else {
        20.0
    };
    let saturation = if saturation.is_finite() {
        saturation.clamp(0.0, hunger)
    } else {
        0.0
    };
    let mut exhaustion = if exhaustion.is_finite() {
        exhaustion.clamp(0.0, 40.0)
    } else {
        0.0
    };
    if difficulty <= 0 {
        return ExhaustionDrainPlan {
            hunger,
            saturation,
            exhaustion: 0.0,
            drained_points: 0,
        };
    }
    let mut hunger = hunger;
    let mut saturation = saturation;
    let mut drained_points = 0;
    while exhaustion >= 4.0 {
        let mut food = crate::velors_adapter::BedrockFood::default();
        food.data.food = (hunger as i32).clamp(0, 20);
        food.data.saturation = saturation;
        food.data.exhaustion = exhaustion;
        food.health = health;
        food.max_health = max_health;
        food.difficulty =
            crate::velors_adapter::velors_difficulty(difficulty)
                .unwrap_or(velors_world::food::Difficulty::Normal);
        food.natural_regeneration = false;
        food.data.timer = 0;
        food.tick();
        hunger = food.data.food as f32;
        saturation = food.data.saturation;
        exhaustion = if food.data.exhaustion < 1e-6 {
            0.0
        } else {
            food.data.exhaustion
        };
        drained_points += 1;
    }
    ExhaustionDrainPlan {
        hunger,
        saturation,
        exhaustion,
        drained_points,
    }
}

/// Dealt fall damage for a raw landing amount (player
/// `fall_damage_amount`, Velors `calculate_fall_damage` --
/// that raw half is already live and stays player-owned):
/// armor points bypassed, Feather Falling / Protection EPF
/// through `armor_epf_total` (Velors-evaluated, cap 20) and
/// Resistance through the live `damage_after_armor` chain.
/// Dead, creative/spectator (`can_take_damage_cause`), and
/// the fall-damage rule off all deal 0 -- the same gates the
/// live server path applies around its inline arm, so
/// adopting this cannot weaken or strengthen a survival hit.
///
/// OWED (server.rs `damage_player_from` "fall" arm): replace
/// `damage_after_armor(amount, 0, 0.0,
/// inv.protection_epf_total("fall"), resistance)` with this
/// plan over the worn pieces' `enchantments_of` lists (empty
/// list per empty slot); EPF already reaches
/// `armor_epf_total` through the inventory delegation.
pub fn fall_damage_plan(
    raw_amount: f64,
    mode: i32,
    dead: bool,
    fall_damage_enabled: bool,
    worn_pieces: &[EnchantList],
    resistance_level: i32,
) -> f64 {
    if dead
        || !fall_damage_enabled
        || !(raw_amount > 0.0)
        || !can_take_damage_cause(mode, "fall")
    {
        return 0.0;
    }
    damage_after_armor(
        raw_amount,
        0,
        0.0,
        armor_epf_total(worn_pieces, "fall"),
        resistance_level,
    )
}

/// `shield_hit_plan` with the live gates the bare plan lacks:
/// dead / creative / spectator, an axe-disabled shield
/// (caller's `item_cooldowns` check), and a non-blockable
/// cause (`inventory::damage_profile`: fall, drown, fire,
/// magic, void, ... never block) all block nothing.
/// `angle_degrees: None` is an unknown attacker position,
/// which live `shield_blocks_attack` counts as frontal.
///
/// OWED (player.rs `shield_blocks_attack` + server shield
/// arm): feed cause/mode/disabled/angle here and apply
/// `durability_damage` to the shield slot, returning
/// `remaining_damage` into the armor chain instead of the
/// current all-or-nothing early return (identical today:
/// the preset blocks frontal hits in full). MODEL CONFLICT
/// to decide at adoption, not silently: live PvP axe-disable
/// fires whenever the target was blocking, even behind the
/// arc or before the raise delay, and clears blocking before
/// that hit lands; this plan's `disable_ticks` only fires on
/// a blocked hit. Keep the server axe arm as the disable
/// owner, or change it deliberately -- do not stack both.
#[allow(clippy::too_many_arguments)]
pub fn shield_hit_plan_for_cause(
    cause: &str,
    mode: i32,
    dead: bool,
    shield_disabled: bool,
    damage: f64,
    angle_degrees: Option<f64>,
    piercing: bool,
    attacker_item: &str,
    raised_ticks: i64,
) -> ShieldHitPlan {
    if dead
        || shield_disabled
        || !gamemode_rules(mode).takes_damage
        || !crate::inventory::damage_profile(cause).shield_blockable
    {
        return ShieldHitPlan {
            blocked_damage: 0.0,
            remaining_damage: damage.max(0.0),
            durability_damage: 0,
            disable_ticks: 0,
        };
    }
    shield_hit_plan(
        damage,
        angle_degrees.unwrap_or(0.0),
        piercing,
        attacker_item,
        raised_ticks,
    )
}

/// One bed interaction, gated in vanilla order. The gamemode
/// gate runs FIRST: a dead/spectator player is `Denied` even
/// in the Nether, where the live server arm reaches
/// `items::bed_use` (Explode) before its `can_sleep` check,
/// so a spectator can currently detonate a bed they may not
/// interact with. After that gate the order matches
/// `bed_use` exactly: dimension explode, occupied, daytime
/// respawn-only, monsters, sleep. Probes stay caller-owned
/// (this file owns no world state): `night_or_thunder` must
/// come from player `can_sleep_at_time` (12541..=23458 or
/// thunder -- the live server inline `time_of_day >= 12542`
/// has no upper bound and disagrees at 12541 and after
/// 23458) and `monsters_nearby` from player
/// `monster_blocks_sleep` (dx/dz <= 8, dy <= 5 -- the live
/// inline probe is Euclidean < 8 over a hardcoded mob subset
/// and disagrees at the corners); both player helpers are
/// currently called by nobody / only the time one, in the
/// second check. Spawnpoint is set only on `Sleep` /
/// `SetRespawnOnly`, as live.
///
/// OWED (server.rs `BlockInteract::Bed` arm): probe
/// occupied/monsters/night, call this plan, and match on it;
/// delete the inline `is_night` / monster scan and the
/// second `can_sleep_at_time` check. Night-skip itself
/// (player `SleepReady` at 101 ticks -> server
/// `try_skip_night` / `required_sleepers`) is already live
/// and untouched by this plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepAttempt {
    Sleep,
    SetRespawnOnly,
    MonstersNearby,
    Occupied,
    Explode,
    Denied,
}

pub fn sleep_attempt_plan(
    mode: i32,
    dead: bool,
    dimension: i32,
    night_or_thunder: bool,
    occupied: bool,
    monsters_nearby: bool,
) -> SleepAttempt {
    if dead || !gamemode_rules(mode).can_sleep {
        return SleepAttempt::Denied;
    }
    if dimension != 0 {
        return SleepAttempt::Explode;
    }
    if occupied {
        return SleepAttempt::Occupied;
    }
    if !night_or_thunder {
        return SleepAttempt::SetRespawnOnly;
    }
    if monsters_nearby {
        return SleepAttempt::MonstersNearby;
    }
    SleepAttempt::Sleep
}

/// Hunger/saturation after one completed eat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EatPlan {
    pub hunger: f32,
    pub saturation: f32,
}

/// One eat, gated then applied: `can_eat` (dead/spectator
/// never, creative/always-edible bypass the hunger<20 gate)
/// with the live peaceful bypass on top (player
/// `can_eat_difficulty`: difficulty <= 0 lets any food be
/// eaten at any hunger, dead/spectator still never), then
/// `food_after_eat` with live `eat_food`'s invariant clamps.
/// None = refuse the eat; the caller must not consume the
/// item, grant its effects, or start the eat timer. Unknown
/// difficulty (> 3) keeps the non-peaceful gate, as live.
///
/// OWED (server.rs food arm + eat completion, player.rs
/// `can_eat_difficulty`/`eat_food`; not live until adopted):
/// gate at use-start with this plan's inputs and re-check /
/// apply the same plan at completion instead of the split
/// player gate + `eat_food` write; consumable effects,
/// remainder, cooldown and consume-one stay at the site.
/// Stacking this beside those copies would make two owners
/// of the eat gate.
#[allow(clippy::too_many_arguments)]
pub fn eat_plan(
    mode: i32,
    dead: bool,
    difficulty: i32,
    hunger: f32,
    saturation: f32,
    always_edible: bool,
    nutrition: i32,
    saturation_gain: f32,
) -> Option<EatPlan> {
    let allowed = if difficulty <= 0 {
        can_use_item(mode, dead)
    } else {
        can_eat(mode, dead, hunger, always_edible)
    };
    if !allowed {
        return None;
    }
    let (hunger, saturation) =
        food_after_eat(hunger, saturation, nutrition, saturation_gain);
    Some(EatPlan { hunger, saturation })
}

/// One exhaustion charge, by the action that caused it.
/// Amounts are player.rs's `EXHAUSTION_*` constants (the
/// single owner today), read directly so this plan cannot
/// drift from the live charges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExhaustionCharge {
    Jump,
    SprintJump,
    AttackLanded,
    BlockBroken,
    /// Caller gates on `damage_profile(cause)
    /// .exhaustion_applies`, as player `note_damage_taken`.
    DamageTaken,
    /// Natural-regen heal (see `vitals_timer_plan`).
    Heal,
    /// Velorstal metres sprinted on the ground this tick.
    SprintDistance(f32),
    /// 3D metres swum this tick.
    SwimDistance(f32),
}

/// Exhaustion after one charge through `exhaustion_after`
/// (Velors `cause_exhaustion`, cap 40), behaviour-preserving
/// against player `add_exhaustion` + the `note_*` charges +
/// the `tick_survival` distance charges: creative/spectator
/// (`hunger_drains` false) gain none; distance charges fire
/// only at difficulty > 0, not riding, and for a segment of
/// at most 2.0 m (teleport-sized jumps are not exertion --
/// the live guard, kept so adoption cannot start charging
/// respawn/dimension jumps); non-positive / non-finite
/// distances charge nothing. The stored value is invariant-
/// clamped first (finite 0..=40, non-finite reads 0, the
/// `exhaustion_drain_plan` invariant), so a corrupt restore
/// cannot poison the drain. Context the caller still owns,
/// exactly as live: SprintDistance only while effectively
/// sprinting on the ground, SwimDistance only in water, and
/// the swim arm wins over the sprint arm when both apply.
///
/// OWED (player.rs `add_exhaustion`/`note_*` + the
/// `tick_survival` distance block; not live until adopted):
/// replace the amount selection + Velors call there with
/// this plan and delete the inline copy; the position
/// sampling / `last_exhaustion_pos` bookkeeping stays.
pub fn exhaustion_charge_plan(
    current: f32,
    mode: i32,
    difficulty: i32,
    riding: bool,
    charge: ExhaustionCharge,
) -> f32 {
    use crate::player::{
        EXHAUSTION_ATTACK, EXHAUSTION_BREAK_BLOCK, EXHAUSTION_HEAL,
        EXHAUSTION_JUMP, EXHAUSTION_SPRINT_JUMP,
        EXHAUSTION_SPRINT_PER_M, EXHAUSTION_SWIM_PER_M,
        EXHAUSTION_TAKE_DAMAGE,
    };
    let current = if current.is_finite() {
        current.clamp(0.0, 40.0)
    } else {
        0.0
    };
    let distance_amount = |per_m: f32, dist: f32| {
        if difficulty > 0 && !riding && dist > 0.0 && dist <= 2.0 {
            per_m * dist
        } else {
            0.0
        }
    };
    let amount = match charge {
        ExhaustionCharge::Jump => EXHAUSTION_JUMP,
        ExhaustionCharge::SprintJump => EXHAUSTION_SPRINT_JUMP,
        ExhaustionCharge::AttackLanded => EXHAUSTION_ATTACK,
        ExhaustionCharge::BlockBroken => EXHAUSTION_BREAK_BLOCK,
        ExhaustionCharge::DamageTaken => EXHAUSTION_TAKE_DAMAGE,
        ExhaustionCharge::Heal => EXHAUSTION_HEAL,
        ExhaustionCharge::SprintDistance(dist) => {
            distance_amount(EXHAUSTION_SPRINT_PER_M, dist)
        }
        ExhaustionCharge::SwimDistance(dist) => {
            distance_amount(EXHAUSTION_SWIM_PER_M, dist)
        }
    };
    exhaustion_after(
        current, amount, !gamemode_rules(mode).hunger_drains)
}

/// Live sprint gate (player `can_sprint`), pure: modes whose
/// hunger does not drain (creative/spectator) always pass;
/// otherwise `enough_food_for_manoeuvres` (hunger > 6, or
/// flight ability -- `can_fly || forced_fly`, the ability,
/// not currently-flying) and neither blind nor blocking.
/// No dead check, as live: the tick force-stop that consumes
/// this runs only for a living player, and adding a dead
/// gate here would change `effective_sprinting` reads on a
/// corpse. The hunger-off force-stop exemption also stays
/// caller-owned (live runs the force-stop only inside the
/// hunger-enabled branch).
///
/// OWED (player.rs `can_sprint`/`enough_food_for_manoeuvres`;
/// not live until adopted): delegate both to this plan /
/// `enough_food_for_manoeuvres` here and delete the direct
/// Velors stored-food copy there.
pub fn can_sprint_plan(
    mode: i32,
    hunger: f32,
    blindness: bool,
    blocking: bool,
) -> bool {
    let rules = gamemode_rules(mode);
    !rules.hunger_drains
        || (enough_food_for_manoeuvres(
            hunger, rules.can_fly || rules.forced_fly)
            && !blindness
            && !blocking)
}

/// Vitals + timers fed into `vitals_timer_plan` (one tick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VitalsTimerInput {
    pub mode: i32,
    pub hunger_enabled: bool,
    pub natural_regeneration: bool,
    pub difficulty: i32,
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub health: f32,
    pub max_health: f32,
    pub regen_timer: i32,
    pub starve_timer: i32,
    pub peaceful_timer: i32,
}

/// Vitals + timers after one tick, plus the events the
/// caller applies: `heal_amount` through its heal path
/// (already capped at max health; 0 = no heal this tick)
/// and `starve_damage` as a "starve" damage event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VitalsTimerPlan {
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub regen_timer: i32,
    pub starve_timer: i32,
    pub peaceful_timer: i32,
    pub heal_amount: f32,
    pub starve_damage: Option<f64>,
    /// Live `tick.vitals_changed` for this branch (peaceful
    /// refill/heal, regen heal; a starve hit alone does not
    /// set it -- the damage path syncs).
    pub vitals_changed: bool,
}

/// Regen / starvation / peaceful timers -- the half of the
/// live hunger branch `exhaustion_drain_plan` deliberately
/// left caller-owned, behaviour-preserving against player
/// `tick_survival`: creative/spectator (hunger does not
/// drain) return the input untouched, timers included, as
/// live (its hunger-off clear is gated on not-invulnerable);
/// hunger rule off in survival/adventure clears exhaustion
/// and all three timers so switching it back on cannot
/// mass-drain or instant-starve, vitals otherwise unclamped
/// as live; otherwise invariants clamp first (hunger
/// finite 0..=20 else 20, saturation finite 0..=hunger else
/// 0, exhaustion finite 0..=40 else 0), peaceful
/// (difficulty <= 0) clears exhaustion, refills 1 hunger /
/// 1 saturation via `food_after_eat` and heals 1 (natural
/// regeneration only) every 10 ticks, regen heals 1 every
/// 80 ticks at hunger >= 18 below max health and charges
/// the Heal exhaustion only when the heal actually landed,
/// starvation hits through the already-live
/// `starvation_damage` every 80 ticks at hunger <= 0.
/// Timers reset whenever their condition lapses; the
/// peaceful timer is NOT reset by a non-peaceful tick (live
/// keeps a stale count across a difficulty switch -- kept,
/// not silently "fixed"). No Java saturation fast-regen:
/// player `saturation_regen_timer` is written by nobody and
/// stays out. Caller must be alive and spawned (live
/// returns before this branch otherwise) and runs the
/// exhaustion drain itself (`exhaustion_drain_plan`) before
/// or after exactly as its current loop orders it -- live
/// drains first, then these timers read the drained hunger.
///
/// OWED (player.rs `tick_survival` hunger branch; not live
/// until adopted): replace the clamp + peaceful/regen/
/// starve timer block with this plan, applying
/// `heal_amount` / `starve_damage` / `vitals_changed` at
/// the site; keep the sprint force-stop (see
/// `can_sprint_plan`) and drain loop ordering there.
pub fn vitals_timer_plan(input: VitalsTimerInput) -> VitalsTimerPlan {
    let mut plan = VitalsTimerPlan {
        hunger: input.hunger,
        saturation: input.saturation,
        exhaustion: input.exhaustion,
        regen_timer: input.regen_timer,
        starve_timer: input.starve_timer,
        peaceful_timer: input.peaceful_timer,
        heal_amount: 0.0,
        starve_damage: None,
        vitals_changed: false,
    };
    if !gamemode_rules(input.mode).hunger_drains {
        return plan;
    }
    if !input.hunger_enabled {
        plan.exhaustion = 0.0;
        plan.regen_timer = 0;
        plan.starve_timer = 0;
        plan.peaceful_timer = 0;
        return plan;
    }
    plan.hunger = if input.hunger.is_finite() {
        input.hunger.clamp(0.0, 20.0)
    } else {
        20.0
    };
    plan.saturation = if input.saturation.is_finite() {
        input.saturation.clamp(0.0, plan.hunger)
    } else {
        0.0
    };
    plan.exhaustion = if input.exhaustion.is_finite() {
        input.exhaustion.clamp(0.0, 40.0)
    } else {
        0.0
    };
    // Live `heal(1.0)` applied amount: non-finite health
    // reads 0, capped at max, never negative. A non-finite
    // or non-positive max heals nothing (live state always
    // has a real max; this only refuses corrupt input).
    let heal_one = |health: f32, max_health: f32| -> f32 {
        if !max_health.is_finite() || max_health <= 0.0 {
            return 0.0;
        }
        let before = if health.is_finite() { health } else { 0.0 };
        ((before + 1.0).min(max_health) - before).max(0.0)
    };
    if input.difficulty <= 0 {
        plan.exhaustion = 0.0;
        plan.peaceful_timer = input.peaceful_timer.saturating_add(1);
        if plan.peaceful_timer >= 10 {
            plan.peaceful_timer = 0;
            if plan.hunger < 20.0 {
                let (hunger, saturation) = food_after_eat(
                    plan.hunger, plan.saturation, 1, 1.0);
                plan.hunger = hunger;
                plan.saturation = saturation;
                plan.vitals_changed = true;
            }
            if input.natural_regeneration {
                plan.heal_amount =
                    heal_one(input.health, input.max_health);
                if plan.heal_amount > 0.0 {
                    plan.vitals_changed = true;
                }
            }
        }
        plan.regen_timer = 0;
        plan.starve_timer = 0;
        return plan;
    }
    if plan.hunger >= 18.0
        && input.health < input.max_health
        && input.natural_regeneration
    {
        plan.regen_timer = input.regen_timer.saturating_add(1);
        if plan.regen_timer >= 80 {
            plan.regen_timer = 0;
            plan.heal_amount = heal_one(input.health, input.max_health);
            if plan.heal_amount > 0.0 {
                plan.exhaustion = exhaustion_charge_plan(
                    plan.exhaustion, input.mode, input.difficulty,
                    false, ExhaustionCharge::Heal);
                plan.vitals_changed = true;
            }
        }
    } else {
        plan.regen_timer = 0;
    }
    if plan.hunger <= 0.0 {
        plan.starve_timer = input.starve_timer.saturating_add(1);
        if plan.starve_timer >= 80 {
            plan.starve_timer = 0;
            plan.starve_damage =
                starvation_damage(input.health, input.difficulty);
        }
    } else {
        plan.starve_timer = 0;
    }
    plan
}

/// Knockback velocity for a landed melee hit: the
/// `AttackResult` strength (0.4 base + 0.5/Knockback level,
/// sprint included) through `knockback_velocity` with the
/// target's knockback resistance. Vertical is the vanilla
/// 0.4 pop scaled by kept resistance; the caller still
/// clamps it against current vertical velocity and adds
/// velorstally onto prior velocity (vanilla `+=`).
///
/// OWED (entities.rs/server knockback application; not live
/// until adopted): resistance scaling is inline there today.
pub fn melee_knockback_velocity(
    attacker_pos: [f64; 3],
    target_pos: [f64; 3],
    attack: &AttackResult,
    knockback_resistance: f64,
) -> [f64; 3] {
    knockback_velocity(
        attacker_pos, target_pos, attack.knockback,
        knockback_resistance)
}

/// One enchanting-table candidate with its registry metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnchantCandidateRow {
    pub name: &'static str,
    pub level: i32,
    pub weight: i32,
    /// Always false from the table pool (treasure enchants
    /// never come from the table); carried so a provider-pool
    /// variant cannot silently drop the distinction.
    pub treasure: bool,
    pub min_cost: Option<i32>,
    pub max_cost: Option<i32>,
}

/// Table candidates at a modified level with weight/treasure/
/// cost-window metadata: `available_enchants` funnelled with
/// `enchant_weight`, `enchant_is_treasure`,
/// `enchant_min_cost`, `enchant_max_cost`. Note Bedrock
/// selection is min-cost-only, so a row can appear whose
/// max_cost is below the modified level (Feather Falling IV
/// at modified 50) -- the window is metadata, not a gate.
///
/// OWED: table UI / option diagnostics; no such surface
/// exists yet, selection itself is already live inside
/// `select_table_enchants`. Do not re-derive selection from
/// these rows at a call site.
pub fn enchant_candidate_rows(
    item_name: &str,
    modified_level: i32,
) -> Vec<EnchantCandidateRow> {
    available_enchants(item_name, modified_level)
        .into_iter()
        .map(|(name, level)| EnchantCandidateRow {
            name,
            level,
            weight: enchant_weight(name).unwrap_or(0),
            treasure: enchant_is_treasure(name),
            min_cost: enchant_min_cost(name, level),
            max_cost: enchant_max_cost(name, level),
        })
        .collect()
}

/// One enchant lore/tooltip line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnchantLoreLine {
    pub display: String,
    /// Curse lines render red in vanilla.
    pub is_curse: bool,
}

/// Lore lines for a stack's enchants, stored order preserved,
/// level <= 0 entries skipped: `enchant_display_name`
/// (roman numerals, omitted for single-level enchants) +
/// `enchant_is_curse`. Namespaced stored names display bare.
///
/// OWED: item lore/NBT display generation; none exists yet
/// (clients render enchant names from ids today). Adopt
/// where server-generated lore is written, not as a second
/// client-side naming path.
pub fn enchant_lore_lines(list: &EnchantList) -> Vec<EnchantLoreLine> {
    list.iter()
        .filter(|(_, level)| *level > 0)
        .map(|(name, level)| EnchantLoreLine {
            display: enchant_display_name(short_name(name), *level),
            is_curse: enchant_is_curse(name),
        })
        .collect()
}

/// Durability outcome of one item use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DurabilityPlan {
    /// Points attempted (0 in creative / undamageable use).
    pub cost: i32,
    pub new_damage: i32,
    pub broke: bool,
    /// Remaining-durability bar fraction at `new_damage`
    /// (`durability_bar`: None = pristine / undamageable,
    /// vanilla hides the bar; 0.0 once broken). Carried on
    /// the plan so the bar rule funnels through this one
    /// surface instead of staying an orphan helper beside
    /// items.rs's own `item_durability_bar` -- adoption
    /// deletes/delegates that copy, never stacks both.
    pub bar_after: Option<f64>,
}

/// One use's durability through `durability_cost` +
/// `apply_durability_damage`, with Unbreaking rolled PER
/// POINT (`rolls[i]` for point i, missing rolls read 0.5):
/// vanilla rolls each point independently, matching
/// inventory `damage_ref` -- a single roll negating a
/// 2-point sword-mine cost would be a weakening. Creative
/// spends nothing. Elytra floors at max-1 and never breaks
/// (inside `apply_durability_damage`).
///
/// OWED (inventory.rs `damage_ref` callers; not live until
/// adopted): amount/unbreaking/break logic is inline there
/// with a deterministic per-stack roll; adopt the plan for
/// the cost-class half (`DurabilityUse`) and keep whichever
/// roll source the caller owns.
pub fn durability_use_plan(
    item_name: &str,
    damage: i32,
    use_: DurabilityUse,
    unbreaking_level: i32,
    rolls: &[f64],
    creative: bool,
) -> DurabilityPlan {
    let cost = durability_cost(item_name, use_);
    if creative || cost <= 0 {
        let new_damage = damage.max(0);
        return DurabilityPlan {
            cost: 0,
            new_damage,
            broke: false,
            bar_after: durability_bar(item_name, new_damage),
        };
    }
    let mut new_damage = damage.max(0);
    let mut broke = false;
    for point in 0..cost {
        let roll = rolls.get(point as usize).copied().unwrap_or(0.5);
        let (next, did_break) = apply_durability_damage(
            item_name, new_damage, 1, unbreaking_level, roll);
        new_damage = next;
        if did_break {
            broke = true;
            break;
        }
    }
    DurabilityPlan {
        cost,
        new_damage,
        broke,
        bar_after: durability_bar(item_name, new_damage),
    }
}

/// One second of elytra gliding: None = cannot glide (worn
/// out, `elytra_usable` false -- the caller must end/refuse
/// the glide, not charge durability). Some((new_damage,
/// usable_after)): charge one GlideSecond point through
/// `durability_use_plan`; usable_after false means this
/// second wore it out and the glide ends.
///
/// OWED (server.rs glide-start auth + `tick_glide`; not live
/// until adopted): both check only that the chest item is
/// `minecraft:elytra`, never its damage, and charge no
/// glide durability.
pub fn elytra_glide_plan(
    damage: i32,
    unbreaking_level: i32,
    roll: f64,
) -> Option<(i32, bool)> {
    if !elytra_usable(damage) {
        return None;
    }
    let plan = durability_use_plan(
        "minecraft:elytra", damage, DurabilityUse::GlideSecond,
        unbreaking_level, &[roll], false);
    Some((plan.new_damage, elytra_usable(plan.new_damage)))
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane13_provider {
    use super::*;
    #[test]
    fn provider_single_and_cost() {
        // Single clamps to max, refuses inapplicable.
        assert_eq!(
            enchant_from_provider(
                EnchantProvider::Single { enchant: "sharpness", level: 99 },
                "minecraft:diamond_sword", &[], false, &[]),
            vec![("sharpness".to_string(), 5)]);
        assert!(enchant_from_provider(
            EnchantProvider::Single { enchant: "sharpness", level: 3 },
            "minecraft:diamond_helmet", &[], false, &[]).is_empty());
        // Treasure from provider pool only when allowed (loot book).
        let rolls = [0.5; 12];
        let no_treasure = select_provider_enchants(
            "minecraft:book", 30, &["mending", "sharpness"], false, &rolls);
        assert!(!no_treasure.iter().any(|(n, _)| n == "mending"));
        let treasure = enchant_from_provider(
            EnchantProvider::Single { enchant: "mending", level: 1 },
            "minecraft:book", &[], true, &[]);
        assert_eq!(treasure, vec![("mending".to_string(), 1)]);
        // Difficulty provider stays in pool and yields valid levels.
        let picks = enchant_from_provider(
            EnchantProvider::ByCostWithDifficulty {
                min_cost: 5, max_cost_span: 20, special: 1.0 },
            "minecraft:diamond_sword", &["sharpness", "looting"],
            false, &rolls);
        for (n, l) in &picks {
            assert!(["sharpness", "looting"].contains(&n.as_str()));
            assert!(*l >= 1 && *l <= enchant_max_level(n).unwrap());
        }
    }
    #[test]
    fn costed_combine_and_effects() {
        // Sharpness IV+IV -> V: Bedrock charges only the
        // one-level increase, weight 10 => x1, book x1 => 1
        // (Java would charge the full resulting V = 5).
        let (out, cost) = combine_enchants_costed(
            &vec![("sharpness".into(), 4)],
            &vec![("sharpness".into(), 4)], true);
        assert_eq!(enchant_level(&out, "sharpness"), 5);
        assert_eq!(cost, 1);
        // Incompatible drop costs 0 on Bedrock (Java: +1).
        let (_, cost) = combine_enchants_costed(
            &vec![("sharpness".into(), 5)],
            &vec![("smite".into(), 5)], false);
        assert_eq!(cost, 0);
        assert_eq!(bane_slowness_ticks(5, "arthropod", 0.0), 20);
        assert_eq!(bane_slowness_ticks(5, "undead", 0.0), 0);
        assert!(bane_slowness_ticks(1, "arthropod", 0.99) <= 30);
        assert!(soul_speed_durability(3, 0.03));
        assert!(!soul_speed_durability(3, 0.5));
        assert_eq!(underwater_dig_factor(false, true), 0.2);
        assert_eq!(underwater_dig_factor(true, true), 1.0);
        assert!(respiration_drown_damage(0, 0.99));
        assert!(!respiration_drown_damage(3, 0.99));
        assert!((depth_strider_swim_factor(3) - 1.0).abs() < 1e-9);
        assert!(frost_walker_can_form(2, true, true, true));
        assert!(!frost_walker_can_form(2, true, true, false));
    }
}

// BH-lane13 part 3: Velors durability.rs (115 lines: stack max
// damage / damageable) harmonised to Bedrock item durability.
// inventory::max_durability already holds the table; this is the
// per-action cost + break rules that were scattered/missing.

/// What the held item was used for (durability cost class).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DurabilityUse {
    /// Digging a block with a tool (pickaxe/axe/shovel/hoe/shears).
    MineBlock,
    /// Hitting a mob/player with a weapon/tool.
    HitEntity,
    /// Breaking a block with a sword (double cost, vanilla).
    SwordMineBlock,
    /// Shooting a bow/crossbow, throwing a trident, fishing cast.
    ShootOrThrow,
    /// Flint & steel / brush / carrot-stick use.
    UseItem,
    /// Elytra gliding, 1 per second of flight.
    GlideSecond,
}
pub fn durability_cost(item_name: &str, use_: DurabilityUse) -> i32 {
    let short = short_name(item_name);
    if crate::inventory::items::item_max_durability(item_name) <= 0 { return 0; }
    match use_ {
        DurabilityUse::SwordMineBlock => 2,
        DurabilityUse::HitEntity => {
            // Axes/trident/mace are weapons (1); digging tools and
            // hoes used as weapons cost 2 (vanilla).
            if short.ends_with("_sword") || short.ends_with("_axe")
                || matches!(short, "trident" | "mace") { 1 } else { 2 }
        }
        _ => 1,
    }
}

/// Apply durability damage with the Unbreaking roll. `damage` is
/// accumulated wear (0 = pristine), `roll` in [0,1) is compared
/// against durability_consume_chance. Returns (new_damage, broke).
/// Elytra never breaks: wear stops at max-1 and it stops gliding
/// (can_glide_using in items.rs must also require damage < max-1).
/// Creative (caller) must not call this at all.
pub fn apply_durability_damage(
    item_name: &str,
    damage: i32,
    cost: i32,
    unbreaking_level: i32,
    roll: f64,
) -> (i32, bool) {
    let max = crate::inventory::items::item_max_durability(item_name);
    if max <= 0 || cost <= 0 { return (damage.max(0), false); }
    // Bare turtle shell is armor for the Unbreaking 60% floor
    // too (`armor_info` knows only the namespaced spelling).
    let is_armor = crate::inventory::armor_info(item_name).is_some()
        || short_name(item_name) == "turtle_helmet";
    if sanitize_roll(roll)
        >= durability_consume_chance(unbreaking_level, is_armor)
    {
        return (damage.max(0), false);
    }
    let new = damage.max(0).saturating_add(cost);
    if short_name(item_name) == "elytra" {
        return (new.min(max - 1), false);
    }
    if new >= max { (max, true) } else { (new, false) }
}

/// Remaining-durability fraction for the item bar; None = no bar
/// (undamageable or pristine, vanilla hides the bar when full).
pub fn durability_bar(item_name: &str, damage: i32) -> Option<f64> {
    let max = crate::inventory::items::item_max_durability(item_name);
    if max <= 0 || damage <= 0 { return None; }
    Some(((max - damage) as f64 / max as f64).clamp(0.0, 1.0))
}
/// ADOPTION (not live): server glide-start (auth-input
/// FLAG_START_JUMPING arm) and `tick_glide` check only that the
/// chest item is `minecraft:elytra`. Gate both on
/// `elytra_usable(inv.damage_of(stack) as i32)` and charge
/// one glide second per second in `tick_glide` through
/// `elytra_glide_plan` (it floors wear at max-1 instead of
/// breaking, and reports when the glide must end).
/// Elytra usable for gliding (not worn out).
pub fn elytra_usable(damage: i32) -> bool {
    let max = crate::inventory::items::item_max_durability("minecraft:elytra");
    damage < max - 1
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane13_durability {
    use super::*;
    #[test]
    fn costs_and_breaking() {
        assert_eq!(durability_cost("minecraft:diamond_sword",
            DurabilityUse::HitEntity), 1);
        assert_eq!(durability_cost("minecraft:diamond_sword",
            DurabilityUse::SwordMineBlock), 2);
        assert_eq!(durability_cost("minecraft:diamond_pickaxe",
            DurabilityUse::HitEntity), 2);
        assert_eq!(durability_cost("minecraft:diamond_pickaxe",
            DurabilityUse::MineBlock), 1);
        assert_eq!(durability_cost("minecraft:dirt",
            DurabilityUse::MineBlock), 0);
        // Break exactly at max; unbreaking roll can save the point.
        assert_eq!(apply_durability_damage(
            "minecraft:wooden_sword", 58, 1, 0, 0.5), (59, true));
        assert_eq!(apply_durability_damage(
            "minecraft:wooden_sword", 58, 1, 3, 0.99), (58, false));
        // Elytra floors at max-1, never breaks, then unusable.
        let (d, broke) = apply_durability_damage(
            "minecraft:elytra", 431, 1, 0, 0.0);
        assert_eq!((d, broke), (431, false));
        assert!(!elytra_usable(431));
        assert!(elytra_usable(430));
        assert_eq!(durability_bar("minecraft:diamond_sword", 0), None);
        let bar = durability_bar("minecraft:diamond_sword", 780).unwrap();
        assert!(bar > 0.49 && bar < 0.51);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane_b {
    use super::*;
    #[test]
    fn velors_damage_agrees_with_f64_to_f32_precision() {
        for (amt, armor, tough, epf, res) in [
            (10.0, 20, 8.0, 0, 0), (10.0, 0, 0.0, 16, 0),
            (7.0, 15, 2.0, 8, 1), (20.0, 20, 12.0, 20, 2),
            (3.0, 5, 0.0, 0, 5),
        ] {
            let f64_result = damage_after_armor(amt, armor, tough, epf, res);
            let velors = damage_after_armor_velors(
                amt as f32, armor, tough as f32, epf, res);
            assert!((f64_result - f64::from(velors)).abs() < 1e-5,
                "{amt} {armor} {tough} {epf} {res}: {f64_result} vs {velors}");
        }
    }
    #[test]
    fn bh10_food_and_vehicle_velors_helpers() {
        // FoodData::eat_properties: caps at 20 / at hunger level.
        assert_eq!(food_after_eat(18.0, 2.0, 4, 6.0), (20.0, 8.0));
        assert_eq!(food_after_eat(10.0, 9.0, 2, 5.0), (12.0, 12.0));
        // cause_exhaustion: cap 40, invulnerable gains none.
        assert_eq!(exhaustion_after(39.0, 6.0, false), 40.0);
        assert_eq!(exhaustion_after(1.0, 6.0, true), 1.0);
        assert_eq!(exhaustion_after(1.0, -6.0, false), 1.0);
        assert_eq!(exhaustion_after(1.0, f32::NAN, false), 1.0);
        // enough_food_for_manoeuvres: hunger > 6 or flight.
        assert!(!enough_food_for_manoeuvres(6.0, false));
        assert!(enough_food_for_manoeuvres(7.0, false));
        assert!(enough_food_for_manoeuvres(0.0, true));
        // Starvation: Velors condition + Bedrock floor clamp.
        assert_eq!(starvation_damage(10.5, 1), Some(0.5));
        assert_eq!(starvation_damage(10.0, 1), None);
        assert_eq!(starvation_damage(2.0, 2), Some(1.0));
        assert_eq!(starvation_damage(1.0, 2), None);
        assert_eq!(starvation_damage(1.0, 3), Some(1.0));
        assert_eq!(starvation_damage(20.0, 0), None);
        assert_eq!(starvation_floor(1), 10.0);
        // Vehicle pure rules, direct velors_gameplay calls.
        assert_eq!(boat_rider_yaw_clamp(120.0, 0.0), (105.0, -15.0));
        assert_eq!(boat_rider_yaw_clamp(30.0, 0.0), (30.0, 0.0));
        assert_eq!(cart_seat([1.0, 64.0, 2.0], 0.5), [1.0, 64.5, 2.0]);
        assert_eq!(cart_push_from([0.0, 64.0, 0.0], [0.0, 64.0, 0.0]), None);
        let (px, pz) = cart_push_from([1.0, 64.0, 0.0], [0.0, 64.0, 0.0]).unwrap();
        assert!(px > 0.0 && pz == 0.0);
        assert!(vehicle_hit_destroys(false, 41.0, false));
        assert!(!vehicle_hit_destroys(false, 40.0, false));
        assert!(vehicle_hit_destroys(true, 1.0, false));
        assert!(tnt_cart_ignites_by_collision(true, 0.01));
        assert!(!tnt_cart_ignites_by_collision(true, 0.001));
        assert_eq!(furnace_cart_fuel_after(0), Some(3600));
        assert_eq!(furnace_cart_fuel_after(32000), None);
        assert!(!can_ride_cart("warden", 0));
        assert!(!can_ride_cart("wither", 0));
        assert!(can_ride_cart("zombie", 0));
        assert!(!can_ride_cart("zombie", 5));
        // Live damage path is the Velors chain now.
        assert!((damage_after_armor(10.0, 20, 8.0, 0, 0) - 3.0).abs() < 1e-5);
        assert_eq!(damage_after_armor(4.0, 0, 0.0, 0, 5), 0.0);
    }
    #[test]
    fn bh_gameplay_velors_combat_shield_gamemode() {
        // EPF magnitudes via Velors damage_protection effects.
        let prot = vec![("protection".to_string(), 4),
            ("fire_protection".to_string(), 4),
            ("feather_falling".to_string(), 4)];
        assert_eq!(protection_epf(&prot, "generic"), 4);
        assert_eq!(protection_epf(&prot, "fire"), 12);
        assert_eq!(protection_epf(&prot, "fall"), 16);
        assert_eq!(protection_epf(&Vec::new(), "fire"), 0);
        // Melee bonus via Velors damage effects + class gate.
        let sharp = vec![("sharpness".to_string(), 5)];
        assert_eq!(enchant_melee_bonus(&sharp, "other"), 3.0);
        let smite = vec![("smite".to_string(), 5)];
        assert_eq!(enchant_melee_bonus(&smite, "undead"), 12.5);
        assert_eq!(enchant_melee_bonus(&smite, "other"), 0.0);
        // Fire Aspect ignite via Velors post_attack effect.
        let fire = vec![("fire_aspect".to_string(), 2)];
        let hit = melee_attack(
            Some("minecraft:diamond_sword"), &fire,
            false, false, 0, 0, "other");
        assert_eq!(hit.fire_ticks, 160);
        // Knockback direction via velors-core Vec3.
        let v = knockback_velocity(
            [0.0, 64.0, 0.0], [3.0, 64.0, 4.0], 0.5, 0.0);
        assert!((v[0] - 0.3).abs() < 1e-9 && (v[2] - 0.4).abs() < 1e-9);
        assert_eq!(knockback_velocity(
            [0.0, 64.0, 0.0], [0.0, 64.0, 0.0], 0.5, 0.0)[0], 0.0);
        // Shield via Velors blocking_rules, canonical preset.
        assert_eq!(shield_raise_delay_ticks(), 5);
        assert_eq!(shield_blocked_damage(10.0, 0.0), 10.0);
        assert_eq!(shield_blocked_damage(10.0, 180.0), 0.0);
        // Regression: a finite damage past f32::MAX (1e300)
        // cast to inf for Velors's f32 resolve, which
        // fail-closes it to 0 blocked even head-on; the f64
        // wide arm must block it in full frontally and
        // nothing from behind, at the cap's edge and at
        // f64::MAX alike. Corrupt inputs fail closed too.
        assert_eq!(shield_blocked_damage(1e300, 0.0), 1e300);
        assert_eq!(shield_blocked_damage(1e300, 45.0), 1e300);
        assert_eq!(shield_blocked_damage(1e300, 180.0), 0.0);
        assert_eq!(shield_blocked_damage(1e300, -180.0), 0.0);
        let just_past_cap = f64::from(f32::MAX) * 2.0;
        assert_eq!(shield_blocked_damage(just_past_cap, 0.0), just_past_cap);
        assert_eq!(shield_blocked_damage(f64::MAX, 0.0), f64::MAX);
        assert_eq!(shield_blocked_damage(f64::MAX, 180.0), 0.0);
        assert_eq!(shield_blocked_damage(f64::INFINITY, 0.0), 0.0);
        assert_eq!(shield_blocked_damage(f64::NAN, 0.0), 0.0);
        assert_eq!(shield_blocked_damage(10.0, f64::NAN), 0.0);
        assert_eq!(shield_blocked_damage(-10.0, 0.0), 0.0);
        assert!(shield_blocks_hit(45.0, false));
        assert!(!shield_blocks_hit(45.0, true));
        assert!(!shield_blocks_hit(135.0, false));
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"), 100);
        assert_eq!(shield_disable_ticks("minecraft:iron_sword"), 0);
        assert_eq!(shield_durability_damage(2.9), 0);
        assert_eq!(shield_durability_damage(10.0), 11);
        // Gamemode identity via velors-core GameMode.
        assert!(gamemode_rules(3).forced_fly);
        assert!(!gamemode_rules(3).attack_mob);
        assert!(gamemode_rules(99).forced_fly);
        assert!(is_spectator(3) && is_creative(1));
        assert!(!is_spectator(0) && !is_creative(2));
        // Starvation decided by FoodData::tick itself.
        assert_eq!(starvation_damage(10.5, 1), Some(0.5));
        assert_eq!(starvation_damage(1.5, 2), Some(0.5));
        assert_eq!(starvation_damage(0.5, 3), Some(0.5));
        assert_eq!(starvation_damage(20.0, 0), None);
        assert_eq!(starvation_damage(0.0, 3), None);
    }
    #[test]
    fn velors_game_mode_is_strict() {
        assert_eq!(velors_game_mode(0).unwrap().name(), "survival");
        assert_eq!(velors_game_mode(3).unwrap().name(), "spectator");
        assert!(velors_game_mode(4).is_none());
        assert!(velors_game_mode(-1).is_none());
        // Clamping API unchanged.
        assert_eq!(normalize_gamemode(99), 3);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_direct_velors_enchant {
    use super::*;

    #[test]
    fn registry_backed_queries() {
        // Weight / costs / max level / anvil cost come from the
        // Velors registry entries, not local arithmetic.
        assert_eq!(enchant_weight("sharpness"), Some(10));
        assert_eq!(enchant_weight("mending"), Some(2));
        assert_eq!(enchant_min_cost("sharpness", 5), Some(45));
        assert_eq!(enchant_max_cost("sharpness", 5), Some(65));
        assert_eq!(enchant_max_level("sharpness"), Some(5));
        assert_eq!(enchant_max_level("sweeping_edge"), Some(3));
        assert_eq!(enchant_max_level("nope"), None);
        assert_eq!(anvil_enchant_cost("sharpness", 5, false), 5);
        assert_eq!(anvil_enchant_cost("mending", 1, true), 2);
        // Compatibility is Velors's exclusive_set check.
        assert!(enchants_conflict("sharpness", "smite"));
        assert!(enchants_conflict("density", "breach"));
        assert!(!enchants_conflict("sharpness", "sharpness"));
        assert!(!enchants_conflict("sharpness", "looting"));
        assert!(!enchants_conflict("sharpness", "nope"));
        // Curse / treasure via Velors tags.
        assert!(enchant_is_curse("curse_of_binding"));
        assert!(!enchant_is_curse("sharpness"));
        assert!(enchant_is_treasure("mending"));
        assert!(!enchant_is_treasure("density"));
        assert!(!enchant_is_treasure("nope"));
        // Enchantability via Velors props, pattern fallback intact.
        assert_eq!(enchantability("minecraft:golden_pickaxe"), 22);
        assert_eq!(enchantability("golden_pickaxe"), 22);
        assert_eq!(enchantability("minecraft:dirt"), 0);
        // Material prefix alone is not enchantable (the old table
        // seeded these into the Velors props): food, ingots,
        // blocks and eggs of an enchantable material read 0 and
        // the table gate refuses them, bare or namespaced.
        for item in [
            "minecraft:golden_apple", "golden_carrot",
            "minecraft:iron_ingot", "netherite_ingot",
            "minecraft:diamond_block", "iron_block",
            "minecraft:turtle_egg", "leather_horse_armor",
            "minecraft:stone_bricks", "leather_sword",
            "wooden_helmet",
        ] {
            assert_eq!(enchantability(item), 0, "{item}");
            assert!(!enchant_table_can_enchant(item, &Vec::new()),
                "{item}");
        }
        // Real armor/tool kinds keep their vanilla values.
        for (item, want) in [
            ("minecraft:wooden_sword", 15), ("stone_pickaxe", 5),
            ("minecraft:iron_axe", 14), ("iron_chestplate", 9),
            ("minecraft:golden_chestplate", 25),
            ("diamond_boots", 10), ("minecraft:netherite_hoe", 15),
            ("leather_chestplate", 15),
            ("minecraft:chainmail_leggings", 12),
            ("turtle_helmet", 9), ("minecraft:turtle_helmet", 9),
        ] {
            assert_eq!(enchantability(item), want, "{item}");
        }
        // Level names via Velors level_name.
        assert_eq!(enchant_level_roman(5), "V");
        assert_eq!(enchant_level_roman(0), "");
    }

    #[test]
    fn velors_table_costs_available_and_select() {
        // Same rolls as the old local formula: selected = 30.
        assert_eq!(
            enchant_table_costs(15, "minecraft:diamond_sword", 7, 15),
            [10, 21, 30]);
        assert_eq!(
            enchant_table_costs(15, "minecraft:dirt", 7, 15), [0; 3]);
        assert_eq!(
            enchant_table_costs(0, "minecraft:book", 0, 0), [1, 1, 1]);
        // Candidates: Bedrock-primary only, no treasure.
        let avail = available_enchants("minecraft:diamond_sword", 50);
        assert!(avail.contains(&("sharpness", 5)));
        assert!(!avail.iter().any(|(n, _)| enchant_is_treasure(n)));
        let axe = available_enchants("minecraft:diamond_axe", 30);
        assert!(axe.iter().any(|(n, _)| *n == "sharpness"));
        let mace = available_enchants("minecraft:mace", 30);
        assert!(mace.iter().any(|(n, _)| *n == "density"));
        assert!(!mace.iter().any(|(n, _)| *n == "wind_burst"));
        // Bedrock selection: deterministic for fixed rolls, picks
        // are primary-applicable, in-level, mutually compatible.
        let rolls = [0.9, 0.9, 0.9, 0.9, 0.1, 0.99, 0.5, 0.5];
        let picks = select_table_enchants(
            "minecraft:diamond_sword", 30, &rolls);
        assert!(!picks.is_empty());
        assert_eq!(picks, select_table_enchants(
            "minecraft:diamond_sword", 30, &rolls));
        for (n, l) in &picks {
            assert!(enchant_primary(n, "minecraft:diamond_sword"));
            assert!(*l >= 1 && *l <= enchant_max_level(n).unwrap());
            assert!(!enchant_is_treasure(n));
        }
        for a in &picks {
            for b in &picks {
                if a.0 != b.0 {
                    assert!(!enchants_conflict(&a.0, &b.0));
                }
            }
        }
        assert!(select_table_enchants(
            "minecraft:dirt", 30, &rolls).is_empty());
        assert!(select_table_enchants(
            "minecraft:diamond_sword", 0, &rolls).is_empty());
        // Provider pool + treasure gate through the same Velors
        // selection path.
        let no_treasure = select_provider_enchants(
            "minecraft:book", 30, &["mending", "sharpness"],
            false, &rolls);
        assert!(!no_treasure.iter().any(|(n, _)| n == "mending"));
    }

    #[test]
    fn direct_damage_chain_values() {
        // Full diamond vs 10, EPF-only, resistance-only, floor at 0.
        assert!((damage_after_armor(10.0, 20, 8.0, 0, 0) - 3.0).abs() < 1e-5);
        assert!((damage_after_armor(10.0, 0, 0.0, 16, 0) - 3.6).abs() < 1e-5);
        assert!((damage_after_armor(10.0, 0, 0.0, 0, 1) - 8.0).abs() < 1e-5);
        assert_eq!(damage_after_armor(10.0, 0, 0.0, 0, 5), 0.0);
        assert_eq!(damage_after_armor(0.0, 20, 8.0, 20, 0), 0.0);
        // Armor points clamp at 20 before Velors sees them.
        assert_eq!(damage_after_armor(10.0, 99, 8.0, 0, 0),
                   damage_after_armor(10.0, 20, 8.0, 0, 0));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wiring_prep {
    use super::*;
    #[test]
    fn dead_sets_adoption_invariants() {
        // Thorns: damage always 1..=4 when it triggers, never at 0.
        assert_eq!(thorns_trigger(0, 0.0), None);
        for i in 0..100 {
            if let Some(d) = thorns_trigger(3, i as f64 / 100.0) {
                assert!((1..=4).contains(&d), "thorns dmg {d}");
            }
        }
        assert_eq!(thorns_trigger(1, 0.15), None); // at, not under, 15%
        // Frost walker / soul speed level gates.
        assert_eq!(frost_walker_radius(0), 0);
        assert_eq!(frost_walker_radius(1), 3);
        assert!(!frost_walker_can_form(0, true, true, true));
        assert_eq!(soul_speed_bonus(0), 0.0);
        assert!((soul_speed_bonus(3) - 0.06).abs() < 1e-9);
        assert!(!soul_speed_durability(0, 0.0));
        // Grindstone: curse-only / empty grants no XP, keeps curses.
        let cursed = vec![("curse_of_binding".to_string(), 1)];
        assert_eq!(grindstone_result(&cursed, 0.5), (cursed, 0));
        assert_eq!(grindstone_result(&Vec::new(), 0.5).1, 0);
        // Anvil: rename-only still bounded by prior work in survival.
        assert_eq!(anvil_total_cost(0, 0, 0, true, false), Some(1));
        assert_eq!(anvil_total_cost(6, 0, 0, true, true), Some(64));
        assert!(!anvil_rename_valid(&"x".repeat(31)));
        // Table slot gate: creative bypasses level+lapis, bad slot no.
        assert!(enchant_slot_allowed(0, 30, 0, 0, true));
        assert!(!enchant_slot_allowed(3, 30, 99, 99, true));
        assert_eq!(enchant_slot_charge(1), Some((2, 2)));
        // Elytra boundary is max-1 (431), matching apply_durability.
        assert!(elytra_usable(0) && elytra_usable(430));
        assert!(!elytra_usable(431) && !elytra_usable(432));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_thorns_identity {
    use super::*;
    // roll 0.0 always procs at level >= 1; dealt 5.0 = clean hit.
    fn proc(
        wearer: ThornsAttacker,
        attacker: Option<ThornsAttacker>,
        cause: &str,
    ) -> Option<(ThornsAttacker, i32)> {
        thorns_retaliation(wearer, attacker, true, cause, 5.0, 3, 0.0)
    }
    #[test]
    fn identity_variants_and_resolve() {
        let p = ThornsAttacker::Player(5);
        let m = ThornsAttacker::Mob(5);
        assert_ne!(p, m); // variant is part of identity
        assert_eq!(p.runtime_id(), 5);
        assert!(p.is_player() && !m.is_player());
        // Melee direct, projectile owner, ownerless, both-set.
        assert_eq!(thorns_resolve_attacker(Some(m), None), Some(m));
        assert_eq!(thorns_resolve_attacker(None, Some(p)), Some(p));
        assert_eq!(thorns_resolve_attacker(None, None), None);
        assert_eq!(thorns_resolve_attacker(Some(m), Some(p)), Some(m));
    }
    #[test]
    fn retaliation_happy_paths() {
        // PvP, mob->player (mob short-name cause), player->mob.
        let (who, dmg) = proc(
            ThornsAttacker::Player(1),
            Some(ThornsAttacker::Player(2)), "player").unwrap();
        assert_eq!(who, ThornsAttacker::Player(2));
        assert!((1..=4).contains(&dmg));
        assert_eq!(
            proc(ThornsAttacker::Player(1),
                 Some(ThornsAttacker::Mob(9)), "zombie")
                .map(|(w, _)| w),
            Some(ThornsAttacker::Mob(9)));
        assert_eq!(
            proc(ThornsAttacker::Mob(9),
                 Some(ThornsAttacker::Player(1)), "melee")
                .map(|(w, _)| w),
            Some(ThornsAttacker::Player(1)));
        // Projectile: owner takes it, via resolve.
        let owner = thorns_resolve_attacker(
            None, Some(ThornsAttacker::Mob(7)));
        assert_eq!(
            proc(ThornsAttacker::Player(1), owner, "arrow")
                .map(|(w, _)| w),
            Some(ThornsAttacker::Mob(7)));
    }
    #[test]
    fn retaliation_never_procs() {
        let w = ThornsAttacker::Player(1);
        let a = Some(ThornsAttacker::Mob(9));
        // No identity / self-hit / dead attacker.
        assert_eq!(proc(w, None, "zombie"), None);
        assert_eq!(proc(w, Some(w), "player"), None);
        assert_eq!(thorns_retaliation(
            w, a, false, "zombie", 5.0, 3, 0.0), None);
        // Recursion + environmental/indirect causes.
        for cause in ["thorns", "fall", "lava", "magic",
                      "explosion", "wither", "void"] {
            assert_eq!(proc(w, a, cause), None, "{cause}");
            assert!(!thorns_cause_eligible(cause));
        }
        assert!(thorns_cause_eligible("zombie"));
        assert!(thorns_cause_eligible("player"));
        // Blocked/i-framed/absorbed (dealt 0), NaN, no thorns,
        // roll at/over the level*15% chance.
        for dealt in [0.0, -1.0, f64::NAN] {
            assert_eq!(thorns_retaliation(
                w, a, true, "zombie", dealt, 3, 0.0), None);
        }
        assert_eq!(thorns_retaliation(
            w, a, true, "zombie", 5.0, 0, 0.0), None);
        assert_eq!(thorns_retaliation(
            w, a, true, "zombie", 5.0, 1, 0.15), None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_grindstone_table_bedrock {
    use super::*;

    #[test]
    fn grindstone_curses_duplicates_and_xp() {
        // Two merged inputs: duplicate curse kept ONCE (highest,
        // namespaced input normalised), duplicate non-curse XP
        // counts for BOTH inputs: base 45+45=90, XP 45..=89.
        let list = vec![
            ("sharpness".into(), 5), ("sharpness".into(), 5),
            ("minecraft:curse_of_binding".into(), 1),
            ("curse_of_binding".into(), 1),
        ];
        let (kept, xp) = grindstone_result(&list, 0.0);
        assert_eq!(kept, vec![("curse_of_binding".to_string(), 1)]);
        assert_eq!(xp, 45);
        assert_eq!(grindstone_result(&list, 0.999).1, 89);
        // Unknown curse_of_* is stripped for no XP; level 0 too.
        let junk = vec![("curse_of_doom".into(), 1),
                        ("sharpness".into(), 0)];
        assert_eq!(grindstone_result(&junk, 0.5), (Vec::new(), 0));
        // NaN roll reads as 0.5, inside the band.
        let one = vec![("sharpness".into(), 5)];
        let xp = grindstone_result(&one, f64::NAN).1;
        assert!((23..=45).contains(&xp));
    }

    #[test]
    fn grindstone_output_rules() {
        assert_eq!(grindstone_next_uses(), 0);
        assert_eq!(
            grindstone_output_item("minecraft:enchanted_book", &vec![]),
            "minecraft:book");
        let curse = vec![("curse_of_vanishing".to_string(), 1)];
        assert_eq!(
            grindstone_output_item("minecraft:enchanted_book", &curse),
            "minecraft:enchanted_book");
        assert_eq!(
            grindstone_output_item("minecraft:diamond_sword", &vec![]),
            "minecraft:diamond_sword");
        // Single-input output gate (Bedrock).
        assert!(grindstone_single_has_output(
            &vec![("sharpness".into(), 1)], 0));
        assert!(!grindstone_single_has_output(&curse, 0));
        assert!(grindstone_single_has_output(&curse, 2));
        assert!(!grindstone_single_has_output(&vec![], 0));
        assert!(grindstone_single_has_output(&vec![], 1));
        // Repair merge: 100+100+floor(250*5%)=212 left, 38 damage;
        // cap at max; books do not repair-merge.
        assert_eq!(grindstone_repaired_damage(250, 150, 150), Some(38));
        assert_eq!(grindstone_repaired_damage(250, 0, 0), Some(0));
        assert_eq!(grindstone_repaired_damage(0, 0, 0), None);
        // Overflow regression: max near i32::MAX must cap at
        // full repair, not panic/wrap in `max * 5` or the
        // remaining-durability sum. Two fully-broken inputs
        // keep only the floor(5% of max) bonus.
        assert_eq!(
            grindstone_repaired_damage(i32::MAX, 0, 0), Some(0));
        assert_eq!(
            grindstone_repaired_damage(i32::MAX, i32::MAX, i32::MAX),
            Some(i32::MAX - (i64::from(i32::MAX) * 5 / 100) as i32));
    }

    #[test]
    fn bedrock_table_candidates() {
        // Min-cost only: Feather Falling IV offered far above its
        // Java max window (23..=29); protection IV at 50 too.
        let boots = available_enchants("minecraft:diamond_boots", 50);
        assert!(boots.contains(&("feather_falling", 4)));
        assert!(boots.contains(&("protection", 4)));
        assert!(boots.contains(&("thorns", 3)));
        // Below every minimum: nothing.
        assert!(available_enchants("minecraft:diamond_boots", 0)
            .is_empty());
        // Mace BE pool: smite/bane/fire aspect, never sharpness.
        let mace = available_enchants("minecraft:mace", 30);
        for e in ["smite", "bane_of_arthropods", "fire_aspect",
                  "density", "breach"] {
            assert!(mace.iter().any(|(n, _)| *n == e), "{e}");
        }
        assert!(!mace.iter().any(|(n, _)| *n == "sharpness"));
        // Input gate: unenchanted + enchantable only.
        assert!(enchant_table_can_enchant(
            "minecraft:diamond_sword", &vec![]));
        assert!(enchant_table_can_enchant("minecraft:book", &vec![]));
        assert!(!enchant_table_can_enchant(
            "minecraft:diamond_sword",
            &vec![("curse_of_vanishing".into(), 1)]));
        assert!(!enchant_table_can_enchant(
            "minecraft:enchanted_book", &vec![]));
        assert!(!enchant_table_can_enchant("minecraft:shears", &vec![]));
        assert!(!enchant_table_can_enchant("minecraft:dirt", &vec![]));
    }

    #[test]
    fn bedrock_selection_book_keeps_all_and_no_conflicts() {
        // Book, cost 30: draws 0,0 (e=1), float 0.99 -> modified
        // floor(31*1.147+0.5)=36; pick, extra-roll 0 passes
        // ((36+1)/50), pick again, extra-roll 0.99 stops.
        // Java would remove one book pick at random; Bedrock
        // keeps both.
        let rolls = [0.0, 0.0, 0.99, 0.0, 0.0, 0.5, 0.99];
        let picks = select_table_enchants("minecraft:book", 30, &rolls);
        assert_eq!(picks.len(), 2, "{picks:?}");
        assert_ne!(picks[0].0, picks[1].0);
        assert!(!enchants_conflict(&picks[0].0, &picks[1].0));
        // Sweep: no duplicates, no conflicts, no treasure, valid
        // levels, primary-only, for many deterministic roll sets.
        for seed in 0..200u32 {
            let rolls: Vec<f64> = (0..24)
                .map(|i| ((seed * 31 + i * 17) % 100) as f64 / 100.0)
                .collect();
            for item in ["minecraft:diamond_sword",
                         "minecraft:diamond_axe",
                         "minecraft:diamond_boots",
                         "minecraft:mace", "minecraft:book"] {
                let picks = select_table_enchants(item, 30, &rolls);
                for (i, (n, l)) in picks.iter().enumerate() {
                    assert!(!enchant_is_treasure(n), "{item} {n}");
                    assert!(*l >= 1
                        && *l <= enchant_max_level(n).unwrap());
                    if item != "minecraft:book" {
                        assert!(enchant_primary(n, item), "{item} {n}");
                    }
                    for (m, _) in &picks[i + 1..] {
                        assert_ne!(n, m, "duplicate {n} on {item}");
                        assert!(!enchants_conflict(n, m),
                                "{n} vs {m} on {item}");
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave2_combat_looting_efficiency {
    use super::*;

    #[test]
    fn efficiency_via_velors_attribute() {
        assert_eq!(efficiency_bonus(0), 0.0);
        assert_eq!(efficiency_bonus(-1), 0.0);
        assert_eq!(efficiency_bonus(1), 2.0);
        assert_eq!(efficiency_bonus(5), 26.0);
        // Past the cache: direct Velors evaluation.
        assert_eq!(efficiency_bonus(20), 401.0);
    }

    #[test]
    fn unbreaking_via_velors_item_damage() {
        assert_eq!(durability_consume_chance(0, false), 1.0);
        assert_eq!(durability_consume_chance(0, true), 1.0);
        // Tool: 1/(level+1); armor: 0.6 + 0.4/(level+1) (f32
        // fraction evaluation, so compare to 1e-6).
        assert!((durability_consume_chance(3, false) - 0.25).abs() < 1e-6);
        assert!((durability_consume_chance(3, true) - 0.7).abs() < 1e-6);
        assert!((durability_consume_chance(1, false) - 0.5).abs() < 1e-6);
        // Cache regression: the cached surface (levels 0..=16,
        // tool + armor rows) is bit-identical to direct Velors
        // evaluation on every level, repeated calls included,
        // and past-the-cache / ghost levels still evaluate (or
        // floor) exactly as the uncached form does.
        for level in -2..=25 {
            for is_armor in [false, true] {
                assert_eq!(
                    durability_consume_chance(level, is_armor),
                    durability_consume_chance_uncached(level, is_armor),
                    "level {level} armor {is_armor}");
                assert_eq!(
                    durability_consume_chance(level, is_armor),
                    durability_consume_chance(level, is_armor),
                    "repeat level {level} armor {is_armor}");
            }
        }
    }

    #[test]
    fn melee_strength_weakness_knockback_via_velors() {
        let none: EnchantList = Vec::new();
        let base = melee_attack(
            Some("minecraft:diamond_sword"), &none,
            false, false, 0, 0, "other");
        assert_eq!(base.damage, 7.0);
        assert_eq!(base.knockback, 0.4);
        // Strength II +3/level, Weakness I -4 (Velors template).
        let buffed = melee_attack(
            Some("minecraft:diamond_sword"), &none,
            false, false, 2, 1, "other");
        assert_eq!(buffed.damage, 9.0);
        // Knockback II: vanilla-composed 0.2 + 0.5*2; sprint +1 level.
        let kb = vec![("knockback".to_string(), 2)];
        let hit = melee_attack(
            Some("minecraft:diamond_sword"), &kb,
            false, false, 0, 0, "other");
        assert_eq!(hit.knockback, 1.2);
        let sprint = melee_attack(
            Some("minecraft:diamond_sword"), &kb,
            false, true, 0, 0, "other");
        assert_eq!(sprint.knockback, 1.7);
    }

    #[test]
    fn looting_and_thorns_via_velors_effects() {
        // equipment_drops +0.01/level, f32-evaluated.
        assert!((looting_rare_chance(0.025, 3) - 0.055).abs() < 1e-6);
        assert_eq!(looting_rare_chance(0.025, 0), 0.025);
        assert!((equipment_drop_chance(3) - 0.115).abs() < 1e-6);
        assert_eq!(equipment_drop_chance(0), 0.085);
        // Bedrock uniform count, unchanged distribution.
        assert_eq!(looting_bonus_count(3, 0.0), 0);
        assert_eq!(looting_bonus_count(3, 0.5), 2);
        assert_eq!(looting_bonus_count(3, 0.99), 3);
        // Thorns bounds/chance from the post_attack definition;
        // exact 15% boundary still does not trigger.
        assert_eq!(thorns_trigger(1, 0.15), None);
        assert!(thorns_trigger(1, 0.149).is_some());
        assert_eq!(thorns_trigger(0, 0.0), None);
        for i in 0..100 {
            if let Some(d) = thorns_trigger(3, i as f64 / 100.0) {
                assert!((1..=4).contains(&d), "thorns dmg {d}");
            }
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave3_enchant_effects {
    use super::*;

    #[test]
    fn attribute_effects_via_velors() {
        // Respiration oxygen bonus: 300-tick base x (1 + level).
        assert_eq!(respiration_air_ticks(0), 300);
        assert_eq!(respiration_air_ticks(3), 1200);
        assert!(respiration_drown_damage(0, 0.99));
        assert!(!respiration_drown_damage(3, 0.25)); // at 1/4, not under
        assert!(respiration_drown_damage(3, 0.24));
        // Soul Speed movement-speed addition (Bedrock values).
        assert_eq!(soul_speed_bonus(0), 0.0);
        assert!((soul_speed_bonus(1) - 0.04).abs() < 1e-9);
        assert!((soul_speed_bonus(3) - 0.06).abs() < 1e-9);
        // Swift Sneak: 0.3 + 0.15/level, capped 0.85, clamped.
        assert!((swift_sneak_factor(0) - 0.3).abs() < 1e-9);
        assert!((swift_sneak_factor(2) - 0.6).abs() < 1e-9);
        assert!((swift_sneak_factor(3) - 0.75).abs() < 1e-9);
        assert!((swift_sneak_factor(9) - 0.75).abs() < 1e-9);
        // Depth Strider efficiency level/3 over the 0.51 base.
        assert!((depth_strider_swim_factor(0) - 0.51).abs() < 1e-9);
        assert!((depth_strider_swim_factor(3) - 1.0).abs() < 1e-9);
        // Aqua Affinity submerged-mining addition cancels 0.2.
        assert_eq!(underwater_dig_factor(false, true), 0.2);
        assert_eq!(underwater_dig_factor(true, true), 1.0);
        assert_eq!(underwater_dig_factor(true, false), 1.0);
    }

    #[test]
    fn disk_bane_soul_durability_mending_via_velors() {
        // Frost Walker replace-disk radius 3 + 1/level above I.
        assert_eq!(frost_walker_radius(0), 0);
        assert_eq!(frost_walker_radius(1), 3);
        assert_eq!(frost_walker_radius(2), 4);
        // Bane slowness duration bounds 20..=30 ticks, arthropod only.
        assert_eq!(bane_slowness_ticks(5, "arthropod", 0.0), 20);
        assert_eq!(bane_slowness_ticks(5, "arthropod", 0.99), 30);
        assert_eq!(bane_slowness_ticks(5, "undead", 0.0), 0);
        // Soul Speed boot durability: 4% boundary is not under.
        assert!(soul_speed_durability(3, 0.039));
        assert!(!soul_speed_durability(3, 0.04));
        assert!(!soul_speed_durability(0, 0.0));
        // Mending repair_with_xp ratio/ceil is pinned once in
        // `curses_mending_names`; not duplicated here.
    }

    #[test]
    fn curses_via_velors_components() {
        let binding = vec![("curse_of_binding".to_string(), 1)];
        assert!(prevents_armor_change(&binding));
        assert!(!prevents_armor_change(&Vec::new()));
        assert!(!prevents_armor_change(
            &vec![("protection".to_string(), 4)]));
        // Namespaced vanishing destroys even with keepInventory.
        let vanishing =
            vec![("minecraft:curse_of_vanishing".to_string(), 1)];
        assert_eq!(death_item_fate(&vanishing, true),
                   DeathItemFate::Destroy);
        assert_eq!(death_item_fate(&binding, true),
                   DeathItemFate::Keep);
        assert_eq!(death_item_fate(&binding, false),
                   DeathItemFate::Drop);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_production_surface {
    use super::*;

    fn list(pairs: &[(&str, i32)]) -> EnchantList {
        pairs.iter()
            .map(|(n, l)| (n.to_string(), *l))
            .collect()
    }

    #[test]
    fn worn_levels_read_correct_slots() {
        // Swift Sneak on boots / Depth Strider on leggings must
        // NOT count: each level comes from its own slot only.
        let levels = WornEnchantLevels::from_armor(
            &list(&[("respiration", 3), ("aqua_affinity", 1)]),
            &list(&[("depth_strider", 3)]),
            &list(&[("swift_sneak", 3)]),
        );
        assert_eq!(levels.respiration, 3);
        assert!(levels.aqua_affinity);
        assert_eq!(levels.swift_sneak, 0);
        assert_eq!(levels.depth_strider, 0);
        // Namespaced stored names read the same as bare.
        let levels = WornEnchantLevels::from_armor(
            &list(&[("minecraft:respiration", 2)]),
            &list(&[("minecraft:swift_sneak", 2)]),
            &list(&[("minecraft:depth_strider", 2)]),
        );
        assert_eq!(levels.respiration, 2);
        assert_eq!(levels.swift_sneak, 2);
        assert_eq!(levels.depth_strider, 2);
        assert!(!levels.aqua_affinity);
    }

    #[test]
    fn worn_factors_match_live_models() {
        let none = worn_enchant_factors(
            WornEnchantLevels::default(), true);
        assert_eq!(none.respiration_air_ticks, 300);
        assert_eq!(none.respiration_air_drain, 1.0);
        assert_eq!(none.underwater_dig_factor, 0.2);
        assert!((none.swift_sneak_factor - 0.3).abs() < 1e-9);
        assert!((none.depth_strider_swim_factor - 0.51).abs() < 1e-9);
        assert_eq!(none.depth_strider_swim_multiplier, 1.0);

        let maxed = worn_enchant_factors(WornEnchantLevels {
            respiration: 3,
            aqua_affinity: true,
            swift_sneak: 3,
            depth_strider: 3,
        }, true);
        assert_eq!(maxed.respiration_air_ticks, 1200);
        // Drain is exactly the live inline 1/(level+1).
        assert_eq!(maxed.respiration_air_drain, 0.25);
        assert_eq!(maxed.underwater_dig_factor, 1.0);
        assert!((maxed.swift_sneak_factor - 0.75).abs() < 1e-9);
        assert!((maxed.depth_strider_swim_factor - 1.0).abs() < 1e-9);
        // Multiplier on existing water speed: 1/0.51 at III.
        assert!((maxed.depth_strider_swim_multiplier
            - 1.0 / 0.51).abs() < 1e-9);
        // Dry head: no dig penalty whatever the helmet.
        let dry = worn_enchant_factors(
            WornEnchantLevels::default(), false);
        assert_eq!(dry.underwater_dig_factor, 1.0);
    }

    fn movement_input() -> WornMovementSpeedInput {
        // player.rs calibration: WALK 4.317, sprint x1.3,
        // swim targets 1.4 wade / 2.2 sprint / 0.9 lava.
        WornMovementSpeedInput {
            walk_speed: 4.317,
            sprint_speed: 4.317 * 1.3,
            sneaking: false,
            blocking: false,
            sprinting: false,
            in_water: false,
            in_lava: false,
            wade_swim_target: 1.4,
            sprint_swim_target: 2.2,
            lava_swim_target: 0.9,
        }
    }

    #[test]
    fn worn_movement_plan_wires_swift_sneak_and_depth_strider() {
        let empty = list(&[]);
        let swift3 = list(&[("swift_sneak", 3)]);
        let depth3 = list(&[("depth_strider", 3)]);
        let sneak = WornMovementSpeedInput {
            sneaking: true, ..movement_input() };
        // No enchant: exactly today's fixed speeds.
        let p = worn_movement_speed_plan(&empty, &empty, sneak);
        assert!((p.ground_speed - 4.317 * 0.3).abs() < 1e-9);
        assert_eq!(p.swim_target, 0.0); // dry: no target
        // Swift Sneak III: walk x 0.75, NOT sneak-speed x 0.75.
        let p = worn_movement_speed_plan(&swift3, &empty, sneak);
        assert!((p.ground_speed - 4.317 * 0.75).abs() < 1e-9);
        // Blocking without sneaking: plain 0.3 pace, no boost.
        let block = WornMovementSpeedInput {
            blocking: true, ..movement_input() };
        let p = worn_movement_speed_plan(&swift3, &empty, block);
        assert!((p.ground_speed - 4.317 * 0.3).abs() < 1e-9);
        // Sneaking while blocking (and sprinting): sneak pace.
        let both = WornMovementSpeedInput {
            sneaking: true, blocking: true, sprinting: true,
            ..movement_input() };
        let p = worn_movement_speed_plan(&swift3, &empty, both);
        assert!((p.ground_speed - 4.317 * 0.75).abs() < 1e-9);
        // Walk / sprint untouched by either enchant.
        let p = worn_movement_speed_plan(
            &swift3, &depth3, movement_input());
        assert_eq!(p.ground_speed, 4.317);
        let sprint = WornMovementSpeedInput {
            sprinting: true, ..movement_input() };
        let p = worn_movement_speed_plan(&swift3, &depth3, sprint);
        assert!((p.ground_speed - 4.317 * 1.3).abs() < 1e-9);
        // Depth Strider III in water: existing target x 1/0.51
        // (the multiplier, never the raw factor).
        let water = WornMovementSpeedInput {
            in_water: true, ..movement_input() };
        let p = worn_movement_speed_plan(&empty, &empty, water);
        assert_eq!(p.swim_target, 1.4);
        let p = worn_movement_speed_plan(&empty, &depth3, water);
        assert!((p.swim_target - 1.4 / 0.51).abs() < 1e-9);
        let sprint_swim = WornMovementSpeedInput {
            in_water: true, sprinting: true, ..movement_input() };
        let p = worn_movement_speed_plan(
            &empty, &depth3, sprint_swim);
        assert!((p.swim_target - 2.2 / 0.51).abs() < 1e-9);
        // Lava: Depth Strider never applies, even with both
        // medium flags set.
        let lava = WornMovementSpeedInput {
            in_water: true, in_lava: true, ..movement_input() };
        let p = worn_movement_speed_plan(&empty, &depth3, lava);
        assert_eq!(p.swim_target, 0.9);
        // Swapped slots count for nothing.
        let p = worn_movement_speed_plan(&depth3, &swift3, sneak);
        assert!((p.ground_speed - 4.317 * 0.3).abs() < 1e-9);
        let p = worn_movement_speed_plan(&depth3, &swift3, water);
        assert_eq!(p.swim_target, 1.4);
        // Namespaced + duplicate max + over-level clamp at III.
        let swift_over = list(&[("swift_sneak", 1),
                                ("minecraft:swift_sneak", 99)]);
        let p = worn_movement_speed_plan(
            &swift_over, &empty, sneak);
        assert!((p.ground_speed - 4.317 * 0.75).abs() < 1e-9);
        let depth_over = list(&[("minecraft:depth_strider", 99)]);
        let p = worn_movement_speed_plan(
            &empty, &depth_over, water);
        assert!((p.swim_target - 1.4 / 0.51).abs() < 1e-9);
        // Negative levels / NaN speeds never invert or poison.
        let neg = list(&[("swift_sneak", -2)]);
        let p = worn_movement_speed_plan(&neg, &empty, sneak);
        assert!((p.ground_speed - 4.317 * 0.3).abs() < 1e-9);
        let nan = WornMovementSpeedInput {
            walk_speed: f64::NAN, ..sneak };
        let p = worn_movement_speed_plan(&swift3, &empty, nan);
        assert_eq!(p.ground_speed, 0.0);
    }

    #[test]
    fn drown_roll_gated_on_empty_air() {
        assert!(!respiration_drown_due(0, false, 0.0));
        assert!(respiration_drown_due(0, true, 0.99));
        assert!(!respiration_drown_due(3, true, 0.25));
        assert!(respiration_drown_due(3, true, 0.24));
    }

    #[test]
    fn bane_effect_arthropod_only_with_amplifier() {
        let sword = list(&[("bane_of_arthropods", 5)]);
        let hit = bane_slowness_effect(&sword, "spider", 0.0)
            .expect("arthropod + bane procs");
        assert_eq!(hit.amplifier, 3); // Slowness IV
        assert_eq!(hit.ticks, 20);
        assert_eq!(
            bane_slowness_effect(&sword, "spider", 0.99)
                .map(|b| b.ticks),
            Some(30));
        assert_eq!(bane_slowness_effect(&sword, "zombie", 0.0), None);
        assert_eq!(
            bane_slowness_effect(&list(&[]), "spider", 0.0), None);
    }

    #[test]
    fn mending_pick_filters_and_maps_index() {
        let candidates = [
            mending_candidate_of(0, &list(&[("mending", 1)])),
            mending_candidate_of(50, &list(&[("unbreaking", 3)])),
            mending_candidate_of(5, &list(&[("mending", 1)])),
            mending_candidate_of(100, &list(&[("mending", 1)])),
        ];
        // Only indices 2 and 3 are eligible; roll picks between
        // them and the ORIGINAL index comes back.
        let first = mending_pick(&candidates, 10, 0.0).unwrap();
        assert_eq!(first.index, 2);
        assert_eq!(first.restored, 5);
        assert_eq!(first.xp_consumed, 3);
        assert_eq!(first.xp_to_levels, 7);
        let second = mending_pick(&candidates, 10, 0.99).unwrap();
        assert_eq!(second.index, 3);
        assert_eq!(second.restored, 20);
        assert_eq!(second.xp_to_levels, 0);
        // No eligible candidate / no XP: whole orb to levels.
        assert_eq!(mending_pick(&candidates[..2], 10, 0.0), None);
        assert_eq!(mending_pick(&candidates, 0, 0.0), None);
        assert_eq!(mending_pick(&[], 10, 0.0), None);
    }

    #[test]
    fn worn_levels_clamp_negative_and_take_duplicate_max() {
        // Corrupt/NBT negative levels clamp to 0; duplicates
        // (bare + namespaced) take the max, never the sum.
        let levels = WornEnchantLevels::from_armor(
            &list(&[("respiration", -2), ("aqua_affinity", 0)]),
            &list(&[("swift_sneak", 1),
                    ("minecraft:swift_sneak", 3)]),
            &list(&[("depth_strider", -1)]),
        );
        assert_eq!(levels.respiration, 0);
        assert!(!levels.aqua_affinity);
        assert_eq!(levels.swift_sneak, 3);
        assert_eq!(levels.depth_strider, 0);
        // Direct struct construction with negatives still
        // yields the no-enchant factors (no inverted drain).
        let f = worn_enchant_factors(WornEnchantLevels {
            respiration: -3,
            aqua_affinity: false,
            swift_sneak: -1,
            depth_strider: -2,
        }, true);
        assert_eq!(f.respiration_air_ticks, 300);
        assert_eq!(f.respiration_air_drain, 1.0);
        assert!((f.swift_sneak_factor - 0.3).abs() < 1e-9);
        assert_eq!(f.depth_strider_swim_multiplier, 1.0);
    }

    #[test]
    fn worn_factors_intermediate_and_overlevel() {
        let f = worn_enchant_factors(WornEnchantLevels {
            respiration: 1,
            aqua_affinity: false,
            swift_sneak: 1,
            depth_strider: 1,
        }, true);
        assert_eq!(f.respiration_air_ticks, 600);
        assert_eq!(f.respiration_air_drain, 0.5);
        assert!((f.swift_sneak_factor - 0.45).abs() < 1e-9);
        // Depth I closes 1/3 of the 0.51 -> 1.0 gap.
        let expect = 0.51 + 0.49 / 3.0;
        assert!((f.depth_strider_swim_factor - expect).abs() < 1e-9);
        assert!((f.depth_strider_swim_multiplier
            - expect / 0.51).abs() < 1e-9);
        // Depth II likewise exact (2/3 through the f64 path;
        // the f32 + micro-snap path read 0.666667 and failed
        // this test in bh-test-full2.log).
        let expect2 = 0.51 + 0.49 * 2.0 / 3.0;
        assert!((depth_strider_swim_factor(2) - expect2).abs()
            < 1e-9);
        // Over-level Swift/Depth clamp at III; Respiration
        // keeps scaling like the live inline drain.
        let over = worn_enchant_factors(WornEnchantLevels {
            respiration: 5,
            aqua_affinity: true,
            swift_sneak: 99,
            depth_strider: 99,
        }, true);
        assert_eq!(over.respiration_air_ticks, 1800);
        assert!((over.swift_sneak_factor - 0.75).abs() < 1e-9);
        assert!((over.depth_strider_swim_factor - 1.0).abs() < 1e-9);
    }

    #[test]
    fn slowness_factor_and_bane_merge_contract() {
        // Amplifier 0 is today's flat 0.85; Bane IV is 0.40;
        // the factor floors at 0 and never speeds up.
        assert!((slowness_speed_factor(0) - 0.85).abs() < 1e-9);
        assert!((slowness_speed_factor(3) - 0.40).abs() < 1e-9);
        assert_eq!(slowness_speed_factor(6), 0.0);
        assert_eq!(slowness_speed_factor(99), 0.0);
        assert!((slowness_speed_factor(-4) - 0.85).abs() < 1e-9);
        let bane = BaneSlowness { amplifier: 3, ticks: 25 };
        assert!((bane.speed_factor() - 0.40).abs() < 1e-9);
        // Merge: none -> incoming; stronger replaces; equal
        // keeps longer; weaker never downgrades.
        assert_eq!(bane_slowness_merge(None, bane), bane);
        let weak = BaneSlowness { amplifier: 0, ticks: 600 };
        assert_eq!(bane_slowness_merge(Some(weak), bane), bane);
        assert_eq!(bane_slowness_merge(Some(bane), weak), bane);
        let shorter = BaneSlowness { amplifier: 3, ticks: 20 };
        assert_eq!(
            bane_slowness_merge(Some(bane), shorter), bane);
        let longer = BaneSlowness { amplifier: 3, ticks: 30 };
        assert_eq!(
            bane_slowness_merge(Some(bane), longer), longer);
    }

    #[test]
    fn bane_all_arthropods_namespaced_and_roll_clamp() {
        // Every arthropod class member procs at any Bane
        // level, amplifier always IV; namespaced stored
        // names read the same; out-of-range rolls clamp to
        // the 20..=30 tick bounds instead of escaping them.
        for target in ["spider", "cave_spider", "silverfish",
                       "endermite", "bee"] {
            let hit = bane_slowness_effect(
                &list(&[("minecraft:bane_of_arthropods", 1)]),
                target, 0.5).expect("arthropod procs");
            assert_eq!(hit.amplifier, 3);
            assert!((20..=30).contains(&hit.ticks));
        }
        let sword = list(&[("bane_of_arthropods", 5)]);
        assert_eq!(
            bane_slowness_effect(&sword, "spider", -1.0)
                .map(|b| b.ticks),
            Some(20));
        assert_eq!(
            bane_slowness_effect(&sword, "spider", 7.0)
                .map(|b| b.ticks),
            Some(30));
        for target in ["zombie", "skeleton", "cow", "player"] {
            assert_eq!(
                bane_slowness_effect(&sword, target, 0.0), None);
        }
    }

    #[test]
    fn mending_pick_invariants_and_roll_clamp() {
        // Namespaced mending counts; negative damage and
        // undamaged/non-mending stacks never pick.
        let candidates = [
            mending_candidate_of(-5, &list(&[("mending", 1)])),
            mending_candidate_of(
                7, &list(&[("minecraft:mending", 1)])),
            mending_candidate_of(9, &list(&[("mending", 1)])),
        ];
        for (roll, want) in [(-1.0, 1usize), (0.0, 1),
                             (0.99, 2), (7.0, 2)] {
            let pick = mending_pick(&candidates, 4, roll)
                .expect("eligible candidate");
            assert_eq!(pick.index, want);
            assert!(pick.restored
                <= candidates[pick.index].damage);
            // No XP created or lost across the split.
            assert_eq!(pick.xp_consumed + pick.xp_to_levels, 4);
        }
        // Orb smaller than the repair: all of it consumed.
        let pick = mending_pick(&candidates, 1, 0.0).unwrap();
        assert_eq!(pick.restored, 2);
        assert_eq!(pick.xp_consumed, 1);
        assert_eq!(pick.xp_to_levels, 0);
        // Negative orb: whole (non-)orb stays with levels.
        assert_eq!(mending_pick(&candidates, -3, 0.0), None);
        // No eligible candidate at all: None (the deleted
        // standalone index helper's empty case, now inlined).
        assert_eq!(mending_pick(&[], 10, 0.5), None);
    }

    #[test]
    fn furnace_xp_plan_fraction_roll_and_drain() {
        // Whole pool pays out exactly, any roll; pool drains.
        for roll in [0.0, 0.5, 0.99] {
            let plan = furnace_xp_plan(7.0, roll);
            assert_eq!(plan.xp_orbs, 7);
            assert_eq!(plan.xp_remaining, 0.0);
        }
        // One iron smelt (0.7): 70% one orb, else nothing --
        // and the fraction never banks for later.
        assert_eq!(furnace_xp_plan(0.7, 0.0).xp_orbs, 1);
        assert_eq!(furnace_xp_plan(0.7, 0.69).xp_orbs, 1);
        assert_eq!(furnace_xp_plan(0.7, 0.7).xp_orbs, 0);
        assert_eq!(furnace_xp_plan(0.7, 0.99).xp_orbs, 0);
        assert_eq!(furnace_xp_plan(0.7, 0.99).xp_remaining, 0.0);
        // Mixed pool: floor guaranteed, fraction rolls once.
        assert_eq!(furnace_xp_plan(3.25, 0.24).xp_orbs, 4);
        assert_eq!(furnace_xp_plan(3.25, 0.25).xp_orbs, 3);
        // Roll outside [0, 1) clamps, never panics.
        assert_eq!(furnace_xp_plan(0.5, -1.0).xp_orbs, 1);
        assert_eq!(furnace_xp_plan(0.5, 7.0).xp_orbs, 0);
        // Empty / corrupt pools pay 0 and drain to 0.
        for stored in [0.0, -2.5, f32::NAN, f32::INFINITY] {
            let plan = furnace_xp_plan(stored, 0.0);
            assert_eq!(plan.xp_orbs, 0);
            assert_eq!(plan.xp_remaining, 0.0);
        }
        // Absurd pool saturates instead of wrapping.
        assert_eq!(
            furnace_xp_plan(1.0e30, 0.0).xp_orbs, i32::MAX);
    }

    #[test]
    fn missing_registry_definition_is_named_not_silent() {
        // Reason strings distinguish absent enchant from absent
        // component; the log-once wrapper is exercised through
        // the degrading entry points (stderr line, 0/None out).
        let absent = missing_effect_reason(
            "no_such_enchant", "minecraft:damage").unwrap();
        assert!(absent.contains("absent from the registry"));
        let no_component = missing_effect_reason(
            "protection", "minecraft:no_such_component").unwrap();
        assert!(no_component.contains("has no"));
        assert_eq!(missing_effect_reason(
            "protection", "minecraft:damage_protection"), None);
        assert_eq!(velors_effect_entry(
            "no_such_enchant", "minecraft:damage"), None);
        assert_eq!(velors_enchant_value(
            "no_such_enchant", 1, "minecraft:damage"), 0.0);
        assert_eq!(velors_attribute_add(
            "no_such_enchant", 1, "minecraft:movement_speed"), 0.0);
        // Present definitions still evaluate (no false log path
        // taken for the live magnitudes).
        assert!(velors_effect_entry(
            "unbreaking", "minecraft:item_damage").is_some());
        assert_eq!(velors_enchant_value(
            "sharpness", 5, "minecraft:damage"), 3.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_production_surface_wave8 {
    use super::*;

    fn list(pairs: &[(&str, i32)]) -> EnchantList {
        pairs.iter()
            .map(|(n, l)| (n.to_string(), *l))
            .collect()
    }

    #[test]
    fn armor_epf_total_fireball_and_cap() {
        // Fireball admits Fire + Projectile on top of
        // Protection (counted once); total caps at 20.
        let piece = list(&[("protection", 4),
                           ("fire_protection", 4),
                           ("projectile_protection", 4)]);
        assert_eq!(protection_epf(&piece, "fireball"), 20);
        assert_eq!(armor_epf_total(&[piece.clone()], "fire"), 12);
        assert_eq!(armor_epf_total(&[piece], "generic"), 4);
        let two = [list(&[("protection", 4),
                          ("feather_falling", 4)]),
                   list(&[("protection", 4)])];
        assert_eq!(armor_epf_total(&two, "fall"), 20);
        assert_eq!(armor_epf_total(&[], "fire"), 0);
    }

    #[test]
    fn table_take_plan_gates_and_prices() {
        let rolls = [0.5; 64];
        let take = enchant_table_take_plan(
            "minecraft:diamond_sword", &list(&[]),
            2, 30, 30, 3, false, &rolls)
            .expect("valid take");
        assert_eq!(take.lapis_cost, 3);
        assert_eq!(take.level_cost, 3);
        assert!(!take.enchants.is_empty());
        // Already enchanted / lapis short / bad slot refuse.
        assert_eq!(enchant_table_take_plan(
            "minecraft:diamond_sword",
            &list(&[("sharpness", 1)]),
            2, 30, 30, 3, false, &rolls), None);
        assert_eq!(enchant_table_take_plan(
            "minecraft:diamond_sword", &list(&[]),
            2, 30, 30, 2, false, &rolls), None);
        assert_eq!(enchant_table_take_plan(
            "minecraft:diamond_sword", &list(&[]),
            3, 30, 30, 3, false, &rolls), None);
        // Creative needs neither level nor lapis.
        assert!(enchant_table_take_plan(
            "minecraft:diamond_sword", &list(&[]),
            2, 30, 0, 0, true, &rolls).is_some());
    }

    #[test]
    fn anvil_plans_costed_rename_only_and_material() {
        // Book combine: sharpness IV+IV -> V, Bedrock
        // increase-only cost 1 (one level x book x1).
        let plan = anvil_combine_plan(
            &list(&[("sharpness", 4)]),
            &list(&[("sharpness", 4)]),
            true, 0, 0, None, None, false).expect("combine");
        assert_eq!(enchant_level(&plan.enchants, "sharpness"), 5);
        assert_eq!(plan.level_cost, 1);
        assert_eq!(plan.next_uses, 1);
        assert!(!plan.rename_only);
        // Rename-only: 1 + penalty, no accumulation; unchanged
        // name and survival >39 refuse, creative pays.
        let plan = anvil_combine_plan(
            &list(&[("sharpness", 4)]), &list(&[]),
            false, 3, 0, None, Some("Excalibur"), false)
            .expect("rename only");
        assert_eq!(plan.level_cost, 8);
        assert_eq!(plan.next_uses, 3);
        assert!(plan.rename_only);
        assert_eq!(plan.name_to_write.as_deref(),
                   Some("Excalibur"));
        assert_eq!(anvil_combine_plan(
            &list(&[]), &list(&[]), false, 0, 0,
            Some("A"), Some("A"), false), None);
        assert_eq!(anvil_combine_plan(
            &list(&[]), &list(&[]), false, 6, 0,
            None, Some("A"), false), None);
        assert_eq!(anvil_combine_plan(
            &list(&[]), &list(&[]), false, 6, 0,
            None, Some("A"), true)
            .map(|p| p.level_cost), Some(64));
        // Material: 4 units restore a 1561 pickaxe from 100.
        let plan = anvil_material_plan(
            1561, 100, 64, 0, None, None, false)
            .expect("material repair");
        assert_eq!(plan.units_consumed, 4);
        assert_eq!(plan.remaining_after, 1561);
        assert_eq!(plan.level_cost, 4);
        assert_eq!(plan.next_uses, 1);
        assert_eq!(anvil_material_plan(
            1561, 1561, 64, 0, None, None, false), None);
    }

    #[test]
    fn anvil_station_plan_all_arms() {
        // Book arm delegates exact Bedrock cost (IV+IV -> V
        // is a one-level increase = 1); damage carried over.
        let plan = anvil_station_plan(
            1561, &list(&[("sharpness", 4)]), 100,
            AnvilSecond::Book(&list(&[("sharpness", 4)])),
            0, 0, None, None, false).expect("book");
        assert_eq!(enchant_level(&plan.enchants, "sharpness"), 5);
        assert_eq!(plan.level_cost, 1);
        assert_eq!(plan.damage_after, 100);
        assert_eq!(plan.consumed_second, 1);
        assert_eq!(plan.next_uses, 1);
        // Empty book and no-work preview are not operations.
        assert_eq!(anvil_station_plan(
            1561, &list(&[]), 0,
            AnvilSecond::Book(&list(&[])),
            0, 0, None, Some("A"), false), None);
        assert_eq!(anvil_station_plan(
            1561, &list(&[]), 0, AnvilSecond::None,
            0, 0, None, None, false), None);
        // Rename-only: penalty priced, not accumulated, free slot.
        let plan = anvil_station_plan(
            1561, &list(&[]), 7, AnvilSecond::None,
            3, 0, None, Some("Excalibur"), false)
            .expect("rename only");
        assert_eq!(plan.level_cost, 8);
        assert_eq!(plan.next_uses, 3);
        assert_eq!(plan.consumed_second, 0);
        assert_eq!(plan.damage_after, 7);
        assert!(plan.rename_only);
        // Material arm in damage shape: 1561 pickaxe at damage
        // 1461, ceil(25%) = 391/unit -> 4 units, fully repaired.
        let plan = anvil_station_plan(
            1561, &list(&[]), 1461,
            AnvilSecond::Material { units_available: 64 },
            0, 0, None, None, false).expect("material");
        assert_eq!(plan.consumed_second, 4);
        assert_eq!(plan.damage_after, 0);
        assert_eq!(plan.level_cost, 4);
        assert_eq!(anvil_station_plan(
            1561, &list(&[]), 0,
            AnvilSecond::Material { units_available: 64 },
            0, 0, None, None, false), None);
        // Same-item: remaining 561 + 561 + 187 (12% of 1561
        // floored) = 1309 -> damage 252; work = 2 repair +
        // sharpness V transfer 5 = 7, plus both penalties
        // (uses 1,2 -> 1+3) = 11; next uses max+1 = 3.
        let plan = anvil_station_plan(
            1561, &list(&[]), 1000,
            AnvilSecond::SameItem {
                enchants: &list(&[("sharpness", 5)]),
                damage: 1000,
            },
            1, 2, None, None, false).expect("same item");
        assert_eq!(plan.damage_after, 252);
        assert_eq!(plan.level_cost, 11);
        assert_eq!(plan.next_uses, 3);
        assert_eq!(plan.consumed_second, 1);
        // Same-item, both undamaged, nothing to transfer: no op.
        assert_eq!(anvil_station_plan(
            1561, &list(&[("sharpness", 5)]), 0,
            AnvilSecond::SameItem {
                enchants: &list(&[]), damage: 0,
            },
            0, 0, None, None, false), None);
        // Undamaged pair transferring enchants pays no +2.
        let plan = anvil_station_plan(
            1561, &list(&[]), 0,
            AnvilSecond::SameItem {
                enchants: &list(&[("sharpness", 5)]), damage: 0,
            },
            0, 0, None, None, false).expect("transfer only");
        assert_eq!(plan.level_cost, 5);
        assert_eq!(plan.damage_after, 0);
        // Rename riding a repair charges exactly +1 more.
        let plan = anvil_station_plan(
            1561, &list(&[]), 1000,
            AnvilSecond::SameItem {
                enchants: &list(&[]), damage: 1000,
            },
            0, 0, None, Some("Excalibur"), false)
            .expect("repair + rename");
        assert_eq!(plan.level_cost, 3);
        assert_eq!(plan.name_to_write.as_deref(),
                   Some("Excalibur"));
        // Too Expensive in survival, allowed in creative.
        assert_eq!(anvil_station_plan(
            1561, &list(&[]), 1000,
            AnvilSecond::SameItem {
                enchants: &list(&[("sharpness", 5)]),
                damage: 1000,
            },
            5, 5, None, None, false), None);
        assert!(anvil_station_plan(
            1561, &list(&[]), 1000,
            AnvilSecond::SameItem {
                enchants: &list(&[("sharpness", 5)]),
                damage: 1000,
            },
            5, 5, None, None, true).is_some());
    }

    #[test]
    fn grindstone_plans_single_and_pair() {
        // Enchanted book stripped bare becomes a plain book.
        let plan = grindstone_single_plan(
            "minecraft:enchanted_book",
            &list(&[("sharpness", 5)]), 0, 0.0)
            .expect("single grind");
        assert_eq!(plan.output_item, "minecraft:book");
        assert!(plan.kept.is_empty());
        assert!(plan.xp > 0);
        assert_eq!(plan.next_uses, 0);
        assert_eq!(plan.damage_after, None);
        // Curse-only with no penalty: red cross. With a
        // penalty to reset, output exists and curse remains.
        assert_eq!(grindstone_single_plan(
            "minecraft:diamond_sword",
            &list(&[("curse_of_binding", 1)]), 0, 0.0), None);
        let plan = grindstone_single_plan(
            "minecraft:enchanted_book",
            &list(&[("curse_of_binding", 1)]), 2, 0.0)
            .expect("penalty reset");
        assert_eq!(plan.output_item, "minecraft:enchanted_book");
        assert_eq!(plan.kept, list(&[("curse_of_binding", 1)]));
        assert_eq!(plan.xp, 0);
        // Pair repair merge: 561+561+78 remaining -> 361 damage.
        let plan = grindstone_pair_plan(
            "minecraft:diamond_sword", 1561, 1000, 1000,
            &list(&[("sharpness", 5)]), 0.0);
        assert_eq!(plan.damage_after, Some(361));
        assert!(plan.xp > 0);
        assert_eq!(plan.next_uses, 0);
        assert_eq!(plan.consumed_second, 1);
    }

    #[test]
    fn grindstone_station_refuses_nothing_to_grind() {
        // plan-2002 gate holes, single input, prior_uses 0:
        // damage alone never creates output.
        // (a) Unenchanted but damaged.
        assert_eq!(grindstone_station_plan(
            "minecraft:diamond_sword", &list(&[]), 500, 0,
            None, 1561, 0.0), None);
        // (b) Curse-only but damaged, every curse spelling:
        // bare, namespaced `minecraft:curse_of_*` (the old
        // server `curse_` prefix test missed this one),
        // Bedrock and Java spellings.
        for curse in ["curse_of_binding",
                      "minecraft:curse_of_binding",
                      "minecraft:curse_of_vanishing",
                      "binding", "vanishing_curse"] {
            assert_eq!(grindstone_station_plan(
                "minecraft:diamond_sword",
                &list(&[(curse, 1)]), 500, 0,
                None, 1561, 0.0), None, "{curse}");
            assert_eq!(grindstone_station_plan(
                "minecraft:diamond_sword",
                &list(&[(curse, 1)]), 0, 0,
                None, 1561, 0.0), None, "{curse} undamaged");
        }
        // Already-empty enchanted book: no free plain book.
        // Level-0 / unknown enchants strip to nothing either.
        assert_eq!(grindstone_station_plan(
            "minecraft:enchanted_book", &list(&[]), 0, 0,
            None, 0, 0.0), None);
        assert_eq!(grindstone_station_plan(
            "minecraft:diamond_sword",
            &list(&[("sharpness", 0)]), 500, 0,
            None, 1561, 0.0), None);
        assert_eq!(grindstone_station_plan(
            "minecraft:diamond_sword",
            &list(&[("minecraft:curse_of_doom", 1)]), 500, 0,
            None, 1561, 0.0), None);
        // Curse-only damaged WITH a penalty to reset does
        // output: damage is carried, curse kept canonical.
        let plan = grindstone_station_plan(
            "minecraft:diamond_sword",
            &list(&[("minecraft:curse_of_binding", 1)]),
            500, 2, None, 1561, 0.0).expect("penalty reset");
        assert_eq!(plan.output_item, "minecraft:diamond_sword");
        assert_eq!(plan.kept, list(&[("curse_of_binding", 1)]));
        assert_eq!(plan.damage_after, None);
        assert_eq!(plan.consumed_second, 0);
        assert_eq!(plan.xp, 0);
        // Emptied enchanted book becomes a plain book
        // (namespaced and bare); a surviving curse keeps it
        // an enchanted book.
        let plan = grindstone_station_plan(
            "minecraft:enchanted_book",
            &list(&[("sharpness", 5)]), 0, 0,
            None, 0, 0.0).expect("strip book");
        assert_eq!(plan.output_item, "minecraft:book");
        assert!(plan.kept.is_empty());
        assert!(plan.xp > 0);
        let plan = grindstone_station_plan(
            "enchanted_book", &list(&[("sharpness", 5)]), 0, 0,
            None, 0, 0.0).expect("strip bare book");
        assert_eq!(plan.output_item, "book");
        let plan = grindstone_station_plan(
            "minecraft:enchanted_book",
            &list(&[("sharpness", 5),
                    ("minecraft:curse_of_vanishing", 1)]),
            0, 0, None, 0, 0.0).expect("strip cursed book");
        assert_eq!(plan.output_item, "minecraft:enchanted_book");
        assert_eq!(plan.kept, list(&[("curse_of_vanishing", 1)]));
        // Pair: different type refused; two emptied books
        // give one plain book; curse-only damaged pair DOES
        // repair-merge (damage matters with two inputs).
        assert_eq!(grindstone_station_plan(
            "minecraft:diamond_sword", &list(&[]), 500, 0,
            Some(("minecraft:diamond_axe", &list(&[]), 500)),
            1561, 0.0), None);
        let plan = grindstone_station_plan(
            "minecraft:enchanted_book",
            &list(&[("sharpness", 5)]), 0, 0,
            Some(("minecraft:enchanted_book",
                  &list(&[("sharpness", 5)]), 0)),
            0, 0.0).expect("pair books");
        assert_eq!(plan.output_item, "minecraft:book");
        assert!(plan.kept.is_empty());
        assert_eq!(plan.consumed_second, 1);
        let plan = grindstone_station_plan(
            "minecraft:diamond_sword",
            &list(&[("minecraft:curse_of_binding", 1)]),
            1000, 0,
            Some(("minecraft:diamond_sword",
                  &list(&[("curse_of_binding", 1)]), 1000)),
            1561, 0.0).expect("pair repair");
        assert_eq!(plan.damage_after, Some(361));
        assert_eq!(plan.kept, list(&[("curse_of_binding", 1)]));
        assert_eq!(plan.xp, 0);
        // Bare vs `minecraft:`-namespaced is the SAME item
        // type (either order): the pair repair-merges instead
        // of refusing as different types. A foreign namespace
        // is still a different item and stays refused.
        for (first, second) in [
            ("diamond_sword", "minecraft:diamond_sword"),
            ("minecraft:diamond_sword", "diamond_sword"),
        ] {
            let plan = grindstone_station_plan(
                first, &list(&[]), 1000, 0,
                Some((second, &list(&[]), 1000)),
                1561, 0.0).expect("bare/namespaced pair");
            assert_eq!(plan.damage_after, Some(361), "{first} {second}");
            assert_eq!(plan.output_item, first);
            assert_eq!(plan.consumed_second, 1);
        }
        assert_eq!(grindstone_station_plan(
            "minecraft:diamond_sword", &list(&[]), 1000, 0,
            Some(("foo:diamond_sword", &list(&[]), 1000)),
            1561, 0.0), None);
    }

    #[test]
    fn shield_plan_delay_arc_piercing_disable() {
        let plan = shield_hit_plan(
            10.0, 0.0, false, "minecraft:iron_axe", 5);
        assert_eq!(plan.blocked_damage, 10.0);
        assert_eq!(plan.remaining_damage, 0.0);
        assert_eq!(plan.durability_damage, 11);
        assert_eq!(plan.disable_ticks, 100);
        // Not yet raised / piercing / behind: nothing blocks,
        // axe cannot disable a shield that did not block.
        for plan in [
            shield_hit_plan(10.0, 0.0, false,
                            "minecraft:iron_axe", 4),
            shield_hit_plan(10.0, 0.0, true,
                            "minecraft:iron_axe", 99),
            shield_hit_plan(10.0, 180.0, false,
                            "minecraft:iron_axe", 99),
        ] {
            assert_eq!(plan.blocked_damage, 0.0);
            assert_eq!(plan.remaining_damage, 10.0);
            assert_eq!(plan.durability_damage, 0);
            assert_eq!(plan.disable_ticks, 0);
        }
        // Sword hit blocks but never disables.
        let plan = shield_hit_plan(
            10.0, 0.0, false, "minecraft:iron_sword", 5);
        assert_eq!(plan.blocked_damage, 10.0);
        assert_eq!(plan.disable_ticks, 0);
    }

    #[test]
    fn knockback_candidate_rows_and_lore() {
        let attack = AttackResult {
            damage: 7.0, knockback: 0.4,
            fire_ticks: 0, critical: false };
        assert_eq!(
            melee_knockback_velocity(
                [0.0, 64.0, 0.0], [1.0, 64.0, 0.0],
                &attack, 0.0),
            [0.4, 0.4, 0.0]);
        // Full resistance: no velorstal, no pop.
        assert_eq!(
            melee_knockback_velocity(
                [0.0, 64.0, 0.0], [1.0, 64.0, 0.0],
                &attack, 1.0),
            [0.0, 0.0, 0.0]);
        // Density IV at modified 30: weight 5, window 29..=49
        // (base 5, per 8, offset 20), never treasure from the table.
        let rows = enchant_candidate_rows("minecraft:mace", 30);
        let density = rows.iter()
            .find(|r| r.name == "density").expect("density row");
        assert_eq!(density.level, 4);
        assert_eq!(density.weight, 5);
        assert!(!density.treasure);
        assert_eq!(density.min_cost, Some(29));
        assert_eq!(density.max_cost, Some(49));
        assert!(rows.iter().all(|r| !r.treasure));
        // Lore: order kept, level 0 skipped, curse flagged,
        // namespaced names display bare, single-level bare.
        let lines = enchant_lore_lines(&list(&[
            ("minecraft:sharpness", 5),
            ("curse_of_binding", 1),
            ("infinity", 1),
            ("looting", 0),
        ]));
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].display, "Sharpness V");
        assert!(!lines[0].is_curse);
        assert!(lines[1].is_curse);
        assert_eq!(lines[2].display, "Infinity");
    }

    #[test]
    fn durability_plan_per_point_and_elytra_glide() {
        // Sword mining costs 2, rolled per point: first point
        // consumed, second saved by Unbreaking III (chance
        // 0.25, roll 0.9) -- one roll must not negate both.
        let plan = durability_use_plan(
            "minecraft:diamond_sword", 0,
            DurabilityUse::SwordMineBlock, 3,
            &[0.0, 0.9], false);
        assert_eq!(plan.cost, 2);
        assert_eq!(plan.new_damage, 1);
        assert!(!plan.broke);
        // Bar fraction rides the plan (durability_bar
        // funnelled): worn shows, pristine hides.
        let max_sword = crate::inventory::max_durability(
            "minecraft:diamond_sword") as f64;
        assert_eq!(
            plan.bar_after,
            Some((max_sword - 1.0) / max_sword));
        // Creative spends nothing.
        let plan = durability_use_plan(
            "minecraft:diamond_sword", 10,
            DurabilityUse::SwordMineBlock, 0, &[0.0], true);
        assert_eq!(plan.cost, 0);
        assert_eq!(plan.new_damage, 10);
        assert_eq!(
            plan.bar_after,
            Some((max_sword - 10.0) / max_sword));
        let plan = durability_use_plan(
            "minecraft:diamond_sword", 0,
            DurabilityUse::SwordMineBlock, 0, &[0.0], true);
        assert_eq!(plan.bar_after, None);
        // Elytra: glide charges 1/s, wears out at max-1,
        // then refuses instead of breaking.
        let max = crate::inventory::max_durability(
            "minecraft:elytra") as i32;
        assert_eq!(elytra_glide_plan(0, 0, 0.0), Some((1, true)));
        assert_eq!(elytra_glide_plan(max - 2, 0, 0.0),
                   Some((max - 1, false)));
        assert_eq!(elytra_glide_plan(max - 1, 0, 0.0), None);
    }

    #[test]
    fn thorns_resolved_blames_owner_not_projectile() {
        let wearer = ThornsAttacker::Player(1);
        let owner = ThornsAttacker::Player(2);
        // Projectile: direct None, owner blamed on a proc.
        assert_eq!(
            thorns_retaliation_resolved(
                wearer, None, Some(owner), true,
                "arrow", 5.0, 3, 0.0),
            thorns_retaliation(
                wearer, Some(owner), true, "arrow", 5.0, 3, 0.0));
        assert!(thorns_retaliation_resolved(
            wearer, None, Some(owner), true,
            "arrow", 5.0, 3, 0.0).is_some());
        // Ownerless projectile: nobody to retaliate against.
        assert_eq!(
            thorns_retaliation_resolved(
                wearer, None, None, true, "arrow", 5.0, 3, 0.0),
            None);
        // Self-hit never procs, direct striker wins over owner.
        assert_eq!(
            thorns_retaliation_resolved(
                wearer, Some(wearer), Some(owner), true,
                "player", 5.0, 3, 0.0),
            None);
    }

    #[test]
    fn survival_air_plan_matches_live_bedrock_model() {
        // Breathing refills +4 to the 300 cap, debt cleared.
        let plan = air_tick_plan(299, 0.5, 0, false, false, false, true);
        assert_eq!((plan.air_ticks, plan.air_debt), (300, 0.0));
        // No Respiration: 1 tick of air per tick; the -20
        // threshold deals 2.0 and resets air to 0.
        let plan = air_tick_plan(10, 0.0, 0, false, true, false, true);
        assert_eq!((plan.air_ticks, plan.drown_damage), (9, 0.0));
        let plan = air_tick_plan(-19, 0.0, 0, false, true, false, true);
        assert_eq!((plan.air_ticks, plan.drown_damage), (0, 2.0));
        // Respiration III drains 1/4 tick per tick, cap stays
        // 300 (capacity view never written into air).
        let mut plan = air_tick_plan(300, 0.0, 3, false, true, false, true);
        for _ in 0..3 {
            plan = air_tick_plan(
                plan.air_ticks, plan.air_debt, 3,
                false, true, false, true);
        }
        assert_eq!(plan.air_ticks, 299);
        assert_eq!(plan.air_debt, 0.0);
        // Drowning rule off: air clamps at 0, no damage.
        let plan = air_tick_plan(-19, 0.0, 0, false, true, false, false);
        assert_eq!((plan.air_ticks, plan.drown_damage), (0, 0.0));
        // Drain fraction is respiration_air_ticks inverted:
        // one tick at level L accrues exactly 1/(L+1) debt
        // (negative level reads as unenchanted, never faster
        // or slower than the old inline formula).
        for level in -1..=5 {
            let plan =
                air_tick_plan(300, 0.0, level, false, true, false, true);
            let want = 1.0 / (level.max(0) + 1) as f32;
            if level <= 0 {
                assert_eq!(plan.air_ticks, 299);
                assert_eq!(plan.air_debt, 0.0);
            } else {
                assert_eq!(plan.air_ticks, 300);
                assert!(
                    (plan.air_debt - want).abs() < 1e-6,
                    "level {level}: {} vs {want}", plan.air_debt);
            }
            assert_eq!(
                respiration_air_ticks(level.max(0)),
                300 * (i64::from(level.max(0)) + 1));
        }
        // Suffocation reports alongside, water-breathing wins.
        let plan = air_tick_plan(10, 0.0, 0, false, false, true, true);
        assert!(plan.suffocating && plan.air_ticks == 9);
        let plan = air_tick_plan(10, 0.0, 0, true, true, true, true);
        assert!(!plan.suffocating && plan.air_ticks == 14);
        // Corrupt-restore extremes terminate on the threshold
        // instead of hanging/overflowing: a huge finite debt
        // drains arithmetically to the -20 reset (one drown
        // hit), a huge negative debt restarts at 0 (no
        // infinite air), and refill saturates at the cap.
        let plan = air_tick_plan(
            300, 1e30, 0, false, true, false, true);
        assert_eq!(
            (plan.air_ticks, plan.air_debt, plan.drown_damage),
            (0, 0.0, 2.0));
        let plan = air_tick_plan(
            10, -1e30, 0, false, true, false, true);
        assert_eq!((plan.air_ticks, plan.air_debt), (9, 0.0));
        let plan = air_tick_plan(
            i32::MAX, 0.0, 0, true, true, false, true);
        assert_eq!(plan.air_ticks, 300);
        // A multi-point debt still drains point-for-point.
        let plan = air_tick_plan(
            10, 2.75, 0, false, true, false, true);
        assert_eq!((plan.air_ticks, plan.air_debt), (7, 0.75));
    }

    #[test]
    fn survival_hunger_drain_plan_matches_live_loop() {
        // Exactly 4.0 exhaustion drains one point (Bedrock
        // >= gate), saturation first, residue zeroed.
        let plan = exhaustion_drain_plan(
            20.0, 5.0, 4.0, 2, 20.0, 20.0);
        assert_eq!(plan.drained_points, 1);
        assert_eq!((plan.hunger, plan.saturation), (20.0, 4.0));
        assert_eq!(plan.exhaustion, 0.0);
        // Accumulated 9.0 drains two points in one tick.
        let plan = exhaustion_drain_plan(
            10.0, 0.0, 9.0, 2, 20.0, 20.0);
        assert_eq!(plan.drained_points, 2);
        assert_eq!((plan.hunger, plan.exhaustion), (8.0, 1.0));
        // Below the gate / peaceful: no drain; peaceful also
        // clears pending exhaustion as live.
        let plan = exhaustion_drain_plan(
            10.0, 2.0, 3.9, 2, 20.0, 20.0);
        assert_eq!((plan.drained_points, plan.hunger), (0, 10.0));
        let plan = exhaustion_drain_plan(
            10.0, 2.0, 40.0, 0, 20.0, 20.0);
        assert_eq!((plan.drained_points, plan.exhaustion), (0, 0.0));
        // Invariants clamp: saturation never above hunger.
        let plan = exhaustion_drain_plan(
            5.0, 99.0, 0.0, 2, 20.0, 20.0);
        assert_eq!(plan.saturation, 5.0);
    }

    #[test]
    fn survival_fall_shield_sleep_plans_gate_like_live() {
        // Fall: bare 10 dealt in full; Feather Falling IV
        // (EPF 12) cuts it; creative / rule-off / dead deal 0.
        assert_eq!(
            fall_damage_plan(10.0, 0, false, true, &[], 0), 10.0);
        let boots = vec![list(&[("feather_falling", 4)])];
        let dealt = fall_damage_plan(10.0, 0, false, true, &boots, 0);
        assert!(dealt < 10.0 && dealt > 0.0, "{dealt}");
        assert_eq!(
            fall_damage_plan(10.0, 1, false, true, &[], 0), 0.0);
        assert_eq!(
            fall_damage_plan(10.0, 0, false, false, &[], 0), 0.0);
        assert_eq!(
            fall_damage_plan(10.0, 0, true, true, &[], 0), 0.0);
        // Shield: blockable cause blocks; fall/fire never do,
        // disabled/creative never do, unknown angle is frontal.
        let plan = shield_hit_plan_for_cause(
            "zombie", 0, false, false, 10.0, None, false,
            "minecraft:iron_sword", 5);
        assert_eq!(plan.blocked_damage, 10.0);
        for cause in ["fall", "drown", "fire", "magic", "void"] {
            let plan = shield_hit_plan_for_cause(
                cause, 0, false, false, 10.0, Some(0.0), false,
                "minecraft:iron_axe", 99);
            assert_eq!(plan.blocked_damage, 0.0, "{cause}");
            assert_eq!(plan.disable_ticks, 0, "{cause}");
        }
        let plan = shield_hit_plan_for_cause(
            "zombie", 0, false, true, 10.0, Some(0.0), false,
            "minecraft:iron_sword", 99);
        assert_eq!(plan.blocked_damage, 0.0);
        // Renamed/unknown axe never disables (items owner).
        assert_eq!(shield_disable_ticks("minecraft:fake_axe"), 0);
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"), 100);
        // Sleep: gamemode gate before explode; then bed_use
        // order occupied -> daytime -> monsters -> sleep.
        assert_eq!(
            sleep_attempt_plan(3, false, 1, true, false, false),
            SleepAttempt::Denied);
        assert_eq!(
            sleep_attempt_plan(0, true, 0, true, false, false),
            SleepAttempt::Denied);
        assert_eq!(
            sleep_attempt_plan(0, false, 1, true, false, false),
            SleepAttempt::Explode);
        assert_eq!(
            sleep_attempt_plan(0, false, 0, true, true, true),
            SleepAttempt::Occupied);
        assert_eq!(
            sleep_attempt_plan(0, false, 0, false, false, true),
            SleepAttempt::SetRespawnOnly);
        assert_eq!(
            sleep_attempt_plan(0, false, 0, true, false, true),
            SleepAttempt::MonstersNearby);
        assert_eq!(
            sleep_attempt_plan(1, false, 0, true, false, false),
            SleepAttempt::Sleep);
    }

    #[test]
    fn survival_eat_plan_gates_like_live() {
        // Full hunger refuses ordinary food in survival AND
        // adventure; always-edible / creative / peaceful pass;
        // dead and spectator never eat, peaceful included.
        assert_eq!(
            eat_plan(0, false, 2, 20.0, 5.0, false, 4, 6.0), None);
        assert_eq!(
            eat_plan(2, false, 2, 20.0, 5.0, false, 4, 6.0), None);
        assert_eq!(
            eat_plan(0, false, 2, 20.0, 5.0, true, 4, 6.0),
            Some(EatPlan { hunger: 20.0, saturation: 11.0 }));
        assert!(eat_plan(1, false, 2, 20.0, 0.0, false, 4, 6.0)
            .is_some());
        assert!(eat_plan(0, false, 0, 20.0, 0.0, false, 4, 6.0)
            .is_some());
        assert_eq!(
            eat_plan(3, false, 0, 0.0, 0.0, true, 4, 6.0), None);
        assert_eq!(
            eat_plan(0, true, 0, 0.0, 0.0, true, 4, 6.0), None);
        // Applied caps match food_after_eat / live eat_food,
        // including corrupt-input invariants.
        assert_eq!(
            eat_plan(0, false, 2, 18.0, 2.0, false, 4, 6.0),
            Some(EatPlan { hunger: 20.0, saturation: 8.0 }));
        assert_eq!(
            food_after_eat(10.0, f32::NAN, -4, -6.0), (6.0, 0.0));
        assert_eq!(food_after_eat(99.0, 99.0, 4, 6.0), (20.0, 20.0));
    }

    #[test]
    fn survival_exhaustion_charge_and_sprint_gate_like_live() {
        // Fixed charges, cap 40, creative/spectator gain none.
        assert_eq!(
            exhaustion_charge_plan(
                0.0, 0, 2, false, ExhaustionCharge::SprintJump),
            0.2);
        assert_eq!(
            exhaustion_charge_plan(
                39.0, 0, 2, false, ExhaustionCharge::Heal),
            40.0);
        for mode in [1, 3] {
            assert_eq!(
                exhaustion_charge_plan(
                    1.0, mode, 2, false, ExhaustionCharge::AttackLanded),
                1.0);
        }
        // Distance: per-metre inside the 2 m guard only;
        // teleport jump, riding, peaceful, NaN charge nothing.
        assert_eq!(
            exhaustion_charge_plan(
                0.0, 0, 2, false, ExhaustionCharge::SprintDistance(1.5)),
            0.15);
        assert_eq!(
            exhaustion_charge_plan(
                0.0, 0, 2, false, ExhaustionCharge::SwimDistance(2.0)),
            0.02);
        for charge in [
            ExhaustionCharge::SprintDistance(2.5),
            ExhaustionCharge::SprintDistance(f32::NAN),
            ExhaustionCharge::SwimDistance(-1.0),
        ] {
            assert_eq!(
                exhaustion_charge_plan(1.0, 0, 2, false, charge), 1.0);
        }
        assert_eq!(
            exhaustion_charge_plan(
                1.0, 0, 2, true, ExhaustionCharge::SprintDistance(1.0)),
            1.0);
        assert_eq!(
            exhaustion_charge_plan(
                1.0, 0, 0, false, ExhaustionCharge::SprintDistance(1.0)),
            1.0);
        // Corrupt stored exhaustion sanitizes, never poisons.
        assert_eq!(
            exhaustion_charge_plan(
                f32::NAN, 0, 2, false, ExhaustionCharge::Jump),
            0.05);
        // Sprint gate: hunger > 6, blindness/blocking stop,
        // creative/spectator pass on hunger-drains alone.
        assert!(!can_sprint_plan(0, 6.0, false, false));
        assert!(can_sprint_plan(0, 7.0, false, false));
        assert!(!can_sprint_plan(0, 20.0, true, false));
        assert!(!can_sprint_plan(0, 20.0, false, true));
        assert!(can_sprint_plan(1, 0.0, true, true));
        assert!(can_sprint_plan(3, 0.0, false, false));
    }

    #[test]
    fn survival_vitals_timer_plan_matches_live_branch() {
        let base = VitalsTimerInput {
            mode: 0,
            hunger_enabled: true,
            natural_regeneration: true,
            difficulty: 2,
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
            health: 10.0,
            max_health: 20.0,
            regen_timer: 0,
            starve_timer: 0,
            peaceful_timer: 0,
        };
        // Regen fires on the 80th tick: heal 1 + Heal charge.
        let plan = vitals_timer_plan(VitalsTimerInput {
            regen_timer: 79, ..base });
        assert_eq!(plan.regen_timer, 0);
        assert_eq!(plan.heal_amount, 1.0);
        assert_eq!(plan.exhaustion, 6.0);
        assert!(plan.vitals_changed);
        // Condition lapsing resets the timer, no heal.
        let plan = vitals_timer_plan(VitalsTimerInput {
            hunger: 17.0, regen_timer: 79, ..base });
        assert_eq!((plan.regen_timer, plan.heal_amount), (0, 0.0));
        // Full health: no regen timer accumulation.
        let plan = vitals_timer_plan(VitalsTimerInput {
            health: 20.0, regen_timer: 79, ..base });
        assert_eq!((plan.regen_timer, plan.heal_amount), (0, 0.0));
        // Starvation on the 80th tick, difficulty floor kept;
        // stale peaceful timer survives a non-peaceful tick.
        let plan = vitals_timer_plan(VitalsTimerInput {
            hunger: 0.0, saturation: 0.0, health: 10.5,
            difficulty: 1, starve_timer: 79, peaceful_timer: 7,
            ..base });
        assert_eq!(plan.starve_damage, Some(0.5));
        assert_eq!(plan.starve_timer, 0);
        assert_eq!(plan.peaceful_timer, 7);
        assert!(!plan.vitals_changed);
        // Peaceful 10th tick: refill + heal, exhaustion and
        // regen/starve timers cleared.
        let plan = vitals_timer_plan(VitalsTimerInput {
            difficulty: 0, hunger: 10.0, saturation: 0.0,
            exhaustion: 30.0, regen_timer: 50, starve_timer: 50,
            peaceful_timer: 9, ..base });
        assert_eq!((plan.hunger, plan.saturation), (11.0, 1.0));
        assert_eq!(plan.heal_amount, 1.0);
        assert_eq!(
            (plan.exhaustion, plan.regen_timer, plan.starve_timer,
             plan.peaceful_timer),
            (0.0, 0, 0, 0));
        // Hunger rule off clears pending state in survival,
        // but creative returns the input untouched as live.
        let plan = vitals_timer_plan(VitalsTimerInput {
            hunger_enabled: false, exhaustion: 40.0,
            regen_timer: 79, starve_timer: 79, peaceful_timer: 9,
            ..base });
        assert_eq!(
            (plan.exhaustion, plan.regen_timer, plan.starve_timer,
             plan.peaceful_timer, plan.hunger),
            (0.0, 0, 0, 0, 20.0));
        let plan = vitals_timer_plan(VitalsTimerInput {
            mode: 1, hunger_enabled: false, exhaustion: 40.0,
            regen_timer: 79, ..base });
        assert_eq!((plan.exhaustion, plan.regen_timer), (40.0, 79));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_enchant_identity_namespaced {
    use super::*;

    fn list(entries: &[(&str, i32)]) -> EnchantList {
        entries.iter().map(|(n, l)| (n.to_string(), *l)).collect()
    }

    #[test]
    fn live_queries_read_namespaced_lists() {
        // NBT-sourced spelling: the live level/id/applicable
        // paths used to read this as no enchant at all.
        let stored = list(&[("minecraft:sharpness", 5),
                            ("minecraft:looting", 3)]);
        assert_eq!(enchant_level(&stored, "sharpness"), 5);
        assert_eq!(enchant_level(&stored, "minecraft:looting"), 3);
        assert_eq!(enchant_level(&stored, "knockback"), 0);
        assert_eq!(enchant_id("minecraft:sharpness"), Some(9));
        assert_eq!(enchant_id("sharpness"), Some(9));
        assert!(enchant_applicable(
            "minecraft:sharpness", "minecraft:diamond_sword"));
        assert!(!enchant_applicable(
            "minecraft:looting", "minecraft:diamond_axe"));
        assert_eq!(
            enchant_display_name("minecraft:sharpness", 5),
            "Sharpness V");
        // Melee magnitude over a namespaced list is live output,
        // not the bare-fist 7.0.
        let hit = melee_attack(
            Some("minecraft:diamond_sword"), &stored,
            false, false, 0, 0, "player");
        assert!((hit.damage - 10.0).abs() < 1e-9, "{}", hit.damage);
        // Duplicate spellings: effective level is the max.
        let dup = list(&[("sharpness", 3),
                         ("minecraft:sharpness", 5)]);
        assert_eq!(enchant_level(&dup, "sharpness"), 5);
        assert_eq!(enchant_level(&dup, "minecraft:sharpness"), 5);
    }

    #[test]
    fn same_enchant_never_conflicts_across_spellings() {
        assert!(!enchants_conflict("minecraft:sharpness", "sharpness"));
        assert!(enchants_conflict("minecraft:sharpness", "smite"));
        assert!(enchants_conflict("sharpness", "minecraft:smite"));
    }

    #[test]
    fn apply_stores_canonical_and_collapses_duplicates() {
        let mut stored = list(&[("minecraft:looting", 2),
                                ("sharpness", 3),
                                ("minecraft:sharpness", 5)]);
        apply_enchantment(
            &mut stored, "minecraft:diamond_sword",
            "minecraft:sharpness", 4, false).unwrap();
        // Position kept, duplicate spelling gone, canonical name.
        assert_eq!(stored, list(&[("minecraft:looting", 2),
                                  ("sharpness", 4)]));
        // Namespaced conflict is still a conflict.
        assert!(apply_enchantment(
            &mut stored, "minecraft:diamond_sword",
            "minecraft:smite", 5, false).is_err());
        // allow_any bypasses max/applicability, not existence.
        let mut any = Vec::new();
        assert!(apply_enchantment(
            &mut any, "minecraft:dirt", "sharpness", 0, true)
            .is_err());
        assert!(apply_enchantment(
            &mut any, "minecraft:dirt", "minecraft:sharpness",
            99, true).is_ok());
        assert_eq!(any, list(&[("sharpness", 99)]));
    }

    #[test]
    fn combine_matches_across_spellings_without_downgrade() {
        // Namespaced book onto bare item: merges, no duplicate.
        let (out, _) = combine_enchants(
            &list(&[("sharpness", 4)]),
            &list(&[("minecraft:sharpness", 4),
                    ("minecraft:looting", 3)]));
        assert_eq!(out, list(&[("sharpness", 5), ("looting", 3)]));
        // Equal over-max levels keep their level (the cap limits
        // only the +1 bump; it used to downgrade 10+10 to 5).
        let (out, _) = combine_enchants(
            &list(&[("sharpness", 10)]),
            &list(&[("minecraft:sharpness", 10)]));
        assert_eq!(enchant_level(&out, "sharpness"), 10);
        // Nothing changes -> base verbatim, so the server anvil
        // `combined == base` no-output check still fires even
        // when the base spelling is namespaced.
        let base = list(&[("minecraft:sharpness", 5)]);
        let (out, _) = combine_enchants(
            &base, &list(&[("smite", 5)]));
        assert_eq!(out, base);
        // Ghost add entries are skipped, absurd levels saturate
        // the cost instead of overflowing.
        let (out, cost) = combine_enchants(
            &list(&[]),
            &list(&[("sharpness", 0),
                    ("looting", i32::MAX),
                    ("knockback", i32::MAX)]));
        assert_eq!(enchant_level(&out, "sharpness"), 0);
        assert_eq!(cost, i32::MAX);
        // Costed form: namespaced sacrifice that merged is not
        // charged as a conflict drop.
        let (out, cost) = combine_enchants_costed(
            &list(&[("sharpness", 4)]),
            &list(&[("minecraft:sharpness", 4)]), true);
        assert_eq!(enchant_level(&out, "sharpness"), 5);
        // Bedrock increase-only: IV -> V is one level at
        // rarity x1, book multiplier stays x1 = 1. (Same
        // number Java's conflict-drop +1 would give, for
        // the opposite reason: this entry merged.)
        assert_eq!(cost, 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_cart_kind_velors {
    use super::*;

    #[test]
    fn minecart_variants_parse_through_velors_cart_kind() {
        // Live path: server use-item dispatch -> entity_place_item
        // -> velors_gameplay::minecarts::CartKind::from_id/id.
        for name in [
            "minecart", "chest_minecart", "hopper_minecart",
            "tnt_minecart", "command_block_minecart",
        ] {
            assert_eq!(
                entity_place_item(&format!("minecraft:{name}"))
                    .as_deref(),
                Some(name),
                "{name}");
            // Bare spelling reads the same (short_name boundary).
            assert_eq!(entity_place_item(name).as_deref(), Some(name));
        }
        // Java-only furnace cart and item-less spawner cart are
        // known to Velors but dead on Bedrock: no placement.
        assert_eq!(entity_place_item("minecraft:furnace_minecart"), None);
        assert_eq!(entity_place_item("minecraft:spawner_minecart"), None);
        // Non-cart fallthrough unchanged: boats still parse,
        // plain items still place nothing.
        assert_eq!(
            entity_place_item("minecraft:oak_boat").as_deref(),
            Some("boat"));
        assert_eq!(entity_place_item("minecraft:stone"), None);
        assert_eq!(entity_place_item("minecraft:minecart_x"), None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_vanishing_turtle_audit {
    use super::*;

    #[test]
    fn vanishing_wider_than_durability_mending_is_not() {
        // Non-wearing vanilla vanishing targets (anvil book):
        // compasses, carved pumpkin, mob heads/skulls.
        for item in [
            "minecraft:compass", "compass",
            "minecraft:recovery_compass",
            "minecraft:lodestone_compass",
            "minecraft:carved_pumpkin", "minecraft:zombie_head",
            "minecraft:skeleton_skull",
            "minecraft:wither_skeleton_skull",
        ] {
            assert!(
                enchant_applicable("curse_of_vanishing", item),
                "{item}");
            // The wider arm must not leak mending/unbreaking
            // onto items with nothing to repair.
            assert!(!enchant_applicable("mending", item), "{item}");
            assert!(!enchant_applicable("unbreaking", item), "{item}");
        }
        // Durability gear keeps all three; plain material none.
        for e in ["curse_of_vanishing", "mending", "unbreaking"] {
            assert!(enchant_applicable(e, "minecraft:diamond_sword"));
            assert!(!enchant_applicable(e, "minecraft:dirt"));
        }
        // Catalog-free `wears` (lock-order fix above) must
        // keep the Bedrock-only damageables the inventory
        // table reads 0 for -- sparkler/glow_stick carry
        // 100 in the catalog projection, so all three
        // durability enchants still apply -- and must keep
        // refusing shape-only fakes the catalog-free table
        // also reads 0 for.
        for item in ["minecraft:sparkler", "glow_stick"] {
            for e in ["curse_of_vanishing", "mending",
                      "unbreaking"] {
                assert!(enchant_applicable(e, item), "{e} {item}");
            }
        }
        for item in ["minecraft:leather_sword",
                     "minecraft:fake_sword",
                     "minecraft:wooden_helmet"] {
            for e in ["curse_of_vanishing", "mending",
                      "unbreaking", "sharpness"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
            }
        }
        // Live surface: survival apply accepts the book target.
        let mut list = Vec::new();
        apply_enchantment(
            &mut list, "minecraft:compass",
            "curse_of_vanishing", 1, false).unwrap();
        assert_eq!(list, vec![("curse_of_vanishing".to_string(), 1)]);
    }

    #[test]
    fn bare_turtle_helmet_is_armor_everywhere() {
        // armor_info knows only minecraft:turtle_helmet; the
        // bare spelling must not read as non-armor here.
        for e in ["protection", "thorns", "curse_of_binding",
                  "respiration", "aqua_affinity"] {
            assert!(enchant_applicable(e, "turtle_helmet"), "{e}");
            assert!(
                enchant_applicable(e, "minecraft:turtle_helmet"),
                "{e}");
        }
        assert_eq!(classify_item_use("turtle_helmet"), ItemUse::Armor);
        assert_eq!(
            classify_item_use("minecraft:turtle_helmet"),
            ItemUse::Armor);
        // Unbreaking III: tool chance 0.25, armor floor raises
        // it to 0.7 -- a 0.5 roll wears armor, spares a tool.
        assert_eq!(
            apply_durability_damage("turtle_helmet", 0, 1, 3, 0.5),
            (1, false));
        assert_eq!(
            apply_durability_damage(
                "minecraft:turtle_helmet", 0, 1, 3, 0.5),
            (1, false));
    }

    #[test]
    fn jack_o_lantern_curses_wolf_armor_unenchantable() {
        // Jack o'lantern: both curses (binding's only
        // non-equippable target), nothing else. Bedrock's
        // canonical id is `lit_pumpkin`; the Java spelling
        // alone left the real stack curse-refused.
        for item in ["jack_o_lantern", "minecraft:jack_o_lantern",
                     "lit_pumpkin", "minecraft:lit_pumpkin"] {
            assert!(enchant_applicable("curse_of_vanishing", item));
            assert!(enchant_applicable("curse_of_binding", item));
            for e in ["mending", "unbreaking", "protection"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
            }
        }
        // Wolf armor has durability (64) yet vanilla refuses
        // every survival enchant on it; the durability arms
        // must not admit vanishing/mending/unbreaking.
        for item in ["wolf_armor", "minecraft:wolf_armor"] {
            for e in ["curse_of_vanishing", "curse_of_binding",
                      "mending", "unbreaking", "protection",
                      "thorns"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
            }
        }
        // Live surface: survival apply accepts the lantern
        // curse, refuses wolf armor; creative bypass still
        // works on wolf armor, as in vanilla.
        let mut list = Vec::new();
        apply_enchantment(
            &mut list, "minecraft:jack_o_lantern",
            "curse_of_binding", 1, false).unwrap();
        assert_eq!(list, vec![("curse_of_binding".to_string(), 1)]);
        // Same live path on the Bedrock-canonical stack name.
        let mut lit = Vec::new();
        apply_enchantment(
            &mut lit, "minecraft:lit_pumpkin",
            "curse_of_vanishing", 1, false).unwrap();
        assert_eq!(lit, vec![("curse_of_vanishing".to_string(), 1)]);
        let mut wolf = Vec::new();
        assert!(apply_enchantment(
            &mut wolf, "minecraft:wolf_armor",
            "curse_of_vanishing", 1, false).is_err());
        assert!(wolf.is_empty());
        apply_enchantment(
            &mut wolf, "minecraft:wolf_armor",
            "curse_of_vanishing", 1, true).unwrap();
        assert_eq!(
            wolf, vec![("curse_of_vanishing".to_string(), 1)]);
    }

    #[test]
    fn technical_and_wall_heads_take_no_curses() {
        // The seven wearable mob heads/skulls keep both
        // curses, bare and namespaced.
        for item in [
            "creeper_head", "minecraft:dragon_head",
            "piglin_head", "player_head", "zombie_head",
            "skeleton_skull", "minecraft:wither_skeleton_skull",
        ] {
            for e in ["curse_of_binding", "curse_of_vanishing"] {
                assert!(enchant_applicable(e, item), "{e} {item}");
            }
        }
        // Technical/wall block forms share the suffix but are
        // not mob heads: the old `_head`/`_skull` rule let
        // both curses onto every one of these.
        for item in [
            "piston_head", "minecraft:piston_head",
            "cave_vines_head", "wither_skull",
            "creeper_wall_head", "dragon_wall_head",
            "piglin_wall_head", "player_wall_head",
            "zombie_wall_head", "skeleton_wall_skull",
            "wither_skeleton_wall_skull",
        ] {
            for e in ["curse_of_binding", "curse_of_vanishing"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
            }
        }
        // Live surface: survival apply refuses the technical
        // block, still accepts a real wearable head.
        let mut list = Vec::new();
        assert!(apply_enchantment(
            &mut list, "minecraft:piston_head",
            "curse_of_binding", 1, false).is_err());
        assert!(list.is_empty());
        apply_enchantment(
            &mut list, "minecraft:zombie_head",
            "curse_of_binding", 1, false).unwrap();
        assert_eq!(
            list, vec![("curse_of_binding".to_string(), 1)]);
    }

    #[test]
    fn non_gear_pattern_names_take_no_enchants() {
        // Suffix shape alone is not gear: armor-material
        // weapons/tools, tool-material armor and invented
        // prefixes match `_sword`/`_helmet`/etc. but are not
        // items, so no survival enchant (and no table offer
        // via `enchant_primary`) may land on them, bare or
        // namespaced.
        for item in [
            "leather_sword", "minecraft:leather_sword",
            "chainmail_sword", "ruby_sword",
        ] {
            for e in ["sharpness", "smite", "bane_of_arthropods",
                      "fire_aspect", "knockback", "looting",
                      "mending", "unbreaking",
                      "curse_of_vanishing"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
                assert!(!enchant_primary(e, item), "{e} {item}");
            }
        }
        for item in [
            "leather_axe", "minecraft:chainmail_axe",
            "leather_pickaxe", "chainmail_shovel",
            "leather_hoe", "ruby_pickaxe",
        ] {
            for e in ["sharpness", "smite", "bane_of_arthropods",
                      "efficiency", "silk_touch", "fortune"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
            }
        }
        for item in [
            "wooden_helmet", "minecraft:wooden_helmet",
            "stone_helmet", "ruby_helmet",
        ] {
            for e in ["respiration", "aqua_affinity",
                      "protection", "thorns",
                      "curse_of_binding"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
                assert!(!enchant_primary(e, item), "{e} {item}");
            }
        }
        for item in ["wooden_boots", "stone_boots",
                     "minecraft:ruby_boots"] {
            for e in ["feather_falling", "depth_strider",
                      "frost_walker", "soul_speed"] {
                assert!(!enchant_applicable(e, item), "{e} {item}");
            }
        }
        for item in ["wooden_leggings", "stone_leggings",
                     "minecraft:ruby_leggings"] {
            assert!(!enchant_applicable("swift_sneak", item),
                    "{item}");
        }
        // Every real gear material keeps its enchants: tool
        // materials for weapons/tools, armor materials (plus
        // the turtle shell) for armor pieces.
        for mat in ["wooden", "stone", "iron", "golden",
                    "diamond", "netherite"] {
            for e in ["sharpness", "looting", "fire_aspect"] {
                assert!(enchant_applicable(
                    e, &format!("minecraft:{mat}_sword")),
                    "{e} {mat}_sword");
            }
            for e in ["sharpness", "efficiency", "fortune"] {
                assert!(enchant_applicable(
                    e, &format!("{mat}_axe")), "{e} {mat}_axe");
            }
            for piece in ["pickaxe", "shovel", "hoe"] {
                for e in ["efficiency", "silk_touch", "fortune"] {
                    assert!(enchant_applicable(
                        e, &format!("{mat}_{piece}")),
                        "{e} {mat}_{piece}");
                }
            }
        }
        for mat in ["leather", "chainmail", "iron", "golden",
                    "diamond", "netherite"] {
            for e in ["respiration", "aqua_affinity",
                      "protection"] {
                assert!(enchant_applicable(
                    e, &format!("minecraft:{mat}_helmet")),
                    "{e} {mat}_helmet");
            }
            for e in ["feather_falling", "soul_speed"] {
                assert!(enchant_applicable(
                    e, &format!("{mat}_boots")), "{e} {mat}_boots");
            }
            assert!(enchant_applicable(
                "swift_sneak", &format!("{mat}_leggings")),
                "{mat}_leggings");
        }
        assert!(enchant_applicable("respiration", "turtle_helmet"));
        // Classification reads the same exact gate.
        assert_ne!(classify_item_use("leather_pickaxe"),
                   ItemUse::Tool);
        assert_ne!(classify_item_use("leather_sword"),
                   ItemUse::Weapon);
        assert_ne!(classify_item_use("wooden_helmet"),
                   ItemUse::Armor);
        assert_eq!(classify_item_use("minecraft:wooden_pickaxe"),
                   ItemUse::Tool);
        // Live surface: survival apply refuses the pattern
        // names, still accepts the real gear.
        let mut list = Vec::new();
        assert!(apply_enchantment(
            &mut list, "minecraft:leather_sword",
            "sharpness", 1, false).is_err());
        assert!(apply_enchantment(
            &mut list, "minecraft:wooden_helmet",
            "respiration", 1, false).is_err());
        assert!(list.is_empty());
        apply_enchantment(
            &mut list, "minecraft:diamond_sword",
            "sharpness", 1, false).unwrap();
        apply_enchantment(
            &mut list, "minecraft:leather_helmet",
            "respiration", 1, false).unwrap();
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn bedrock_java_curse_spellings_are_one_enchant() {
        // Bedrock ids `binding`/`vanishing`, Java/Velors ids
        // `binding_curse`/`vanishing_curse`, stored internal
        // `curse_of_*`: one identity on every surface.
        for name in ["binding", "minecraft:binding",
                     "binding_curse", "minecraft:binding_curse",
                     "curse_of_binding"] {
            assert_eq!(enchant_id(name), Some(27), "{name}");
            assert_eq!(enchant_max_level(name), Some(1), "{name}");
            assert!(enchant_is_curse(name), "{name}");
            assert!(enchant_is_treasure(name), "{name}");
            assert_eq!(enchant_weight(name),
                       enchant_weight("curse_of_binding"), "{name}");
            assert_eq!(enchant_min_cost(name, 1),
                       enchant_min_cost("curse_of_binding", 1), "{name}");
            assert_eq!(anvil_enchant_cost(name, 1, false),
                       anvil_enchant_cost("curse_of_binding", 1, false),
                       "{name}");
            assert_eq!(enchant_display_name(name, 1),
                       "Curse Of Binding", "{name}");
            // Applicability, incl. the Bedrock lit_pumpkin stack.
            for item in ["minecraft:lit_pumpkin", "minecraft:elytra",
                         "carved_pumpkin", "minecraft:zombie_head",
                         "diamond_helmet", "enchanted_book"] {
                assert!(enchant_applicable(name, item), "{name} {item}");
            }
            for item in ["diamond_sword", "compass", "wolf_armor"] {
                assert!(!enchant_applicable(name, item), "{name} {item}");
            }
            assert!(!enchants_conflict(name, "curse_of_binding"));
            assert!(!enchants_conflict(name, "protection"));
        }
        for name in ["vanishing", "minecraft:vanishing",
                     "vanishing_curse", "curse_of_vanishing"] {
            assert_eq!(enchant_id(name), Some(28), "{name}");
            assert_eq!(enchant_max_level(name), Some(1), "{name}");
            assert!(enchant_is_curse(name), "{name}");
            assert_eq!(enchant_display_name(name, 1),
                       "Curse Of Vanishing", "{name}");
            for item in ["minecraft:lit_pumpkin", "compass",
                         "diamond_sword", "enchanted_book"] {
                assert!(enchant_applicable(name, item), "{name} {item}");
            }
            assert!(!enchant_applicable(name, "wolf_armor"), "{name}");
            assert!(!enchants_conflict(name, "vanishing"));
        }
        // Unknown curse-shaped names stay unknown.
        assert_eq!(enchant_id("curse_of_doom"), None);
        assert_eq!(enchant_max_level("binding_doom"), None);
        assert!(!enchant_applicable("vanishing_doom", "compass"));
        // Level reads across spellings on both sides.
        let list = vec![("binding".to_string(), 1),
                        ("minecraft:vanishing_curse".to_string(), 1)];
        assert_eq!(enchant_level(&list, "curse_of_binding"), 1);
        assert_eq!(enchant_level(&list, "vanishing"), 1);
        // Live apply stores canonical and collapses spellings.
        let mut lit = Vec::new();
        apply_enchantment(&mut lit, "minecraft:lit_pumpkin",
                          "binding", 1, false).unwrap();
        apply_enchantment(&mut lit, "minecraft:lit_pumpkin",
                          "minecraft:binding_curse", 1, false).unwrap();
        assert_eq!(lit, vec![("curse_of_binding".to_string(), 1)]);
        let mut compass = Vec::new();
        apply_enchantment(&mut compass, "minecraft:compass",
                          "vanishing", 1, false).unwrap();
        assert_eq!(compass,
                   vec![("curse_of_vanishing".to_string(), 1)]);
        assert!(apply_enchantment(&mut compass, "minecraft:compass",
                                  "curse_of_doom", 1, true).is_err());
        // Anvil combine merges/canonicalises across spellings;
        // costed combine does not read the merge as a drop.
        let (combined, _) = combine_enchants(
            &vec![("binding".to_string(), 1)],
            &vec![("vanishing_curse".to_string(), 1)]);
        assert_eq!(combined, vec![
            ("curse_of_binding".to_string(), 1),
            ("curse_of_vanishing".to_string(), 1)]);
        let (same, cost) = combine_enchants_costed(
            &vec![("curse_of_binding".to_string(), 1)],
            &vec![("binding".to_string(), 1)], false);
        assert_eq!(same.len(), 1);
        assert_eq!(enchant_level(&same, "binding_curse"), 1);
        // No level increase (I + I at max I): Bedrock cost 0,
        // not the full x8 rarity price Java would charge.
        assert_eq!(cost, 0);
        // Provider generation stores canonical too.
        assert_eq!(enchant_from_provider(
            EnchantProvider::Single { enchant: "binding", level: 1 },
            "minecraft:lit_pumpkin", &[], true, &[]),
            vec![("curse_of_binding".to_string(), 1)]);
        // Grindstone keeps each curse once, canonical, any
        // spelling; curse-only input still has no output.
        let (kept, xp) = grindstone_result(&vec![
            ("binding".to_string(), 1),
            ("minecraft:vanishing_curse".to_string(), 1),
            ("curse_of_binding".to_string(), 1),
            ("sharpness".to_string(), 5)], 0.5);
        assert_eq!(kept, vec![
            ("curse_of_binding".to_string(), 1),
            ("curse_of_vanishing".to_string(), 1)]);
        assert!(xp > 0);
        assert!(!grindstone_single_has_output(
            &vec![("binding".to_string(), 1)], 0));
        assert!(grindstone_single_has_output(&vec![
            ("vanishing".to_string(), 1),
            ("sharpness".to_string(), 1)], 0));
        // Worn/death effects read Bedrock/Java spellings.
        assert!(prevents_armor_change(
            &vec![("binding".to_string(), 1)]));
        assert!(!can_unequip_armor(
            &vec![("binding_curse".to_string(), 1)], false, false));
        assert_eq!(death_item_fate(
            &vec![("vanishing_curse".to_string(), 1)], true),
            DeathItemFate::Destroy);
        // Lore: canonical display, red curse flag.
        let lore = enchant_lore_lines(&list);
        assert_eq!(lore.len(), 2);
        assert_eq!(lore[0].display, "Curse Of Binding");
        assert!(lore.iter().all(|l| l.is_curse));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_sweeping_edge_bedrock_audit {
    use super::*;

    #[test]
    fn java_only_sweeping_edge_applicable_to_nothing_on_bedrock() {
        // Identity stays in the Velors registry (max/cost for a
        // grandfathered stack), but there is no Bedrock id and
        // it is neither curse nor treasure.
        assert_eq!(enchant_id("sweeping_edge"), None);
        assert_eq!(enchant_id("minecraft:sweeping_edge"), None);
        assert_eq!(enchant_max_level("sweeping_edge"), Some(3));
        assert_eq!(enchant_weight("sweeping_edge"), Some(2));
        assert!(!enchant_is_curse("sweeping_edge"));
        assert!(!enchant_is_treasure("sweeping_edge"));
        assert!(!enchant_is_treasure("minecraft:sweeping_edge"));
        // Applicable/primary to nothing, book included, either
        // spelling; the sword enchants Bedrock does have are
        // the control.
        for name in ["sweeping_edge", "minecraft:sweeping_edge"] {
            for item in [
                "minecraft:diamond_sword", "diamond_sword",
                "minecraft:diamond_axe", "book", "minecraft:book",
                "enchanted_book", "minecraft:enchanted_book",
                "minecraft:mace", "minecraft:dirt",
            ] {
                assert!(!enchant_applicable(name, item),
                        "{name} {item}");
                assert!(!enchant_primary(name, item),
                        "{name} {item}");
            }
        }
        for e in ["knockback", "looting", "sharpness"] {
            assert!(enchant_applicable(e, "minecraft:diamond_sword"),
                    "{e}");
            assert!(enchant_applicable(e, "minecraft:book"), "{e}");
        }
        // No invented conflict either: Java has none for it.
        assert!(!enchants_conflict("sweeping_edge", "sharpness"));
        assert!(!enchants_conflict("sweeping_edge", "sweeping_edge"));
    }

    #[test]
    fn no_path_mints_sweeping_edge() {
        // Live apply path: refused survival AND allow_any
        // (commands/creative have no Bedrock name/id for it),
        // list untouched either way.
        for allow_any in [false, true] {
            let mut list = Vec::new();
            assert!(apply_enchantment(
                &mut list, "minecraft:diamond_sword",
                "sweeping_edge", 3, allow_any).is_err());
            assert!(apply_enchantment(
                &mut list, "minecraft:book",
                "minecraft:sweeping_edge", 1, allow_any).is_err());
            assert!(list.is_empty());
        }
        // Table selection / candidates never offer it, sword
        // or book, at any modified level.
        for item in ["minecraft:diamond_sword", "minecraft:book"] {
            assert!(!available_enchants(item, 50)
                .iter().any(|(n, _)| *n == "sweeping_edge"),
                "{item}");
            assert!(!enchant_candidate_rows(item, 50)
                .iter().any(|r| r.name == "sweeping_edge"),
                "{item}");
            let picks = select_table_enchants(
                item, 30, &[0.9, 0.9, 0.9, 0.9, 0.1, 0.99]);
            assert!(!picks.iter()
                .any(|(n, _)| n == "sweeping_edge"), "{item}");
        }
        // Provider generation: Single on sword/book and a
        // ByCost pool naming only it all come back empty; a
        // real Bedrock Single on a book still generates.
        for item in ["minecraft:diamond_sword", "minecraft:book",
                     "book"] {
            assert!(enchant_from_provider(
                EnchantProvider::Single {
                    enchant: "sweeping_edge", level: 3 },
                item, &[], true, &[]).is_empty(), "{item}");
        }
        assert!(select_provider_enchants(
            "minecraft:diamond_sword", 30, &["sweeping_edge"],
            true, &[0.9, 0.9, 0.9]).is_empty());
        assert_eq!(enchant_from_provider(
            EnchantProvider::Single {
                enchant: "sharpness", level: 5 },
            "minecraft:book", &[], true, &[]),
            vec![("sharpness".to_string(), 5)]);
        // Anvil combine drops a Sweeping Edge add entry like a
        // conflict (plain legacy form +1; costed Bedrock form
        // 0, as for any incompatible drop) instead of charging
        // full price for an enchant the output cannot carry.
        let base = vec![("sharpness".to_string(), 5)];
        let (out, cost) = combine_enchants(
            &base, &vec![("sweeping_edge".to_string(), 3)]);
        assert_eq!(out, base);
        assert_eq!(cost, 1);
        let (out, cost) = combine_enchants_costed(
            &base, &vec![("minecraft:sweeping_edge".to_string(), 3)],
            true);
        assert_eq!(out, base);
        assert_eq!(cost, 0);
        // Other enchants in the same sacrifice still merge.
        let (out, _) = combine_enchants(&base, &vec![
            ("sweeping_edge".to_string(), 3),
            ("looting".to_string(), 3)]);
        assert_eq!(enchant_level(&out, "sweeping_edge"), 0);
        assert_eq!(enchant_level(&out, "looting"), 3);
    }

    #[test]
    fn grandfathered_sweeping_edge_still_grindstones() {
        // A stack that somehow already carries it (external
        // NBT / pre-fix save) keeps its identity: level reads,
        // lore names it, combine preserves the base entry, and
        // the grindstone removes it for its vanilla XP
        // (min cost III = 5 + 9*2 = 23; roll 0 pays ceil/2).
        let list = vec![("sweeping_edge".to_string(), 3)];
        assert_eq!(enchant_level(&list, "sweeping_edge"), 3);
        assert_eq!(enchant_min_cost("sweeping_edge", 3), Some(23));
        assert_eq!(enchant_display_name("sweeping_edge", 3),
                   "Sweeping Edge III");
        let (out, _) = combine_enchants(
            &list, &vec![("looting".to_string(), 3)]);
        assert_eq!(enchant_level(&out, "sweeping_edge"), 3);
        assert_eq!(enchant_level(&out, "looting"), 3);
        assert!(grindstone_single_has_output(&list, 0));
        let (kept, xp) = grindstone_result(&list, 0.0);
        assert!(kept.is_empty());
        assert_eq!(xp, 12);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_unknown_enchant_combine_audit {
    use super::*;

    #[test]
    fn unknown_enchant_mints_nowhere_else() {
        // Control audit for the combine leak below: every other
        // mint/identity path already refuses an unknown name,
        // curse-shaped or namespaced, while a real Bedrock
        // enchant still works on the same surfaces.
        for name in ["curse_of_doom", "minecraft:nope",
                     "binding_doom"] {
            assert_eq!(enchant_id(name), None, "{name}");
            assert_eq!(enchant_max_level(name), None, "{name}");
            assert!(!enchant_is_curse(name), "{name}");
            assert!(!enchant_is_treasure(name), "{name}");
            assert!(!enchant_applicable(name, "minecraft:book"),
                    "{name}");
            assert!(!enchant_applicable(
                name, "minecraft:diamond_sword"), "{name}");
            assert!(!enchant_primary(name, "minecraft:book"),
                    "{name}");
            // Live apply refuses even allow_any (commands have
            // no Bedrock name/id to bypass to), list untouched.
            let mut list = Vec::new();
            assert!(apply_enchantment(
                &mut list, "minecraft:diamond_sword", name, 1,
                true).is_err(), "{name}");
            assert!(list.is_empty(), "{name}");
            // Provider generation: Single and a ByCost pool
            // naming only it both come back empty.
            assert!(enchant_from_provider(
                EnchantProvider::Single { enchant: name, level: 1 },
                "minecraft:book", &[], true, &[]).is_empty(),
                "{name}");
            assert!(select_provider_enchants(
                "minecraft:book", 30, &[name], true,
                &[0.9, 0.9, 0.9]).is_empty(), "{name}");
            assert!(!available_enchants("minecraft:book", 50)
                .iter().any(|(n, _)| *n == short_name(name)),
                "{name}");
        }
        assert!(enchant_applicable("sharpness", "minecraft:book"));
        assert_eq!(enchant_from_provider(
            EnchantProvider::Single {
                enchant: "sharpness", level: 5 },
            "minecraft:book", &[], true, &[]),
            vec![("sharpness".to_string(), 5)]);
    }

    #[test]
    fn combine_drops_unknown_add_entry_like_a_conflict() {
        // The leak: the live anvil combine used to push an
        // unknown sacrifice entry into the output and charge
        // for it, minting a ghost the NBT writer drops for its
        // missing Bedrock id. Now it drops like a conflict
        // (plain legacy +1, costed Bedrock 0), base returned
        // verbatim so the server book arm's
        // `combined == base` no-output check fires.
        let base = vec![("sharpness".to_string(), 5)];
        for name in ["curse_of_doom", "minecraft:nope"] {
            let (out, cost) = combine_enchants(
                &base, &vec![(name.to_string(), 3)]);
            assert_eq!(out, base, "{name}");
            assert_eq!(cost, 1, "{name}");
            let (out, cost) = combine_enchants_costed(
                &base, &vec![(name.to_string(), 3)], true);
            assert_eq!(out, base, "{name}");
            assert_eq!(cost, 0, "{name}");
        }
        // Unknown-only sacrifice is no anvil operation at all
        // on the costed plan surface either.
        assert!(anvil_combine_plan(
            &base, &vec![("curse_of_doom".to_string(), 1)],
            true, 0, 0, None, None, false).is_none());
        // Real enchants in the same sacrifice still merge, and
        // a real curse spelling is not mistaken for unknown.
        let (out, _) = combine_enchants(&base, &vec![
            ("curse_of_doom".to_string(), 3),
            ("looting".to_string(), 3),
            ("binding".to_string(), 1)]);
        assert_eq!(enchant_level(&out, "curse_of_doom"), 0);
        assert_eq!(enchant_level(&out, "looting"), 3);
        assert_eq!(enchant_level(&out, "curse_of_binding"), 1);
    }

    #[test]
    fn grandfathered_unknown_base_preserved_not_raised() {
        // A stack that somehow already carries an unknown entry
        // (external NBT / pre-fix save) keeps it verbatim through
        // combine; re-adding the same name neither raises it
        // nor charges past the plain +1 drop (costed Bedrock
        // form charges 0 -- base presence is not a merge and
        // there is no level increase). Grindstone remains the
        // removal path: stripped, no XP for the unknown entry.
        let base = vec![("curse_of_doom".to_string(), 2),
                        ("sharpness".to_string(), 5)];
        let (out, cost) = combine_enchants(
            &base, &vec![("minecraft:curse_of_doom".to_string(), 2)]);
        assert_eq!(out, base);
        assert_eq!(cost, 1);
        let (out, cost) = combine_enchants_costed(
            &base, &vec![("curse_of_doom".to_string(), 2)], true);
        assert_eq!(out, base);
        assert_eq!(cost, 0);
        assert_eq!(enchant_level(&out, "curse_of_doom"), 2);
        let (kept, xp) = grindstone_result(&base, 0.0);
        assert!(kept.is_empty());
        assert!(xp > 0); // sharpness V only
        let (kept, xp) = grindstone_result(
            &vec![("curse_of_doom".to_string(), 2)], 0.0);
        assert!(kept.is_empty());
        assert_eq!(xp, 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_duplicate_sacrifice_combine_audit {
    use super::*;

    fn list(entries: &[(&str, i32)]) -> EnchantList {
        entries.iter()
            .map(|(n, l)| (n.to_string(), *l)).collect()
    }

    #[test]
    fn duplicate_sacrifice_never_self_bumps_or_double_charges() {
        // One sacrifice item carrying IV twice (bare +
        // namespaced, as NBT can) is Sharpness IV, the same
        // reading enchant_level gives the list -- not a V
        // minted by combining the book with itself, and not
        // charged twice. Control: IV base + single IV
        // sacrifice still bumps to V.
        let dup = list(&[("sharpness", 4), ("minecraft:sharpness", 4)]);
        assert_eq!(enchant_level(&dup, "sharpness"), 4);
        let (out, cost) = combine_enchants(&Vec::new(), &dup);
        assert_eq!(out, list(&[("sharpness", 4)]));
        assert_eq!(cost, 4);
        let (out, cost) = combine_enchants(
            &list(&[("sharpness", 4)]), &list(&[("sharpness", 4)]));
        assert_eq!(out, list(&[("sharpness", 5)]));
        assert_eq!(cost, 5);
        // Differing duplicate levels read as their max, in
        // either order, at one charge (plain level sum and
        // costed book price: weight 10 -> x1, book x1 = 5).
        for add in [list(&[("sharpness", 3), ("sharpness", 5)]),
                    list(&[("sharpness", 5), ("sharpness", 3)]),
                    list(&[("sharpness", 5),
                           ("minecraft:sharpness", 5)])] {
            let (out, cost) = combine_enchants(&Vec::new(), &add);
            assert_eq!(out, list(&[("sharpness", 5)]), "{add:?}");
            assert_eq!(cost, 5, "{add:?}");
            let (out, cost) =
                combine_enchants_costed(&Vec::new(), &add, true);
            assert_eq!(out, list(&[("sharpness", 5)]), "{add:?}");
            assert_eq!(cost, 5, "{add:?}");
        }
        // Curse spellings are one identity too: binding +
        // namespaced curse_of_binding collapse to one stored
        // entry, priced once (weight 1 -> x8, book half = 4).
        let dup = list(&[("binding", 1),
                         ("minecraft:curse_of_binding", 1)]);
        let (out, cost) = combine_enchants(&Vec::new(), &dup);
        assert_eq!(out, list(&[("curse_of_binding", 1)]));
        assert_eq!(cost, 1);
        let (_, cost) = combine_enchants_costed(&Vec::new(), &dup, true);
        assert_eq!(cost, 4);
        // A level-0 ghost copy does not shadow the real entry.
        let (out, cost) = combine_enchants(
            &Vec::new(),
            &list(&[("sharpness", 0), ("sharpness", 4)]));
        assert_eq!(out, list(&[("sharpness", 4)]));
        assert_eq!(cost, 4);
    }

    #[test]
    fn duplicated_drop_plain_plus_one_costed_zero_no_change_none() {
        // A duplicated conflict / unknown / Sweeping Edge
        // sacrifice entry is ONE dropped enchant: plain
        // legacy form charges its +1 drop once, costed
        // Bedrock form charges 0, base verbatim either way.
        let base = list(&[("sharpness", 5)]);
        for add in [list(&[("smite", 5), ("minecraft:smite", 5)]),
                    list(&[("curse_of_doom", 3),
                           ("minecraft:curse_of_doom", 3)]),
                    list(&[("sweeping_edge", 3),
                           ("minecraft:sweeping_edge", 3)])] {
            let (out, cost) = combine_enchants(&base, &add);
            assert_eq!(out, base, "{add:?}");
            assert_eq!(cost, 1, "{add:?}");
            let (out, cost) =
                combine_enchants_costed(&base, &add, true);
            assert_eq!(out, base, "{add:?}");
            assert_eq!(cost, 0, "{add:?}");
        }
        // Duplicate sacrifice that changes nothing: base
        // verbatim (server no-output check), one charge, and
        // the plan surface is no operation at all.
        let dup = list(&[("sharpness", 5), ("sharpness", 5)]);
        let (out, cost) = combine_enchants(&base, &dup);
        assert_eq!(out, base);
        assert_eq!(cost, 5);
        assert!(anvil_combine_plan(
            &base, &dup, true, 0, 0, None, None, false).is_none());
    }

    #[test]
    fn plan_prices_duplicate_book_sacrifice_once() {
        // The adoption surface over the costed combine: IV
        // base + a book listing IV twice bumps once to V at
        // the single Bedrock increase price (1), uses 0 -> 1.
        let plan = anvil_combine_plan(
            &list(&[("sharpness", 4)]),
            &list(&[("sharpness", 4), ("minecraft:sharpness", 4)]),
            true, 0, 0, None, None, false)
            .expect("IV + IV book is an operation");
        assert_eq!(plan.enchants, list(&[("sharpness", 5)]));
        assert_eq!(plan.level_cost, 1);
        assert_eq!(plan.next_uses, 1);
        assert!(!plan.rename_only);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_anvil_bedrock_cost_audit {
    use super::*;

    fn list(entries: &[(&str, i32)]) -> EnchantList {
        entries.iter()
            .map(|(n, l)| (n.to_string(), *l)).collect()
    }

    #[test]
    fn bedrock_charges_only_the_level_increase() {
        // Wiki Anvil mechanics worked example, item sacrifice:
        // Sharpness II + Looting II target, Smite V + Looting
        // II sacrifice. Smite is incompatible (Bedrock 0,
        // Java +1); Looting II+II -> III is a one-level
        // increase at x4 = 4. Total 4, not Java's 13.
        let (out, cost) = combine_enchants_costed(
            &list(&[("sharpness", 2), ("looting", 2)]),
            &list(&[("smite", 5), ("looting", 2)]), false);
        assert_eq!(out, list(&[("sharpness", 2), ("looting", 3)]));
        assert_eq!(cost, 4);
        // Same bump from a book: book multiplier halves to
        // x2, still only the increase: 2, not Java's 6.
        let (out, cost) = combine_enchants_costed(
            &list(&[("looting", 2)]),
            &list(&[("looting", 2)]), true);
        assert_eq!(out, list(&[("looting", 3)]));
        assert_eq!(cost, 2);
        // A brand-new enchant has initial level 0, so the
        // increase is its full level (book x2 x III = 6;
        // item x4 x III = 12) -- same as Java here.
        let (_, cost) = combine_enchants_costed(
            &list(&[]), &list(&[("looting", 3)]), true);
        assert_eq!(cost, 6);
        let (_, cost) = combine_enchants_costed(
            &list(&[]), &list(&[("looting", 3)]), false);
        assert_eq!(cost, 12);
        // Higher sacrifice pays only the difference
        // (Sharpness II + V book -> V: 3 levels at x1 = 3,
        // not the full resulting 5).
        let (out, cost) = combine_enchants_costed(
            &list(&[("sharpness", 2)]),
            &list(&[("sharpness", 5)]), true);
        assert_eq!(out, list(&[("sharpness", 5)]));
        assert_eq!(cost, 3);
        // No increase pays 0: lower sacrifice, equal at max,
        // and a max-1 curse re-added.
        for (base, add) in [
            (list(&[("sharpness", 5)]), list(&[("sharpness", 3)])),
            (list(&[("sharpness", 5)]), list(&[("sharpness", 5)])),
            (list(&[("curse_of_binding", 1)]),
             list(&[("binding", 1)])),
        ] {
            let (out, cost) =
                combine_enchants_costed(&base, &add, true);
            assert_eq!(out, base, "{add:?}");
            assert_eq!(cost, 0, "{add:?}");
        }
        // Incompatible drops are 0 each, however many: every
        // other protection flavour against Protection, and a
        // mixed sacrifice still pays only for what merged
        // (new Looting III book = 6, Smite drop = 0).
        let base = list(&[("protection", 4)]);
        let (out, cost) = combine_enchants_costed(
            &base,
            &list(&[("fire_protection", 4),
                    ("blast_protection", 4),
                    ("projectile_protection", 4)]), false);
        assert_eq!(out, base);
        assert_eq!(cost, 0);
        let (out, cost) = combine_enchants_costed(
            &list(&[("sharpness", 5)]),
            &list(&[("smite", 5), ("looting", 3)]), true);
        assert_eq!(out, list(&[("sharpness", 5), ("looting", 3)]));
        assert_eq!(cost, 6);
        // Grandfathered conflicting pair already on the base:
        // re-adding Smite drops against Sharpness, and the
        // surviving Smite II is presence, not a merge or an
        // increase -- cost 0, base verbatim.
        let base = list(&[("sharpness", 5), ("smite", 2)]);
        let (out, cost) = combine_enchants_costed(
            &base, &list(&[("smite", 5)]), false);
        assert_eq!(out, base);
        assert_eq!(cost, 0);
        // Duplicate base spellings read at their max for the
        // initial level: III + namespaced V already holds V,
        // so a IV sacrifice raises nothing (cost 0); IV + IV
        // duplicates bump to V for the one-level increase.
        let (_, cost) = combine_enchants_costed(
            &list(&[("sharpness", 3), ("minecraft:sharpness", 5)]),
            &list(&[("sharpness", 4)]), true);
        assert_eq!(cost, 0);
        let (out, cost) = combine_enchants_costed(
            &list(&[("sharpness", 4), ("minecraft:sharpness", 4)]),
            &list(&[("sharpness", 4)]), true);
        assert_eq!(out, list(&[("sharpness", 5)]));
        assert_eq!(cost, 1);
        // Absurd grandfathered levels saturate, never wrap.
        let (_, cost) = combine_enchants_costed(
            &list(&[]),
            &list(&[("looting", i32::MAX),
                    ("knockback", i32::MAX)]), true);
        assert_eq!(cost, i32::MAX);
    }

    #[test]
    fn plan_and_station_carry_the_bedrock_cost() {
        // Conflict-only book is no operation at all (and no
        // Java +1 sneaks into a rename riding along: the
        // rename alone is the only charge).
        let base = list(&[("sharpness", 5)]);
        assert!(anvil_combine_plan(
            &base, &list(&[("smite", 5)]),
            true, 0, 0, None, None, false).is_none());
        let plan = anvil_combine_plan(
            &base, &list(&[("smite", 5)]),
            true, 0, 0, None, Some("Excalibur"), false)
            .expect("rename with incompatible book");
        assert_eq!(plan.enchants, base);
        assert_eq!(plan.level_cost, 1);
        // Same-item station arm: durability repair (+2) with
        // only an incompatible enchant to transfer pays the
        // repair alone, no conflict +1 on top.
        let plan = anvil_station_plan(
            1561, &base, 1000,
            AnvilSecond::SameItem {
                enchants: &list(&[("smite", 5)]),
                damage: 1000,
            },
            0, 0, None, None, false).expect("repair only");
        assert_eq!(plan.enchants, base);
        assert_eq!(plan.damage_after, 252);
        assert_eq!(plan.level_cost, 2);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_extra_enchant_chance_audit {
    use super::*;

    // Book pool through the provider surface: same
    // `bedrock_select_enchants` the table uses, but the pool
    // pins the candidate set so the modified level and every
    // pick are exact. Book enchantability 1 => both randInt
    // draws are 0 whatever the rolls say.
    fn picks(cost: i32, pool: &[&str], rolls: &[f64]) -> EnchantList {
        select_provider_enchants(
            "minecraft:book", cost, pool, false, rolls)
    }

    #[test]
    fn extra_enchant_chance_is_e_plus_one_over_fifty() {
        // Modified level 2 (cost 1, float roll 0 => x0.85):
        // candidates Sharpness I + Efficiency I. The extra
        // chance is (2+1)/50 = 6%, a discrete nextInt(50) <= 2
        // draw, so an extra roll of 0.05 (draw 2) continues;
        // the old continuous test broke there (0.05*50 > 2)
        // and only ever continued 4% of the time.
        let pool = ["sharpness", "efficiency"];
        assert_eq!(
            picks(1, &pool, &[0.0, 0.0, 0.0, 0.0, 0.05, 0.0]),
            vec![("sharpness".to_string(), 1),
                 ("efficiency".to_string(), 1)]);
        assert_eq!(
            picks(1, &pool, &[0.0, 0.0, 0.0, 0.0, 0.059, 0.0])
                .len(),
            2);
        // Draw 3 is past the chance: exactly one pick.
        assert_eq!(
            picks(1, &pool, &[0.0, 0.0, 0.0, 0.0, 0.06, 0.0]),
            vec![("sharpness".to_string(), 1)]);
    }

    #[test]
    fn extra_enchant_boundary_and_decay_at_twenty() {
        // Modified level 20 (cost 19, float roll 0.5 => x1.0):
        // Sharpness II, Knockback I, Looting I, picked in
        // table order by zero pick rolls. Extra chance
        // 21/50: roll 0.41 (draw 20) continues, 0.42 (draw
        // 21) stops -- the old test stopped at both.
        let pool = ["sharpness", "knockback", "looting"];
        assert_eq!(
            picks(19, &pool,
                  &[0.0, 0.0, 0.5, 0.0, 0.41, 0.0, 0.99]),
            vec![("sharpness".to_string(), 2),
                 ("knockback".to_string(), 1)]);
        assert_eq!(
            picks(19, &pool, &[0.0, 0.0, 0.5, 0.0, 0.42, 0.0]),
            vec![("sharpness".to_string(), 2)]);
        // After one extra, e_cost decays floor(4*20/5)+1 = 17,
        // so the second extra chance is 18/50: roll 0.35
        // (draw 17) takes the third enchant, 0.36 (draw 18)
        // stops at two.
        assert_eq!(
            picks(19, &pool,
                  &[0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.35, 0.0]),
            vec![("sharpness".to_string(), 2),
                 ("knockback".to_string(), 1),
                 ("looting".to_string(), 1)]);
        assert_eq!(
            picks(19, &pool,
                  &[0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.36, 0.0])
                .len(),
            2);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_roll_chance_sanitize {
    use super::*;

    #[test]
    fn sanitize_roll_is_the_one_contract() {
        assert_eq!(sanitize_roll(0.25), 0.25);
        assert_eq!(sanitize_roll(-2.0), 0.0);
        assert_eq!(sanitize_roll(2.0), 0.999_999);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(sanitize_roll(bad), 0.5, "{bad}");
        }
    }

    #[test]
    fn looting_chance_never_guarantees_from_corrupt_base() {
        // NaN base used to read as 1.0 (guaranteed rare drop).
        assert_eq!(looting_rare_chance(f64::NAN, 3), 0.0);
        assert_eq!(looting_rare_chance(f64::NEG_INFINITY, 3), 0.0);
        assert_eq!(looting_rare_chance(f64::INFINITY, 0), 1.0);
        assert_eq!(looting_rare_chance(2.0, 0), 1.0);
        assert_eq!(looting_rare_chance(-1.0, 0), 0.0);
        // Finite negative base offsets against the bonus
        // first: -0.005 + 3% = 2.5%, not a pre-clamped 3%.
        assert!((looting_rare_chance(-0.005, 3) - 0.025).abs()
            < 1e-6);
        // Sane vanilla values unchanged.
        assert!((looting_rare_chance(0.025, 3) - 0.055).abs()
            < 1e-6);
        assert_eq!(equipment_drop_chance(i32::MAX), 1.0);
        assert_eq!(equipment_drop_chance(-5), 0.085);
        // NaN routes into the clamp above, never raw to RNG.
        assert!(looting_is_rare(f64::NAN));
        assert!(looting_is_rare(0.025));
        assert!(!looting_is_rare(0.5));
        assert!(!looting_is_rare(f64::INFINITY));
    }

    #[test]
    fn looting_bonus_count_saturates_and_sanitizes() {
        assert_eq!(looting_bonus_count(3, f64::NAN), 2);
        assert_eq!(looting_bonus_count(3, f64::INFINITY), 2);
        assert_eq!(looting_bonus_count(3, -1.0), 0);
        assert_eq!(looting_bonus_count(3, 0.99), 3);
        // level + 1 overflowed here before saturating_add.
        assert_eq!(looting_bonus_count(i32::MAX, 0.0), 0);
        assert!(looting_bonus_count(i32::MAX, 0.5) > 0);
    }

    #[test]
    fn thorns_negative_roll_no_longer_deals_negative_damage() {
        // Was Some(-1): proc test passed, damage wrapped
        // through the modulo. Now the roll clamps to 0.
        assert_eq!(thorns_trigger(1, -1.0), Some(1));
        assert_eq!(thorns_trigger(1, f64::NAN), None);
        // Midpoint roll at IV (60%): damage band top.
        assert_eq!(thorns_trigger(4, f64::NAN), Some(4));
        for roll in [-9.0, -0.1, 0.0, 0.14, f64::NAN] {
            if let Some(dmg) = thorns_trigger(3, roll) {
                assert!((1..=4).contains(&dmg), "{roll} {dmg}");
            }
        }
    }

    #[test]
    fn non_finite_roll_reads_midpoint_everywhere() {
        // Bane duration: midpoint of 20..=30, not the floor.
        assert_eq!(
            bane_slowness_ticks(5, "arthropod", f64::NAN), 25);
        assert_eq!(
            bane_slowness_ticks(5, "arthropod", f64::INFINITY),
            25);
        // Soul Speed 4% still misses at midpoint; Respiration
        // with no bonus always lands (probability 1).
        assert!(!soul_speed_durability(1, f64::NAN));
        assert!(respiration_drown_damage(0, f64::NAN));
        // Mending picks the midpoint candidate, not the first.
        let candidates = [
            MendingCandidate { damage: 10, has_mending: true },
            MendingCandidate { damage: 10, has_mending: true },
        ];
        assert_eq!(
            mending_pick(&candidates, 4, f64::NAN)
                .map(|p| p.index),
            Some(1));
        // Furnace fraction: midpoint beats 0.7, loses to 0.25
        // exactly as a real 0.5 draw would.
        assert_eq!(furnace_xp_plan(0.7, f64::NAN).xp_orbs, 1);
        assert_eq!(furnace_xp_plan(0.25, f64::NAN).xp_orbs, 0);
        // Provider difficulty roll: NaN == explicit midpoint.
        let provider = EnchantProvider::ByCostWithDifficulty {
            min_cost: 1, max_cost_span: 10, special: 1.0,
        };
        let pool = ["sharpness", "efficiency"];
        assert_eq!(
            enchant_from_provider(
                provider, "minecraft:book", &pool, false,
                &[f64::NAN, 0.0, 0.0, 0.5, 0.0]),
            enchant_from_provider(
                provider, "minecraft:book", &pool, false,
                &[0.5, 0.0, 0.0, 0.5, 0.0]));
    }

    #[test]
    fn durability_absurd_cost_saturates_to_break() {
        // damage + cost overflowed at i32::MAX cost; NaN roll
        // is the midpoint, still under Unbreaking-0's 100%.
        assert_eq!(
            apply_durability_damage(
                "minecraft:wooden_sword", 0, i32::MAX, 0,
                f64::NAN),
            (59, true));
        assert_eq!(
            apply_durability_damage(
                "minecraft:wooden_sword", 58, 1, 0, f64::NAN),
            (59, true));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_anvil_book_multiplier_audit {
    use super::*;

    #[test]
    fn book_halves_multiplier_not_total() {
        // x1 enchants stay x1 from a book (the old total
        // halving priced Sharpness V at 2).
        for (name, level) in [("sharpness", 5), ("efficiency", 5),
                              ("protection", 4), ("power", 5),
                              ("piercing", 4)] {
            assert_eq!(anvil_enchant_cost(name, level, true),
                       level, "{name}");
            assert_eq!(anvil_enchant_cost(name, level, false),
                       level, "{name}");
        }
        // Even multipliers halve exactly as before.
        assert_eq!(anvil_enchant_cost("unbreaking", 3, true), 3);
        assert_eq!(anvil_enchant_cost("mending", 1, true), 2);
        assert_eq!(anvil_enchant_cost("thorns", 3, true), 12);
        assert_eq!(anvil_enchant_cost("thorns", 3, false), 24);
        // Bedrock Impaling: x2 item / x1 book, not Java x4/x2.
        assert_eq!(anvil_enchant_cost("impaling", 5, false), 10);
        assert_eq!(anvil_enchant_cost("impaling", 5, true), 5);
        assert_eq!(
            anvil_enchant_cost("minecraft:impaling", 5, true), 5);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_enchant_level_ghost_floor {
    use super::*;

    fn list(entries: &[(&str, i32)]) -> EnchantList {
        entries.iter().map(|(n, l)| (n.to_string(), *l)).collect()
    }

    #[test]
    fn ghost_only_levels_read_as_unenchanted() {
        // Level <= 0 is a ghost everywhere else in this file
        // (apply refuses it, collapsed_sacrifice drops it), so
        // the effective level must floor at 0 like an absent
        // enchant -- not leak -2 into live magnitude callers
        // (server bow Power, entities Looting).
        let ghost = list(&[("power", -2), ("minecraft:looting", -1),
                           ("binding", -3), ("sharpness", 0)]);
        assert_eq!(enchant_level(&ghost, "power"), 0);
        assert_eq!(enchant_level(&ghost, "looting"), 0);
        assert_eq!(enchant_level(&ghost, "curse_of_binding"), 0);
        assert_eq!(enchant_level(&ghost, "sharpness"), 0);
        assert_eq!(enchant_level(&ghost, "knockback"), 0);
        assert_eq!(enchant_level(&Vec::new(), "power"), 0);
    }

    #[test]
    fn ghost_copy_never_shadows_real_level() {
        // Max-over-duplicates is unchanged for real levels,
        // whichever spelling/order the ghost copy arrives in.
        let mixed = list(&[("minecraft:power", -2), ("power", 5)]);
        assert_eq!(enchant_level(&mixed, "power"), 5);
        let mixed = list(&[("power", 5), ("minecraft:power", -2)]);
        assert_eq!(enchant_level(&mixed, "minecraft:power"), 5);
        // Over-max command levels still pass through verbatim.
        let over = list(&[("sharpness", 10)]);
        assert_eq!(enchant_level(&over, "sharpness"), 10);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_mending_extreme_overflow_audit {
    use super::*;

    #[test]
    fn extreme_damage_and_orb_do_not_overflow_consumed_xp() {
        // Ratio 2: restoring i32::MAX durability spends
        // ceil(i32::MAX / 2) XP and leaves the rest for
        // levels. The old i32 ceil form overflowed on
        // `restored + ratio - 1` at exactly this input.
        assert_eq!(
            mending_repair(i32::MAX, i32::MAX),
            (i32::MAX, 1_073_741_824, 1_073_741_823)
        );
        // The live pick surface carries the same arithmetic
        // and keeps consumed + leftover == orb value.
        let candidates = [MendingCandidate {
            damage: i32::MAX,
            has_mending: true,
        }];
        let pick = mending_pick(&candidates, i32::MAX, 0.0).unwrap();
        assert_eq!(pick.restored, i32::MAX);
        assert_eq!(
            i64::from(pick.xp_consumed)
                + i64::from(pick.xp_to_levels),
            i64::from(i32::MAX)
        );
        // Sane inputs are unchanged.
        assert_eq!(mending_repair(5, 10), (5, 3, 7));
        assert_eq!(mending_repair(100, 10), (20, 10, 0));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bookshelf_probe_once {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn each_ring_cell_is_probed_at_most_once() {
        // Full ring: the old form re-probed both heights of
        // every shelf column (96 probes) and built an offsets
        // Vec; the count now stops at the 15 cap after the
        // eighth column (16 shelves), i.e. 16 probes.
        let probes = Cell::new(0);
        let count = count_enchant_bookshelves(&|_, _, _| {
            probes.set(probes.get() + 1);
            (true, true)
        });
        assert_eq!(count, 15);
        assert_eq!(probes.get(), 16);

        // No shelves, gaps air: every one of the 32 ring
        // cells exactly once, never a repeat.
        let probes = Cell::new(0);
        let count = count_enchant_bookshelves(&|_, _, _| {
            probes.set(probes.get() + 1);
            (false, true)
        });
        assert_eq!(count, 0);
        assert_eq!(probes.get(), 32);

        // Lower gap blocked everywhere: the whole column is
        // disqualified, so the upper cell is never probed.
        let probes = Cell::new(0);
        let count = count_enchant_bookshelves(&|_, dy, _| {
            probes.set(probes.get() + 1);
            (true, dy == 1)
        });
        assert_eq!(count, 0);
        assert_eq!(probes.get(), 16);

        // Upper gap blocked: both cells probed, nothing
        // counts (Bedrock both-heights rule, unchanged).
        let probes = Cell::new(0);
        let count = count_enchant_bookshelves(&|_, dy, _| {
            probes.set(probes.get() + 1);
            (true, dy == 0)
        });
        assert_eq!(count, 0);
        assert_eq!(probes.get(), 32);
    }

    #[test]
    fn mixed_ring_counts_exactly_as_before() {
        // Three lower shelves on the north side, gaps air.
        let three = |dx: i32, dy: i32, dz: i32| {
            (dy == 0 && dz == -2 && dx.abs() <= 1, true)
        };
        assert_eq!(count_enchant_bookshelves(&three), 3);
        // Both layers shelved in one column count twice; a
        // second column with a blocked upper gap counts zero
        // even though both its cells hold shelves.
        let mixed = |dx: i32, dy: i32, dz: i32| {
            let shelf = (dx, dz) == (-2, -2) || (dx, dz) == (2, 2);
            let gap_air = !((dx, dz) == (2, 2) && dy == 1);
            (shelf, gap_air)
        };
        assert_eq!(count_enchant_bookshelves(&mixed), 2);
        // Exactly 14 valid shelves stay 14 (cap is not a
        // rounding-up): lower ring (16 cells) minus two.
        let fourteen = |dx: i32, dy: i32, dz: i32| {
            (dy == 0 && (dx, dz) != (2, 2) && (dx, dz) != (-2, -2),
             true)
        };
        assert_eq!(count_enchant_bookshelves(&fourteen), 14);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_effect_entry_borrowed {
    use super::*;

    #[test]
    fn effect_entry_is_borrowed_from_registry_not_cloned() {
        // Same registry entry, same address, every call: the
        // old form deep-cloned the effect JSON per call, so
        // two calls could never share an address (and the
        // live durability/thorns/frost/looting paths paid
        // that allocation each time). Pointer identity pins
        // the borrow; re-adding `.cloned()` breaks it.
        for (name, component) in [
            ("unbreaking", "minecraft:item_damage"),
            ("thorns", "minecraft:post_attack"),
            ("frost_walker", "minecraft:location_changed"),
            ("looting", "minecraft:equipment_drops"),
            ("bane_of_arthropods", "minecraft:post_attack"),
            ("soul_speed", "minecraft:location_changed"),
        ] {
            let first = velors_effect_entry(name, component)
                .expect("registered effect entry");
            let second = velors_effect_entry(name, component)
                .expect("registered effect entry");
            assert!(
                std::ptr::eq(first, second),
                "{name}/{component} must borrow, not clone");
        }
        // Missing definitions still read None (log-once path
        // unchanged), never a fabricated entry.
        assert_eq!(
            velors_effect_entry(
                "no_such_enchant", "minecraft:damage"),
            None);
        assert_eq!(
            velors_effect_entry(
                "protection", "minecraft:no_such_component"),
            None);
    }

    #[test]
    fn borrowed_entry_magnitudes_unchanged() {
        // Every magnitude that funnels through the borrowed
        // entry keeps its exact pre-change value.
        assert!(
            (durability_consume_chance(3, false) - 0.25).abs()
                < 1e-6);
        assert!(
            (durability_consume_chance(3, true) - 0.7).abs()
                < 1e-6);
        assert_eq!(thorns_trigger(3, 0.0), Some(1));
        assert_eq!(thorns_trigger(1, 0.99), None);
        assert_eq!(frost_walker_radius(1), 3);
        assert_eq!(frost_walker_radius(2), 4);
        assert!(
            (looting_rare_chance(0.025, 3) - 0.055).abs()
                < 1e-6);
        assert_eq!(bane_slowness_ticks(5, "arthropod", 0.0), 20);
        assert_eq!(bane_slowness_ticks(5, "arthropod", 0.99), 30);
        assert!(soul_speed_durability(3, 0.039));
        assert!(!soul_speed_durability(3, 0.04));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_damage_boundary_sanitize {
    use super::*;

    #[test]
    fn corrupt_damage_inputs_never_heal_amplify_or_poison() {
        // Non-positive / NaN amount deals exactly 0, whatever
        // the armor state: no negative damage, no NaN health.
        for amount in [0.0, -1.0, -100.0, f64::NAN] {
            assert_eq!(
                damage_after_armor(amount, 20, 8.0, 16, 1), 0.0,
                "amount {amount}");
            assert_eq!(
                damage_after_armor(amount, 0, 0.0, 0, 0), 0.0,
                "amount {amount}");
        }
        // Ghost EPF / Resistance levels read as absent, so a
        // corrupt negative can never amplify a hit past raw.
        assert_eq!(damage_after_armor(10.0, 0, 0.0, -5, 0), 10.0);
        assert_eq!(damage_after_armor(10.0, 0, 0.0, 0, -3), 10.0);
        assert_eq!(
            damage_after_armor(10.0, 0, 0.0, i32::MIN, i32::MIN),
            10.0);
        // Non-finite / negative toughness reads as no
        // toughness, identical to the plain armor result.
        let plain = damage_after_armor(10.0, 20, 0.0, 0, 0);
        for toughness in
            [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -8.0]
        {
            assert_eq!(
                damage_after_armor(10.0, 20, toughness, 0, 0),
                plain, "toughness {toughness}");
        }
        // EPF past the vanilla cap stays capped at 20, and
        // Resistance V+ still nullifies, as before.
        assert_eq!(
            damage_after_armor(10.0, 0, 0.0, i32::MAX, 0),
            damage_after_armor(10.0, 0, 0.0, 20, 0));
        assert_eq!(damage_after_armor(10.0, 0, 0.0, 0, 5), 0.0);
    }

    #[test]
    fn sane_damage_math_unchanged() {
        // The pinned vanilla values from `armor_math_vanilla`.
        assert!(
            (damage_after_armor(10.0, 20, 8.0, 0, 0) - 3.0).abs()
                < 1e-5);
        assert!(
            (damage_after_armor(10.0, 0, 0.0, 16, 0) - 3.6).abs()
                < 1e-5);
        assert!(
            (damage_after_armor(10.0, 0, 0.0, 0, 1) - 8.0).abs()
                < 1e-5);
        assert_eq!(
            damage_after_armor(10.0, 99, 8.0, 0, 0),
            damage_after_armor(10.0, 20, 8.0, 0, 0));
        // The f32 twin inherits the same boundary.
        assert_eq!(
            damage_after_armor_velors(f32::NAN, 20, 8.0, 16, 1),
            0.0);
        assert_eq!(
            damage_after_armor_velors(10.0, 0, f32::NAN, -5, -3),
            10.0);
    }

    #[test]
    fn corrupt_knockback_never_poisons_velocity() {
        let from = [0.0, 64.0, 0.0];
        let target = [3.0, 64.0, 4.0];
        // Corrupt strength / resistance / positions fail
        // closed to no velocity instead of a NaN (or reversed,
        // or infinite) velocity integrated into position.
        for strength in [f64::NAN, f64::INFINITY, -0.4] {
            assert_eq!(
                knockback_velocity(from, target, strength, 0.0),
                [0.0; 3], "strength {strength}");
        }
        assert_eq!(
            knockback_velocity(from, target, 0.5, f64::NAN),
            [0.0; 3]);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                knockback_velocity(
                    [bad, 64.0, 0.0], target, 0.5, 0.0),
                [0.0; 3], "from {bad}");
            assert_eq!(
                knockback_velocity(
                    from, [3.0, 64.0, bad], 0.5, 0.0),
                [0.0; 3], "target {bad}");
        }
        // Sane inputs unchanged: direction, pop, resistance
        // clamp, and strength 0 still pops.
        assert_eq!(
            knockback_velocity(from, target, 0.5, 0.0),
            [0.3, 0.4, 0.4]);
        assert_eq!(
            knockback_velocity(from, target, 0.5, 1.0),
            [0.0; 3]);
        assert_eq!(
            knockback_velocity(from, target, 0.0, 0.0),
            [0.0, 0.4, 0.0]);
        assert_eq!(
            knockback_velocity(from, target, 0.5, -1.0),
            [0.3, 0.4, 0.4]);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_slowness_amplifier_overflow {
    use super::*;

    #[test]
    fn corrupt_max_amplifier_immobilises_never_speeds_up() {
        // Regression: `amplifier.max(0) + 1` overflowed at
        // i32::MAX -- panic in debug, and in release the
        // wrapped negative level read as a huge speed-up
        // factor instead of immobilising. The `+ 1` now
        // runs in f64.
        assert_eq!(slowness_speed_factor(i32::MAX), 0.0);
        assert_eq!(slowness_speed_factor(i32::MAX - 1), 0.0);
        let corrupt = BaneSlowness {
            amplifier: i32::MAX,
            ticks: 25,
        };
        assert_eq!(corrupt.speed_factor(), 0.0);
        // Sane amplifiers are unchanged, negative included.
        assert!((slowness_speed_factor(0) - 0.85).abs() < 1e-9);
        assert!((slowness_speed_factor(3) - 0.40).abs() < 1e-9);
        assert_eq!(slowness_speed_factor(6), 0.0);
        assert!((slowness_speed_factor(-4) - 0.85).abs() < 1e-9);
        assert!((slowness_speed_factor(i32::MIN) - 0.85).abs() < 1e-9);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_armor_stand_yaw_sanitize {
    use super::*;

    #[test]
    fn corrupt_yaw_never_places_a_nan_rotation() {
        // Regression: a NaN / infinite client yaw passed the
        // 22.5-degree snap and `rem_euclid` untouched, so the
        // placed armor stand stored a NaN rotation. It now
        // reads as 0, position unchanged.
        for yaw in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let (pos, placed) =
                armor_stand_placement([10, 64, 10], 1, yaw);
            assert_eq!(pos, [10.5, 65.0, 10.5], "yaw {yaw}");
            assert_eq!(placed, 0.0, "yaw {yaw}");
            assert!(!placed.is_sign_negative(), "yaw {yaw}");
        }
        // Sane yaws snap exactly as before, wrap included, and
        // a small negative yaw no longer stores -0.0.
        for (yaw, want) in [
            (100.0, 90.0),
            (359.0, 0.0),
            (-11.25, 337.5),
            (11.25, 22.5),
            (-10.0, 0.0),
            (0.0, 0.0),
        ] {
            let (_, placed) =
                armor_stand_placement([10, 64, 10], 1, yaw);
            assert_eq!(placed, want, "yaw {yaw}");
            assert!(!placed.is_sign_negative(), "yaw {yaw}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_provider_difficulty_overflow {
    use super::*;

    fn difficulty(
        min_cost: i32,
        max_cost_span: i32,
        special: f64,
        roll: f64,
    ) -> EnchantList {
        let mut rolls = vec![roll];
        rolls.extend_from_slice(&[0.5; 12]);
        enchant_from_provider(
            EnchantProvider::ByCostWithDifficulty {
                min_cost,
                max_cost_span,
                special,
            },
            "minecraft:diamond_sword",
            &["sharpness", "looting"],
            false,
            &rolls,
        )
    }

    fn at_cost(cost: i32) -> EnchantList {
        select_provider_enchants(
            "minecraft:diamond_sword",
            cost,
            &["sharpness", "looting"],
            false,
            &[0.5; 12],
        )
    }

    #[test]
    fn corrupt_difficulty_saturates_never_overflows() {
        // Regression: `special` infinite / huge saturated
        // the f64->i32 cast at i32::MAX and `min_cost +
        // extra` then overflowed (panic in debug, wrapped
        // negative top/cost in release). Roll 0 pins the
        // cost to min_cost, so the saturated top is the
        // only thing under test.
        for special in [f64::INFINITY, 1e30, f64::MAX] {
            assert_eq!(
                difficulty(5, 20, special, 0.0),
                at_cost(5),
                "special {special}");
            assert_eq!(
                difficulty(30, 20, special, 0.0),
                at_cost(30),
                "special {special}");
        }
        // Span at i32::MAX: top saturates at i32::MAX and
        // `span + 1` must not overflow either.
        assert_eq!(difficulty(0, i32::MAX, 1.0, 0.0), at_cost(0));
        // NaN / negative special and negative span read as
        // no span at all: cost is exactly min_cost at any
        // roll, as before.
        for (span, special) in [
            (20, f64::NAN),
            (20, -1.0),
            (20, f64::NEG_INFINITY),
            (-5, 1.0),
        ] {
            assert_eq!(
                difficulty(15, span, special, 0.99),
                at_cost(15),
                "span {span} special {special}");
        }
    }

    #[test]
    fn sane_difficulty_cost_unchanged() {
        // top = 5 + 1.0 * 20 = 25, span 20: roll 0.5 ->
        // 5 + trunc(0.5 * 21) = 15; roll 0.99 -> top 25;
        // fractional special truncates the extra first
        // (0.5 * 20 = 10, top 15, roll 0.99 -> 15).
        assert_eq!(difficulty(5, 20, 1.0, 0.5), at_cost(15));
        assert_eq!(difficulty(5, 20, 1.0, 0.99), at_cost(25));
        assert_eq!(difficulty(5, 20, 0.5, 0.99), at_cost(15));
        assert_eq!(difficulty(5, 20, 1.0, 0.0), at_cost(5));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_anvil_same_item_bonus_overflow {
    use super::*;

    #[test]
    fn extreme_max_durability_bonus_never_overflows() {
        // Regression: the same-item repair bonus was
        // `max_dur * 12 / 100`, which overflowed for a
        // corrupt max near i64::MAX -- panic in debug, a
        // wrapped negative bonus (less remaining durability
        // than either input) in release. Both inputs fully
        // damaged isolate the bonus: damage_after is
        // exactly max - floor(12% of max), priced at the
        // +2 repair work cost. The i128 form is the
        // independent expected value.
        let empty: EnchantList = Vec::new();
        for max_dur in [
            99,
            100,
            101,
            1561,
            i64::MAX / 12,
            i64::MAX / 12 + 1,
            i64::MAX,
        ] {
            let plan = anvil_station_plan(
                max_dur, &empty, max_dur,
                AnvilSecond::SameItem {
                    enchants: &empty,
                    damage: max_dur,
                },
                0, 0, None, None, false)
                .expect("repair bonus is an operation");
            let bonus = (i128::from(max_dur) * 12 / 100) as i64;
            assert_eq!(
                plan.damage_after, max_dur - bonus,
                "max_dur {max_dur}");
            assert_eq!(plan.level_cost, 2, "max_dur {max_dur}");
            assert_eq!(plan.consumed_second, 1);
            assert_eq!(plan.next_uses, 1);
            assert!(!plan.rename_only);
        }
        // Sane merge unchanged: remaining 561 + 561 + 187
        // (12% of 1561 floored) = 1309 -> damage 252.
        let plan = anvil_station_plan(
            1561, &empty, 1000,
            AnvilSecond::SameItem {
                enchants: &empty,
                damage: 1000,
            },
            0, 0, None, None, false).expect("same item");
        assert_eq!(plan.damage_after, 252);
        assert_eq!(plan.level_cost, 2);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_spawn_egg_place_alloc_free {
    use super::*;

    #[test]
    fn is_spawn_egg_matches_spawn_egg_entity_some_ness() {
        // The allocation-free boolean must agree with
        // `spawn_egg_entity(..).is_some()` on every spelling,
        // including the empty-entity and generic-egg edges.
        for name in [
            "minecraft:zombie_spawn_egg",
            "zombie_spawn_egg",
            "minecraft:zombie_pigman_spawn_egg",
            "other:creeper_spawn_egg",
            "minecraft:spawn_egg",
            "spawn_egg",
            "minecraft:_spawn_egg",
            "_spawn_egg",
            "minecraft:egg",
            "minecraft:apple",
            "",
            "minecraft:",
            "minecraft:zombie_spawn_egg_extra",
        ] {
            assert_eq!(
                is_spawn_egg(name),
                spawn_egg_entity(name).is_some(),
                "{name}");
        }
        assert!(is_spawn_egg("minecraft:zombie_spawn_egg"));
        assert!(!is_spawn_egg("minecraft:spawn_egg"));
        assert!(!is_spawn_egg("minecraft:_spawn_egg"));
    }

    #[test]
    fn entity_place_item_same_for_borrowed_and_owned_id() {
        // Borrowed path: caller already passed
        // `minecraft:{short}`. Owned path: bare, foreign
        // namespace, or a second colon -- all must hand
        // Velors the same `minecraft:{short}` string and
        // therefore answer identically.
        for (name, want) in [
            ("minecraft:oak_boat", Some("boat")),
            ("oak_boat", Some("boat")),
            ("other:oak_boat", Some("boat")),
            ("minecraft:other:oak_boat", Some("boat")),
            ("minecraft:oak_chest_boat", Some("chest_boat")),
            ("oak_chest_boat", Some("chest_boat")),
            ("minecraft:minecart", Some("minecart")),
            ("minecart", Some("minecart")),
            ("other:chest_minecart", Some("chest_minecart")),
            ("minecraft:furnace_minecart", None),
            ("furnace_minecart", None),
            ("minecraft:spawner_minecart", None),
            ("minecraft:apple", None),
            ("apple", None),
            ("minecraft:_boat", None),
            ("_boat", None),
            ("minecraft:", None),
            ("", None),
        ] {
            assert_eq!(
                entity_place_item(name).as_deref(), want, "{name}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_worn_factors_single_swim_eval {
    use super::*;

    #[test]
    fn multiplier_is_exact_quotient_of_reported_factor() {
        // `worn_enchant_factors` now derives the multiplier
        // from its already-computed swim factor instead of
        // calling `depth_strider_swim_multiplier`, which
        // re-evaluated the Velors attribute. Pin the exact
        // (bit-for-bit) equivalence at every level shape:
        // negative and over-max levels clamp inside the
        // factor helper, so the quotient must still match
        // the two-call form exactly, not approximately.
        for level in [
            i32::MIN, -5, -1, 0, 1, 2, 3, 4, 99, i32::MAX,
        ] {
            let factors = worn_enchant_factors(
                WornEnchantLevels {
                    depth_strider: level,
                    ..Default::default()
                },
                true,
            );
            assert_eq!(
                factors.depth_strider_swim_factor,
                depth_strider_swim_factor(level),
                "level {level}");
            assert_eq!(
                factors.depth_strider_swim_multiplier,
                factors.depth_strider_swim_factor
                    / DEPTH_STRIDER_BASE_FACTOR,
                "level {level}");
            assert_eq!(
                factors.depth_strider_swim_multiplier,
                depth_strider_swim_multiplier(level),
                "level {level}");
        }
        // Sane anchors unchanged: no enchant is a 1.0
        // multiplier, Depth Strider III reaches land speed.
        let none = worn_enchant_factors(
            WornEnchantLevels::default(), true);
        assert_eq!(none.depth_strider_swim_multiplier, 1.0);
        let maxed = worn_enchant_factors(
            WornEnchantLevels {
                depth_strider: 3,
                ..Default::default()
            },
            true,
        );
        assert!((maxed.depth_strider_swim_factor - 1.0).abs()
            < 1e-9);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_mending_pick_two_pass {
    use super::*;

    #[test]
    fn two_pass_pick_matches_collected_indices() {
        // `mending_pick` no longer collects the eligible
        // indices into a `Vec` per XP orb; it counts, then
        // takes the `picked`-th eligible entry. Pin the
        // ordinal-to-original-index mapping against the
        // collected-list form (built here in the test) over
        // mixed candidate shapes and boundary rolls, so the
        // allocation removal cannot shift which stack an
        // orb repairs.
        let shapes: &[&[(i32, bool)]] = &[
            &[(10, true)],
            &[(0, true), (5, false), (7, true), (9, true)],
            &[(3, true), (0, true), (4, true), (1, false),
              (6, true), (2, true)],
            &[(-5, true), (8, true), (8, false)],
            &[(1, true), (2, true), (3, true), (4, true),
              (5, true), (6, true)],
        ];
        for shape in shapes {
            let candidates: Vec<MendingCandidate> = shape
                .iter()
                .map(|&(damage, has_mending)| MendingCandidate {
                    damage,
                    has_mending,
                })
                .collect();
            let eligible: Vec<usize> = candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| c.has_mending && c.damage > 0)
                .map(|(index, _)| index)
                .collect();
            assert!(!eligible.is_empty());
            for roll in [
                -1.0, 0.0, 0.1, 0.25, 0.499_999, 0.5,
                0.75, 0.999_999, 1.0, 2.0,
                f64::NAN, f64::INFINITY, f64::NEG_INFINITY,
            ] {
                let picked = ((sanitize_roll(roll)
                    * eligible.len() as f64) as usize)
                    .min(eligible.len() - 1);
                let want_index = eligible[picked];
                let pick = mending_pick(&candidates, 3, roll)
                    .expect("eligible candidate");
                assert_eq!(pick.index, want_index,
                           "shape {shape:?} roll {roll}");
                // Repair arithmetic rides the same pick:
                // consumed + leftover is the whole orb.
                let (restored, consumed, to_levels) =
                    mending_repair(
                        candidates[want_index].damage, 3);
                assert_eq!(pick.restored, restored);
                assert_eq!(pick.xp_consumed, consumed);
                assert_eq!(pick.xp_to_levels, to_levels);
                assert_eq!(consumed + to_levels, 3);
            }
        }
        // No eligible candidate / no XP still refuse, so the
        // whole orb goes to levels exactly as before.
        let none_eligible = [
            MendingCandidate { damage: 0, has_mending: true },
            MendingCandidate { damage: 9, has_mending: false },
            MendingCandidate { damage: -1, has_mending: true },
        ];
        assert_eq!(mending_pick(&none_eligible, 10, 0.0), None);
        assert_eq!(mending_pick(&[], 10, 0.5), None);
        let one = [MendingCandidate {
            damage: 10,
            has_mending: true,
        }];
        assert_eq!(mending_pick(&one, 0, 0.0), None);
        assert_eq!(mending_pick(&one, -3, 0.0), None);
    }
}

/// One vanilla fishing catch. `enchant_levels` is set for
/// treasure gear/book (enchanted as if level 22..=30);
/// `remaining_permille` is set for damaged junk gear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FishingCatch {
    pub item: &'static str,
    pub category: &'static str,
    pub enchant_levels: Option<(i32, i32)>,
    pub damaged: bool,
}

fn fishing_pick<'a>(
    roll: f64,
    table: &[(&'a str, f64)],
) -> &'a str {
    let total: f64 = table.iter().map(|(_, w)| *w).sum();
    let mut at = roll.clamp(0.0, 0.999_999) * total;
    for (item, weight) in table {
        if at < *weight {
            return item;
        }
        at -= *weight;
    }
    table[table.len() - 1].0
}

/// Vanilla Bedrock fishing pools. Base category split is
/// fish 85 / junk 10 / treasure 5; Luck of the Sea shifts
/// junk (and a little fish) into treasure. Treasure needs
/// open water: without it the treasure weight is removed
/// and fish/junk renormalise, as in the loot table.
pub fn fishing_catch(
    category_roll: f64,
    item_roll: f64,
    luck_of_the_sea: i32,
    jungle: bool,
    open_water: bool,
) -> FishingCatch {
    let luck = luck_of_the_sea.clamp(0, 3) as usize;
    let fish_w = [85.0, 84.848, 84.694, 84.536][luck];
    let treasure_w = if open_water {
        [5.0, 7.071, 9.184, 11.340][luck]
    } else {
        0.0
    };
    let junk_w = 100.0 - fish_w
        - [5.0, 7.071, 9.184, 11.340][luck];
    let category = fishing_pick(category_roll, &[
        ("fish", fish_w),
        ("junk", junk_w),
        ("treasure", treasure_w),
    ]);
    match category {
        "treasure" => {
            // Bedrock: book 6/31, the other five 5/31 each.
            let item = fishing_pick(item_roll, &[
                ("minecraft:enchanted_book", 6.0),
                ("minecraft:bow", 5.0),
                ("minecraft:fishing_rod", 5.0),
                ("minecraft:name_tag", 5.0),
                ("minecraft:nautilus_shell", 5.0),
                ("minecraft:saddle", 5.0),
            ]);
            FishingCatch {
                item,
                category,
                enchant_levels: matches!(
                    item,
                    "minecraft:enchanted_book"
                        | "minecraft:bow"
                        | "minecraft:fishing_rod"
                ).then_some((22, 30)),
                damaged: false,
            }
        }
        "junk" => {
            let mut table: Vec<(&str, f64)> = vec![
                ("minecraft:lily_pad", 17.0),
                ("minecraft:leather", 10.0),
                ("minecraft:bone", 10.0),
                ("minecraft:potion", 10.0),
                ("minecraft:string", 5.0),
                ("minecraft:fishing_rod", 2.0),
                ("minecraft:bowl", 10.0),
                ("minecraft:stick", 5.0),
                ("minecraft:ink_sac", 1.0),
                ("minecraft:tripwire_hook", 10.0),
                ("minecraft:rotten_flesh", 10.0),
                ("minecraft:leather_boots", 10.0),
            ];
            if jungle {
                table.push(("minecraft:bamboo", 10.0));
                table.push(("minecraft:cocoa_beans", 10.0));
            }
            let item = fishing_pick(item_roll, &table);
            FishingCatch {
                item,
                category,
                enchant_levels: None,
                damaged: matches!(
                    item,
                    "minecraft:fishing_rod"
                        | "minecraft:leather_boots"
                ),
            }
        }
        _ => {
            let item = if jungle {
                fishing_pick(item_roll, &[
                    ("minecraft:cod", 52.0),
                    ("minecraft:salmon", 35.0),
                    ("minecraft:pufferfish", 11.0),
                    ("minecraft:tropical_fish", 2.0),
                ])
            } else {
                fishing_pick(item_roll, &[
                    ("minecraft:cod", 60.0),
                    ("minecraft:salmon", 25.0),
                    ("minecraft:pufferfish", 13.0),
                    ("minecraft:tropical_fish", 2.0),
                ])
            };
            FishingCatch {
                item,
                category: "fish",
                enchant_levels: None,
                damaged: false,
            }
        }
    }
}

/// Bite delay in ticks: vanilla 5..=30 seconds, each Lure
/// level removes 5 seconds from both ends.
pub fn fishing_bite_delay_ticks(
    roll_ticks: i64,
    lure: i32,
) -> u64 {
    let lure = lure.clamp(0, 3) as i64;
    let lo = (100 - 100 * lure).max(0);
    let hi = (600 - 100 * lure).max(lo);
    (roll_ticks - 100 * lure).clamp(lo, hi) as u64
}

#[cfg(test)]
mod fishing_vanilla_tests {
    use super::*;

    #[test]
    fn category_split_and_open_water_gate() {
        assert_eq!(fishing_catch(0.50, 0.0, 0, false, true).category, "fish");
        assert_eq!(fishing_catch(0.90, 0.0, 0, false, true).category, "junk");
        assert_eq!(fishing_catch(0.97, 0.0, 0, false, true).category, "treasure");
        // No open water: the same roll can never be treasure.
        for i in 0..100 {
            assert_ne!(
                fishing_catch(i as f64 / 100.0, 0.0, 3, false, false).category,
                "treasure"
            );
        }
        // Luck III treasure starts below the base 95% line.
        assert_eq!(fishing_catch(0.90, 0.0, 3, false, true).category, "treasure");
    }

    #[test]
    fn fish_and_treasure_pools() {
        assert_eq!(fishing_catch(0.0, 0.0, 0, false, true).item, "minecraft:cod");
        assert_eq!(fishing_catch(0.0, 0.99, 0, false, true).item, "minecraft:tropical_fish");
        let book = fishing_catch(0.99, 0.0, 0, false, true);
        assert_eq!(book.item, "minecraft:enchanted_book");
        assert_eq!(book.enchant_levels, Some((22, 30)));
        let saddle = fishing_catch(0.99, 0.99, 0, false, true);
        assert_eq!(saddle.item, "minecraft:saddle");
        assert_eq!(saddle.enchant_levels, None);
    }

    #[test]
    fn lure_shortens_both_ends() {
        assert_eq!(fishing_bite_delay_ticks(100, 0), 100);
        assert_eq!(fishing_bite_delay_ticks(600, 0), 600);
        assert_eq!(fishing_bite_delay_ticks(100, 3), 0);
        assert_eq!(fishing_bite_delay_ticks(600, 3), 300);
    }
}

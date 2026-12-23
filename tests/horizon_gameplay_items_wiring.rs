//! BH lane14 wiring-proof tests: gameplay / items call sites.
//!
//! Status these tests pin (2026-12-15, see PROVENANCE.md):
//! `crates/horizon-gameplay` + `crates/horizon-items` are vendored
//! verbatim, are root `[dependencies]`, and are re-exported from
//! `src/lib.rs` (`pub use horizon_gameplay; pub use horizon_items;`),
//! so this file calls the vendored code directly through
//! `pocketrust::horizon_gameplay` / `pocketrust::horizon_items` and
//! cross-checks the Bedrock call sites against it. Root deps now
//! also include `horizon-command`, `horizon-client-lib`
//! (`default-features = false`) and `mod_api`
//! (`horizon-mod-vocab`); `src/lib.rs` re-exports command/core/
//! gameplay/items/world/`mod_api` but NOT `horizon_client_lib`,
//! which the cfg-gated code in `entities.rs` names directly,
//! plus exactly one shim use in `gameplay.rs`
//! (`use horizon_client_lib::mobs::Species;` inside the vehicle
//! `can_ride_cart`) and exactly one fully-qualified
//! `horizon_client_lib::mobs::Species::Zombie` in `player.rs`
//! (inside `can_ride_cart_horizon`), both pinned by exact count
//! below -- not a blanket allowance for client-lib use.
//! The level bridge DOES exist now (`BedrockHorizonLevel` +
//! `horizon_level::{horizon_villager_social_tick,
//! horizon_mob_loot_tick}` in `entities.rs`, plus
//! `DirectVillagerGameplay` in `villager.rs`, with cfg-gated tick
//! entry points and a `#[cfg(not(...))]` Bedrock fallback), and
//! the gate is now ON by default: root `build.rs` emits
//! `cargo:rustc-cfg=bedrock_horizon_gameplay` (plus the
//! `rustc-check-cfg` declaration) for every build of the root
//! package -- lib, bin, tests and the Android cdylib, so
//! `scripts/*.sh` / the APK inherit it with no `RUSTFLAGS`.
//! `HORIZON_GAMEPLAY_WIRED` / `VILLAGER_GAMEPLAY_WIRED` are
//! therefore true in a default build. Opt-out for bisect /
//! fallback comparison only: `BH_NO_HORIZON_GAMEPLAY=1`.
//!
//! Honest scope -- cfg ON is not "all Horizon gameplay live".
//! Only gated systems with a live caller run. Today that is:
//! (a) the 200-tick villager social pass in `tick_mobs_impl`,
//! which calls `horizon_level::horizon_villager_social_tick`
//! (reputation / meet / farmer composter work / golem,
//! instantiating `DirectVillagerGameplay` exactly once,
//! pinned below) instead of the Bedrock fallback; and
//! (b) ground loot -- `server.rs` swapped to
//! `tick_mobs_with_items` / `tick_mobs_single_with_items` with
//! `&mut dim.items` (pinned by
//! `server_tick_mobs_with_items_swap_is_live` below), so
//! `mob_loot_pickup` -> `horizon_mob_loot_tick` runs on the
//! live server. That loot pass DOES instantiate
//! `DirectHorizonGameplay` (exactly once, pinned below) and
//! runs mob looting / villager pickups / reputation through
//! it, plus one direct `piglins::piglin_pickups(` call.
//! Still not live via the entities adapter: its pure
//! TNT/boat/minecart rules have no server caller through
//! `HorizonGameplayAdapter` (boat/cart rules reach the server
//! via the separate `player.rs` `*_horizon` methods below);
//! the Bedrock fallback adapters are what an opt-out
//! (`BH_NO_HORIZON_GAMEPLAY=1`) build runs.
//!
//! Proven two ways:
//! 1. Behaviour: vendored pure rules (boats / minecarts / primed
//!    TNT / mining / cooldown component / enchant level names)
//!    called directly and matched against the `entities` adapter
//!    fallback, `inventory::items` (food, shield, bundle, dig
//!    speed / break time; its `use_cooldown_ticks` feeds
//!    Bedrock prototype seconds (ender pearl/chorus 1s, goat
//!    horn 7s, wind charge 0.5s) into Horizon
//!    `horizon_items::cooldowns` resolution, asserted directly
//!    below -- shield 0, its 5-tick raise delay is separate) and
//!    `horizon_adapter` (id mapping,
//!    bundle, cooldowns, food, damage chain, shield, POI, modes,
//!    merchant cost, immunity, fall, mining modifiers/progress);
//!    `inventory::gameplay` horizon-world/core calls cross-checked
//!    against the adapter so call paths cannot drift.
//! 2. Source audit (`include_str!`, comment lines stripped): the
//!    direct `horizon_gameplay::*` call sites exist in
//!    `entities.rs` / `villager.rs` and, except exactly three
//!    inline-`#[cfg(bedrock_horizon_gameplay)]` calls in
//!    entities.rs before `DirectHorizonGameplay` (one
//!    `piglins::finish_admiring(` in the tick; exact counts
//!    pinned), every one
//!    sits at or after the cfg-gated `DirectHorizonGameplay` /
//!    `DirectVillagerGameplay` structs (the tick entry points
//!    before them call `horizon_level::*` under their own cfg);
//!    their vendored targets exist. `player.rs` now also calls
//!    `horizon_gameplay::*` directly: exactly 5 code references
//!    (boats `clamp_rider_yaw`, minecarts `cart_seat` /
//!    `cart_push_from` / `cart_is_destroyed` / `can_ride_cart`,
//!    in the ungated `*_horizon` rider methods, beside the older
//!    adapter-generic methods). `server.rs` calls 4 of those 5
//!    (`can_ride_cart_horizon`, `minecart_push_horizon`,
//!    `clamp_boat_rider_yaw_horizon`,
//!    `minecart_seat_position_horizon`); `vehicle_hit_destroys_horizon`
//!    has NO server caller yet (0, pinned) -- compiled/tested in
//!    `player.rs` only, not live behaviour.
//!    live `horizon_items::` / `horizon_adapter::` /
//!    `horizon_world::` / `horizon_core::` call sites exist in
//!    items / gameplay / containers / crafting / inventory /
//!    entities / player / horizon_adapter; `server.rs` really
//!    calls `inventory::gameplay::*` + `inventory::items::*` and
//!    the `tick_mobs_with_items` / `tick_mobs_single_with_items`
//!    swap with `&mut dim.items` that makes loot live; root
//!    Cargo.toml depends on horizon-core/world/gameplay/items/
//!    command/client-lib + `mod_api`. `gameplay::can_ride_cart`
//!    is now the direct `minecarts::can_ride_cart(Species, ..)`
//!    call (Bedrock short name mapped to `Species`); its single
//!    `horizon_client_lib` shim use is pinned by exact count.
//!    Food `eat_ticks` in `items.rs` is a local Bedrock table
//!    value (32 normal / 16 dried kelp), NOT a
//!    `horizon_world::consumable::consume_ticks` call -- that
//!    call has 0 occurrences in `items.rs`, pinned below. The
//!    old durability/enchant inject-and-read-back wrappers are
//!    gone as tautologies: `inventory.rs` proper names
//!    `horizon_items::` exactly 3 times, all equipment-slot
//!    ordinals/names (`equipment::{ARMOR, OFFHAND}`,
//!    `equipment::{CHEST, HEAD, OFFHAND}`,
//!    `equipment::SLOT_NAMES`; pinned exactly below), not
//!    durability -- its `max_durability` is still a local
//!    Bedrock table; `gameplay`/`items` are `#[path]` submodules
//!    pinned via their own files), and `crafting.rs` names no
//!    `horizon_items::durability::stack_max_damage(` /
//!    `crate::horizon_adapter::short_name(` (it imports the owner
//!    `crate::inventory::gameplay::short_name`;
//!    its real Horizon call is the bundle `from_items`).
//!    `gameplay.rs` damage now calls
//!    `horizon_world::damage_reduction::{after_armor,after_magic}`
//!    (not `combat_rules::after_*`; `combat_rules::ArmorWorld`
//!    is the trait it implements).
//!
//! The cfg gate became default via `build.rs` (2026-12-15); the
//! old pinned-gate assertion was flipped, not deleted:
//! `direct_gameplay_cfg_on_by_default` now asserts WIRED true
//! (via the `BH_HORIZON_GAMEPLAY_CFG` marker `build.rs` emits,
//! so an intentional `BH_NO_HORIZON_GAMEPLAY=1` opt-out build
//! asserts the consistent off state instead of a false red),
//! and `build_rs_turns_horizon_gameplay_on_by_default` audits
//! `build.rs` / `Cargo.toml` / `scripts/*.sh` so the default
//! cannot silently regress to opt-in. If the cfg is ever
//! removed entirely, flip these pins to assert the ungated
//! direct path instead of deleting the proof.

use pocketrust::entities::{
    horizon_damage_after_reduction, horizon_entity_loot_table_id,
    horizon_mob_id, horizon_villager_poi, BedrockGameplayAdapter,
    HorizonGameplayAdapter, HORIZON_GAMEPLAY_WIRED,
};
use pocketrust::horizon_adapter as adapter;
use pocketrust::horizon_core::equipment_slot::EquipmentSlot;
use pocketrust::horizon_core::game_mode::GameMode;
use pocketrust::horizon_world::poi::PoiType;
use pocketrust::horizon_core::geometry::Vec3;
use pocketrust::horizon_gameplay::{boats, minecarts, tnt};
use pocketrust::horizon_items::{cooldowns as item_cooldowns, enchant, mining};
use pocketrust::inventory::{gameplay, items};
use pocketrust::player::{
    horizon_fall_step, horizon_shield_blocked_damage, vehicle_kind,
    VehicleKind,
};
use pocketrust::villager::{
    BedrockVillagerAdapter, VillagerGameplayAdapter,
    VILLAGER_GAMEPLAY_WIRED,
};

// ---------------------------------------------------------------------------
// 1a. Gameplay adapter boundary (entities): fallback behaviour
// ---------------------------------------------------------------------------

/// What root `build.rs` decided for this build: "on" unless the
/// builder explicitly opted out with `BH_NO_HORIZON_GAMEPLAY=1`.
/// Emitted as `cargo:rustc-env` alongside the cfg itself, so the
/// pin below can assert WIRED-true-by-default without turning an
/// intentional opt-out (bisect) build red for the wrong reason.
const HORIZON_GAMEPLAY_CFG: &str = env!("BH_HORIZON_GAMEPLAY_CFG");

#[test]
fn direct_gameplay_cfg_on_by_default() {
    // Root deps (incl. horizon-client-lib) + re-exports are live
    // (proven below by calling the vendored crates), the level
    // bridge exists (pinned in the source audit), and build.rs
    // now sets the cfg by default -- so in a default build both
    // WIRED flags are true and the gated direct paths compile
    // in. The marker check keeps this honest in both modes:
    // default => marker "on" + WIRED true; opt-out build =>
    // marker "off" + WIRED false (fallback adapters). A build
    // where marker and flags disagree means build.rs and the
    // cfg sites drifted apart.
    assert!(
        matches!(HORIZON_GAMEPLAY_CFG, "on" | "off"),
        "build.rs marker BH_HORIZON_GAMEPLAY_CFG=\
         {HORIZON_GAMEPLAY_CFG:?}, want \"on\" (default) or \
         \"off\" (BH_NO_HORIZON_GAMEPLAY=1 opt-out)"
    );
    let cfg_on = HORIZON_GAMEPLAY_CFG == "on";
    assert_eq!(
        HORIZON_GAMEPLAY_WIRED, cfg_on,
        "HORIZON_GAMEPLAY_WIRED must be true in the default \
         build (build.rs emits the cfg; opt out only via \
         BH_NO_HORIZON_GAMEPLAY=1)"
    );
    assert_eq!(
        VILLAGER_GAMEPLAY_WIRED, cfg_on,
        "VILLAGER_GAMEPLAY_WIRED must be true in the default \
         build (build.rs emits the cfg; opt out only via \
         BH_NO_HORIZON_GAMEPLAY=1)"
    );
    // Honest scope: WIRED true means the gated code compiles
    // in, not that every gated system runs. The live direct
    // systems are the tick_mobs villager social pass
    // (instantiates DirectVillagerGameplay) and ground loot
    // via the server tick_mobs_with_items swap (loot pass
    // instantiates DirectHorizonGameplay), both pinned by
    // exact count below. The Bedrock fallback adapters are
    // the opt-out path. See the file header.
    assert!(!BedrockGameplayAdapter.is_direct_horizon());
    assert!(!BedrockVillagerAdapter.is_direct_horizon());
}

#[test]
fn vendored_gameplay_pure_rules_called_directly_match_fallback() {
    // Direct horizon_gameplay calls through the lib re-export.
    let a = BedrockGameplayAdapter;
    for item in [
        "minecraft:oak_boat",
        "minecraft:oak_chest_boat",
        "minecraft:bamboo_raft",
        "minecraft:bamboo_chest_raft",
        "minecraft:boat",
        "minecraft:apple",
    ] {
        assert_eq!(
            boats::any_boat_wood(item),
            a.boat_wood(item),
            "boat wood for {item}"
        );
    }
    // Bare `chest_boat`/`chest_raft` are the one deliberate
    // divergence, not a match: Bedrock carries the wood in
    // aux/meta, so the fallback (and the adapter, whose wood
    // whitelist shields callers) refuse to guess and answer
    // `None` -- pinned again in `gameplay_adapter_boat_rules`
    // below. The vendored Horizon suffix strip has no such
    // guard: `chest_boat` loses `_boat` and reports a bogus
    // wood `"chest"` with chest=false, so the raw vendored
    // call must never be fed a bare Bedrock id directly.
    for item in ["minecraft:chest_boat", "minecraft:chest_raft"] {
        assert_eq!(
            boats::any_boat_wood(item),
            Some(("chest", false)),
            "vendored quirk for {item}"
        );
        assert_eq!(a.boat_wood(item), None, "fallback for {item}");
        assert_eq!(adapter::boat_wood(item), None, "adapter for {item}");
    }
    assert_eq!((boats::WIDTH, boats::HEIGHT), a.boat_size());
    // Vendored sizes are f32-as-f64, fallback literals are f64:
    // same vanilla values, not bit-identical.
    assert!((minecarts::WIDTH - a.minecart_size().0).abs() < 1e-6);
    assert!((minecarts::HEIGHT - a.minecart_size().1).abs() < 1e-6);
    assert_eq!(tnt::PrimedTnt::SIZE, 0.98_f32 as f64);

    let mut direct_yaw = 120.0f32;
    let mut fallback_yaw = 120.0f32;
    boats::clamp_rider_yaw(&mut direct_yaw, 0.0);
    a.clamp_boat_rider_yaw(&mut fallback_yaw, 0.0);
    assert!((direct_yaw - fallback_yaw).abs() < 1e-4);
    assert!((direct_yaw - 105.0).abs() < 1e-4);

    assert_eq!(
        minecarts::cart_push_from(
            Vec3::new(1.0, 64.0, 0.0),
            Vec3::new(0.0, 64.0, 0.0)
        ),
        a.cart_push_from([1.0, 64.0, 0.0], [0.0, 64.0, 0.0])
    );
    assert_eq!(
        minecarts::cart_push_from(
            Vec3::new(0.0, 64.0, 0.0),
            Vec3::new(0.0, 64.0, 0.0)
        ),
        None
    );
    let seat = minecarts::cart_seat(Vec3::new(1.0, 64.0, 2.0), 0.35);
    assert_eq!([seat.x, seat.y, seat.z], a.cart_seat([1.0, 64.0, 2.0], 0.35));
    for (creative, damage, ignites) in
        [(false, 41.0, false), (false, 40.0, false), (true, 0.0, false)]
    {
        assert_eq!(
            minecarts::cart_is_destroyed(creative, damage, ignites),
            a.cart_is_destroyed(creative, damage, ignites)
        );
    }
    assert_eq!(
        minecarts::tnt_ignites_by_collision(true, 0.01),
        a.tnt_cart_ignites_by_collision(true, 0.01)
    );
    assert_eq!(minecarts::furnace_fuel_after(0), a.furnace_cart_fuel_after(0));
    assert_eq!(
        minecarts::furnace_fuel_after(32000),
        a.furnace_cart_fuel_after(32000)
    );
}

#[test]
fn vendored_items_mining_cooldown_enchant_called_directly() {
    // Direct horizon_items calls through the lib re-export.
    let modifiers = mining::DestroySpeedModifiers {
        mining_efficiency: 0.0,
        haste: 1.0,
        mining_fatigue: 1.0,
        block_break_speed: 1.0,
        submerged_mining_speed: None,
        on_ground: true,
    };
    assert_eq!(mining::destroy_speed(6.0, &modifiers), 6.0);
    assert_eq!(mining::destroy_progress(1.5, true, 6.0), 6.0 / 1.5 / 30.0);
    assert_eq!(mining::destroy_progress(-1.0, true, 6.0), 0.0);

    // Adapter mining path is the same vendored arithmetic.
    let adapter_modifiers = adapter::destroy_speed_modifiers(0, None, None, true, false);
    assert_eq!(
        adapter::mining_progress(6.0, &adapter_modifiers, 1.5, true),
        mining::destroy_progress(
            1.5,
            true,
            mining::destroy_speed(6.0, &modifiers)
        )
    );
    assert_eq!(
        adapter::mining_ticks(6.0, &adapter_modifiers, 1.5, true),
        Some(8) // ceil(1 / (6/1.5/30)) = ceil(7.5)
    );
    assert_eq!(
        adapter::mining_ticks(6.0, &adapter_modifiers, -1.0, true),
        None
    );
    // Efficiency V modifier is level^2+1 = 26, haste I is x1.2.
    let boosted = adapter::destroy_speed_modifiers(5, Some(0), None, true, false);
    assert_eq!(boosted.mining_efficiency, 26.0);
    assert!((boosted.haste - 1.2).abs() < 1e-6);

    // items::dig_speed / break_time_seconds ride the same calls.
    let ctx = items::MiningContext::default();
    assert!((items::dig_speed(6.0, true, &ctx) - 6.0).abs() < 1e-6);
    assert!((items::break_time_seconds(1.5, 6.0, true) - 0.375).abs() < 1e-6);
    assert_eq!(items::break_time_seconds(0.0, 6.0, true), 0.0);
    // Bedrock wrapper treats non-positive hardness as instant;
    // the vendored progress call itself is 0 for -1 (above).
    assert_eq!(items::break_time_seconds(-1.0, 6.0, true), 0.0);

    // Cooldowns, honestly split: the vendored UseCooldown
    // component is called directly here, and
    // items::use_cooldown_ticks now resolves through Horizon
    // `horizon_items::cooldowns::component` +
    // `UseCooldown::ticks` over Bedrock prototype seconds
    // (ender pearl/chorus 1s, goat horn 7s, wind charge 0.5s;
    // exact source count pinned in the audit below; cooldown
    // *state* is still the adapter's BedrockCooldowns, pinned
    // in adapter_cooldowns_keyed_by_horizon_id). Shield is 0:
    // its 0.25 s / 5-tick raise delay
    // (shield_rules().delay_ticks()) is separate from a use
    // cooldown, and axe-disable is shield_disable_ticks.
    let cooldown = item_cooldowns::UseCooldown { seconds: 1.0, group: None };
    assert_eq!(cooldown.ticks(), 20);
    assert_eq!(items::use_cooldown_ticks("minecraft:ender_pearl"), 20);
    assert_eq!(items::use_cooldown_ticks("minecraft:goat_horn"), 140);
    assert_eq!(items::use_cooldown_ticks("minecraft:wind_charge"), 10);
    assert_eq!(items::use_cooldown_ticks("minecraft:shield"), 0);
    assert_eq!(adapter::shield_rules().delay_ticks(), 5);
    assert_eq!(items::use_cooldown_ticks("minecraft:apple"), 0);

    // Enchant level names: vendored table via adapter.
    assert_eq!(enchant::level_name(1), "I");
    assert_eq!(enchant::level_name(5), "V");
    assert_eq!(adapter::enchant_level_name(5), enchant::level_name(5));
}

#[test]
fn gameplay_adapter_boat_rules() {
    let a = BedrockGameplayAdapter;
    assert_eq!(a.boat_wood("minecraft:oak_boat"), Some(("oak", false)));
    assert_eq!(
        a.boat_wood("minecraft:oak_chest_boat"),
        Some(("oak", true))
    );
    assert_eq!(
        a.boat_wood("minecraft:bamboo_raft"),
        Some(("bamboo", false))
    );
    assert_eq!(
        a.boat_wood("minecraft:bamboo_chest_raft"),
        Some(("bamboo", true))
    );
    // Aux-dependent bare Bedrock ids are not guessed.
    assert_eq!(a.boat_wood("minecraft:boat"), None);
    assert_eq!(a.boat_wood("minecraft:chest_boat"), None);
    assert_eq!(a.boat_wood("minecraft:apple"), None);
    assert_eq!(a.boat_size(), (1.375, 0.5625));

    // Rider yaw clamps to +/-105 degrees of the boat heading.
    let mut yaw = 120.0f32;
    a.clamp_boat_rider_yaw(&mut yaw, 0.0);
    assert!((yaw - 105.0).abs() < 1e-4, "yaw {yaw}");
    let mut yaw = -120.0f32;
    a.clamp_boat_rider_yaw(&mut yaw, 0.0);
    assert!((yaw + 105.0).abs() < 1e-4, "yaw {yaw}");
    let mut yaw = 30.0f32;
    a.clamp_boat_rider_yaw(&mut yaw, 0.0);
    assert!((yaw - 30.0).abs() < 1e-4, "yaw {yaw}");
}

#[test]
fn gameplay_adapter_minecart_and_tnt_rules() {
    let a = BedrockGameplayAdapter;
    assert_eq!(a.minecart_size(), (0.98, 0.7));
    assert_eq!(a.cart_push_from([0.0, 64.0, 0.0], [0.0, 64.0, 0.0]), None);
    let (px, pz) = a
        .cart_push_from([1.0, 64.0, 0.0], [0.0, 64.0, 0.0])
        .expect("offset entity pushes the cart");
    assert!(px > 0.0 && pz == 0.0, "push ({px}, {pz})");
    assert_eq!(a.cart_seat([1.0, 64.0, 2.0], 0.35), [1.0, 64.35, 2.0]);
    assert!(a.cart_is_destroyed(false, 41.0, false));
    assert!(!a.cart_is_destroyed(false, 40.0, false));
    assert!(a.cart_is_destroyed(true, 0.0, false));
    assert!(a.cart_is_destroyed(false, 0.0, true));
    assert!(a.tnt_cart_ignites_by_collision(true, 0.01));
    assert!(!a.tnt_cart_ignites_by_collision(true, 0.001));
    assert!(!a.tnt_cart_ignites_by_collision(false, 1.0));
    assert_eq!(a.furnace_cart_fuel_after(0), Some(3600));
    assert_eq!(a.furnace_cart_fuel_after(32000), None);
    assert!(!a.can_ride_cart("warden", 0));
    assert!(!a.can_ride_cart("wither", 0));
    assert!(a.can_ride_cart("zombie", 0));
    assert!(!a.can_ride_cart("zombie", 5));

    assert_eq!(a.tnt_fuse_ticks(), 80);
    assert_eq!(a.tnt_power(), 4.0);
    let (min, max) = a.tnt_bounds([0.5, 64.0, 0.5]);
    assert!((max[0] - min[0] - 0.98).abs() < 1e-6);
    assert!((max[1] - min[1] - 0.98).abs() < 1e-6);
    assert_eq!(min[1], 64.0);
}

#[test]
fn gameplay_adapter_stateful_villager_surface_on_empty_state() {
    // The stateful half of the boundary (villagers / mob looting)
    // must be callable through the trait today; on empty Bedrock
    // state it is a no-op / None, never a panic. The direct
    // horizon_gameplay versions need the level bridge (see header).
    let mut a = BedrockGameplayAdapter;
    a.villager_reputation_tick(&mut []);
    a.villager_pickups(&mut [], &mut []);
    assert_eq!(a.villager_meet(&mut [], 1, 2), 0);
    a.villager_golem_check(&mut [], 1, 3);
    assert!(!a.villager_kick_out_of_bed(&mut [], [0, 64, 0]));
    assert_eq!(a.villager_reputation(&[], 1, 2), None);
}

#[test]
fn entities_horizon_world_direct_helpers() {
    assert_eq!(
        horizon_mob_id("zombie_pigman").as_deref(),
        Some("minecraft:zombified_piglin")
    );
    assert_eq!(
        horizon_mob_id("evocation_illager").as_deref(),
        Some("minecraft:evoker")
    );
    assert_eq!(
        horizon_entity_loot_table_id("zombie").as_deref(),
        Some("minecraft:entities/zombie")
    );
    assert!(horizon_villager_poi("minecraft:composter", false).is_some());
    assert!(horizon_villager_poi("minecraft:stone", false).is_none());
    // No armor/effects: the Horizon chain is the identity.
    assert_eq!(horizon_damage_after_reduction(10.0, 0, 0.0, 0.0, 0), 10.0);
    assert!(horizon_damage_after_reduction(10.0, 20, 8.0, 0.0, 0) < 10.0);
}

// ---------------------------------------------------------------------------
// 1b. Player-side call sites
// ---------------------------------------------------------------------------

#[test]
fn player_vehicle_kind_and_horizon_helpers() {
    assert_eq!(vehicle_kind("boat"), Some(VehicleKind::Boat { chest: false }));
    assert_eq!(
        vehicle_kind("minecraft:chest_boat"),
        Some(VehicleKind::Boat { chest: true })
    );
    assert_eq!(
        vehicle_kind("oak_boat"),
        Some(VehicleKind::Boat { chest: false })
    );
    assert_eq!(
        vehicle_kind("oak_chest_boat"),
        Some(VehicleKind::Boat { chest: true })
    );
    assert_eq!(
        vehicle_kind("minecart"),
        Some(VehicleKind::Minecart { tnt: false })
    );
    assert_eq!(
        vehicle_kind("tnt_minecart"),
        Some(VehicleKind::Minecart { tnt: true })
    );
    assert_eq!(vehicle_kind("horse"), None);
    assert_eq!(vehicle_kind("villager"), None);

    // Shield helper is the adapter's Horizon BlockingRules resolve.
    assert_eq!(horizon_shield_blocked_damage(10.0, 0.0), 10.0);
    assert_eq!(horizon_shield_blocked_damage(10.0, 180.0), 0.0);
    assert_eq!(
        horizon_shield_blocked_damage(10.0, 0.0),
        adapter::shield_blocked_damage(10.0, 0.0)
    );

    // Fall tracker accumulates while falling, reports on landing.
    let mut tracker = adapter::FallTracker::default();
    assert_eq!(horizon_fall_step(&mut tracker, -1.0, false, false), None);
    assert_eq!(horizon_fall_step(&mut tracker, -2.0, false, false), None);
    let landed = horizon_fall_step(&mut tracker, -0.5, true, false);
    assert!(landed.is_some_and(|d| d >= 3.0), "landed {landed:?}");
}

// ---------------------------------------------------------------------------
// 1c. horizon_adapter: direct horizon-core / horizon-world calls
// ---------------------------------------------------------------------------

#[test]
fn adapter_item_and_mob_id_mapping() {
    assert_eq!(
        adapter::bedrock_item_to_horizon("minecraft:apple")
            .unwrap()
            .to_string(),
        "minecraft:apple"
    );
    assert_eq!(
        adapter::bedrock_item_to_horizon("minecraft:grass_path")
            .unwrap()
            .path(),
        "dirt_path"
    );
    assert_eq!(
        adapter::bedrock_item_to_horizon("tallgrass").unwrap().path(),
        "short_grass"
    );
    assert_eq!(
        adapter::bedrock_item_to_horizon("minecraft:oak_double_slab")
            .unwrap()
            .path(),
        "oak_slab"
    );
    // Aux-dependent legacy ids are not guessed.
    assert!(adapter::bedrock_item_to_horizon("minecraft:dye").is_none());
    assert!(adapter::bedrock_item_to_horizon("minecraft:bed").is_none());
    assert!(adapter::bedrock_item_to_horizon("minecraft:boat").is_none());
    // Round trip for renamed ids.
    let id = adapter::bedrock_item_to_horizon("minecraft:grass_path").unwrap();
    assert_eq!(adapter::horizon_item_to_bedrock(&id), "minecraft:grass_path");

    assert_eq!(
        adapter::bedrock_mob_to_horizon("zombie_pigman").unwrap().path(),
        "zombified_piglin"
    );
    let id = adapter::bedrock_mob_to_horizon("xp_orb").unwrap();
    assert_eq!(adapter::horizon_mob_to_bedrock(&id), "xp_orb");
    assert_eq!(
        adapter::horizon_entity_loot_table("zombie").as_deref(),
        Some("minecraft:entities/zombie")
    );
    assert_eq!(
        adapter::horizon_block_loot_table("minecraft:grass_path").as_deref(),
        Some("minecraft:blocks/dirt_path")
    );
}

#[test]
fn adapter_cooldowns_keyed_by_horizon_id() {
    let mut cooldowns = adapter::BedrockCooldowns::new();
    cooldowns.add("minecraft:ender_pearl", 20);
    assert!(cooldowns.is_on_cooldown("ender_pearl"));
    for _ in 0..20 {
        cooldowns.tick();
    }
    assert!(!cooldowns.is_on_cooldown("minecraft:ender_pearl"));

    // Renamed ids share one cooldown group via the Horizon id,
    // whichever edition's spelling is passed: added under the
    // Bedrock name, seen under the Horizon name, and vice versa.
    let mut cooldowns = adapter::BedrockCooldowns::new();
    cooldowns.add("minecraft:zombie_pigman_spawn_egg", 20);
    assert!(cooldowns.is_on_cooldown("minecraft:zombified_piglin_spawn_egg"));
    let mut cooldowns = adapter::BedrockCooldowns::new();
    cooldowns.add("minecraft:zombified_piglin_spawn_egg", 20);
    assert!(cooldowns.is_on_cooldown("minecraft:zombie_pigman_spawn_egg"));
    // Aux-dependent ids have no Horizon id and never cool down,
    // and the Horizon-spelling path invents no group for
    // unregistered or foreign-namespace ids.
    cooldowns.add("minecraft:dye", 20);
    cooldowns.add("minecraft:does_not_exist", 20);
    cooldowns.add("custom:zombified_piglin_spawn_egg", 20);
    assert!(!cooldowns.is_on_cooldown("minecraft:dye"));
    let mut ended = Vec::new();
    for _ in 0..20 {
        ended.extend(cooldowns.tick());
    }
    assert_eq!(ended, vec!["minecraft:zombified_piglin_spawn_egg".to_string()]);
}

#[test]
fn adapter_food_damage_shield_and_trade() {
    let mut food = adapter::BedrockFood::default();
    food.data.food = 10;
    food.data.saturation = 0.0;
    assert!(food.can_eat(false, false));
    food.eat(8.0, 12.8); // steak
    assert_eq!(food.data.food, 18);
    assert!((food.data.saturation - 12.8).abs() < 1e-6);
    food.eat(8.0, 12.8);
    assert_eq!(food.data.food, 20);
    assert!(!food.can_eat(false, false));
    assert!(food.can_eat(true, false));
    assert_eq!(adapter::consume_ticks(1.6), 32);
    assert_eq!(adapter::consume_ticks(0.8), 16);

    // 10 dmg, 20 armor, 8 toughness -> 3.0 (vanilla arithmetic).
    let inputs = adapter::DamageInputs {
        armor_points: 20,
        toughness: 8.0,
        ..Default::default()
    };
    assert!((adapter::damage_after_reduction(10.0, inputs) - 3.0).abs() < 1e-6);
    let inputs = adapter::DamageInputs {
        resistance_level: 5,
        ..Default::default()
    };
    assert_eq!(adapter::damage_after_reduction(10.0, inputs), 0.0);
    assert_eq!(
        adapter::damage_after_reduction(0.0, adapter::DamageInputs::default()),
        0.0
    );

    let rules = adapter::shield_rules();
    assert_eq!(rules.delay_ticks(), 5);
    assert_eq!(rules.disable_ticks(5.0), 100);
    assert_eq!(adapter::shield_blocked_damage(10.0, 0.0), 10.0);
    assert_eq!(adapter::shield_blocked_damage(10.0, 180.0), 0.0);

    assert_eq!(adapter::modified_cost_count(10, 3, 0.2, 0), 16);
    assert_eq!(adapter::modified_cost_count(10, -3, 0.2, 0), 10);
    assert_eq!(adapter::modified_cost_count(1, 0, 0.05, -5), 1);
}

#[test]
fn adapter_poi_modes_slots_and_immunity() {
    assert_eq!(
        adapter::horizon_poi_for_block("minecraft:blast_furnace", false),
        Some(PoiType::Armorer)
    );
    assert_eq!(
        adapter::horizon_poi_for_block("minecraft:portal", false),
        Some(PoiType::NetherPortal)
    );
    assert_eq!(adapter::horizon_poi_for_block("minecraft:bed", false), None);
    assert_eq!(
        adapter::horizon_poi_for_block("minecraft:bed", true),
        Some(PoiType::Home)
    );
    assert_eq!(adapter::horizon_poi_for_block("minecraft:stone", false), None);

    assert_eq!(adapter::horizon_game_mode(0), Some(GameMode::Survival));
    assert_eq!(adapter::horizon_game_mode(1), Some(GameMode::Creative));
    assert_eq!(adapter::horizon_game_mode(99), None);
    assert_eq!(adapter::bedrock_game_mode(GameMode::Creative), 1);
    assert!(adapter::horizon_difficulty(3).is_some());
    assert!(adapter::horizon_difficulty(99).is_none());

    assert_eq!(
        adapter::horizon_equipment_slot("chest"),
        Some(EquipmentSlot::Chest)
    );
    assert_eq!(adapter::horizon_equipment_slot("nope"), None);
    assert_eq!(
        adapter::bedrock_equipment_slot_name(EquipmentSlot::MainHand),
        "mainhand"
    );

    let mut inputs = adapter::ImmunityInputs::default();
    assert!(!adapter::player_damage_immune(&mut inputs));
    inputs.is_fall = true;
    inputs.fall_damage_rule = false;
    assert!(adapter::player_damage_immune(&mut inputs));
}

// ---------------------------------------------------------------------------
// 1d. inventory::items / inventory::gameplay direct Horizon calls,
//     cross-checked against the adapter path
// ---------------------------------------------------------------------------

#[test]
fn items_food_gate_and_application_match_adapter() {
    let steak = items::food_def("minecraft:cooked_beef").expect("steak def");
    assert_eq!(steak.hunger, 8.0);
    // eat_ticks is a LOCAL Bedrock table value in items.rs
    // (32 normal / 16 dried kelp), not sourced from
    // horizon_world::consumable::consume_ticks (0 occurrences
    // there, pinned in the source audit). The adapter helper
    // happens to agree numerically; that is a cross-check of
    // the values, not proof items.rs calls it.
    assert_eq!(steak.eat_ticks, 32);
    assert_eq!(steak.eat_ticks, adapter::consume_ticks(1.6));
    let kelp = items::food_def("minecraft:dried_kelp").expect("kelp def");
    assert_eq!(kelp.eat_ticks, 16);
    assert_eq!(kelp.eat_ticks, adapter::consume_ticks(0.8));
    assert!(items::food_def("minecraft:stone").is_none());

    assert!(items::can_eat("minecraft:cooked_beef", 10.0, 0));
    assert!(!items::can_eat("minecraft:cooked_beef", 20.0, 0));
    assert!(items::can_eat("minecraft:golden_apple", 20.0, 0));
    assert!(!items::can_eat("minecraft:cooked_beef", 10.0, 3));
    assert!(!items::can_eat("minecraft:stone", 10.0, 0));

    // items::apply_food (horizon_world FoodData) == adapter eat.
    let (hunger, saturation) = items::apply_food(10.0, 0.0, &steak);
    let mut food = adapter::BedrockFood::default();
    food.data.food = 10;
    food.data.saturation = 0.0;
    food.eat(steak.hunger, steak.saturation);
    assert_eq!(hunger, food.data.food as f32);
    assert!((saturation - food.data.saturation).abs() < 1e-6);
}

#[test]
fn items_shield_and_bundle_match_adapter() {
    assert!(items::shield_blocks(true, false));
    assert!(!items::shield_blocks(false, false));
    assert!(!items::shield_blocks(true, true));
    assert_eq!(items::SHIELD_DISABLE_TICKS, 100);
    assert_eq!(
        items::SHIELD_DISABLE_TICKS,
        i64::from(adapter::shield_rules().disable_ticks(5.0))
    );

    assert_eq!(items::bundle_weight_per_piece(64), 1);
    assert_eq!(items::bundle_weight_per_piece(16), 4);
    assert_eq!(items::bundle_weight_per_piece(1), 64);
    // Half-full bundle (32/64 weight) fits 32 more 64-stack pieces.
    assert_eq!(items::bundle_fits(32, "minecraft:apple", 64, 64), 32);
    assert_eq!(items::bundle_fits(64, "minecraft:apple", 64, 64), 0);
    assert_eq!(items::bundle_fits(0, "minecraft:shulker_box", 64, 4), 1);
}

#[test]
fn gameplay_damage_and_eat_gate_match_adapter() {
    // gameplay::damage_after_armor_horizon (horizon_world
    // damage_reduction::after_armor/after_magic) == adapter
    // chain (damage_reduction) == the
    // f64 Bedrock formula, to f32 precision.
    for (amount, armor, toughness, epf, resistance) in [
        (10.0f32, 20, 8.0f32, 0, 0),
        (10.0, 0, 0.0, 20, 0),
        (10.0, 0, 0.0, 0, 1),
        (20.0, 15, 4.0, 8, 1),
    ] {
        let horizon =
            gameplay::damage_after_armor_horizon(amount, armor, toughness, epf, resistance);
        let via_adapter = adapter::damage_after_reduction(
            f64::from(amount),
            adapter::DamageInputs {
                armor_points: armor,
                toughness: f64::from(toughness),
                epf: epf as f32,
                resistance_level: resistance,
                ..Default::default()
            },
        );
        assert!(
            (f64::from(horizon) - via_adapter).abs() < 1e-4,
            "horizon {horizon} vs adapter {via_adapter} for \
             amount={amount} armor={armor} epf={epf} res={resistance}"
        );
        let bedrock = gameplay::damage_after_armor(
            f64::from(amount),
            armor,
            f64::from(toughness),
            epf,
            resistance,
        );
        assert!((bedrock - via_adapter).abs() < 1e-4);
    }

    assert_eq!(gameplay::horizon_game_mode(1), Some(GameMode::Creative));
    assert_eq!(gameplay::horizon_game_mode(99), None);
    assert_eq!(
        gameplay::horizon_game_mode(1),
        adapter::horizon_game_mode(1)
    );

    assert!(gameplay::can_eat(0, false, 10.0, false));
    assert!(!gameplay::can_eat(0, false, 20.0, false));
    assert!(gameplay::can_eat(0, false, 20.0, true));
    assert!(gameplay::can_eat(1, false, 20.0, false));
    assert!(!gameplay::can_eat(3, false, 10.0, true));
    assert!(!gameplay::can_eat(0, true, 10.0, true));
}

#[test]
fn gameplay_vehicle_and_inventory_durability_call_sites() {
    // gameplay vehicle pure rules are ungated direct
    // horizon_gameplay calls and must agree with the vendored
    // rules called directly above, can_ride_cart included: it
    // maps the Bedrock short name to Species via the single
    // horizon_client_lib shim use pinned in the source audit,
    // then calls minecarts::can_ride_cart(Species, ..) directly.
    let (yaw, _delta) = gameplay::boat_rider_yaw_clamp(120.0, 0.0);
    assert!((yaw - 105.0).abs() < 1e-4, "yaw {yaw}");
    assert_eq!(gameplay::cart_seat([1.0, 64.0, 2.0], 0.35), [1.0, 64.35, 2.0]);
    assert_eq!(
        gameplay::cart_push_from([1.0, 64.0, 0.0], [0.0, 64.0, 0.0]),
        minecarts::cart_push_from(
            Vec3::new(1.0, 64.0, 0.0),
            Vec3::new(0.0, 64.0, 0.0)
        )
    );
    assert!(gameplay::vehicle_hit_destroys(false, 41.0, false));
    assert!(!gameplay::vehicle_hit_destroys(false, 40.0, false));
    assert!(gameplay::tnt_cart_ignites_by_collision(true, 0.01));
    assert_eq!(gameplay::furnace_cart_fuel_after(0), Some(3600));
    assert!(!gameplay::can_ride_cart("warden", 0));
    assert!(gameplay::can_ride_cart("zombie", 0));

    // inventory::max_durability is a LOCAL Bedrock table (the
    // horizon_items::durability::stack_max_damage inject-and-
    // read-back wrapper was removed as a tautology; its absence
    // in inventory.rs/crafting.rs is pinned in the audit).
    assert_eq!(
        pocketrust::inventory::max_durability("minecraft:diamond_pickaxe"),
        1561
    );
    assert_eq!(
        pocketrust::inventory::max_durability("minecraft:shield"),
        336
    );
    assert_eq!(pocketrust::inventory::max_durability("minecraft:apple"), 0);
}

// ---------------------------------------------------------------------------
// 2. Source audit: call sites exist, are gated as claimed, and
//    their vendored targets exist. Comment lines are stripped so
//    doc mentions cannot fake a call site.
// ---------------------------------------------------------------------------

fn code_lines(src: &str) -> Vec<&str> {
    src.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect()
}

fn count_code(src: &str, needle: &str) -> usize {
    code_lines(src)
        .iter()
        .filter(|line| line.contains(needle))
        .count()
}

fn assert_code_contains(src: &str, file: &str, needles: &[&str]) {
    for needle in needles {
        assert!(
            count_code(src, needle) > 0,
            "{file}: missing call site `{needle}`"
        );
    }
}

const ENTITIES: &str = include_str!("../src/entities.rs");
const PLAYER: &str = include_str!("../src/player.rs");
const ITEMS: &str = include_str!("../src/items.rs");
const GAMEPLAY: &str = include_str!("../src/gameplay.rs");
const INVENTORY: &str = include_str!("../src/inventory.rs");
const CONTAINERS: &str = include_str!("../src/containers.rs");
const CRAFTING: &str = include_str!("../src/crafting.rs");
const SERVER: &str = include_str!("../src/server.rs");
const LIB: &str = include_str!("../src/lib.rs");
const ROOT_CARGO: &str = include_str!("../Cargo.toml");
const ADAPTER: &str = include_str!("../src/horizon_adapter.rs");
const VILLAGER: &str = include_str!("../src/villager.rs");
const BUILD_RS: &str = include_str!("../build.rs");
const BUILD_SLOT_SH: &str = include_str!("../scripts/build-slot.sh");
const BUILD_APK_SH: &str = include_str!("../scripts/build-apk.sh");
const VERIFY_DIST_SH: &str = include_str!("../scripts/verify-dist.sh");

#[test]
fn direct_gameplay_call_sites_exist_and_are_cfg_gated() {
    // Every direct call the Direct impl is supposed to make.
    assert_code_contains(
        ENTITIES,
        "src/entities.rs",
        &[
            "horizon_gameplay::villagers::villager_reputation_tick(",
            "horizon_gameplay::villagers::villager_pickups(",
            "horizon_gameplay::villagers::villager_meet(",
            "horizon_gameplay::villagers::villager_golem_check(",
            "horizon_gameplay::villagers::kick_villager_out_of_bed(",
            "horizon_gameplay::villagers::villager_reputation_of(",
            "horizon_gameplay::mob_looting::tick_mob_looting(",
            "horizon_gameplay::piglins::finish_admiring(",
            "horizon_gameplay::tnt::PrimedTnt::SIZE",
            "PrimedTnt::tick_velocity(",
            "PrimedTnt::after_move_velocity(",
            "PrimedTnt::next_fuse(",
            "PrimedTnt::metadata_due(",
            "horizon_gameplay::boats::any_boat_wood(",
            "horizon_gameplay::boats::WIDTH",
            "horizon_gameplay::boats::HEIGHT",
            "horizon_gameplay::boats::clamp_rider_yaw(",
            "horizon_gameplay::minecarts::WIDTH",
            "horizon_gameplay::minecarts::HEIGHT",
            "horizon_gameplay::minecarts::cart_push_from(",
            "horizon_gameplay::minecarts::cart_seat(",
            "horizon_gameplay::minecarts::cart_is_destroyed(",
            "horizon_gameplay::minecarts::tnt_ignites_by_collision(",
            "horizon_gameplay::minecarts::furnace_fuel_after(",
            "horizon_gameplay::minecarts::can_ride_cart(",
            "horizon_gameplay::villager_level::VillagerLevel",
            "horizon_gameplay::mob_looting::LootingLevel",
            // horizon-client-lib dep is named only inside the
            // cfg-gated direct/bridge code (Species for
            // can_ride_cart, the shadow level's Mob/Item types).
            "use horizon_client_lib::mobs::Species;",
            "use horizon_client_lib as hc;",
            "pub use horizon_level::BedrockHorizonLevel;",
            "pub mod horizon_level {",
            // Cfg-gated tick entry points + Bedrock fallback.
            "horizon_level::horizon_villager_social_tick(",
            "horizon_level::horizon_mob_loot_tick(",
            "#[cfg(not(bedrock_horizon_gameplay))]",
        ],
    );
    assert!(
        count_code(ENTITIES, "#[cfg(bedrock_horizon_gameplay)]") >= 4,
        "src/entities.rs: cfg-gated direct/bridge paths vanished"
    );

    // All horizon_gameplay / horizon_client_lib code references
    // sit after the cfg-gated Direct struct starts, except the
    // pinned pre-Direct calls: the piglin hand-over and admire
    // finish (ungated single-owner Horizon paths; local fallback
    // cores deleted, finish total count 2 incl. one entities
    // test call after the Direct struct), pinned exactly
    // below. The one fox_food call is the bridge
    // `FoxLevel::fox_food` after the Direct struct (the
    // facade fox/dolphin duplicates are deleted). No other
    // ungated direct reference may
    // silently become a live claim.
    assert_eq!(
        count_code(
            ENTITIES,
            "horizon_gameplay::piglins::finish_admiring("
        ),
        2,
        "src/entities.rs piglin finish_admiring count changed \
         from 2 (1 ungated tick call + 1 test call)"
    );
    assert_eq!(
        count_code(ENTITIES, "horizon_gameplay::foxes::fox_food("),
        1,
        "src/entities.rs fox_food count changed from 1 \
         (bridge FoxLevel::fox_food only; facade duplicates \
         deleted)"
    );
    // Live instantiations, exact counts (re-audited
    // 2026-12-15): the loot pass instantiates
    // DirectHorizonGameplay once and calls piglin_pickups
    // once; the social pass instantiates
    // DirectVillagerGameplay once. Zero would mean the
    // header's live-scope claim is stale again.
    for (needle, want) in [
        ("let mut adapter = DirectHorizonGameplay { level };", 1),
        ("horizon_gameplay::piglins::piglin_pickups(", 1),
        ("DirectVillagerGameplay::new(level)", 1),
        ("adapter.mob_looting_tick(", 1),
        ("adapter.work_at_composter(", 1),
    ] {
        assert_eq!(
            count_code(ENTITIES, needle),
            want,
            "src/entities.rs `{needle}` count changed from \
             {want}: update the header live-scope note honestly"
        );
    }
    let direct_start = ENTITIES
        .find("pub struct DirectHorizonGameplay")
        .expect("DirectHorizonGameplay exists");
    let cfg_at = ENTITIES[..direct_start]
        .rfind("#[cfg(bedrock_horizon_gameplay)]")
        .expect("DirectHorizonGameplay is cfg-gated");
    assert!(cfg_at < direct_start);
    for (idx, line) in ENTITIES.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        if line.contains("horizon_gameplay::")
            || line.contains("horizon_client_lib")
        {
            let byte = ENTITIES
                .lines()
                .take(idx)
                .map(|l| l.len() + 1)
                .sum::<usize>();
            // The pre-Direct allow-list: the ungated piglin
            // hand-over/admire-finish single-owner paths (incl.
            // the bridge ItemStack construction; exact counts
            // pinned above, so this allow-list cannot silently
            // widen in count).
            let inline_cfg_exception = line.contains(
                "horizon_gameplay::piglins::finish_admiring(",
            ) || line.contains(
                "horizon_gameplay::piglins::give_piglin(",
            ) || line.contains(
                "horizon_client_lib::items::ItemStack::new(",
            );
            assert!(
                byte > direct_start || inline_cfg_exception,
                "src/entities.rs:{}: ungated horizon_gameplay call: {}",
                idx + 1,
                line.trim()
            );
        }
    }

    // Player side: BOTH paths exist now. The adapter-generic
    // rider methods remain, AND the ungated `*_horizon` rider
    // methods call horizon_gameplay directly -- exactly 5 code
    // references (not 0; the old adapter-only pin is stale).
    // Exact count + each needle, so a 6th direct call must be
    // justified and this pin updated deliberately.
    assert_eq!(
        count_code(PLAYER, "horizon_gameplay::"),
        5,
        "src/player.rs horizon_gameplay count changed from the \
         5 direct *_horizon rider calls: update lane14 pins"
    );
    assert_code_contains(
        PLAYER,
        "src/player.rs",
        &[
            "adapter.clamp_boat_rider_yaw(",
            "adapter.cart_seat(",
            "adapter.cart_push_from(",
            "adapter.cart_is_destroyed(",
            "horizon_gameplay::boats::clamp_rider_yaw(",
            "horizon_gameplay::minecarts::cart_seat(",
            "horizon_gameplay::minecarts::cart_push_from(",
            "horizon_gameplay::minecarts::cart_is_destroyed(",
            "horizon_gameplay::minecarts::can_ride_cart(",
            "horizon_client_lib::mobs::Species::Zombie",
        ],
    );
    // Its single client-lib reference is that Species::Zombie
    // argument to can_ride_cart (no `use` shim in player.rs).
    assert_eq!(
        count_code(PLAYER, "horizon_client_lib"),
        1,
        "src/player.rs horizon_client_lib count changed from \
         the single Species::Zombie in can_ride_cart_horizon"
    );
    // Live reach: server.rs calls 4 of the 5 *_horizon rider
    // methods; vehicle_hit_destroys_horizon has no server
    // caller yet, so do not claim it as live behaviour.
    assert_code_contains(
        SERVER,
        "src/server.rs",
        &[
            "can_ride_cart_horizon(",
            "minecart_push_horizon(",
            "clamp_boat_rider_yaw_horizon(",
            "minecart_seat_position_horizon(",
        ],
    );
    assert_eq!(
        count_code(SERVER, "vehicle_hit_destroys_horizon("),
        0,
        "src/server.rs started calling \
         vehicle_hit_destroys_horizon: flip this pin and the \
         header live-scope note honestly"
    );

    // villager.rs: same shape -- DirectVillagerGameplay exists
    // behind the cfg, every horizon_gameplay code reference sits
    // at/after it, and the wired flag is cfg-driven.
    assert_code_contains(
        VILLAGER,
        "src/villager.rs",
        &[
            "pub const VILLAGER_GAMEPLAY_WIRED: bool =",
            "pub struct DirectVillagerGameplay<L> {",
            "horizon_gameplay::villagers::villager_reputation_tick(",
            "horizon_gameplay::villagers::villager_reputation(",
            "horizon_gameplay::villagers::villager_reputation_of(",
        ],
    );
    let villager_direct = VILLAGER
        .find("pub struct DirectVillagerGameplay")
        .expect("DirectVillagerGameplay exists");
    assert!(
        VILLAGER[..villager_direct]
            .rfind("#[cfg(bedrock_horizon_gameplay)]")
            .is_some(),
        "DirectVillagerGameplay is cfg-gated"
    );
    for (idx, line) in VILLAGER.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        if line.contains("horizon_gameplay::") {
            let byte = VILLAGER
                .lines()
                .take(idx)
                .map(|l| l.len() + 1)
                .sum::<usize>();
            assert!(
                byte > villager_direct,
                "src/villager.rs:{}: ungated horizon_gameplay call: {}",
                idx + 1,
                line.trim()
            );
        }
    }
}

#[test]
fn vendored_gameplay_targets_of_the_call_sites_exist() {
    // The cfg-gated calls above must name real vendored symbols,
    // not invented ones: check each target definition exists.
    let boats = include_str!("../crates/horizon-gameplay/src/boats.rs");
    assert_code_contains(
        boats,
        "crates/horizon-gameplay/src/boats.rs",
        &[
            "pub fn any_boat_wood(",
            "pub fn clamp_rider_yaw(",
            "pub const WIDTH",
            "pub const HEIGHT",
        ],
    );
    let minecarts = include_str!("../crates/horizon-gameplay/src/minecarts.rs");
    assert_code_contains(
        minecarts,
        "crates/horizon-gameplay/src/minecarts.rs",
        &[
            "pub fn cart_push_from(",
            "pub fn cart_seat(",
            "pub fn cart_is_destroyed(",
            "pub fn tnt_ignites_by_collision(",
            "pub fn furnace_fuel_after(",
            "pub fn can_ride_cart(",
            "pub const WIDTH",
            "pub const HEIGHT",
        ],
    );
    let villagers = include_str!("../crates/horizon-gameplay/src/villagers.rs");
    assert_code_contains(
        villagers,
        "crates/horizon-gameplay/src/villagers.rs",
        &[
            "pub fn villager_reputation_tick",
            "pub fn villager_pickups",
            "pub fn villager_meet",
            "pub fn villager_golem_check",
            "pub fn kick_villager_out_of_bed",
            "pub fn villager_reputation",
            "pub fn villager_reputation_of",
        ],
    );
    let looting = include_str!("../crates/horizon-gameplay/src/mob_looting.rs");
    assert_code_contains(
        looting,
        "crates/horizon-gameplay/src/mob_looting.rs",
        &["pub fn tick_mob_looting", "pub trait LootingLevel"],
    );
    let tnt = include_str!("../crates/horizon-gameplay/src/tnt.rs");
    assert_code_contains(
        tnt,
        "crates/horizon-gameplay/src/tnt.rs",
        &["pub const SIZE", "pub fn tick_velocity",
          "pub fn after_move_velocity", "pub fn next_fuse",
          "pub fn metadata_due"],
    );
    let villager_level =
        include_str!("../crates/horizon-gameplay/src/villager_level.rs");
    assert_code_contains(
        villager_level,
        "crates/horizon-gameplay/src/villager_level.rs",
        &["pub trait VillagerLevel"],
    );

    // Vendored crate surfaces the wiring will consume.
    let gameplay_lib = include_str!("../crates/horizon-gameplay/src/lib.rs");
    assert_code_contains(
        gameplay_lib,
        "crates/horizon-gameplay/src/lib.rs",
        &[
            "pub mod villagers;",
            "pub mod boats;",
            "pub mod minecarts;",
            "pub mod tnt;",
            "pub mod mob_looting;",
        ],
    );
    let items_lib = include_str!("../crates/horizon-items/src/lib.rs");
    assert_code_contains(
        items_lib,
        "crates/horizon-items/src/lib.rs",
        &[
            "pub mod items;",
            "pub mod mining;",
            "pub mod enchant;",
            "pub mod cooldowns;",
            "pub mod bundle;",
            "pub mod durability;",
        ],
    );
}

#[test]
fn live_adapter_and_horizon_world_call_sites_exist() {
    // horizon_adapter is a real lib module backed by root deps.
    assert_code_contains(
        LIB,
        "src/lib.rs",
        &[
            "pub mod horizon_adapter;",
            "pub use horizon_command;",
            "pub use horizon_core;",
            "pub use horizon_world;",
            "pub use horizon_gameplay;",
            "pub use horizon_items;",
            "pub use mod_api;",
        ],
    );
    // horizon-client-lib is a root dep but is NOT re-exported:
    // only cfg-gated entities code, the single Species shim
    // in gameplay::can_ride_cart and the single
    // Species::Zombie in player::can_ride_cart_horizon (exact
    // counts pinned above) name it. Flip when that changes
    // instead of assuming the re-export exists.
    assert_eq!(
        count_code(LIB, "pub use horizon_client_lib"),
        0,
        "src/lib.rs started re-exporting horizon_client_lib: \
         update the lane14 header/pins"
    );

    // Live horizon_adapter call sites (bundle / shield / POI /
    // trade / damage / food / fall) in the server modules.
    assert_code_contains(
        CONTAINERS,
        "src/containers.rs",
        &[
            "horizon_items::bundle::CustomBundleContents::from_items(",
            "horizon_items::bundle::BundleSpec::VANILLA",
        ],
    );
    // crafting.rs: real Horizon call is the bundle weight
    // (from_items under BundleSpec::VANILLA, contents built via
    // inventory::items::horizon_bundle_stack). The old
    // stack_max_damage / horizon_adapter::short_name needles
    // are gone (short_name is imported from its owner
    // inventory::gameplay; durability is inventory's local
    // table) -- pinned at exactly 0 below, not assumed.
    assert_code_contains(
        CRAFTING,
        "src/crafting.rs",
        &[
            "horizon_items::bundle::CustomBundleContents::from_items(",
            "horizon_items::bundle::BundleSpec::VANILLA",
            "crate::inventory::items::horizon_bundle_stack(",
            "use crate::inventory::gameplay::short_name;",
        ],
    );
    assert_eq!(
        count_code(
            CRAFTING,
            "horizon_items::durability::stack_max_damage("
        ),
        0,
        "src/crafting.rs reintroduced stack_max_damage: \
         update the local-table pins honestly"
    );
    assert_eq!(
        count_code(CRAFTING, "crate::horizon_adapter::short_name("),
        0,
        "src/crafting.rs started calling \
         horizon_adapter::short_name: update lane14 pins"
    );
    // inventory.rs proper: shield_rules via the adapter, a
    // LOCAL max_durability table, gameplay/items as #[path]
    // submodules (their Horizon calls are pinned via
    // GAMEPLAY/ITEMS, not through this file), and exactly 3
    // direct horizon_items:: references -- all equipment-slot
    // ordinals/names, not durability (the durability/bundle/
    // enchant inject-and-read-back wrappers stay removed as
    // tautologies; max_durability remains the local table).
    assert_code_contains(
        INVENTORY,
        "src/inventory.rs",
        &[
            "crate::horizon_adapter::shield_rules()",
            "pub fn max_durability(",
            "#[path = \"gameplay.rs\"]",
            "#[path = \"items.rs\"]",
            "pub mod gameplay;",
            "pub mod items;",
            "use horizon_items::equipment::{ARMOR, OFFHAND};",
            "use horizon_items::equipment::{CHEST, HEAD, OFFHAND};",
            "horizon_items::equipment::SLOT_NAMES",
        ],
    );
    assert_eq!(
        count_code(INVENTORY, "horizon_items::"),
        3,
        "src/inventory.rs horizon_items:: count changed from \
         the 3 equipment-slot references: justify it and \
         update these pins, do not relabel the local \
         max_durability table as Horizon wiring"
    );
    assert_code_contains(
        ENTITIES,
        "src/entities.rs",
        &[
            "crate::horizon_adapter::bedrock_mob_to_horizon(",
            "crate::horizon_adapter::horizon_entity_loot_table(",
            "crate::horizon_adapter::horizon_poi_for_block(",
            "crate::horizon_adapter::modified_cost_count(",
            "crate::horizon_adapter::damage_after_reduction(",
        ],
    );
    // player.rs resolves gamemode strict via GameMode::from_id
    // directly; it does NOT call the adapter horizon_game_mode
    // helper (dead-but-tested boundary helper, identical chain).
    assert_code_contains(
        PLAYER,
        "src/player.rs",
        &[
            "horizon_core::game_mode::GameMode::from_id(",
            "crate::horizon_adapter::shield_blocked_damage(",
            "crate::horizon_adapter::BedrockFood",
            "crate::horizon_adapter::FallTracker",
        ],
    );

    // Adapter calls horizon-items directly (mining/enchant/cooldowns).
    assert_code_contains(
        ADAPTER,
        "src/horizon_adapter.rs",
        &[
            "use horizon_items::cooldowns::{Cooldowns, UseCooldown};",
            "horizon_items::mining::destroy_speed(",
            "horizon_items::mining::destroy_progress(",
            "horizon_items::enchant::level_name(",
        ],
    );
    // The dead Enchantments re-export/import was deleted from
    // the adapter; pin it at exactly 0 so it cannot creep back.
    assert_eq!(
        count_code(ADAPTER, "use horizon_items::enchant::Enchantments;"),
        0,
        "src/horizon_adapter.rs reintroduced the dead \
         Enchantments import: update pins honestly, do not \
         restore dead code to satisfy a pin"
    );

    // items/gameplay call vendored horizon-world/core/items directly.
    // No horizon_world::consumable::consume_ticks pin here:
    // food eat_ticks is a local Bedrock table value in items.rs
    // (eat_ticks: 32 normal, f.eat_ticks = 16 dried kelp), not
    // a Horizon call; its absence is pinned exactly below.
    assert_code_contains(
        ITEMS,
        "src/items.rs",
        &[
            "eat_ticks: 32",
            "f.eat_ticks = 16",
            "horizon_world::player_food::bedrock_can_eat(",
            "eat_properties(",
            "horizon_world::blocking_rules::",
            "horizon_items::bundle::{BundleSpec, CustomBundleContents}",
            // Cooldown resolution is Horizon now: Bedrock
            // prototype seconds in, cooldowns::group/component
            // resolution out (exact count pinned below).
            "horizon_items::cooldowns::group(",
            "horizon_items::cooldowns::component(",
            "horizon_items::mining::destroy_speed(",
            "horizon_items::mining::destroy_progress(",
        ],
    );
    // Cooldowns flipped honestly: items.rs code names
    // horizon_items::cooldowns exactly 4 times (UseCooldown
    // return type + construction in use_cooldown_component,
    // group( in use_cooldown_group, component( in
    // use_cooldown_ticks). The Bedrock seconds table is the
    // prototype input to that Horizon resolution, not a
    // purely local table any more.
    assert_eq!(
        count_code(ITEMS, "horizon_items::cooldowns"),
        4,
        "src/items.rs horizon_items::cooldowns count changed \
         from 4 (component type/ctor + group + component): \
         update the cooldown pins honestly"
    );
    // Same honesty for eat time: items.rs code names no
    // horizon_world::consumable::consume_ticks; eat_ticks is
    // the local 32/16 table pinned above. If that call is ever
    // really wired in, flip this pin instead of deleting it.
    assert_eq!(
        count_code(ITEMS, "horizon_world::consumable::consume_ticks("),
        0,
        "src/items.rs started calling \
         horizon_world::consumable::consume_ticks: update the \
         local eat_ticks pins honestly"
    );
    assert_code_contains(
        GAMEPLAY,
        "src/gameplay.rs",
        &[
            "horizon_world::damage_reduction::after_armor(",
            "horizon_world::damage_reduction::after_magic(",
            "impl horizon_world::combat_rules::ArmorWorld",
            "horizon_core::game_mode::GameMode::from_id(",
            "horizon_world::player_food::bedrock_can_eat(",
            "horizon_gameplay::boats::clamp_rider_yaw(",
            "horizon_gameplay::minecarts::cart_seat(",
            "horizon_gameplay::minecarts::cart_push_from(",
            "horizon_gameplay::minecarts::cart_is_destroyed(",
            "horizon_gameplay::minecarts::tnt_ignites_by_collision(",
            "horizon_gameplay::minecarts::furnace_fuel_after(",
            "horizon_gameplay::minecarts::can_ride_cart(",
            "pub fn can_ride_cart(",
            // The one client-lib shim use, see exact pin below.
            "use horizon_client_lib::mobs::Species;",
        ],
    );
    // gameplay::can_ride_cart IS direct now: exactly one
    // horizon_gameplay::minecarts::can_ride_cart( call, fed by
    // exactly one horizon_client_lib code reference -- the
    // `use horizon_client_lib::mobs::Species;` shim inside that
    // vehicle predicate (Species is the type horizon-gameplay
    // itself aliases, so no renderer/client surface is pulled
    // in). Exact counts, not a blanket allowance: any second
    // client-lib use in gameplay.rs must be justified and this
    // pin updated deliberately.
    assert_eq!(
        count_code(
            GAMEPLAY,
            "horizon_gameplay::minecarts::can_ride_cart("
        ),
        1,
        "gameplay::can_ride_cart direct-call count changed: \
         update lane14 pins honestly"
    );
    assert_eq!(
        count_code(GAMEPLAY, "horizon_client_lib"),
        1,
        "src/gameplay.rs horizon_client_lib count changed from \
         the single Species shim in can_ride_cart: justify the \
         new use and update this exact pin, do not blanket-allow"
    );
    assert_eq!(
        count_code(GAMEPLAY, "use horizon_client_lib::mobs::Species;"),
        1,
        "the single gameplay.rs horizon_client_lib use must stay \
         the Species shim in can_ride_cart"
    );

    // The running server really consumes gameplay/items logic.
    assert!(
        count_code(SERVER, "inventory::gameplay::") >= 10,
        "src/server.rs: gameplay call sites vanished"
    );
    assert!(
        count_code(SERVER, "inventory::items::") >= 5,
        "src/server.rs: items call sites vanished"
    );
}

#[test]
fn root_cargo_depends_on_gameplay_items_and_client_lib() {
    // Wiring proof at the manifest level: the vendored crates are
    // real root dependencies (not only workspace members), which
    // is what lets src/ and this file call them directly.
    let dep_line = |name: &str| {
        ROOT_CARGO.lines().any(|line| {
            let line = line.trim();
            !line.starts_with('#')
                && line
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.trim_start().starts_with('='))
        })
    };
    for name in [
        "horizon-core",
        "horizon-world",
        "horizon-gameplay",
        "horizon-items",
        "horizon-command",
        "horizon-client-lib",
        "mod_api",
    ] {
        assert!(dep_line(name), "root dep {name} missing");
    }
    // Client-lib is the no-renderer shim configuration.
    assert!(
        ROOT_CARGO.lines().any(|line| {
            line.trim_start().starts_with("horizon-client-lib")
                && line.contains("default-features = false")
        }),
        "horizon-client-lib dep lost default-features = false"
    );
    // That dep is consumed by the cfg-gated entities code,
    // plus the single Species shim in gameplay::can_ride_cart
    // and the single Species::Zombie in
    // player::can_ride_cart_horizon (exact count 1 each,
    // pinned in the source audit above).
    // Exactly 2 code references (re-audited 2026-12-15):
    // `use horizon_client_lib::mobs::Species;` and
    // `use horizon_client_lib as hc;`, both cfg-gated.
    assert_eq!(
        count_code(ENTITIES, "horizon_client_lib"),
        2,
        "src/entities.rs horizon_client_lib count changed \
         from the 2 cfg-gated uses: justify and update pins"
    );

    // And the live horizon_items call sites that dep enables.
    assert!(count_code(ITEMS, "horizon_items::") >= 5,
            "src/items.rs: horizon_items call sites vanished");
    assert!(count_code(ADAPTER, "horizon_items::") >= 5,
            "src/horizon_adapter.rs: horizon_items call sites vanished");
}

#[test]
fn build_rs_turns_horizon_gameplay_on_by_default() {
    // The default-ON mechanism itself, pinned at the source so
    // it cannot silently regress to "nothing sets the cfg":
    // build.rs declares the cfg, emits it unless the documented
    // opt-out is set, re-runs when that knob changes, and
    // stamps the marker the WIRED pin above reads. Comment
    // lines are stripped (code_lines), so doc mentions of these
    // strings cannot fake the emission.
    assert_code_contains(
        BUILD_RS,
        "build.rs",
        &[
            "cargo:rustc-check-cfg=cfg(bedrock_horizon_gameplay)",
            "cargo:rustc-cfg=bedrock_horizon_gameplay",
            "cargo:rerun-if-env-changed=BH_NO_HORIZON_GAMEPLAY",
            "env::var(\"BH_NO_HORIZON_GAMEPLAY\")",
            "cargo:rustc-env=BH_HORIZON_GAMEPLAY_CFG=on",
            "cargo:rustc-env=BH_HORIZON_GAMEPLAY_CFG=off",
        ],
    );
    // The cfg emission must sit in the not-opted-out branch:
    // the opt-out check is read before the rustc-cfg line, and
    // there is exactly one emission site (no unconditional
    // second emission that would defeat the opt-out).
    let opt_out_at = BUILD_RS
        .find("env::var(\"BH_NO_HORIZON_GAMEPLAY\")")
        .expect("build.rs reads the opt-out knob");
    let emit_at = BUILD_RS
        .find("cargo:rustc-cfg=bedrock_horizon_gameplay")
        .expect("build.rs emits the cfg");
    assert!(
        opt_out_at < emit_at,
        "build.rs must decide the opt-out before emitting the cfg"
    );
    assert_eq!(
        count_code(BUILD_RS, "cargo:rustc-cfg=bedrock_horizon_gameplay"),
        1,
        "build.rs: exactly one cfg emission site, in the \
         not-opted-out branch"
    );

    // Cargo.toml names the build script explicitly and
    // documents the opt-out next to it.
    assert!(
        ROOT_CARGO
            .lines()
            .any(|line| line.trim() == "build = \"build.rs\""),
        "Cargo.toml lost build = \"build.rs\""
    );
    assert!(
        ROOT_CARGO.contains("BH_NO_HORIZON_GAMEPLAY=1"),
        "Cargo.toml lost the documented opt-out"
    );

    // Scripts/APK inherit through build.rs: they build this
    // package with cargo and must not set/clear the cfg or the
    // opt-out themselves (that would make script builds differ
    // from plain cargo builds). build-slot.sh is sourced by
    // every build entry point and reports the mode;
    // build-apk.sh builds the lib cdylib of this package, so
    // the APK gets the cfg from build.rs like everything else.
    for (script, name) in [
        (BUILD_SLOT_SH, "scripts/build-slot.sh"),
        (BUILD_APK_SH, "scripts/build-apk.sh"),
    ] {
        assert_eq!(
            count_code(script, "RUSTFLAGS"),
            0,
            "{name} must not override RUSTFLAGS/cfg; build.rs \
             owns the bedrock_horizon_gameplay default"
        );
        assert_eq!(
            count_code(script, "unset BH_NO_HORIZON_GAMEPLAY"),
            0,
            "{name} must not clear the documented opt-out"
        );
    }
    assert!(
        BUILD_SLOT_SH.contains("BH_NO_HORIZON_GAMEPLAY"),
        "scripts/build-slot.sh lost the gameplay-mode report"
    );
    assert!(
        BUILD_APK_SH.contains("--lib")
            && BUILD_APK_SH.contains("aarch64-linux-android"),
        "scripts/build-apk.sh no longer builds the root lib \
         cdylib (APK would stop inheriting build.rs)"
    );
    // verify-dist treats build.rs as source: an artifact older
    // than build.rs cannot be claimed to contain the cfg
    // default it predates.
    assert!(
        VERIFY_DIST_SH.contains("build.rs"),
        "scripts/verify-dist.sh lost build.rs from its \
         stale-artifact source check"
    );
}

#[test]
fn server_tick_mobs_with_items_swap_is_live() {
    // The swap that makes ground loot live, pinned at the source
    // (comment lines stripped, so doc mentions cannot fake it):
    // server.rs must call BOTH the parallel and sequential
    // with-items entries, each passing the dimension's dropped
    // items (`&mut dim.items`) beside the near mobs. Reverting
    // either branch to legacy `tick_mobs` / `tick_mobs_single`
    // (no items in that signature) silently kills mob looting /
    // villager pickups on the live server -- that is exactly the
    // stale state the honesty comments used to describe, so it
    // must turn this pin red instead.
    assert_code_contains(
        SERVER,
        "src/server.rs",
        &[
            "entities::tick_mobs_with_items(",
            "entities::tick_mobs_single_with_items(",
            "&mut near, &mut dim.items,",
        ],
    );
    assert_eq!(
        count_code(SERVER, "&mut near, &mut dim.items,"),
        2,
        "src/server.rs: both tick branches must pass &mut dim.items"
    );
    // No legacy no-items mob tick call may creep back into the
    // server (the entries still exist for tests/benchmarks).
    assert_eq!(
        count_code(SERVER, "entities::tick_mobs("),
        0,
        "src/server.rs reverted to legacy tick_mobs: loot not live"
    );
    assert_eq!(
        count_code(SERVER, "entities::tick_mobs_single("),
        0,
        "src/server.rs reverted to legacy tick_mobs_single: \
         loot not live"
    );
    // And the entries server calls really reach the loot pass:
    // tick_mobs_impl ends each tick step with mob_loot_pickup
    // over the supplied items, which under the cfg is the
    // direct Horizon horizon_mob_loot_tick.
    assert_code_contains(
        ENTITIES,
        "src/entities.rs",
        &[
            "pub fn tick_mobs_with_items(",
            "pub fn tick_mobs_single_with_items(",
            "step_events.extend(mob_loot_pickup(",
            "horizon_level::horizon_mob_loot_tick(\n        mobs, items, players, world, ctx)",
        ],
    );
}

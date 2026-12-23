//! Minecarts (`AbstractMinecart` with `OldMinecartBehavior`): the cart's state, its kinds, the
//! rail shapes, the coarse index of carts and mobs for pushes, the pure rules around them, and
//! the save and load of a cart. The parts that need `Game` stay in horizon-client.
//!
//! Bedrock status (honest, not a live claim), three tiers:
//! (1) Live in `src/` with an output effect: `CartKind::from_id`/`id`/
//! `item`/`slots` (entities/gameplay parse, server drop item,
//! containers slot count), `WIDTH`/`HEIGHT`, the pure rules
//! `cart_push_from`, `cart_seat`, `can_ride_cart`,
//! `cart_is_destroyed` + `CartHurt` (accumulated vehicle
//! damage on `Mob::cart_hurt`: survival hits wobble and
//! wear off in the vehicle tick instead of popping the
//! cart instantly; creative / past-40 / TNT-ignite break
//! it in the server attack path), `tnt_ignites_by_collision` +
//! `tnt_explosion_power` (an unprimed TNT cart stopped by a
//! block at speed detonates in `tick_one_vehicle` after its
//! collision move, and the primed-fuse blast there takes the
//! same speed-scaled power instead of the former local 4.0),
//! and the rail decision core
//! `rail_axis_x`/`rider_rail_push`/`powered_rail_step`/
//! `rail_slope_delta`/`rail_friction_keep`/`cap_rail_speed`,
//! `activator_action` (activator rail in `tick_one_vehicle`:
//! powered ejects rider / primes TNT cart fuse, which then
//! counts down and explodes there, and disables a hopper
//! cart; unpowered re-enables it -- the flag rides the cart
//! mob's persisted `HOPPER_DISABLED_TAG` tag and gates the
//! hopper-cart transfer there),
//! `detector_signal`+`container_signal` (detector rail under
//! any cart, container carts included, drives redstone
//! `set_source` at 15 -- contents fullness is only the
//! comparator analog reading, never the rail's power; the
//! contents themselves are keyed by
//! `cart_container_key` in the container store and opened
//! from `interact_mob` as a vehicle container),
//! `container_keep`+`cart_in_water` (chest/hopper cart rail
//! slowdown from that same real contents signal, with the
//! 0.95 in-water factor now fed by the real feet/head water
//! scan in the vehicle tick instead of a hardcoded `false`;
//! `loot_pending` stays `false` -- Bedrock cart contents
//! carry no unrolled loot table, data-absent),
//! `rail_centre`/`rail_cross_keep`/`rail_yaw`/`rail_target_y`/
//! `rail_vel_y`/`off_rail_step`/`cart_push_gate`/`push_quarter`,
//! `TNT_PRIME_FUSE`/`BEDROCK_SEAT_OFFSET`, the container-store
//! keying `CART_KEY_Y`/`cart_container_key`/`cart_id_from_key`
//! (server cart contents, open-container auto-close and snapshot
//! prune; `CART_KEY_Y` also gates `src/containers.rs`), and the
//! hopper-cart rules `HOPPER_DISABLED_TAG`/`hopper_enabled`/
//! `HOPPER_CART_TRANSFER_COOLDOWN`/`hopper_cart_can_suck`
//! (`tick_hopper_cart`/`hopper_cart_suck_items` in
//! `src/server.rs`: disabled carts transfer nothing, the
//! cooldown paces one-item moves, the suck boxes pick item
//! entities); the vehicle tick's remaining inline cart
//! arithmetic is deleted there, and
//! `CartKind::interact_passes` (server `interact_mob` mounts
//! only carts whose interact does not pass/open a container)
//! (server `tick_one_vehicle` calls them directly; the inline
//! local arithmetic they replace is deleted, values unchanged).
//! (2) Demoted `#[cfg(test)] pub(crate)` (compile-enforced:
//! absent from production and unreachable from other crates;
//! grep of `src/`+`crates/` finds no external reference),
//! zero production callers, and their
//! former `src/horizon_adapter.rs` test-only wrappers deleted:
//! `SEAT`/`PASSENGER_Y` (Bedrock seat offset is the local 0.35),
//! `default_display_offset` (no Bedrock display block),
//! `push_along` (no furnace cart in Bedrock),
//! `java_degrees` (local yaw is axis-set).
//! (3) Zero production callers, demoted `#[cfg(test)] pub(crate)`
//! below (types, fields and methods alike): the
//! `Minecart` state body and its save/load (the cart entity itself
//! is local; nothing outside this file names the type),
//! `NearCarts`, `CartIgnition`, `CartIndex`, `CartModels`,
//! `Rail`/`Shape` (live rail shapes are
//! `horizon_world::level::RailShape` via `src/block_tick.rs`),
//! `Minecart::container_signal` (delegates to the live free
//! `container_signal`; the local duplicate
//! `containers::vehicle_container_signal` is deleted) and the
//! seat/cells helpers are `#[cfg(test)] pub(crate)` below. Not completely
//! fully live: the cart/rail entity body, collision, events
//! and command/spawner carts remain local/parked; cart
//! contents live in the container store under the cart's
//! runtime key (spilled on pop-off, pruned before snapshot
//! serialize, so they share the cart's non-persisted
//! lifetime) and hopper-cart transfer pulls one item per
//! cooldown from the container above, else sucks item
//! entities over/touching the cart (`hopper_cart_can_suck`,
//! Horizon's two suck boxes; whole take stops the walk,
//! partial leaves the remainder), else pushes one item
//! into the container below. (4) Private (compile-enforced,
//! zero references in `src/`+`crates/` outside this file,
//! grep-verified): `DEFAULT_EXPLOSION_POWER`/
//! `DEFAULT_EXPLOSION_SPEED_FACTOR` (live only through
//! `tnt_explosion_power` and the demoted save/load), and
//! `MAX_RAIL_SPEED` (live only through `cap_rail_speed`);
//! `CartHurt`'s fields are likewise private (external code
//! uses only `Default`/`hurt`/`wear_off`). Not demotable from
//! this file alone: `furnace_fuel_after` has no Bedrock
//! furnace cart and no server output caller -- only
//! production-compiled wrappers (`horizon_adapter`,
//! `gameplay`, the `entities` adapter trait impl) and tests
//! name it, so it stays `pub` for them and is NOT live.
//! Re-audited 2026-12-17: every other remaining `pub` item
//! above has a non-comment external reference in `src/` or
//! `crates/` (grep per symbol), so no further demotion is
//! possible from this file alone without breaking callers;
//! the same-named `cart_push_from` wrappers in
//! `horizon_adapter`/`gameplay`/`entities` delegate here and
//! hold no duplicate rule.
//! Unrun until integrator TEST;
//! not phone-proven.
#[cfg(test)]
use horizon_client::fast_hash::FxHashSet;
#[cfg(test)]
use horizon_client::join_seq::{JoinList, ListStamp};
#[cfg(test)]
use horizon_client::mobs::seen_grid::SeenGrid;
#[cfg(test)]
use horizon_client::mobs::Mob;
#[cfg(test)]
use horizon_client::mobs::Who;
#[cfg(test)]
use horizon_client::items::Items;
#[cfg(test)]
use horizon_client::items::ItemStack;
use horizon_client::mobs::Species;
#[cfg(test)]
use horizon_core::geometry::Aabb;
use horizon_core::geometry::Vec3;
#[cfg(test)]
use horizon_core::random::EntityRandom;
#[cfg(test)]
use horizon_world::registry::BlockStateId;
#[cfg(test)]
use horizon_client::mobs::Part;
#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
pub(crate) mod cells;
/// Seat helpers (`PASSENGER_Y`/`cart_seat_offset`/
/// `cart_motion_face`/`dismount_offsets`) have zero production
/// callers (Bedrock seat offset is the local 0.35), so the whole
/// submodule is demoted with `cells`, not re-exported live.
#[cfg(test)]
pub(crate) mod seat;
#[cfg(test)]
pub(crate) use seat::*;

/// `Entity.load`'s `TicksFrozen` (an int; 0 when absent).
#[cfg(test)]
fn saved_ticks_frozen(tag: &horizon_core::nbt::Tag) -> i32 {
    horizon_client::save::number(tag.get("TicksFrozen")).unwrap_or(0) as i32
}
/// `Entity.saveWithoutId`: `TicksFrozen` is written only while positive.
#[cfg(test)]
fn put_ticks_frozen(map: &mut horizon_core::nbt::Compound, ticks: i32) {
    if ticks > 0 {
        map.insert("TicksFrozen".into(), horizon_core::nbt::Tag::Int(ticks));
    } else {
        map.remove(&"TicksFrozen".into());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CartKind {
    Rideable,
    Chest,
    Hopper,
    Furnace,
    Tnt,
    /// `MinecartCommandBlock`: its `BaseCommandBlock` is `Minecart::command`,
    /// run by a powered activator rail (`game/administration/command_minecarts.rs`).
    CommandBlock,
    /// `MinecartSpawner`: a `BaseSpawner` that ticks where the cart is
    /// (`Minecart::spawner`). Only `/summon` makes one: there is no item.
    Spawner,
}
impl CartKind {
    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id.strip_prefix("minecraft:")? {
            "minecart" => Self::Rideable,
            "chest_minecart" => Self::Chest,
            "hopper_minecart" => Self::Hopper,
            "furnace_minecart" => Self::Furnace,
            "tnt_minecart" => Self::Tnt,
            "command_block_minecart" => Self::CommandBlock,
            "spawner_minecart" => Self::Spawner,
            _ => return None,
        })
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Rideable => "minecraft:minecart",
            Self::Chest => "minecraft:chest_minecart",
            Self::Hopper => "minecraft:hopper_minecart",
            Self::Furnace => "minecraft:furnace_minecart",
            Self::Tnt => "minecraft:tnt_minecart",
            Self::CommandBlock => "minecraft:command_block_minecart",
            Self::Spawner => "minecraft:spawner_minecart",
        }
    }
    /// `AbstractMinecart.getDropItem` and `getPickResult`: the item a cart drops and
    /// is picked as (a spawner minecart's is a plain minecart: there is no item of its own).
    pub fn item(self) -> &'static str {
        match self {
            Self::Spawner => "minecraft:minecart",
            kind => kind.id(),
        }
    }
    pub fn slots(self) -> usize {
        match self {
            Self::Chest => 27,
            Self::Hopper => 5,
            _ => 0,
        }
    }
    /// Whether this cart's `interact` passes on the client, so that
    /// `Minecraft.startUseItem` uses the held item instead: `MinecartTNT` has
    /// none of its own (`Entity.interact`), `MinecartCommandBlock.interact`
    /// needs a game master, and `Minecart.interact` a player not sneaking at
    /// an empty cart.
    pub fn interact_passes(self, sneaking: bool, ridden: bool, game_master: bool) -> bool {
        match self {
            Self::Tnt | Self::Spawner => true,
            Self::CommandBlock => !game_master,
            Self::Rideable => sneaking || ridden,
            Self::Chest | Self::Hopper | Self::Furnace => false,
        }
    }
}
/// The boxes of the other carts that meet `area`, taken in list order when a cart's tick began: the
/// carts do not move while one of them ticks, so the boxes its moves meet inside `area` are in here.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct NearCarts {
    pub(crate) area: Aabb,
    pub(crate) boxes: Vec<Aabb>,
}
/// How far past a cart's box the boxes are taken when its tick begins (a longer move asks the list).
#[cfg(test)]
pub(crate) const NEAR_CARTS_REACH: f64 = 8.0;
#[cfg(test)]
impl NearCarts {
    /// The boxes that meet `near`, in list order; None when `near` is not inside the area taken.
    pub(crate) fn meeting(&self, near: Aabb) -> Option<Vec<Aabb>> {
        let inside = [
            horizon_core::geometry::Axis::X,
            horizon_core::geometry::Axis::Y,
            horizon_core::geometry::Axis::Z,
        ]
        .into_iter()
        .all(|a| self.area.min(a) <= near.min(a) && near.max(a) <= self.area.max(a));
        inside.then(|| {
            self.boxes
                .iter()
                .copied()
                .filter(|b| b.intersects(near))
                .collect()
        })
    }
}

/// `MinecartTNT.ignitionSource`'s causing entity (`DamageSource.getEntity()`
/// of the source that lit the cart): who lit it, kept in memory only, never
/// saved, like vanilla's field. The first source to light the cart wins.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct CartIgnition {
    /// The player or mob that lit the cart.
    pub(crate) who: Who,
    /// The igniter's connection when it is a guest player.
    pub(crate) guest: Option<u32>,
    /// Its entity id, captured when the cart was lit.
    pub(crate) entity: u32,
    /// Its display name then, kept for the blast's death message if it is
    /// gone (or renamed) by the time the blast goes off.
    pub(crate) name: horizon_client::text::Text,
    /// A mob igniter's species, as the blast's cause reads it.
    pub(crate) species: Option<Species>,
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct Minecart {
    pub(crate) attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    /// When it joined its list (`horizon_client::join_seq`); set by the list.
    pub(crate) join: horizon_client::join_seq::JoinSeq,
    pub(crate) id: u32,
    pub(crate) kind: CartKind,
    pub(crate) position: Vec3,
    pub(crate) previous: Vec3,
    pub(crate) velocity: Vec3,
    pub(crate) yaw: f32,
    pub(crate) previous_yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) previous_pitch: f32,
    /// Minecart's client-only accumulated turn and the passenger's eased turn.
    pub(crate) rotation_offset: f32,
    pub(crate) player_rotation_offset: f32,
    pub(crate) passenger_yaw_delta: f32,
    /// Experimental track steps, drained by the server entity tracker.
    pub(crate) lerp_steps: Vec<horizon_protocol::packets::play::MinecartStep>,
    pub(crate) flipped: bool,
    /// `AbstractMinecart.onRails`: transitions into rails need a position snap.
    pub(crate) on_rails: bool,
    pub(crate) on_ground: bool,
    pub(crate) horizontal_collision: bool,
    pub(crate) fall_distance: f64,
    /// The squared speed `MinecartTNT.causeFallDamage` blows up with, set by
    /// a landing of three blocks or more and taken by the cart's next tick
    /// step (vanilla explodes inside the move itself).
    pub(crate) fall_blast: Option<f64>,
    /// `Entity.stuckSpeedMultiplier`: set by a cobweb the cart's box is in,
    /// scaled into its next move.
    pub(crate) stuck: Vec3,
    pub(crate) hurt_time: i32,
    pub(crate) hurt_dir: i32,
    pub(crate) damage: f32,
    /// `Entity.noGravity` (`NoGravity` in its save).
    pub(crate) no_gravity: bool,
    /// `Entity.ticksFrozen` (`TicksFrozen` in its save): powder snow builds
    /// it up (`InsideBlockEffectType.FREEZE`), lava cauldrons clear it.
    pub(crate) ticks_frozen: i32,
    /// The cactus hits its `applyEffectsFromBlocks` met this tick, taken once it is stored.
    pub(crate) cactus_hits: u32,
    /// `LavaCauldronBlock.entityInside` hurts pending on the stored cart.
    pub(crate) lava_cauldron_hits: usize,
    pub(crate) items: Vec<Option<ItemStack>>,
    /// Furnace minecarts: fuel ticks and `MinecartFurnace.push`. Its y part
    /// stays between ticks (it sets the push's length), only saving drops it.
    pub(crate) fuel: i32,
    pub(crate) push: Vec3,
    /// TNT minecarts: ticks until the explosion, -1 when not primed.
    pub(crate) fuse: i32,
    /// TNT minecarts: `explosionPowerBase` and `explosionSpeedFactor`, the
    /// blast's power at rest and its gain with the cart's speed.
    pub(crate) explosion_power: f32,
    pub(crate) explosion_speed_factor: f32,
    /// TNT minecarts: `MinecartTNT.ignitionSource`'s causing entity, set by
    /// the first hit or prime that carries one and read by every blast the
    /// cart makes (fuse out, collision, fall).
    pub(crate) ignition: Option<CartIgnition>,
    /// Hopper minecarts: an unpowered activator rail enables them.
    pub(crate) enabled: bool,
    /// Chest minecarts: the loot table rolled into `items` on load, saved
    /// again while the items are still that roll.
    pub(crate) loot: Option<horizon_client::save::PendingContainerLoot>,
    /// `Entity.firstTick`: not ticked yet (saved negated as `HasTicked`).
    pub(crate) first_tick: bool,
    /// `first_tick` as it stood when the cart last ticked, kept for the
    /// tick-end lava pass that runs after the tick cleared the flag itself.
    /// Set at every tick's entry, on the server and rider paths alike.
    pub(crate) first_tick_now: bool,
    /// Where the cart stood right after the move of this tick (the old
    /// behavior's `AbstractMinecart.move` runs `applyEffectsFromBlocks` there);
    /// taken by the fire pass.
    pub(crate) fire_move_at: Option<Vec3>,
    /// `Entity.isInWater` (`wasTouchingWater`): `AbstractMinecart.tick`
    /// updates it after the move (`updateFluidInteraction`), so the move
    /// goes by where the cart was a tick before, and a new cart's first
    /// move is a dry one.
    pub(crate) in_water: bool,
    /// Command block minecarts: the cart's `BaseCommandBlock` (command,
    /// success count, last output, output tracking). The block-only flags of
    /// `CommandBlock` stay unset.
    pub(crate) command: horizon_client::command_block::CommandBlock,
    /// `Entity.tickCount`, which `MinecartCommandBlock.activateMinecart`
    /// measures its `ACTIVATION_DELAY` against.
    pub(crate) tick_count: i32,
    /// Server tick in which the cart last moved under its own tick.
    pub(crate) last_tick: Option<u64>,
    /// `MinecartCommandBlock.lastActivated`.
    pub(crate) last_activated: i32,
    /// An activator rail asked for the command during this tick; it runs once
    /// the cart is back in the level (`command_minecarts.rs`).
    pub(crate) command_due: bool,
    /// Spawner minecarts: the cart's `BaseSpawner` (`Delay`, `SpawnData`,
    /// `SpawnPotentials` and the rest as a spawner block saves them).
    pub(crate) spawner: Option<Box<horizon_client::mobs::spawner::Spawner>>,
    /// The synched `DATA_ID_COMMAND_NAME` and `DATA_ID_LAST_OUTPUT`, which
    /// follow the command block only at `onUpdated`.
    pub(crate) synced_command: String,
    pub(crate) synced_output: String,
    /// `AbstractMinecart.customDisplayBlockState` (`DisplayState`): the block
    /// state's NBT form, resolved against the registry where it draws.
    pub(crate) custom_display: Option<horizon_core::nbt::Tag>,
    /// `AbstractMinecart.customDisplayOffset` (`DisplayOffset`), in sixteenths.
    pub(crate) custom_offset: Option<i32>,
    pub(crate) random: EntityRandom,
    /// Collision boxes cached during this cart's movement.
    pub(crate) near_carts: Option<Box<NearCarts>>,
}
/// `EntityType.MINECART`'s `sized(0.98F, 0.7F)`: float dimensions, widened.
pub const WIDTH: f64 = 0.98_f32 as f64;
pub const HEIGHT: f64 = 0.7_f32 as f64;
/// `EntityEvent.TNT_PRIME`. `MinecartTNT.primeFuse` broadcasts it;
/// `MinecartTNT.handleEntityEvent` answers by calling `primeFuse`.
#[cfg(test)]
pub(crate) const TNT_PRIME_EVENT: i8 = 70;
/// `AbstractMinecart.getDefaultDisplayOffset` (6), in sixteenths of a block, as
/// `MinecartChest` (8) and `MinecartHopper` (1) override it.
#[cfg(test)]
pub(crate) fn default_display_offset(kind: CartKind) -> f64 {
    match kind {
        CartKind::Chest => 8.0,
        CartKind::Hopper => 1.0,
        CartKind::Rideable
        | CartKind::Furnace
        | CartKind::Tnt
        | CartKind::CommandBlock
        | CartKind::Spawner => 6.0,
    }
}
/// `AbstractMinecart.getDisplayOffset`: the saved `DisplayOffset`, else the default.
#[cfg(test)]
pub(crate) fn display_offset(c: &Minecart) -> f64 {
    c.custom_offset
        .map_or_else(|| default_display_offset(c.kind), f64::from)
}

/// World-space envelope of the cart model and its optional displayed block,
/// based on the same root position and display offset used by the renderer.
#[cfg(test)]
pub(crate) fn cart_render_bounds(position: Vec3, offset: f64, has_display: bool) -> Aabb {
    let (bottom, top) = if has_display {
        let display_shift = 0.75 * (offset - 8.0) / 16.0;
        (
            (position.y - 0.5).min(position.y + 0.375 - 0.4 + display_shift),
            (position.y + 0.9).max(position.y + 0.375 + 0.4 + display_shift + 0.9),
        )
    } else {
        (position.y - 0.5, position.y + 0.9)
    };
    Aabb::new(
        Vec3::new(position.x - 1.0, bottom, position.z - 1.0),
        Vec3::new(position.x + 1.0, top, position.z + 1.0),
    )
}
/// A display state that is air shows nothing.
#[cfg(test)]
pub(crate) fn shown_unless_air(
    state: Option<BlockStateId>,
    is_air: impl Fn(BlockStateId) -> bool,
) -> Option<BlockStateId> {
    state.filter(|&s| !is_air(s))
}
/// `readAdditionalSaveData`'s `input.read("DisplayState", CODEC)` is empty
/// when the state does not decode: the cart forgets it (and no longer saves it).
#[cfg(test)]
pub(crate) fn forget_unreadable_display(
    c: &mut Minecart,
    resolves: impl Fn(&horizon_core::nbt::Tag) -> bool,
) {
    if c.custom_display.as_ref().is_some_and(|t| !resolves(t)) {
        c.custom_display = None;
    }
}

/// The carts' and mobs' boxes for one tick's cart pushes (`push_from_cart`,
/// `pickup_from_cart`), so a cart reads its neighbours instead of every cart and
/// every mob of the level. Both answer in slot order, as the scans did.
///
/// The cart grid follows each ticked cart ([`CartIndex::moved`]); it is
/// rebuilt once the list's length changed (a cart gone or added), and dropped
/// after a command, which can move or replace any cart
/// ([`CartIndex::forget_carts`]). The mob grid holds until the mob
/// list's next write ([`ListStamp`]). A native mod's hook can move either kind
/// unseen, so with mods loaded both scans stay.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct CartIndex {
    /// The tick pass over the carts shares a grid for the movement snapshots.
    pub(crate) pass: bool,
    pub(crate) carts: Option<(SeenGrid, Vec<u32>)>,
    /// The grid, and the carts a mob rides.
    pub(crate) mobs: Option<(ListStamp, SeenGrid, FxHashSet<u32>)>,
    pub(crate) near: Vec<u32>,
}
#[cfg(test)]
impl CartIndex {
    pub(crate) fn usable() -> bool {
        mod_api::__private::mods().is_empty()
    }
    /// The cart in slot `i` has these bounds now.
    pub(crate) fn moved(&mut self, i: usize, bounds: Aabb) {
        if let Some((grid, ids)) = &mut self.carts
            && i < ids.len()
        {
            grid.update(i, bounds);
        }
    }
    pub(crate) fn forget_carts(&mut self) {
        self.carts = None;
    }
    /// The slots of the carts whose box may meet `area`, for the cart in slot
    /// `i` (just moved); false: scan them all.
    pub(crate) fn carts_near(
        &mut self,
        carts: &[Minecart],
        i: usize,
        area: Aabb,
        out: &mut Vec<u32>,
    ) -> bool {
        // A slot past the list (the cart was removed under the
        // caller) scans them all; raw, the freshness check below
        // indexed `ids[i]` and panicked the tick.
        if i >= carts.len() {
            return false;
        }
        if !Self::usable() {
            return false;
        }
        // Removing a cart and adding another keeps the length, and
        // replacing one in place keeps every slot: checking only
        // slot `i` and the last id let a replaced middle cart keep
        // its predecessor's grid box, and when that box was far
        // from `area` the new cart never became a candidate, so
        // the stale-id check below never fired and the nearby
        // cart was silently missed. Comparing every id is the
        // same O(n) `SeenGrid::candidates` already walks.
        let fresh = |ids: &[u32]| {
            ids.len() == carts.len()
                && ids.iter().zip(carts).all(|(id, c)| *id == c.id)
        };
        if !self.carts.as_ref().is_some_and(|(_, ids)| fresh(ids)) {
            self.carts = Some((
                SeenGrid::new(carts.iter().map(Minecart::bounds)),
                carts.iter().map(|c| c.id).collect(),
            ));
        }
        let Some((grid, ids)) = &mut self.carts else {
            return false;
        };
        grid.update(i, carts[i].bounds());
        if !grid.candidates(area, out) {
            return false;
        }
        if out.iter().any(|&j| ids[j as usize] != carts[j as usize].id) {
            // A cart was replaced in place: start over next time.
            self.carts = None;
            return false;
        }
        true
    }
    /// The boxes of the other carts that meet `area`, in list order, for the cart in slot `i`;
    /// None: the cart asks the list itself.
    pub(crate) fn near_snapshot(&mut self, carts: &[Minecart], i: usize, area: Aabb) -> Option<NearCarts> {
        if !self.pass {
            return None;
        }
        // Reuse the index's scratch buffer: a fresh `Vec` here
        // allocated (and dropped) a slot list for every cart of
        // every tick pass, while `near` sat unused. The buffer
        // is restored empty on both paths, so its capacity --
        // sized by the widest snapshot so far -- is the only
        // allocation the pass ever pays.
        let mut slots = std::mem::take(&mut self.near);
        slots.clear();
        if !self.carts_near(carts, i, area, &mut slots) {
            slots.clear();
            self.near = slots;
            return None;
        }
        let id = carts[i].id;
        let boxes = slots
            .iter()
            .map(|&j| &carts[j as usize])
            .filter(|o| o.id != id)
            .map(Minecart::bounds)
            .filter(|b| b.intersects(area))
            .collect();
        slots.clear();
        self.near = slots;
        Some(NearCarts { area, boxes })
    }
    /// The slots of the mobs whose box may meet `area` into `out`, and
    /// whether a mob rides cart `cart`; None: scan them all.
    pub(crate) fn mobs_near(
        &mut self,
        mobs: &JoinList<Mob>,
        cart: u32,
        area: Aabb,
        out: &mut Vec<u32>,
    ) -> Option<bool> {
        if !Self::usable() {
            return None;
        }
        if !self
            .mobs
            .as_ref()
            .is_some_and(|(stamp, ..)| *stamp == mobs.stamp())
        {
            let mut mounted = FxHashSet::default();
            let grid = SeenGrid::new(mobs.iter().map(|m| {
                if let Some(v) = m.extra.mount {
                    mounted.insert(v);
                }
                m.bounds()
            }));
            self.mobs = Some((mobs.stamp(), grid, mounted));
        }
        let (_, grid, mounted) = self.mobs.as_ref()?;
        grid.candidates(area, out).then(|| mounted.contains(&cart))
    }
}
/// Where the cart `id` is in `carts`: at `hint` (where it was a moment ago,
/// the usual case while carts tick in order) or found by a scan. A world
/// with hundreds of mineshaft chest carts asked this of every cart several
/// times a tick.
#[cfg(test)]
pub(crate) fn cart_at(carts: &[Minecart], id: u32, hint: usize) -> Option<usize> {
    if carts.get(hint).is_some_and(|c| c.id == id) {
        return Some(hint);
    }
    carts.iter().position(|c| c.id == id)
}
/// `AbstractMinecart.push(entity)` for a non-cart `entity` at `feet`:
/// the push the cart loses (the entity gets a quarter of it back).
pub fn cart_push_from(feet: Vec3, cart: Vec3) -> Option<(f64, f64)> {
    let (xa, za) = (feet.x - cart.x, feet.z - cart.z);
    let dd = xa * xa + za * za;
    // `!(dd >= ..)` rather than `dd < ..`: a NaN separation (corrupt
    // position reaching the pure rule) must read as no push, not as
    // `Some((NaN, NaN))` velocity for the cart and the entity. The
    // finiteness half covers an infinite separation and a finite one
    // so large its square overflows: `xa / d` there is `Inf / Inf`.
    if !dd.is_finite() || !(dd >= f64::from(1.0e-4f32)) {
        return None;
    }
    let d = dd.sqrt();
    let k = f64::from(0.1f32) * 0.5;
    // `pow` was `(1.0 / d).min(1.0)`: under a block apart --
    // the usual push, an entity touching the cart -- `d <= 1`
    // makes that exactly 1, so the reciprocal division was
    // computed only for `min` to discard it, and the `* 1.0`
    // after it was the identity on the finite ratio. Branching
    // on `dd` keeps both arms bit-identical to the old
    // expression (at `dd` just under 1, `d` can round to
    // exactly 1, where the old `pow` is still 1; at `dd` just
    // over 1 the far arm still divides by the actual `d`)
    // without paying that division per push.
    if dd >= 1.0 {
        let pow = 1.0 / d;
        Some((xa / d * pow * k, za / d * pow * k))
    } else {
        Some((xa / d * k, za / d * k))
    }
}
/// `MinecartFurnace.calculateNewPushAlong`: the push is re-aimed along
/// the movement itself (`movement.normalize().scale(push.length())`),
/// whatever angle it had to the movement. Projecting the push onto the
/// movement first would keep an anti-aligned push pointing backwards
/// and collapse a perpendicular push to zero, so a furnace cart pushed
/// against (or across) its travel would never take up the new heading.
#[cfg(test)]
pub(crate) fn push_along(push: Vec3, movement: Vec3) -> Vec3 {
    // Corrupt-input guards, in the rule itself: a non-finite push is
    // no push at all (returning it would poison the cart's velocity
    // with NaN), and the re-aim runs only when both vectors and both
    // lengths are finite — an infinite movement normalizes to
    // NaN components and an overflowing push length scales to them.
    // The movement's full length needs its own check: the
    // horizontal guard does not bound `y`, so a finite movement
    // like `(1, 1e200, 0)` passed it while `normalize` divided by
    // an overflowed infinite length and annihilated the push to
    // zero. A finite push with a corrupt movement is kept as it
    // stands.
    if !(push.x.is_finite() && push.y.is_finite() && push.z.is_finite()) {
        return Vec3::ZERO;
    }
    let push_h = push.horizontal_distance_squared();
    let move_h = movement.horizontal_distance_squared();
    if push_h.is_finite()
        && push_h > 1.0e-4
        && movement.x.is_finite()
        && movement.y.is_finite()
        && movement.z.is_finite()
        && move_h.is_finite()
        && move_h > 0.001
        && movement.length().is_finite()
        && push.length().is_finite()
    {
        movement.normalize().scale(push.length())
    } else {
        push
    }
}
/// The minecart's passenger attachment minus Player.DEFAULT_VEHICLE_ATTACHMENT.
#[cfg(test)]
pub(crate) const SEAT: f64 = PASSENGER_Y - 0.6;
/// The placeholder container key under which an open cart's items live.
pub const CART_KEY_Y: i32 = horizon_client::lan::menu::VEHICLE_KEY_Y;
/// Container-store key cell for a cart's contents: the cart's
/// runtime id split across x/z at `CART_KEY_Y`, far below any
/// real block, so a chest/hopper cart's slots ride the
/// existing container store (open/sync/set, comparator
/// signal) without a second contents owner. Live in
/// `src/server.rs` (`cart_container_pos`, interact open,
/// detector/`container_keep` signal, pop-off spill).
pub fn cart_container_key(runtime_id: i64) -> (i32, i32, i32) {
    (
        runtime_id as i32,
        CART_KEY_Y,
        (runtime_id >> 32) as i32,
    )
}
/// Inverse of `cart_container_key`: the cart runtime id a
/// container-store cell belongs to, `None` for a real block
/// cell. Live in `src/server.rs` (open-container auto-close
/// against the cart's live position, snapshot prune).
pub fn cart_id_from_key(x: i32, y: i32, z: i32) -> Option<i64> {
    (y == CART_KEY_Y)
        .then(|| i64::from(x as u32) | (i64::from(z as u32) << 32))
}
/// Persisted mob tag marking a hopper cart disabled by a
/// powered activator rail (`MinecartHopper.enabled == false`;
/// absence is enabled, the constructor default). Live in
/// `tick_one_vehicle`: activator flips it, transfer reads it.
pub const HOPPER_DISABLED_TAG: &str = "velors:hopper_disabled";
/// `MinecartHopper.enabled` from the disabled tag's presence.
pub fn hopper_enabled(disabled_tag_present: bool) -> bool {
    !disabled_tag_present
}
/// `MinecartHopper` transfer cooldown stored after a
/// one-item move while enabled. Vanilla rate: Java/Horizon
/// pulls one item every tick, Bedrock one item every two
/// ticks (10/s, four times a hopper block) -- harmonized
/// to Bedrock here. The live caller (`tick_hopper_cart`)
/// decrements a positive cooldown at the tick's start and
/// returns, so the stored value is one less than the
/// move period: 1 gives moves two ticks apart. The former
/// 4 gave one item per five ticks (4/s), matching neither
/// edition.
pub const HOPPER_CART_TRANSFER_COOLDOWN: u32 = 1;
/// `MinecartHopper.tryConsumeItems` item-entity suck boxes,
/// copied from Horizon's `hopper_cart_suck` then harmonized
/// to the Bedrock cart position (feet centre): pass 0 is
/// `Hopper.SUCK_AABB` moved to the cart (11/16 above it to
/// two blocks up, half a block sideways), tried only when
/// no container sits above the cart; pass 1 is the cart's
/// own box inflated 0.25 sideways, tried when pass 0 (or
/// the container pull above) took nothing whole. Live in
/// `src/server.rs` `tick_hopper_cart`: each pass walks the
/// dimension's item entities in list order, adds each
/// meeting stack to the cart's container-store entry, and
/// stops at the first taken whole (a partial take leaves
/// the remainder on the item entity and the walk goes on,
/// as Horizon's `suck_item_entities` does).
/// Whether an item entity at `item` (feet centre; its box
/// is 0.25 wide and 0.25 tall) meets the hopper cart's
/// suck box for `pass`: Horizon's strict box intersection
/// (`lo < max && hi > min` on every axis). A corrupt
/// non-finite cart/item position meets nothing, so it is
/// never sucked into the cart (or teleported by a take):
/// the strict comparisons already say so on the corrupt
/// axis (every comparison against NaN is false, and an
/// infinite bound or item edge fails its strict side), so
/// no separate finiteness guard is paid per item entity
/// the caller's walk tests, twice a tick per hopper cart.
pub fn hopper_cart_can_suck(cart: Vec3, item: Vec3, pass: usize) -> bool {
    // The caller walks every item entity in the dimension,
    // twice a tick per hopper cart, and most are far away:
    // reject an unknown pass and a far item on x (then z)
    // before paying for the y bounds, instead of building
    // both box corners up front for every item tested. The
    // bound expressions and strict comparisons are the box
    // form's own, axis order aside, so exact-face and
    // corrupt-position answers are unchanged.
    match pass {
        0 => {
            item.x - 0.125 < cart.x + 0.5
                && item.x + 0.125 > cart.x - 0.5
                && item.z - 0.125 < cart.z + 0.5
                && item.z + 0.125 > cart.z - 0.5
                && item.y < cart.y + 2.0
                && item.y + 0.25 > cart.y + 11.0 / 16.0
        }
        1 => {
            let half = WIDTH / 2.0 + 0.25;
            item.x - 0.125 < cart.x + half
                && item.x + 0.125 > cart.x - half
                && item.z - 0.125 < cart.z + half
                && item.z + 0.125 > cart.z - half
                && item.y < cart.y + HEIGHT
                && item.y + 0.25 > cart.y
        }
        _ => false,
    }
}

/// `OldMinecartBehavior.pushAndPickupEntities`: living entities the cart
/// offers `startRiding` instead of `Entity.push`. Players click to board;
/// iron golems always push; a cart that already has a rider is `isVehicle`.
#[cfg(test)]
pub(crate) fn pickup_instead_of_push(species: Species, is_passenger: bool, cart_is_vehicle: bool) -> bool {
    !cart_is_vehicle && !is_passenger && species != Species::IronGolem
}

/// `EntitySelector.pushableBy` asks `isPushable`: `Shulker` takes no push
/// (`Mob::pushable` leaves it out) but still counts, so a cart offers it
/// `startRiding` like any other living entity.
#[cfg(test)]
pub(crate) fn offered_pickup(pushable: bool, species: Species, alive: bool) -> bool {
    pushable || species == Species::Shulker && alive
}

/// `Shulker.push(Entity)` is empty, so a shulker that is not picked up (it
/// already rides something) neither moves nor slows the cart.
#[cfg(test)]
pub(crate) fn takes_push_from_cart(species: Species) -> bool {
    species != Species::Shulker
}

/// `Entity.canRide` for a cart: the boarding cooldown, and a warden or the
/// wither never rides (`canRide` false).
pub fn can_ride_cart(species: Species, boarding_cooldown: i32) -> bool {
    boarding_cooldown <= 0 && !matches!(species, Species::Warden | Species::Wither)
}

/// `Entity.positionRider` on an `AbstractMinecart`: the seat offset
/// (`cart_seat_offset`) above the cart.
pub fn cart_seat(cart: Vec3, seat_offset: f64) -> Vec3 {
    // A corrupt (non-finite) offset, or a finite one whose addition
    // overflows, seats the rider at the cart's own height instead of
    // teleporting it to a NaN/infinite y.
    let y = cart.y + seat_offset;
    let y = if y.is_finite() || !cart.y.is_finite() {
        y
    } else {
        cart.y
    };
    Vec3::new(cart.x, y, cart.z)
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Shape {
    NorthSouth,
    EastWest,
    AscendingEast,
    AscendingWest,
    AscendingNorth,
    AscendingSouth,
    SouthEast,
    SouthWest,
    NorthWest,
    NorthEast,
}
#[cfg(test)]
impl Shape {
    pub(crate) fn parse(s: &str) -> Self {
        match s {
            "east_west" => Self::EastWest,
            "ascending_east" => Self::AscendingEast,
            "ascending_west" => Self::AscendingWest,
            "ascending_north" => Self::AscendingNorth,
            "ascending_south" => Self::AscendingSouth,
            "south_east" => Self::SouthEast,
            "south_west" => Self::SouthWest,
            "north_west" => Self::NorthWest,
            "north_east" => Self::NorthEast,
            _ => Self::NorthSouth,
        }
    }
    pub(crate) fn is_slope(self) -> bool {
        matches!(
            self,
            Self::AscendingEast | Self::AscendingWest | Self::AscendingNorth | Self::AscendingSouth
        )
    }
    /// `AbstractMinecart.EXITS`.
    pub(crate) fn exits(self) -> ([i32; 3], [i32; 3]) {
        let (w, e, n, s) = ([-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]);
        let below = |v: [i32; 3]| [v[0], -1, v[2]];
        match self {
            Self::NorthSouth => (n, s),
            Self::EastWest => (w, e),
            Self::AscendingEast => (below(w), e),
            Self::AscendingWest => (w, below(e)),
            Self::AscendingNorth => (n, below(s)),
            Self::AscendingSouth => (below(n), s),
            Self::SouthEast => (s, e),
            Self::SouthWest => (s, w),
            Self::NorthWest => (n, w),
            Self::NorthEast => (n, e),
        }
    }
}
#[cfg(test)]
pub(crate) struct Rail {
    pub(crate) name: Arc<str>,
    pub(crate) shape: Shape,
    pub(crate) powered: bool,
}
#[cfg(test)]
impl Minecart {
    /// `Minecart.tick`: stationary rotation does not turn the passenger.
    #[cfg(test)]
    pub(crate) fn accumulate_rotation(&mut self) {
        self.passenger_yaw_delta = 0.0;
        if self.kind == CartKind::Rideable && self.position.subtract(self.previous).length() > 0.01
        {
            // A corrupt (non-finite) yaw or previous yaw is no
            // turn: raw, `NaN % 360.0` poisoned `rotation_offset`
            // for good, so every later finite turn stayed NaN and
            // `rotate_passenger` handed the passenger a NaN yaw.
            // A corrupt stored offset likewise restarts from 0
            // instead of carrying the NaN into the next turn.
            let turn = ((f64::from(self.yaw) - f64::from(self.previous_yaw)) % 360.0) as f32;
            if turn.is_finite() {
                if !self.rotation_offset.is_finite() {
                    self.rotation_offset = 0.0;
                }
                self.rotation_offset += turn;
                self.rotation_offset %= 360.0;
            }
        }
    }
    /// `Minecart.positionRider`: double rotLerp, then round back to float.
    /// Only yaw follows; the player's pitch and manual look remain their own.
    #[cfg(test)]
    pub(crate) fn rotate_passenger(&mut self, yaw: &mut f32) {
        // A corrupt (non-finite) offset is no turn, never a NaN
        // passenger yaw: resync the eased offset to the finite
        // accumulated one (0 when that is corrupt too) so the
        // next finite turn eases from a real heading.
        if !(self.rotation_offset.is_finite() && self.player_rotation_offset.is_finite()) {
            self.player_rotation_offset = if self.rotation_offset.is_finite() {
                self.rotation_offset
            } else {
                0.0
            };
            self.passenger_yaw_delta = 0.0;
            return;
        }
        let mut delta =
            (f64::from(self.rotation_offset) - f64::from(self.player_rotation_offset)) % 360.0;
        if delta >= 180.0 {
            delta -= 360.0;
        }
        if delta < -180.0 {
            delta += 360.0;
        }
        let next = (f64::from(self.player_rotation_offset) + 0.5 * delta) as f32;
        let previous = *yaw;
        *yaw -= next - self.player_rotation_offset;
        self.passenger_yaw_delta = *yaw - previous;
        self.player_rotation_offset = next;
    }
    /// `Entity.onGround`.
    pub(crate) fn on_ground(&self) -> bool {
        self.on_ground
    }
    pub(crate) fn new(id: u32, kind: CartKind, position: Vec3) -> Self {
        Self {
            join: Default::default(),
            attachment_lifetime: Default::default(),
            id,
            kind,
            position,
            previous: position,
            velocity: Vec3::ZERO,
            yaw: 0.0,
            previous_yaw: 0.0,
            pitch: 0.0,
            previous_pitch: 0.0,
            rotation_offset: 0.0,
            player_rotation_offset: 0.0,
            passenger_yaw_delta: 0.0,
            lerp_steps: Vec::new(),
            flipped: false,
            on_rails: false,
            on_ground: false,
            horizontal_collision: false,
            fall_distance: 0.0,
            fall_blast: None,
            stuck: Vec3::ZERO,
            hurt_time: 0,
            hurt_dir: 1,
            damage: 0.0,
            no_gravity: false,
            ticks_frozen: 0,
            cactus_hits: 0,
            lava_cauldron_hits: 0,
            items: vec![None; kind.slots()],
            fuel: 0,
            push: Vec3::ZERO,
            fuse: -1,
            explosion_power: DEFAULT_EXPLOSION_POWER,
            explosion_speed_factor: DEFAULT_EXPLOSION_SPEED_FACTOR,
            ignition: None,
            enabled: true,
            loot: None,
            first_tick: true,
            first_tick_now: false,
            fire_move_at: None,
            in_water: false,
            command: horizon_client::command_block::CommandBlock::default(),
            tick_count: 0,
            last_tick: None,
            last_activated: 0,
            command_due: false,
            // A fresh `BaseSpawner`, as `MinecartSpawner`'s constructor makes.
            spawner: (kind == CartKind::Spawner).then(Default::default),
            synced_command: String::new(),
            synced_output: String::new(),
            custom_display: None,
            custom_offset: None,
            random: EntityRandom::own(horizon_client::random_source::entity()),
            near_carts: None,
        }
    }
    pub(crate) fn bounds(&self) -> Aabb {
        let (w, p) = (WIDTH / 2.0, self.position);
        Aabb::new(
            Vec3::new(p.x - w, p.y, p.z - w),
            Vec3::new(p.x + w, p.y + HEIGHT, p.z + w),
        )
    }
    /// The horizontal speed as `sqrt(x * x + z * z)`: `hypot` rounds differently in the last
    /// bit when both components are set (a cart on a curve or a diagonal push).
    pub(crate) fn horizontal(&self) -> f64 {
        self.velocity.horizontal_distance()
    }
    /// `AbstractContainerMenu.getRedstoneSignalFromContainer` of `slots`.
    #[cfg(test)]
    pub(crate) fn container_signal(slots: &[Option<ItemStack>], items: &Items) -> i32 {
        let counts: Vec<Option<(i32, i32)>> = slots.iter().map(|s| {
            s.as_ref().map(|s| {
                (s.count, items.get(&s.item).map_or(64, |i| i.max_stack))
            })
        }).collect();
        container_signal(&counts)
    }
}
/// `AbstractContainerMenu.getRedstoneSignalFromContainer` over
/// `(count, max_stack)` slots: fullness fraction, then
/// `Mth.lerpDiscrete(total, 0, 15)`. Single owner; the local
/// `containers::vehicle_container_signal` duplicate is deleted.
pub fn container_signal(slots: &[Option<(i32, i32)>]) -> i32 {
    let mut total = 0.0f32;
    for &(count, max) in slots.iter().flatten() {
        // A corrupt count (negative, or past its stack cap) must not
        // push the signal outside 0..=15: clamp each slot's fullness
        // to empty..full, as `container_keep` already clamps
        // the signal itself. A corrupt non-positive stack cap has
        // no fullness to measure: raw, a `.max(1)` denominator read
        // one item in such a slot as a completely full slot.
        // A positive cap is the denominator as it stands, uncapped:
        // vanilla divides by the stack's own max (Java's
        // `max_stack_size` component runs past 64, to 99), so a
        // 64-of-99 slot is two-thirds full, not full; the
        // empty/full branches below bound a corrupt count.
        // An empty/corrupt slot (non-positive count or cap)
        // adds exactly nothing, so it pays neither the cap
        // test's second half nor an f32 add of 0.0: `total`
        // starts at +0.0 and every term added below is finite
        // and positive, so it is never NaN or -0.0 and the
        // skipped `+= 0.0` was the identity, bit for bit.
        // The slot still counts in the denominator below
        // (`slots.len()`), so the dilution is unchanged --
        // the usual chest cart is mostly empty slots, tested
        // here every tick.
        if count > 0 && max > 0 {
            // Full slots need no division: their clamped
            // fullness is exactly 1 (a count past the cap
            // clamps to 1), and a partial slot's ratio already
            // lies in 0..=1, so the clamp was the identity
            // there. Same total, bit for bit, without an f32
            // divide per full slot of every container cart,
            // every tick.
            total += if count >= max {
                1.0
            } else if max == 64 {
                // The common stack caps are powers of two, so
                // scaling by the exact reciprocal is bit-for-bit
                // the division without an f32 divide for
                // every partial slot of every container cart,
                // every tick; other caps keep the division.
                count as f32 * (1.0 / 64.0)
            } else if max == 16 {
                count as f32 * (1.0 / 16.0)
            } else {
                count as f32 / max as f32
            };
        }
    }
    // The steady states need no division or floor: an empty
    // cart's total is exactly 0 (ratio 0, signal 0, the
    // no-slots case included), and a completely full one's
    // total equals its slot count as an `f32`, so the ratio
    // below would be exactly 1 (floor 14, plus 1, clamped
    // to 15). Every partial total still takes the division.
    if total == 0.0 {
        return 0;
    }
    if total == slots.len() as f32 {
        return 15;
    }
    total /= slots.len().max(1) as f32;
    ((total * 14.0).floor() as i32 + i32::from(total > 0.0)).clamp(0, 15)
}
/// `AbstractMinecartContainer.applyNaturalSlowdown`'s keep factor, in the
/// float arithmetic vanilla uses: 0.98 plus a thousandth per empty step of the
/// comparator signal (none while a loot table is still unrolled), times 0.95
/// in water.
pub fn container_keep(signal: i32, loot_pending: bool, in_water: bool) -> f64 {
    let mut keep = 0.98_f32;
    if !loot_pending {
        // A comparator signal is 0..=15; clamp here, in the rule
        // itself, so no caller has to pre-guard it: raw, `15 - signal`
        // overflows at `i32::MIN` (panic in debug, wrap in release)
        // and an out-of-range signal pushes the keep factor past 1,
        // turning natural slowdown into a speedup.
        keep += (15 - signal.clamp(0, 15)) as f32 * 0.001_f32;
    }
    if in_water {
        keep *= 0.95_f32;
    }
    f64::from(keep)
}
/// Whether a cart counts as in water for `container_keep`'s
/// `isInWater` factor, from the block names at its feet cell
/// and the cell above (the cart is `HEIGHT` 0.7 tall, so those
/// two cells are the ones its box meets; same feet/head scan
/// the server's player water check uses). Water, flowing
/// water and bubble columns count, and so do the
/// water-carrier plants (kelp / kelp_plant / seagrass /
/// tall_seagrass carry source water, as the server's
/// `bedrock_is_water_block` fluid set reads them): a cart
/// whose feet/head cell is kelp or seagrass is in water,
/// not dry. A waterlogged rail cell
/// reads as the rail, not water, so a cart on a submerged
/// rail counts only once water reaches its feet/head cell.
/// Live in `tick_one_vehicle`, which feeds the result to
/// `container_keep` instead of the former hardcoded `false`
/// (a chest/hopper cart rolling through water now actually
/// takes the 0.95 slowdown). `loot_pending` stays `false`
/// there: Bedrock cart contents carry no unrolled loot table,
/// so that arm remains data-absent, not faked.
///
/// Live cell names may carry their state inline
/// (`minecraft:kelp[age=25]`, `minecraft:water[liquid_depth=0]`,
/// as the rail and player water predicates already accept):
/// identity is the name before the `[`, so a state-carrying
/// water cell is wet, not dry. Bare and `minecraft:` spellings
/// count; a foreign namespace is never guessed to be vanilla
/// water.
pub fn cart_in_water(feet_block: &str, above_block: &str) -> bool {
    fn is_water_name(name: &str) -> bool {
        // Fast reject for the dry names a cart actually sits
        // in (`minecraft:rail...`, `minecraft:air`, and the
        // same-first-letter dry blocks around a track --
        // stone, sand, snow, torch, terracotta, fence,
        // bedrock), twice a tick per container cart: every
        // wet name below starts with one of these two-letter
        // pairs, bare or after `minecraft:` (colon at byte 9,
        // pair at bytes 10..12), so a name with neither shape
        // is dry on two bytes alone, without paying the
        // ten-byte `minecraft:` prefix comparison, scanning
        // for its inline state, or comparing against all
        // seven names. The first byte picks the shape: no
        // bare wet name starts with `m`, and no prefixed wet
        // name starts with anything else, so a prefixed name
        // -- the live form -- tests only its pair at bytes
        // 10..12 instead of first failing the bare pair on
        // `mi` and then testing that pair anyway, and a
        // foreign prefix starting with another letter
        // (`abcdefghi:water`) now rejects on its bare pair
        // instead of passing to the exact match; either way
        // it stays dry. A name that passes is still matched
        // exactly below, so a foreign `m` prefix that merely
        // puts a wet pair at bytes 10..12 (`mxxxxxxx:water`)
        // stays dry, and a bare wet name whose state carries
        // a colon still passes on its opening pair.
        fn wet_pair(pair: &[u8]) -> bool {
            matches!(
                pair,
                [b'w', b'a']
                    | [b'f', b'l']
                    | [b'b', b'u']
                    | [b'k', b'e']
                    | [b's', b'e']
                    | [b't', b'a']
            )
        }
        let bytes = name.as_bytes();
        let passes = if bytes.first() == Some(&b'm') {
            bytes.get(9) == Some(&b':')
                && wet_pair(bytes.get(10..12).unwrap_or(&[]))
        } else {
            wet_pair(bytes.get(..2).unwrap_or(&[]))
        };
        if !passes {
            return false;
        }
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        // An exact wet name needs no state scan; otherwise
        // the identity is the head before `[`. Matching that
        // head exactly subsumes the old bare-name colon
        // check: no wet name contains a colon, so a foreign
        // `custom:water` or a `water:foo[...]` head never
        // equals one, while a colon inside the state
        // (`water[note=a:b]`) still reads wet.
        let wet = |s: &str| {
            matches!(
                s,
                "water"
                    | "flowing_water"
                    | "bubble_column"
                    | "kelp"
                    | "kelp_plant"
                    | "seagrass"
                    | "tall_seagrass"
            )
        };
        wet(short)
            || short
                .split_once('[')
                .is_some_and(|(head, _)| wet(head))
    }
    is_water_name(feet_block) || is_water_name(above_block)
}
#[cfg(test)]
pub(crate) struct CartModels {
    pub(crate) models: HashMap<CartKind, Part>,
}
#[cfg(test)]
impl CartModels {
    pub(crate) fn load(document: Option<&horizon_client::mobs::EntityModelDocument>) -> Self {
        let kinds = [
            CartKind::Rideable,
            CartKind::Chest,
            CartKind::Hopper,
            CartKind::Furnace,
            CartKind::Tnt,
            CartKind::CommandBlock,
            CartKind::Spawner,
        ];
        let models = kinds
            .into_iter()
            .filter_map(|k| document?.model(&format!("{}#main", k.id())).map(|m| (k, m)))
            .collect();
        Self { models }
    }
}
/// Saving and loading.
#[cfg(test)]
impl Minecart {
    pub(crate) fn to_nbt(
        &self,
        uuid: [i32; 4],
        raw: Option<&horizon_core::nbt::Tag>,
    ) -> horizon_core::nbt::Tag {
        use horizon_core::nbt::{JavaString, Tag};
        let mut tag = horizon_client::entity_nbt::vehicle_to_nbt(
            self.kind.id(),
            self.position,
            self.velocity,
            [self.yaw, self.pitch],
            (self.on_ground, self.fall_distance),
            uuid,
            raw,
        );
        horizon_client::entity_nbt::write_saved_flags(&mut tag, self.on_ground, self.no_gravity);
        if let Tag::Compound(map) = &mut tag {
            // ContainerEntity.addChestVehicleSaveData belongs only to the
            // container subclasses, never to a plain or specialized cart.
            if self.kind.slots() == 0 {
                map.remove(&JavaString::from("Items"));
            }
            if self.kind == CartKind::CommandBlock {
                // `CustomName` is the command block's own key on
                // this cart (the cart body has no separate entity
                // name field, and `load` reads it into
                // `command.custom_name`): remove the raw one like
                // `LastOutput`/`LastExecution`, so the match below
                // re-puts the live name and a cleared name does
                // not resurrect the stale raw one.
                for key in ["LastOutput", "LastExecution", "CustomName"] {
                    map.remove(&JavaString::from(key));
                }
            }
            map.remove(&JavaString::from("DisplayOffset"));
            map.remove(&JavaString::from("DisplayState"));
            map.remove(&JavaString::from("explosion_power"));
            map.remove(&JavaString::from("explosion_speed_factor"));
            // Subclass save keys belong only to their kind, as with
            // `Items` above: a raw tag carrying another kind's keys
            // (a corrupt or converted save) must not re-save them on
            // a cart whose `addAdditionalSaveData` never writes them.
            // The owning kinds re-put their keys in the match below.
            if self.kind != CartKind::Hopper {
                map.remove(&JavaString::from("Enabled"));
            }
            if self.kind != CartKind::Furnace {
                for key in ["PushX", "PushZ", "Fuel"] {
                    map.remove(&JavaString::from(key));
                }
            }
            if self.kind != CartKind::Tnt {
                map.remove(&JavaString::from("fuse"));
            }
            // Same for the command-block and spawner subclasses:
            // their keys in a raw tag belong only to those kinds
            // (the owning kinds re-put theirs in the match below;
            // `CustomName` stays for the other kinds as the
            // entity's own key, and for a command cart it was
            // removed above and re-put from `command` below).
            // The block-only flags (`powered`/`conditionMet`/
            // `auto`) are never a cart's keys at all -- the
            // command arm filters them out of `command.save()`,
            // so a raw tag must not smuggle them back in. A
            // spawner cart's `SpawnData` is likewise removed
            // first: its save re-puts it only while a next spawn
            // is set, so a stale raw one must not survive a
            // spawner that has none.
            if self.kind != CartKind::CommandBlock {
                for key in [
                    "Command",
                    "SuccessCount",
                    "TrackOutput",
                    "LastOutput",
                    "UpdateLastExecution",
                    "LastExecution",
                ] {
                    map.remove(&JavaString::from(key));
                }
            }
            for key in ["powered", "conditionMet", "auto"] {
                map.remove(&JavaString::from(key));
            }
            if self.kind != CartKind::Spawner {
                for key in [
                    "Delay",
                    "MinSpawnDelay",
                    "MaxSpawnDelay",
                    "SpawnCount",
                    "MaxNearbyEntities",
                    "RequiredPlayerRange",
                    "SpawnRange",
                    "SpawnPotentials",
                ] {
                    map.remove(&JavaString::from(key));
                }
            }
            map.remove(&JavaString::from("SpawnData"));
            put_ticks_frozen(map, self.ticks_frozen);
            let loaded_fire = map
                .get(&JavaString::from("Fire"))
                .and_then(horizon_client::nbt_path::int_value)
                .unwrap_or(0) as i16;
            let mut put = |k: &str, v: Tag| {
                map.insert(JavaString::from(k), v);
            };
            put("FlippedRotation", Tag::Byte(i8::from(self.flipped)));
            // Entity saves `HasTicked` as the negation of firstTick
            // (`putBoolean("HasTicked", !firstTick)`): a cart that has
            // ticked writes 1, a fresh one 0. Writing first_tick itself
            // inverted the flag for every other reader (a vanilla save's
            // normal HasTicked=1 loaded back as never-ticked). A cart
            // that is not on fire never burns: Entity.move sets
            // -getFireImmuneTicks(), 0 for all but players. One loaded
            // on fire stays so, with no baseTick to count its fire
            // ticks down.
            put("HasTicked", Tag::Byte(i8::from(!self.first_tick)));
            put("Fire", Tag::Short(loaded_fire.max(0)));
            // addAdditionalSaveData: the offset only off its default, the state only when set.
            if let Some(offset) = self.custom_offset
                && f64::from(offset) != default_display_offset(self.kind)
            {
                put("DisplayOffset", Tag::Int(offset));
            }
            if let Some(state) = &self.custom_display {
                put("DisplayState", state.clone());
            }
            match self.kind {
                CartKind::Chest | CartKind::Hopper => {
                    put("Items", horizon_client::save::encode_items(&self.items));
                    if self.kind == CartKind::Hopper {
                        put("Enabled", Tag::Byte(i8::from(self.enabled)));
                    }
                }
                CartKind::Furnace => {
                    put("PushX", Tag::Double(self.push.x.to_bits()));
                    put("PushZ", Tag::Double(self.push.z.to_bits()));
                    put("Fuel", Tag::Short(self.fuel as i16));
                }
                // MinecartTNT.addAdditionalSaveData: the powers only off their defaults.
                CartKind::Tnt => {
                    put("fuse", Tag::Int(self.fuse));
                    for (key, value, default) in [
                        (
                            "explosion_power",
                            self.explosion_power,
                            DEFAULT_EXPLOSION_POWER,
                        ),
                        (
                            "explosion_speed_factor",
                            self.explosion_speed_factor,
                            DEFAULT_EXPLOSION_SPEED_FACTOR,
                        ),
                    ] {
                        if value != default {
                            put(key, Tag::Float(value.to_bits()));
                        }
                    }
                }
                // BaseCommandBlock.save, `CustomName` included:
                // it is this cart's only name owner (above), so
                // filtering it out dropped a name set in memory
                // whenever no raw tag carried one.
                CartKind::CommandBlock => {
                    for (key, value) in self.command.save() {
                        if !matches!(key, "powered" | "conditionMet" | "auto") {
                            put(key, value);
                        }
                    }
                }
                // BaseSpawner.save: the delays, ranges, SpawnData and SpawnPotentials.
                CartKind::Spawner => {
                    if let Some(spawner) = &self.spawner {
                        for (key, value) in
                            horizon_client::mobs::spawner::SpawnerExt::save(&**spawner)
                        {
                            put(key, value);
                        }
                    }
                }
                CartKind::Rideable => {}
            }
            map.remove(&JavaString::from("LootTable"));
            map.remove(&JavaString::from("LootTableSeed"));
            // The pending-loot overlay belongs only to the
            // container subclasses, like `Items` above: `load`
            // clears `loot` on a non-container kind, but a stale
            // one left in memory on a plain/specialized cart
            // still re-saved its `LootTable`/`LootTableSeed`
            // here -- the one subclass save arm with no kind
            // guard, writing keys that cart's
            // `addAdditionalSaveData` never writes.
            if self.kind.slots() > 0
                && let Some(pending) = &self.loot
            {
                let items = map.get(&"Items".into()).cloned();
                pending.write_tags(map);
                if self.items.iter().any(Option::is_some) {
                    map.extend(items.map(|items| ("Items".into(), items)));
                }
            }
        }
        tag
    }
    pub(crate) fn from_nbt(tag: &horizon_core::nbt::Tag, id: u32, kind: CartKind) -> Option<Self> {
        let (position, _, _) = horizon_client::entity_nbt::boat_from_nbt(tag)?;
        let mut c = Self::new(id, kind, position);
        c.load(tag)?;
        Some(c)
    }
    /// `Entity.load` on this cart: the saved fields are read over the live
    /// ones, the rest (riders, lerp, hurt state) stays; its kind never changes.
    /// `None`, with nothing changed, when the compound has no position.
    pub(crate) fn load(&mut self, tag: &horizon_core::nbt::Tag) -> Option<()> {
        use horizon_core::nbt::Tag;
        let (position, velocity, yaw) = horizon_client::entity_nbt::boat_from_nbt(tag)?;
        let kind = self.kind;
        let c = self;
        c.position = position;
        c.previous = position;
        c.velocity = velocity;
        c.yaw = yaw;
        c.previous_yaw = yaw;
        c.no_gravity = horizon_client::entity_nbt::flag(tag, "NoGravity");
        c.on_ground = horizon_client::entity_nbt::flag(tag, "OnGround");
        c.pitch = horizon_client::entity_nbt::rotation(tag)[1];
        c.previous_pitch = c.pitch;
        // ValueInput's numeric getters take any NumericTag: getIntOr is its
        // intValue, getShortOr the low 16 bits of it, getBooleanOr
        // `byteValue() != 0` (the low 8), getDoubleOr its doubleValue.
        let int = |k: &str| tag.get(k).and_then(horizon_client::nbt_path::int_value);
        let flag = |k: &str, default: bool| int(k).map_or(default, |v| v as i8 != 0);
        let double = |k: &str| match tag.get(k) {
            Some(Tag::Byte(v)) => f64::from(*v),
            Some(Tag::Short(v)) => f64::from(*v),
            Some(Tag::Int(v)) => f64::from(*v),
            Some(Tag::Long(v)) => *v as f64,
            Some(Tag::Float(v)) => f64::from(f32::from_bits(*v)),
            Some(Tag::Double(v)) => f64::from_bits(*v),
            _ => 0.0,
        };
        // Entity.load: OnGround and fall_distance, as saved.
        (c.on_ground, c.fall_distance) = horizon_client::entity_nbt::ground_from_nbt(tag);
        c.ticks_frozen = saved_ticks_frozen(tag);
        c.flipped = flag("FlippedRotation", false);
        // Entity.load: `firstTick = !getBooleanOr("HasTicked", false)`,
        // so an absent key (an old save) reads as never ticked.
        c.first_tick = !flag("HasTicked", false);
        if kind.slots() > 0 {
            c.loot = horizon_client::save::PendingContainerLoot::from_tag(tag);
            c.items = if c.loot.is_some() {
                vec![None; kind.slots()]
            } else {
                horizon_client::save::decode_items(tag.get("Items"), kind.slots())
            };
        } else {
            // A non-container kind owns no contents: stale items
            // or an unrolled loot table left in memory would
            // outlive the load while `to_nbt` strips their keys,
            // so the live cart and its save would disagree.
            c.items.clear();
            c.loot = None;
        }
        // Each subclass's readAdditionalSaveData reads only its own
        // keys: a foreign key in the tag (corrupt or converted save)
        // leaves the constructor default, it does not arm a plain
        // cart with a fuse or disable a chest cart. The same reset
        // applies to state already in memory on a non-owning kind
        // (explosion powers, command/synced strings, spawner
        // below), as `enabled`/`fuel`/`push`/`fuse` already do.
        c.enabled = kind != CartKind::Hopper || flag("Enabled", true);
        c.fuel = if kind == CartKind::Furnace {
            int("Fuel").map_or(0, |v| i32::from(v as i16))
        } else {
            0
        };
        // readAdditionalSaveData: the saved push has no y.
        c.push = if kind == CartKind::Furnace {
            Vec3::new(double("PushX"), 0.0, double("PushZ"))
        } else {
            Vec3::ZERO
        };
        c.fuse = if kind == CartKind::Tnt {
            int("fuse").unwrap_or(-1)
        } else {
            -1
        };
        if kind == CartKind::Tnt {
            // MinecartTNT.readAdditionalSaveData: getFloatOr, kept to 0..128.
            let float = |k: &str, default: f32| match tag.get(k) {
                Some(Tag::Float(v)) => f32::from_bits(*v),
                Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
                Some(Tag::Long(v)) => *v as f32,
                Some(other) => {
                    horizon_client::nbt_path::int_value(other).map_or(default, |v| v as f32)
                }
                None => default,
            };
            // `clamp` passes NaN through, so a corrupt saved NaN
            // would survive the 0..128 bound, re-save itself
            // (`NaN != default`), and poison any blast power
            // computed from the field; it reads as the default,
            // as a missing key does. Infinities still clamp.
            let bounded = |k: &str, default: f32| {
                let v = float(k, default);
                if v.is_nan() { default } else { v.clamp(0.0, 128.0) }
            };
            c.explosion_power = bounded("explosion_power", DEFAULT_EXPLOSION_POWER);
            c.explosion_speed_factor =
                bounded("explosion_speed_factor", DEFAULT_EXPLOSION_SPEED_FACTOR);
        } else {
            c.explosion_power = DEFAULT_EXPLOSION_POWER;
            c.explosion_speed_factor = DEFAULT_EXPLOSION_SPEED_FACTOR;
        }
        // readAdditionalSaveData: DisplayState, DisplayOffset (default offset when absent).
        c.custom_display = tag.get("DisplayState").cloned();
        c.custom_offset = int("DisplayOffset");
        if kind == CartKind::CommandBlock {
            c.command = horizon_client::command_block::CommandBlock::load(tag);
            // MinecartCommandBlock.readAdditionalSaveData sets the synched command.
            // A changed value invokes onSyncedDataUpdated -> setCommand, resetting successes.
            if c.synced_command != c.command.command {
                c.synced_command.clone_from(&c.command.command);
                c.command.set_command(&c.synced_command);
            }
            c.synced_output = c.command.last_output_string();
        } else {
            c.command = horizon_client::command_block::CommandBlock::default();
            c.synced_command.clear();
            c.synced_output.clear();
        }
        // MinecartSpawner.readAdditionalSaveData: BaseSpawner.load.
        if kind == CartKind::Spawner {
            c.spawner = Some(Box::new(horizon_client::mobs::spawner::SpawnerExt::load(
                tag,
            )));
        } else {
            c.spawner = None;
        }
        Some(())
    }
}

/// `MinecartTNT` default explosion powers
/// (`explosionPowerBase`/`explosionSpeedFactor`).
const DEFAULT_EXPLOSION_POWER: f32 = 4.0;
const DEFAULT_EXPLOSION_SPEED_FACTOR: f32 = 1.0;

/// `MinecartTNT.explode(speedSqr)`: the blast power is the
/// base plus a random gain with the cart's speed --
/// `base + random * speedFactor * 1.5 * min(sqrt(speedSqr), 5)`
/// -- harmonized to the Bedrock explode call's `f64` power
/// (Java casts to float). `random_unit` is the caller's
/// `random.nextDouble()` in `0..1`. Live in
/// `tick_one_vehicle`: both the primed-fuse blast and the
/// collision detonation take this power; the former local
/// flat 4.0 at the fuse explode call is deleted. Corrupt
/// inputs read as a cart at rest with no gain, never a
/// NaN/infinite power for the explosion to propagate.
pub fn tnt_explosion_power(speed_sqr: f64, random_unit: f64) -> f64 {
    let speed = if speed_sqr.is_finite() && speed_sqr > 0.0 {
        speed_sqr.sqrt().min(5.0)
    } else {
        0.0
    };
    let random = if random_unit.is_finite() {
        random_unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    f64::from(DEFAULT_EXPLOSION_POWER)
        + random * f64::from(DEFAULT_EXPLOSION_SPEED_FACTOR) * 1.5 * speed
}

/// `VehicleEntity.hurtServer`'s destroy test: a creative player, damage past
/// 40, or (`MinecartTNT.shouldSourceDestroy`) fire or an explosion hitting a
/// TNT cart.
pub fn cart_is_destroyed(creative: bool, damage: f32, ignites_tnt: bool) -> bool {
    // Non-finite damage is corrupt input, not a killing blow: NaN
    // already failed `> 40.0`, but `+Inf` passed it. Creative and
    // ignition still destroy, as the callers' own guards assume.
    creative || (damage.is_finite() && damage > 40.0) || ignites_tnt
}

/// `VehicleEntity` hurt state without a `Minecart` body:
/// `DATA_ID_HURT`/`DATA_ID_HURTDIR` and the accumulated
/// `damage` (`Minecart::hurt_time`/`hurt_dir`/`damage` in
/// the demoted state body above). Production caller:
/// stored on `Mob::cart_hurt`, fed by the server attack
/// path, worn off in `server::tick_one_vehicle` -- a
/// survival hit no longer pops the cart instantly; it
/// breaks only past the vanilla damage threshold
/// ([`cart_is_destroyed`]) or in creative, exactly as
/// `boats::BoatHurt` does for hulls. A TNT cart lit by
/// fire/an explosion (`shouldSourceDestroy`) breaks at
/// once through the same test's `ignites_tnt` arm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CartHurt {
    time: i32,
    dir: i32,
    damage: f32,
}
impl Default for CartHurt {
    fn default() -> Self { Self { time: 0, dir: 1, damage: 0.0 } }
}
impl CartHurt {
    /// One hit of `amount` (vanilla `VehicleEntity.hurtServer`:
    /// flip hurt direction, hurt time 10,
    /// `damage += amount * 10`); returns true when the cart
    /// breaks ([`cart_is_destroyed`]: creative, accumulated
    /// damage past 40, or `ignites_tnt`). A
    /// negative/non-finite amount is no hit at all in
    /// survival and does not light a TNT cart either, but a
    /// zero-amount fire/explosion hit still destroys a TNT
    /// cart: vanilla checks `shouldSourceDestroy` before the
    /// amount, as [`cart_is_destroyed`] already does -- raw,
    /// the amount guard below returned first, so such a hit
    /// (an explosion at the edge of its radius dealing 0)
    /// left the cart standing where the destroy test alone
    /// said it breaks.
    pub fn hurt(&mut self, amount: f32, creative: bool, ignites_tnt: bool) -> bool {
        if creative || (ignites_tnt && amount == 0.0) { return true; }
        if !amount.is_finite() || amount <= 0.0 { return false; }
        self.dir = -self.dir.signum().clamp(-1, 1);
        if self.dir == 0 { self.dir = -1; }
        self.time = 10;
        // Vanilla wear-off (below) can leave `damage`
        // negative (down to just above -1) after a
        // fractional hit, and the next hit accumulates
        // from there; clamping the stored value to 0 here
        // (and in `wear_off`) erased that credit, so a
        // cart worn past zero broke one hit sooner than
        // vanilla (as `boats::BoatHurt` already keeps).
        // A corrupt stored value below -1 keeps only the
        // most credit vanilla can hold.
        let base = if self.damage.is_finite() { self.damage.max(-1.0) } else { 0.0 };
        self.damage = (base + amount * 10.0).min(f32::MAX);
        cart_is_destroyed(false, self.damage, ignites_tnt)
    }
    /// `AbstractMinecart.tick`: hurt wobble and damage wear off.
    /// Vanilla decrements `damage` only while it is
    /// positive, so a fractional remainder wears past zero
    /// to a negative credit (above -1) the next hit
    /// accumulates from, instead of stopping at 0.
    pub fn wear_off(&mut self) {
        // Saturating: a corrupt stored time at `i32::MIN`
        // must wear off to 0, not overflow-panic the tick.
        self.time = self.time.saturating_sub(1).max(0);
        if !self.damage.is_finite() {
            self.damage = 0.0;
        } else if self.damage > 0.0 {
            self.damage -= 1.0;
        } else {
            // Already worn out: keep the negative credit,
            // bounded to what vanilla wear-off can leave;
            // exactly 0 stays 0 (no decrement at zero).
            self.damage = self.damage.max(-1.0);
        }
    }
}

/// `MinecartTNT.tick`'s collision detonation: a cart still moving at a tenth
/// of a block a tick or more when a block stops it blows up.
pub fn tnt_ignites_by_collision(horizontal_collision: bool, speed_sqr: f64) -> bool {
    // A corrupt non-finite speed must not detonate the cart: NaN
    // already failed the comparison, but `+Inf` passed it.
    horizontal_collision && speed_sqr.is_finite() && speed_sqr >= 0.009_999_999_776_482_582
}

/// NewMinecartBehavior's `(float) (Math.atan2(y, x) * 180.0 / Math.PI)` before
/// the cast: HotSpot's atan2, multiplied then divided in Java's order.
#[cfg(test)]
pub(crate) fn java_degrees(y: f64, x: f64) -> f64 {
    // Corrupt non-finite input reads as no turn, never a NaN yaw
    // (`atan2(Inf, Inf)` is NaN) for the caller to propagate.
    if !(y.is_finite() && x.is_finite()) {
        return 0.0;
    }
    horizon_core::jmath::atan2(y, x) * 180.0 / std::f64::consts::PI
}

/// `MinecartFurnace.addFuel`: Java int arithmetic, so a fuel a mod set near
/// `i32::MAX` wraps negative and takes more.
pub fn furnace_fuel_after(fuel: i32) -> Option<i32> {
    let next = fuel.wrapping_add(3600);
    (next <= 32000).then_some(next)
}

/// `MinecartFurnace.getMaxSpeed`: half the behavior's speed, three quarters
/// in water.
#[cfg(test)]
pub(crate) fn furnace_speed(c: &Minecart, base: f64) -> f64 {
    if c.kind == CartKind::Furnace {
        base * if c.in_water { 0.75 } else { 0.5 }
    } else {
        base
    }
}
#[cfg(test)]
horizon_client::impl_joined!(Minecart);
#[cfg(test)]
horizon_mod_runtime::impl_attachment_lifetime!(Minecart);
#[cfg(test)]
impl horizon_client::entity_rules::EntityRules for Minecart {
    fn is_no_gravity(&self) -> bool {
        self.no_gravity
    }
    /// `AbstractMinecart.getDefaultGravity`.
    fn get_default_gravity(&self) -> f64 {
        if self.in_water { 0.005 } else { 0.04 }
    }
}


/// Rail movement decision core: the single owner of the pure
/// arithmetic the Bedrock vehicle tick applies on a rail. Values
/// are the tick's former inline constants, unchanged; cart state,
/// collision and events stay local in `src/server.rs`.
/// Whether a Bedrock `rail_direction` runs east-west: 1/2/3 are
/// east-west (2/3 ascending), 0/4/5 north-south (4/5 ascending),
/// curves 6-9 follow the dominant velocity axis.
pub fn rail_axis_x(direction: i64, vel_x: f64, vel_z: f64) -> bool {
    match direction {
        1 | 2 | 3 => true,
        0 | 4 | 5 => false,
        // A corrupt (non-finite) component has no magnitude: raw,
        // `finite >= NaN` is false, so a NaN z would pick the z
        // axis and hand the tick that NaN as its speed even when
        // the x component is a perfectly good travel speed.
        _ => {
            let mag = |v: f64| if v.is_finite() { v.abs() } else { 0.0 };
            mag(vel_x) >= mag(vel_z)
        }
    }
}
/// Rider push along the rail: forward input past the dead zone
/// adds `0.012` in the look direction's rail sign; `None` inside
/// the dead zone (no push this tick).
pub fn rider_rail_push(input_fwd: f64, look_along: f64) -> Option<f64> {
    // A corrupt (non-finite) input or look direction is no push,
    // never a NaN speed for the tick to propagate into velocity
    // and position (same guard as `cart_push_from`).
    // `look_along == 0.0` (driver looking across the rail) is also
    // no push: `f64::signum(0.0)` is `1.0`, which would shove the
    // cart in the +rail direction for a perpendicular look.
    (input_fwd.is_finite()
        && look_along.is_finite()
        && look_along != 0.0
        && input_fwd.abs() > 0.05)
        // Forward input is a -1..=1 axis; clamp it in the rule so
        // a corrupt/cheat packet value cannot turn the 0.012
        // nudge into an unbounded speed before the rail cap.
        .then(|| input_fwd.clamp(-1.0, 1.0) * look_along.signum() * 0.012)
}
/// Powered-rail step (`OldMinecartBehavior`'s powered-rail arm):
/// powered boosts `0.06` along the travel sign only once the cart
/// is actually moving (horizontal speed past `0.01`; a stopped
/// cart is launched by a solid block behind it, which the caller
/// does not model, so it stays stopped here instead of taking an
/// arbitrary `+0.06` from `signum(0.0)`); unpowered stops the
/// cart outright only when the entering speed is under `0.03`
/// and otherwise brakes it to half (`OldMinecartBehavior`'s
/// halt arm checks the horizontal speed before halving), so a
/// cart entering at `0.03..0.06` still rolls this tick at its
/// halved `0.015..0.03` instead of stopping a tick early.
/// The driver's look alone never
/// launches or reverses the cart: the caller passes it whenever
/// a driver sits in the cart, input or not, so a former kick to
/// `0.05` in the look sign auto-launched a stopped cart with no
/// input and reversed a near-stopped one whose rider pressed
/// backward (`rider_rail_push` had just put `-0.012` in `speed`).
/// Real rider input needs no kick: that push is already in
/// `speed` and past the `0.01` threshold, so it still boosts.
/// The look parameter stays for the caller's signature.
pub fn powered_rail_step(speed: f64, powered: bool, _driver_look_along: Option<f64>) -> f64 {
    // A corrupt non-finite speed reads as stopped: it may not
    // hand the tick a NaN/infinite speed to propagate.
    // `+ 0.0` normalizes -0.0: `(-0.0).signum()` is -1.0, so a
    // cart stopped with a negative zero would boost backwards
    // where the same stopped cart at +0.0 boosts forwards.
    let speed = if speed.is_finite() { speed + 0.0 } else { 0.0 };
    if powered {
        if speed.abs() > 0.01 {
            speed + speed.signum() * 0.06
        } else {
            speed
        }
    } else if speed.abs() < 0.03 {
        0.0
    } else {
        speed * 0.5
    }
}
/// Slope acceleration on ascending rails (2 east, 3 west,
/// 5 south, 4 north); flat and curve directions add nothing.
/// Gravity pulls the cart downhill, away from the raised end
/// (`Shape::exits`: ascending east/west/north/south rise toward
/// +x/-x/-z/+z), so the delta on the travel axis points back
/// down the slope: an ascending-east or ascending-south cart
/// gains negative axis speed, ascending-west/north positive --
/// the sign `OldMinecartBehavior` applies per shape. The
/// former table had every sign inverted, so a cart at rest on
/// a slope accelerated uphill instead of rolling back down.
pub fn rail_slope_delta(direction: i64) -> f64 {
    match direction {
        3 | 4 => 0.008,
        2 | 5 => -0.008,
        _ => 0.0,
    }
}
/// Natural slowdown keep factor on a rail: a ridden cart keeps
/// `0.995`, an empty one `0.96`. (Container carts use
/// `container_keep` instead, in the same tick.)
pub fn rail_friction_keep(has_riders: bool) -> f64 {
    if has_riders { 0.995 } else { 0.96 }
}
/// Rail speed cap: 0.4 blocks/tick (8 m/s vanilla).
const MAX_RAIL_SPEED: f64 = 0.4;
pub fn cap_rail_speed(speed: f64) -> f64 {
    // `clamp` passes NaN through; a corrupt speed caps to stopped
    // instead of poisoning the cart's velocity and position.
    if speed.is_finite() {
        speed.clamp(-MAX_RAIL_SPEED, MAX_RAIL_SPEED)
    } else {
        0.0
    }
}
/// What an activator rail does to a passing cart
/// (`ActivatorRailBlock` -> `activateMinecart`): powered
/// primes a TNT cart, disables a hopper cart, ejects a rider
/// from the kinds that keep
/// `AbstractMinecart.activateMinecart` (rideable, chest,
/// furnace, spawner); unpowered re-enables a hopper cart
/// (`MinecartHopper.activateMinecart` sets
/// `enabled = !powered`) and does nothing to the rest. A
/// command-block cart overrides it to run its command
/// instead of ejecting; that run is parked (no Bedrock
/// command cart), so it maps to `None` here rather than a
/// wrong eject. Live in `tick_one_vehicle` (eject / TNT
/// fuse / hopper enable tag).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivatorAction {
    None,
    EjectPassenger,
    PrimeTnt,
    DisableHopperCart,
    EnableHopperCart,
}
pub fn activator_action(kind: CartKind, powered: bool) -> ActivatorAction {
    if !powered {
        return if kind == CartKind::Hopper {
            ActivatorAction::EnableHopperCart
        } else {
            ActivatorAction::None
        };
    }
    match kind {
        CartKind::Tnt => ActivatorAction::PrimeTnt,
        CartKind::Hopper => ActivatorAction::DisableHopperCart,
        CartKind::Rideable
        | CartKind::Chest
        | CartKind::Furnace
        | CartKind::Spawner => ActivatorAction::EjectPassenger,
        CartKind::CommandBlock => ActivatorAction::None,
    }
}
/// Detector-rail redstone power (`DetectorRailBlock.getSignal`:
/// the `POWERED` state, set while any cart interacts with the
/// rail): 15 under any cart, container carts included. A
/// container cart's contents fullness is only the rail's
/// comparator analog output (`getAnalogOutputSignal`, the
/// `container_signal` value itself), never its power: an
/// empty chest/hopper cart still powers the rail at 15, and
/// a half-full one does not drop the power to its contents
/// signal. Live in `tick_one_vehicle` via redstone
/// `set_source`; the contents argument stays in the signature
/// so that caller keeps passing the one signal it computed
/// for `container_keep`, and is deliberately not the power.
pub fn detector_signal(has_cart: bool, _container_signal: Option<i32>) -> i32 {
    if has_cart { 15 } else { 0 }
}

/// `MinecartTNT.primeFuse`: ticks from an activator rail prime
/// to the blast. Live in `tick_one_vehicle` (sets the Bedrock
/// cart fuse; the countdown/explode stay there).
pub const TNT_PRIME_FUSE: i32 = 80;
/// Bedrock rider seat height above a cart (the Java
/// `PASSENGER_Y` attachment is demoted in `seat.rs`; Bedrock
/// clients seat at 0.35). Live in the vehicle tick seat sync.
pub const BEDROCK_SEAT_OFFSET: f64 = 0.35;
/// Centre a cart on its rail cell: ease 30% of the way to the
/// cell centre on the cross axis. A corrupt position/cell
/// centre difference keeps the position as it stands rather
/// than easing toward NaN.
pub fn rail_centre(pos: f64, cell: i32) -> f64 {
    let centre = cell as f64 + 0.5;
    let next = pos + (centre - pos) * 0.3;
    if next.is_finite() || !pos.is_finite() { next } else { pos }
}
/// Cross-axis velocity keep on a rail: half per tick. A
/// corrupt component reads as stopped, not propagated.
pub fn rail_cross_keep(vel: f64) -> f64 {
    if vel.is_finite() { vel * 0.5 } else { 0.0 }
}
/// Cart yaw on a rail from its travel axis/sign (Bedrock yaw:
/// +x 270, -x 90, +z 0, -z 180; stopped reads as forward).
pub fn rail_yaw(axis_x: bool, speed: f64) -> f64 {
    // NaN speed has no sign: `NaN >= 0.0` is false and would
    // flip a stopped cart to the reverse yaw.
    let forward = !speed.is_finite() || speed >= 0.0;
    match (axis_x, forward) {
        (true, true) => 270.0,
        (true, false) => 90.0,
        (false, true) => 0.0,
        (false, false) => 180.0,
    }
}
/// Y a cart sits at on a rail cell (rail top, 1/16 up).
pub fn rail_target_y(rail_y: i32) -> f64 {
    rail_y as f64 + 0.0625
}
/// Vertical velocity on a rail: floored at -0.1, and zeroed
/// once seated on the rail top. Corrupt values read as seated.
pub fn rail_vel_y(vel_y: f64, pos_y: f64, target_y: f64) -> f64 {
    if !vel_y.is_finite() || !pos_y.is_finite() || !target_y.is_finite() {
        return 0.0;
    }
    let vel_y = vel_y.max(-0.1);
    if pos_y <= target_y + 0.01 { 0.0 } else { vel_y }
}
/// Off-rail cart step: gravity/drag on y (constants supplied
/// by the caller, single owner stays with entity physics),
/// 0.85 horizontal friction, and a driver's forward nudge
/// (`0.01` along the look vector past the 0.05 dead zone).
/// Corrupt velocity components read as stopped and a corrupt
/// or out-of-axis driver input gives no unbounded nudge: the
/// look vector is unit-capped as a vector, not per component,
/// so a corrupt diagonal look `(1, 1)` cannot give a
/// sqrt(2)-times nudge past the `0.01` the rule promises.
/// The physics parameters are range-guarded in the rule too:
/// a negative gravity would accelerate the cart upward (a
/// huge one overflowing `vel.y - gravity` to `+Inf`), a drag
/// past 1 would flip the vertical velocity's sign, and a
/// non-negative terminal velocity -- or a non-finite one read
/// as the old `0.0` floor -- would launch or hover the cart
/// instead of letting it fall: zero itself is that hover
/// floor, not a fall speed, so only a strictly negative
/// terminal velocity bounds the fall.
pub fn off_rail_step(
    vel: Vec3,
    gravity: f64,
    drag: f64,
    terminal: f64,
    driver: Option<(f64, f64, f64)>,
) -> Vec3 {
    let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
    let gravity = fin(gravity).max(0.0);
    let drag = fin(drag).clamp(0.0, 1.0);
    // A corrupt terminal velocity (non-finite, or
    // non-negative -- zero included, either sign of it) is
    // no floor at all, never a `0.0` floor that stops the
    // cart falling: raw, `terminal == 0.0` passed the old
    // `<= 0.0` guard and `max` handed back that zero, so a
    // cart falling at -10 hovered instead of falling, the
    // one corrupt value the positive/NaN arms already
    // rejected.
    let terminal = if terminal.is_finite() && terminal < 0.0 {
        terminal
    } else {
        f64::NEG_INFINITY
    };
    // Overflow guard: a finite fall speed minus a huge finite
    // gravity can overflow to `-Inf`; with a corrupt terminal
    // velocity there is then no floor to catch it, and `-Inf`
    // would poison the cart's position, so keep the incoming
    // finite fall speed instead. Full drag stops the vertical
    // motion outright before that subtraction: raw, `-Inf * 0.0`
    // is NaN and `f64::max` hands back the finite terminal
    // velocity, so a fully-dragged cart fell at terminal speed.
    let vel_y = if drag >= 1.0 {
        0.0
    } else {
        ((fin(vel.y) - gravity) * (1.0 - drag)).max(terminal)
    };
    let vel_y = if vel_y.is_finite() { vel_y } else { fin(vel.y) };
    let mut out = Vec3::new(fin(vel.x) * 0.85, vel_y, fin(vel.z) * 0.85);
    if let Some((input_fwd, fwd_x, fwd_z)) = driver
        && input_fwd.is_finite()
        && fwd_x.is_finite()
        && fwd_z.is_finite()
        && input_fwd.abs() > 0.05
    {
        let input = input_fwd.clamp(-1.0, 1.0);
        // Unit-cap the look vector as a whole: clamping each
        // component alone let a corrupt diagonal `(1, 1)` keep
        // length sqrt(2) and nudge sqrt(2) * 0.01, past the
        // promised `0.01` along the look. A shorter look (the
        // caller's unit sin/cos, or less) is left as it stands.
        let (fx, fz) = (fwd_x.clamp(-1.0, 1.0), fwd_z.clamp(-1.0, 1.0));
        let len_sqr = fx * fx + fz * fz;
        let scale = if len_sqr > 1.0 { len_sqr.sqrt().recip() } else { 1.0 };
        out.x += fx * scale * input * 0.01;
        out.z += fz * scale * input * 0.01;
    }
    out
}
/// Contact gate for a player shoving a cart: within 0.9
/// blocks horizontally (squared 0.81) and 1.2 vertically.
/// Corrupt separations never shove.
pub fn cart_push_gate(dx: f64, dy: f64, dz: f64) -> bool {
    // The caller tests every player against every cart each
    // tick and almost all are far away: reject on each axis
    // before squaring, instead of paying three finiteness
    // checks and both squares for a player a hundred blocks
    // off. Exact, not an approximation: `0.9 * 0.9` rounds
    // to exactly `0.81` and squaring is monotonic, so
    // `|dx| >= 0.9` (likewise `dz`) already puts the squared
    // sum at or past 0.81, and a NaN/infinite separation
    // fails its axis comparison, which subsumes the old
    // `is_finite` guards. The squared test still decides
    // the diagonal near case.
    dx.abs() < 0.9
        && dz.abs() < 0.9
        && dy.abs() < 1.2
        && dx * dx + dz * dz < 0.81
}
/// The quarter of a cart push the pusher gets back
/// (`AbstractMinecart.push`); corrupt pushes give nothing.
pub fn push_quarter(push: (f64, f64)) -> (f64, f64) {
    let q = |v: f64| if v.is_finite() { v / 4.0 } else { 0.0 };
    (q(push.0), q(push.1))
}

#[cfg(test)]
mod horizontal_speed_tests {
    use super::{CartKind, Minecart};
    use horizon_core::geometry::Vec3;

    /// Both components set: `sqrt(x * x + z * z)` is 1.5538481772378294 here. `hypot` depends on
    /// the platform's libm: glibc's gives 1.5538481772378296, so this catches it on Linux only.
    #[test]
    fn demoted_zero_caller_surface_still_behaves() {
        use super::*;
        let cart = Minecart::new(7, CartKind::Chest, Vec3::new(1.0, 64.0, 2.0));
        assert_eq!(display_offset(&cart), 8.0);
        assert_eq!(cart_at(&[cart.clone()], 7, 0), Some(0));
        assert_eq!(cart_at(&[cart.clone()], 9, 0), None);
        assert_eq!(furnace_speed(&cart, 2.0), 2.0);
        assert!(pickup_instead_of_push(Species::Pig, false, false));
        assert!(!pickup_instead_of_push(Species::IronGolem, false, false));
        assert!(offered_pickup(false, Species::Shulker, true));
        assert!(!takes_push_from_cart(Species::Shulker));
        assert_eq!(shown_unless_air(Some(BlockStateId(3)), |_| false), Some(BlockStateId(3)));
        assert_eq!(shown_unless_air(Some(BlockStateId(3)), |_| true), None);
        let bounds = cart_render_bounds(Vec3::ZERO, 6.0, false);
        assert!(bounds.intersects(Aabb::new(Vec3::ZERO, Vec3::new(0.5, 0.5, 0.5))));
        let mut c = cart.clone();
        c.custom_display = Some(horizon_core::nbt::Tag::Int(1));
        forget_unreadable_display(&mut c, |_| false);
        assert!(c.custom_display.is_none());
        let mut idx = CartIndex::default();
        idx.forget_carts();
        assert!(idx.carts.is_none());
        // A slot past the cart list is a scan, not a panic.
        idx.pass = true;
        let mut slots = Vec::new();
        let area = Aabb::new(Vec3::ZERO, Vec3::ZERO);
        assert!(!idx.carts_near(&[], 0, area, &mut slots));
        assert!(idx.near_snapshot(&[], 0, area).is_none());
        // A middle cart replaced in place (same length, slot `i`
        // and the last cart unchanged) must not keep its
        // predecessor's far-away grid box: the replacement beside
        // cart 0 is a candidate, not silently missed.
        let mut idx = CartIndex::default();
        let mut carts = vec![
            Minecart::new(1, CartKind::Rideable, Vec3::new(0.0, 64.0, 0.0)),
            Minecart::new(2, CartKind::Rideable, Vec3::new(100.0, 64.0, 0.0)),
            Minecart::new(3, CartKind::Rideable, Vec3::new(200.0, 64.0, 0.0)),
        ];
        let area = Aabb::new(Vec3::new(-2.0, 63.0, -2.0), Vec3::new(2.0, 66.0, 2.0));
        assert!(idx.carts_near(&carts, 0, area, &mut slots));
        assert_eq!(slots, [0]);
        carts[1] = Minecart::new(99, CartKind::Rideable, Vec3::new(0.5, 64.0, 0.0));
        assert!(idx.carts_near(&carts, 0, area, &mut slots));
        assert_eq!(slots, [0, 1]);
        // The snapshot reuses the index's scratch buffer
        // instead of allocating a slot list per cart per
        // pass: after a snapshot the buffer is back, empty,
        // with the capacity the snapshot grew it to (the
        // self slot plus the neighbour), a second snapshot
        // answers the same, and the scan-fallback path
        // (slot past the list) restores it too.
        idx.pass = true;
        let snap = idx.near_snapshot(&carts, 0, area).unwrap();
        assert_eq!(snap.boxes.len(), 1);
        assert!(idx.near.is_empty());
        assert!(idx.near.capacity() >= 2);
        let snap = idx.near_snapshot(&carts, 0, area).unwrap();
        assert_eq!(snap.boxes.len(), 1);
        assert!(idx.near_snapshot(&carts, 99, area).is_none());
        assert!(idx.near.is_empty());
        assert!(idx.near.capacity() >= 2);
        assert_eq!(CartModels::load(None).models.len(), 0);
        assert_eq!(NEAR_CARTS_REACH, 8.0);
        assert_eq!(TNT_PRIME_EVENT, 70);
        let _ = CART_KEY_Y;
        // seat/cells helpers demoted with the rest.
        assert_eq!(cart_seat_offset(Species::Villager, 0.6), -0.6);
        assert_eq!(cart_motion_face(0.0, false, false), 1);
        assert_eq!(dismount_offsets(0)[0], (-1, 0));
        assert_eq!(
            cells::bounds([0.0, 0.0, 0.0], [3.0, 0.0, 0.0], 2.0, 8),
            Some(([0, 0, 0], [1, 0, 0]))
        );
        assert_eq!(cells::covered([0, 0, 0], [1, 0, 0]).count(), 2);
        // `calculateNewPushAlong` re-aims along the movement itself:
        // an anti-aligned or perpendicular push takes the movement's
        // heading at its own length, it does not stay backwards or
        // collapse to zero.
        let reaimed = push_along(Vec3::new(-2.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!((reaimed.x, reaimed.y, reaimed.z), (2.0, 0.0, 0.0));
        let reaimed = push_along(Vec3::new(0.0, 0.0, 2.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!((reaimed.x, reaimed.y, reaimed.z), (2.0, 0.0, 0.0));
        // A negligible push is left untouched.
        let kept = push_along(Vec3::new(0.001, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!((kept.x, kept.y, kept.z), (0.001, 0.0, 0.0));
        // Out-of-range comparator signals clamp inside the rule:
        // no `15 - i32::MIN` overflow, no keep factor past the
        // empty-cart value.
        assert_eq!(
            container_keep(i32::MIN, false, false),
            container_keep(0, false, false)
        );
        assert_eq!(
            container_keep(i32::MAX, false, false),
            container_keep(15, false, false)
        );
        // In-water detection for the container slowdown: feet
        // or head cell, water/flowing/bubble/water-carrier plants.
        assert!(cart_in_water("minecraft:water", "minecraft:air"));
        assert!(cart_in_water("minecraft:rail", "minecraft:flowing_water"));
        assert!(cart_in_water("minecraft:bubble_column", "minecraft:air"));
        // Water-carrier plants carry source water: a cart in
        // kelp/seagrass is in water (and takes the 0.95
        // container slowdown), not dry; dry look-alikes are not.
        for plant in [
            "minecraft:kelp",
            "minecraft:kelp_plant",
            "minecraft:seagrass",
            "minecraft:tall_seagrass",
        ] {
            assert!(cart_in_water(plant, "minecraft:air"), "{plant}");
            assert!(cart_in_water("minecraft:rail", plant), "{plant}");
        }
        assert!(!cart_in_water("minecraft:dried_kelp_block", "minecraft:air"));
        assert!(!cart_in_water("minecraft:sea_pickle", "minecraft:air"));
        assert!(!cart_in_water("minecraft:rail", "minecraft:air"));
        assert!(!cart_in_water("minecraft:lava", "minecraft:air"));
        // Live cell names may carry their state inline: the
        // identity before `[` decides, so a state-carrying
        // water/plant cell is wet (raw exact matching read
        // every one of these as dry and skipped the 0.95
        // container slowdown). Bare spellings count; a
        // foreign namespace and dry look-alikes with state
        // do not.
        for wet in [
            "minecraft:water[liquid_depth=0]",
            "minecraft:flowing_water[liquid_depth=3]",
            "minecraft:bubble_column[drag_down=true]",
            "minecraft:kelp[age=25]",
            "minecraft:kelp_plant[age=0]",
            "minecraft:seagrass[sea_grass_type=double]",
            "minecraft:tall_seagrass[upper_block_bit=true]",
            "water",
            "kelp",
            "flowing_water",
            "bubble_column",
            "kelp_plant",
            "seagrass",
            "tall_seagrass",
        ] {
            assert!(cart_in_water(wet, "minecraft:air"), "{wet}");
            assert!(cart_in_water("minecraft:rail", wet), "{wet}");
        }
        for dry in [
            "custom:water",
            "custom:kelp[age=1]",
            ":water",
            "minecraft:dried_kelp_block[hydration=0]",
            "minecraft:sea_pickle[cluster_count=4]",
            "minecraft:water_lily",
            "minecraft:rail[rail_direction=6]",
        ] {
            assert!(!cart_in_water(dry, "minecraft:air"), "{dry}");
        }
        // The two-letter fast reject keeps the exact old
        // semantics: same-first-letter dry names (stone,
        // sand, torch, ...) reject on the pair, pair-passing
        // dry names (tall_grass, sea_lantern, warped_planks,
        // flowering_azalea) still compare and miss,
        // empty/bracket-only/one-letter names are dry, a
        // foreign namespace with state is dry, a colon in
        // the head before `[` is not a wet name, and a colon
        // inside a bare name's state is not a namespace.
        for dry in [
            "minecraft:stone",
            "minecraft:sand",
            "minecraft:snow",
            "minecraft:spruce_planks",
            "minecraft:torch",
            "minecraft:terracotta",
            "minecraft:fern",
            "minecraft:fence",
            "minecraft:beetroot",
            "minecraft:bedrock",
            "minecraft:white_wool",
            "minecraft:kelp2",
            "minecraft:tall_grass",
            "minecraft:sea_lantern",
            "minecraft:warped_planks",
            "minecraft:flowering_azalea",
            "minecraft:air",
            "stone",
            "sand[foo=bar]",
            "w",
            "wa",
            "water2",
            "wat[er]",
            "water:foo",
            "seagrass:foo[bar]",
            "minecraft:water:foo",
            "",
            "minecraft:",
            "minecraft:[water",
            "[water",
            "custom:water[age=1]",
            // A foreign prefix that puts a wet pair at bytes
            // 10..12 is still not `minecraft:` water: one
            // starting with another letter rejects on its
            // bare pair, an `m` one passes the two-byte
            // reject and misses the exact match.
            "abcdefghi:water",
            "abcdefghi:water[x]",
            "mxxxxxxx:water",
            "mxxxxxxx:kelp[age=1]",
            "minecraf:water",
            "minecraftwater",
            "mwater",
        ] {
            assert!(!cart_in_water(dry, "minecraft:air"), "{dry}");
        }
        assert!(cart_in_water("water[note=a:b]", "minecraft:air"));
        assert!(cart_in_water("kelp[note=a:b]", "minecraft:air"));
        // A colon as the first state byte of a bare wet name
        // is state, not a namespace: it passes on its
        // opening pair.
        assert!(cart_in_water("seagrass[:x]", "minecraft:air"));
        // And it actually slows the cart: wet keep is the dry
        // keep times 0.95, strictly less at every signal.
        for signal in [0, 8, 15] {
            assert!(
                container_keep(signal, false, true)
                    < container_keep(signal, false, false)
            );
        }
        // A NaN separation is no push, never a NaN velocity.
        assert_eq!(
            cart_push_from(Vec3::new(f64::NAN, 64.0, 0.0), Vec3::ZERO),
            None
        );
        // Neither is an infinite one, nor a finite one whose square
        // overflows (`Inf / Inf` would be the push).
        assert_eq!(
            cart_push_from(Vec3::new(f64::INFINITY, 64.0, 0.0), Vec3::ZERO),
            None
        );
        assert_eq!(
            cart_push_from(Vec3::new(1.0e308, 64.0, 1.0e308), Vec3::ZERO),
            None
        );
        // The push itself, bit for bit in each arm of the
        // `dd >= 1.0` branch that replaced `(1.0 / d).min(1.0)`:
        // under a block apart the old `pow` was exactly 1 (no
        // reciprocal), at exactly a block it is 1 either way,
        // and past a block it is the reciprocal of the actual
        // distance. `k` is the rule's own `0.1f32 * 0.5`.
        let k = f64::from(0.1f32) * 0.5;
        assert_eq!(
            cart_push_from(Vec3::new(0.3, 64.0, 0.4), Vec3::ZERO),
            Some((0.3 / 0.5 * k, 0.4 / 0.5 * k))
        );
        assert_eq!(
            cart_push_from(Vec3::new(1.0, 64.0, 0.0), Vec3::ZERO),
            Some((k, 0.0))
        );
        assert_eq!(
            cart_push_from(Vec3::new(3.0, 64.0, 4.0), Vec3::ZERO),
            Some((3.0 / 5.0 * (1.0 / 5.0) * k, 4.0 / 5.0 * (1.0 / 5.0) * k))
        );
        // Just under a block apart (`dd < 1`, the near arm
        // at its boundary): the separation over its own
        // length is exactly 1, so the push is `k` -- the old
        // expression's value there too, where `pow` was 1.
        let near = cart_push_from(
            Vec3::new(1.0 - f64::EPSILON / 2.0, 64.0, 0.0),
            Vec3::ZERO,
        );
        assert_eq!(near, Some((k, 0.0)));
        // Corrupt push/movement in `push_along`: a non-finite push is
        // no push; a finite push survives a corrupt movement as-is.
        assert_eq!(
            push_along(Vec3::new(f64::NAN, 0.0, 1.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::ZERO
        );
        assert_eq!(
            push_along(Vec3::new(1.0, f64::INFINITY, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::ZERO
        );
        let kept = push_along(
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(f64::INFINITY, 0.0, 0.0),
        );
        assert_eq!((kept.x, kept.y, kept.z), (0.0, 0.0, 2.0));
        let kept = push_along(Vec3::new(0.0, 0.0, 2.0), Vec3::new(1.0, f64::NAN, 0.0));
        assert_eq!((kept.x, kept.y, kept.z), (0.0, 0.0, 2.0));
        // A finite movement whose vertical part overflows the
        // full length (the horizontal guard does not bound `y`)
        // is corrupt movement too: raw, `normalize` divided by
        // the infinite length and annihilated the finite push
        // to zero instead of keeping it as it stands.
        let kept = push_along(
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(1.0, 1.0e200, 0.0),
        );
        assert_eq!((kept.x, kept.y, kept.z), (0.0, 0.0, 2.0));
        // A large but length-finite movement still re-aims.
        let reaimed = push_along(
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(1.0e100, 0.0, 0.0),
        );
        assert_eq!((reaimed.x, reaimed.y, reaimed.z), (2.0, 0.0, 0.0));
        // A corrupt seat offset seats at the cart's own height.
        assert_eq!(cart_seat(Vec3::new(1.0, 64.0, 2.0), f64::NAN).y, 64.0);
        assert_eq!(
            cart_seat(Vec3::new(1.0, 64.0, 2.0), f64::INFINITY).y,
            64.0
        );
        assert_eq!(cart_seat(Vec3::new(1.0, 64.0, 2.0), 0.35).y, 64.35);
        // Non-finite damage/speed never destroy or detonate; the
        // creative/ignite arms and finite thresholds still do.
        assert!(!cart_is_destroyed(false, f32::INFINITY, false));
        assert!(!cart_is_destroyed(false, f32::NAN, false));
        assert!(cart_is_destroyed(false, 41.0, false));
        assert!(cart_is_destroyed(true, f32::NAN, false));
        assert!(!tnt_ignites_by_collision(true, f64::INFINITY));
        assert!(!tnt_ignites_by_collision(true, f64::NAN));
        assert!(tnt_ignites_by_collision(true, 0.01));
        assert!(!tnt_ignites_by_collision(false, 0.16));
        assert!(!tnt_ignites_by_collision(true, 0.009));
        // `CartHurt`: a bare-hand hit (1.0) wobbles, does not
        // pop; quick hits accumulate past 40 and break;
        // wear-off decays damage 1/tick and time to 0;
        // creative and TNT-ignite break at once; corrupt
        // amounts/state never break or poison.
        let mut hurt = CartHurt::default();
        assert!(!hurt.hurt(1.0, false, false));
        assert_eq!((hurt.time, hurt.dir, hurt.damage), (10, -1, 10.0));
        assert!(!hurt.hurt(1.0, false, false));
        assert_eq!((hurt.dir, hurt.damage), (1, 20.0));
        hurt.wear_off();
        assert_eq!((hurt.time, hurt.damage), (9, 19.0));
        assert!(hurt.hurt(3.0, false, false));
        assert!(CartHurt::default().hurt(0.0, true, false));
        assert!(CartHurt::default().hurt(1.0, false, true));
        // A zero-amount fire/explosion hit still destroys a
        // TNT cart (`shouldSourceDestroy` is checked before
        // the amount, as `cart_is_destroyed` says), without
        // wobbling it first; a corrupt negative/NaN amount
        // with the same source is no hit at all.
        let mut hurt = CartHurt::default();
        assert!(hurt.hurt(0.0, false, true));
        assert_eq!((hurt.time, hurt.damage), (0, 0.0));
        assert!(CartHurt::default().hurt(-0.0, false, true));
        assert!(!CartHurt::default().hurt(f32::NAN, false, true));
        assert!(!CartHurt::default().hurt(-1.0, false, true));
        assert!(!CartHurt::default().hurt(0.0, false, false));
        let mut hurt = CartHurt { time: i32::MIN, dir: 0, damage: f32::NAN };
        assert!(!hurt.hurt(f32::NAN, false, false));
        assert!(!hurt.hurt(-1.0, false, true));
        assert!(!hurt.hurt(1.0, false, false));
        assert_eq!((hurt.dir, hurt.damage), (-1, 10.0));
        hurt.time = i32::MIN;
        hurt.wear_off();
        assert_eq!(hurt.time, 0);
        // Vanilla wear-off decrements only while damage is
        // positive: a fractional remainder wears past zero
        // to a negative credit the next hit accumulates
        // from (9.5, not 10), further wear-off does not
        // deepen it, exactly 0 stays 0, and a corrupt
        // credit below -1 is bounded to -1.
        let mut hurt = CartHurt { time: 0, dir: 1, damage: 0.5 };
        hurt.wear_off();
        assert_eq!(hurt.damage, -0.5);
        hurt.wear_off();
        assert_eq!(hurt.damage, -0.5);
        assert!(!hurt.hurt(1.0, false, false));
        assert_eq!(hurt.damage, 9.5);
        let mut hurt = CartHurt::default();
        hurt.wear_off();
        assert_eq!(hurt.damage, 0.0);
        let mut hurt = CartHurt { time: 0, dir: 1, damage: -5.0 };
        hurt.wear_off();
        assert_eq!(hurt.damage, -1.0);
        // `MinecartTNT.explode`: base 4 at rest, random gain
        // 1.5 * speed capped at speed 5, corrupt reads as rest.
        assert_eq!(tnt_explosion_power(0.0, 1.0), 4.0);
        assert_eq!(tnt_explosion_power(0.16, 1.0), 4.0 + 1.5 * 0.4);
        assert_eq!(tnt_explosion_power(0.16, 0.0), 4.0);
        assert_eq!(tnt_explosion_power(100.0, 1.0), 4.0 + 1.5 * 5.0);
        assert_eq!(tnt_explosion_power(f64::NAN, f64::NAN), 4.0);
        assert_eq!(tnt_explosion_power(f64::INFINITY, 1.0), 4.0);
        assert_eq!(tnt_explosion_power(-1.0, 50.0), 4.0);
        // Corrupt angles read as no turn, never NaN.
        assert_eq!(java_degrees(f64::INFINITY, f64::INFINITY), 0.0);
        assert_eq!(java_degrees(f64::NAN, 1.0), 0.0);
        // Demoted state body: near-cart snapshot answers only inside
        // its taken area; a tag with no position loads nothing.
        // Rail decision core (live via server tick_one_vehicle):
        // axis, rider push dead zone, powered boost/brake,
        // slope, friction, cap -- former inline tick values.
        assert!(rail_axis_x(1, 0.0, 1.0));
        assert!(!rail_axis_x(0, 1.0, 0.0));
        assert!(rail_axis_x(6, 0.2, 0.1));
        assert!(!rail_axis_x(9, 0.1, 0.2));
        assert_eq!(rider_rail_push(0.05, 1.0), None);
        assert_eq!(rider_rail_push(1.0, -0.5), Some(-0.012));
        assert_eq!(powered_rail_step(0.1, true, None), 0.1 + 0.06);
        assert_eq!(powered_rail_step(-0.1, true, None), -0.1 - 0.06);
        // Look alone never launches a stopped cart (the caller
        // passes it for any seated driver, input or not), and
        // never reverses a near-stopped one: a rider pressing
        // backward against their look (`-0.012` already in the
        // speed from `rider_rail_push`) boosts backward, while
        // pressing forward (`+0.012`) boosts forward.
        assert_eq!(powered_rail_step(0.0, true, Some(-1.0)), 0.0);
        assert_eq!(powered_rail_step(-0.012, true, Some(1.0)), -0.012 - 0.06);
        assert_eq!(powered_rail_step(0.012, true, Some(1.0)), 0.012 + 0.06);
        // A stopped (or barely creeping) cart with no driver is
        // not launched by the rail itself: no arbitrary +0.06.
        assert_eq!(powered_rail_step(0.0, true, None), 0.0);
        assert_eq!(powered_rail_step(0.01, true, None), 0.01);
        assert_eq!(powered_rail_step(-0.005, true, None), -0.005);
        assert_eq!(powered_rail_step(0.4, false, None), 0.2);
        // Unpowered halt checks the entering speed, as
        // Horizon's `OldMinecartBehavior` does: under 0.03
        // stops outright, at or past it the cart brakes to
        // half and keeps rolling this tick (0.03..0.06 enters,
        // 0.015..0.03 rolls), sign preserved.
        assert_eq!(powered_rail_step(0.029, false, None), 0.0);
        assert_eq!(powered_rail_step(-0.01, false, None), 0.0);
        assert_eq!(powered_rail_step(0.03, false, None), 0.015);
        assert_eq!(powered_rail_step(0.059, false, None), 0.059 * 0.5);
        assert_eq!(powered_rail_step(-0.059, false, None), -0.059 * 0.5);
        assert_eq!(powered_rail_step(0.06, false, None), 0.03);
        assert_eq!(powered_rail_step(-0.06, false, None), -0.03);
        assert_eq!(powered_rail_step(0.1, false, None), 0.05);
        // Slope gravity points downhill, away from the raised
        // end: ascending east (2, rises +x) and ascending
        // south (5, rises +z) gain negative axis speed;
        // ascending west (3, rises -x) and ascending north
        // (4, rises -z) gain positive. Flat/curve: nothing.
        assert_eq!(rail_slope_delta(2), -0.008);
        assert_eq!(rail_slope_delta(5), -0.008);
        assert_eq!(rail_slope_delta(3), 0.008);
        assert_eq!(rail_slope_delta(4), 0.008);
        assert_eq!(rail_slope_delta(0), 0.0);
        assert_eq!(rail_slope_delta(1), 0.0);
        assert_eq!(rail_slope_delta(6), 0.0);
        assert_eq!(rail_friction_keep(true), 0.995);
        assert_eq!(rail_friction_keep(false), 0.96);
        assert_eq!(cap_rail_speed(0.5), MAX_RAIL_SPEED);
        assert_eq!(cap_rail_speed(-0.5), -MAX_RAIL_SPEED);
        // Corrupt rail inputs never hand the tick a NaN speed:
        // no rider push, no powered kick, cap reads as stopped.
        assert_eq!(rider_rail_push(1.0, f64::NAN), None);
        // Perpendicular look: no push / no kick (signum(0.0)==1.0
        // must not shove the cart +rail).
        assert_eq!(rider_rail_push(1.0, 0.0), None);
        assert_eq!(
            powered_rail_step(0.0, true, Some(0.0)),
            powered_rail_step(0.0, true, None)
        );
        assert_eq!(rider_rail_push(f64::INFINITY, 1.0), None);
        assert_eq!(powered_rail_step(f64::NAN, false, None), 0.0);
        assert_eq!(powered_rail_step(f64::INFINITY, false, None), 0.0);
        assert_eq!(
            powered_rail_step(0.0, true, Some(f64::NAN)),
            powered_rail_step(0.0, true, None)
        );
        assert_eq!(cap_rail_speed(f64::NAN), 0.0);
        assert_eq!(cap_rail_speed(f64::INFINITY), 0.0);
        // A corrupt component has no magnitude on a curve: the
        // finite axis wins instead of the NaN one being picked.
        assert!(rail_axis_x(6, 0.2, f64::NAN));
        assert!(!rail_axis_x(6, f64::NAN, 0.2));
        assert!(rail_axis_x(6, f64::NAN, f64::INFINITY));
        // Stopped is stopped: -0.0 boosts like +0.0, not backwards.
        assert_eq!(
            powered_rail_step(-0.0, true, None),
            powered_rail_step(0.0, true, None)
        );
        // Forward input clamps to its -1..=1 axis in the rule.
        assert_eq!(rider_rail_push(1.0e308, 1.0), Some(0.012));
        assert_eq!(rider_rail_push(-50.0, 1.0), Some(-0.012));
        // Corrupt slot counts stay inside the 0..=15 signal range.
        assert_eq!(container_signal(&[Some((-64, 64))]), 0);
        assert_eq!(container_signal(&[Some((128, 64))]), 15);
        assert_eq!(container_signal(&[Some((64, 64))]), 15);
        assert_eq!(container_signal(&[Some((0, 64))]), 0);
        // A corrupt non-positive stack cap is not a full slot.
        assert_eq!(container_signal(&[Some((1, 0))]), 0);
        assert_eq!(container_signal(&[Some((64, -1))]), 0);
        assert_eq!(
            container_signal(&[Some((64, 64)), Some((1, 0))]),
            8
        );
        // A stack cap past 64 is the denominator as it stands:
        // 64 of a 99-cap stack is not a full slot (signal 10,
        // not 15), and a full 99 still reads 15.
        assert_eq!(container_signal(&[Some((64, 99))]), 10);
        assert_eq!(container_signal(&[Some((99, 99))]), 15);
        // Empty/full slots skip the division but not the
        // maths: (0 + 0 + 1 + 1/2) / 4 = 0.375 -> 5 + 1, and
        // an overfull slot beside a negative one is half full.
        assert_eq!(
            container_signal(&[
                None,
                Some((0, 64)),
                Some((64, 64)),
                Some((32, 64)),
            ]),
            6
        );
        assert_eq!(
            container_signal(&[Some((128, 64)), Some((-5, 64))]),
            8
        );
        // Partial slots at the power-of-two stack caps scale
        // by the exact reciprocal instead of dividing; the
        // signal is unchanged, boundary partials included,
        // and a non-power-of-two cap still divides:
        // (1/64 + 1/16 + 63/64 + 15/16) / 4 = 0.5 -> 8,
        // 63/64 and 15/16 -> 14, 1/3 -> 5.
        assert_eq!(
            container_signal(&[
                Some((1, 64)),
                Some((1, 16)),
                Some((63, 64)),
                Some((15, 16)),
            ]),
            8
        );
        assert_eq!(container_signal(&[Some((63, 64))]), 14);
        assert_eq!(container_signal(&[Some((15, 16))]), 14);
        assert_eq!(container_signal(&[Some((1, 64))]), 1);
        assert_eq!(container_signal(&[Some((1, 3))]), 5);
        // The empty/full steady states return before the
        // division, with the same signal it gave: no slots
        // and all-empty slots are 0, every slot full is 15,
        // and a full slot beside an empty one is still the
        // partial ratio (1/2 -> 8), not the full shortcut.
        assert_eq!(container_signal(&[]), 0);
        assert_eq!(container_signal(&[None, None]), 0);
        assert_eq!(
            container_signal(&[Some((64, 64)), Some((16, 16))]),
            15
        );
        assert_eq!(container_signal(&[Some((64, 64)), None]), 8);
        // Empty/corrupt slots add nothing to the total but
        // still dilute it through the denominator: one full
        // slot among 26 empty ones is 1/27 full (signal 1,
        // not the full shortcut), and a half slot beside an
        // empty, a `None` and two corrupt slots is
        // 0.5/5 = 0.1 (floor(1.4) + 1 = 2).
        let mut chest = vec![Some((0, 64)); 27];
        chest[13] = Some((64, 64));
        assert_eq!(container_signal(&chest), 1);
        chest[13] = Some((0, 64));
        assert_eq!(container_signal(&chest), 0);
        assert_eq!(
            container_signal(&[
                Some((0, 0)),
                Some((32, 64)),
                None,
                Some((-1, -1)),
                Some((0, 64)),
            ]),
            2
        );
        // Demoted activator/detector decisions, single owner here.
        assert_eq!(
            activator_action(CartKind::Tnt, true),
            ActivatorAction::PrimeTnt
        );
        assert_eq!(
            activator_action(CartKind::Hopper, true),
            ActivatorAction::DisableHopperCart
        );
        assert_eq!(
            activator_action(CartKind::Rideable, true),
            ActivatorAction::EjectPassenger
        );
        assert_eq!(
            activator_action(CartKind::Tnt, false),
            ActivatorAction::None
        );
        // Unpowered activator re-enables a hopper cart only.
        assert_eq!(
            activator_action(CartKind::Hopper, false),
            ActivatorAction::EnableHopperCart
        );
        assert_eq!(
            activator_action(CartKind::Rideable, false),
            ActivatorAction::None
        );
        assert!(hopper_enabled(false));
        assert!(!hopper_enabled(true));
        // Bedrock rate, one item per two ticks: the caller
        // decrements-and-returns on a positive cooldown, so
        // the stored cooldown is period - 1 (see the const).
        assert_eq!(HOPPER_CART_TRANSFER_COOLDOWN, 1);
        // Hopper-cart suck: pass 0 takes items over the cart
        // (11/16 up to two blocks, half a block sideways),
        // pass 1 items touching the inflated cart box; a
        // touching-at-the-face item and corrupt positions
        // meet neither (strict intersection).
        let cart = Vec3::new(10.5, 64.0625, -3.5);
        assert!(hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, 65.0, -3.5),
            0
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, 64.0625, -3.5),
            0
        ));
        assert!(hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, 64.0625, -3.5),
            1
        ));
        assert!(hopper_cart_can_suck(
            cart,
            Vec3::new(11.3, 64.2, -3.5),
            1
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(11.375, 64.2, -3.5),
            1
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, 66.0625, -3.5),
            0
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(f64::NAN, 65.0, -3.5),
            0
        ));
        assert!(!hopper_cart_can_suck(
            Vec3::new(f64::INFINITY, 64.0, 0.0),
            Vec3::new(10.5, 65.0, -3.5),
            1
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, 65.0, -3.5),
            2
        ));
        // The strict comparisons alone reject every corrupt
        // position (no finiteness guard in the rule): NaN or
        // infinite cart/item on any axis, either pass, and a
        // finite-but-huge pair whose box edges overflow.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for pass in [0, 1] {
                assert!(!hopper_cart_can_suck(
                    Vec3::new(bad, 64.0, 0.0),
                    Vec3::new(10.5, 65.0, -3.5),
                    pass
                ));
                assert!(!hopper_cart_can_suck(
                    cart,
                    Vec3::new(10.5, bad, -3.5),
                    pass
                ));
                assert!(!hopper_cart_can_suck(
                    cart,
                    Vec3::new(10.5, 65.0, bad),
                    pass
                ));
            }
        }
        assert!(!hopper_cart_can_suck(
            Vec3::new(1.0e308, 1.0e308, 0.0),
            Vec3::new(1.0e308, 1.0e308, 0.0),
            0
        ));
        // Cart contents key round-trips the full runtime id
        // and never claims a real block cell.
        for id in [0i64, 1, -1, i64::MAX, 0x1_0000_0001] {
            let (x, y, z) = cart_container_key(id);
            assert_eq!(y, CART_KEY_Y);
            assert_eq!(cart_id_from_key(x, y, z), Some(id));
        }
        assert_eq!(cart_id_from_key(0, 64, 0), None);
        // Spawner keeps the base eject; command-block overrides
        // with a command run (parked), never an eject.
        assert_eq!(
            activator_action(CartKind::Spawner, true),
            ActivatorAction::EjectPassenger
        );
        assert_eq!(
            activator_action(CartKind::CommandBlock, true),
            ActivatorAction::None
        );
        assert_eq!(detector_signal(false, None), 0);
        assert_eq!(detector_signal(true, None), 15);
        // Power is 15 under any cart: a container cart's
        // contents signal is the comparator analog reading,
        // so an empty chest cart (0) still powers the rail
        // and a half-full one (8) does not weaken it.
        assert_eq!(detector_signal(true, Some(0)), 15);
        assert_eq!(detector_signal(true, Some(8)), 15);
        assert_eq!(detector_signal(false, Some(8)), 0);
        // Rail centering/yaw/seat/fuse and off-rail/push rules
        // (live in tick_one_vehicle; former inline values).
        assert_eq!(TNT_PRIME_FUSE, 80);
        assert_eq!(BEDROCK_SEAT_OFFSET, 0.35);
        assert_eq!(rail_centre(2.0, 2), 2.0 + 0.5 * 0.3);
        assert_eq!(rail_centre(f64::NAN, 2).is_nan(), true);
        assert_eq!(rail_cross_keep(0.4), 0.2);
        assert_eq!(rail_cross_keep(f64::NAN), 0.0);
        assert_eq!(rail_yaw(true, 0.1), 270.0);
        assert_eq!(rail_yaw(true, -0.1), 90.0);
        assert_eq!(rail_yaw(false, 0.0), 0.0);
        assert_eq!(rail_yaw(false, -0.1), 180.0);
        assert_eq!(rail_yaw(true, f64::NAN), 270.0);
        assert_eq!(rail_target_y(64), 64.0625);
        assert_eq!(rail_vel_y(-0.5, 65.0, 64.0625), -0.1);
        assert_eq!(rail_vel_y(-0.5, 64.0625, 64.0625), 0.0);
        assert_eq!(rail_vel_y(f64::NAN, 64.0, 64.0625), 0.0);
        let off = off_rail_step(Vec3::new(1.0, 0.0, 1.0), 0.08, 0.02, -3.92, None);
        assert_eq!((off.x, off.z), (0.85, 0.85));
        assert_eq!(off.y, -0.08 * 0.98);
        let driven = off_rail_step(
            Vec3::ZERO, 0.0, 0.0, -3.92, Some((50.0, 1.0, 0.0)));
        assert_eq!(driven.x, 0.01);
        let dead = off_rail_step(
            Vec3::ZERO, 0.0, 0.0, -3.92, Some((0.05, 1.0, 0.0)));
        assert_eq!(dead.x, 0.0);
        // A corrupt diagonal look is unit-capped as a vector:
        // per-component clamping alone kept `(1, 1)` at length
        // sqrt(2) and nudged sqrt(2) * 0.01 instead of 0.01.
        // A shorter-than-unit look keeps its own length.
        let diag = off_rail_step(
            Vec3::ZERO, 0.0, 0.0, -3.92, Some((1.0, 1.0, 1.0)));
        assert_eq!(diag.x, diag.z);
        assert!(diag.x > 0.007 && diag.x < 0.01);
        assert!(((diag.x * diag.x + diag.z * diag.z).sqrt() - 0.01).abs() < 1.0e-15);
        let half = off_rail_step(
            Vec3::ZERO, 0.0, 0.0, -3.92, Some((1.0, 0.5, 0.0)));
        assert_eq!(half.x, 0.005);
        // Corrupt physics parameters never launch, flip or
        // hover the cart: negative/huge gravity, drag past 1
        // and a positive terminal velocity all read as a
        // cart that simply does not rise, and a non-finite
        // terminal velocity is no floor, not a 0.0 floor.
        assert_eq!(
            off_rail_step(Vec3::ZERO, -1.0e308, 2.0, 10.0, None).y,
            0.0
        );
        assert_eq!(
            off_rail_step(
                Vec3::new(0.0, -1.0, 0.0), 0.08, 0.02, f64::NAN, None
            )
            .y,
            -1.08 * 0.98
        );
        assert_eq!(
            off_rail_step(
                Vec3::new(0.0, -10.0, 0.0), 0.08, 0.02, 5.0, None
            )
            .y,
            -9.8784
        );
        // Zero is not a fall speed either, in either sign:
        // raw, a `0.0`/`-0.0` terminal velocity passed the
        // guard as a floor and the same falling cart hovered
        // at 0 instead of falling like the corrupt positive
        // and NaN values above. A strictly negative terminal
        // velocity still floors the fall.
        for terminal in [0.0, -0.0] {
            assert_eq!(
                off_rail_step(
                    Vec3::new(0.0, -10.0, 0.0), 0.08, 0.02, terminal, None
                )
                .y,
                -9.8784
            );
        }
        assert_eq!(
            off_rail_step(
                Vec3::new(0.0, -10.0, 0.0), 0.08, 0.02, -3.92, None
            )
            .y,
            -3.92
        );
        // A fall speed and gravity whose difference overflows
        // never hand the tick `-Inf`/NaN, even with a corrupt
        // terminal velocity offering no floor.
        assert_eq!(
            off_rail_step(
                Vec3::new(0.0, -1.0e308, 0.0), 1.0e308, 0.0, f64::NAN, None
            )
            .y,
            -1.0e308
        );
        assert_eq!(
            off_rail_step(
                Vec3::new(0.0, -1.0e308, 0.0), 1.0e308, 1.0, f64::NAN, None
            )
            .y,
            0.0
        );
        // Full drag stops vertical motion even when the
        // overflowed subtraction would be NaN and a finite
        // terminal velocity is there for `f64::max` to hand
        // back instead of the dragged-to-zero speed: raw,
        // this fell at -3.92 despite the full drag.
        assert_eq!(
            off_rail_step(
                Vec3::new(0.0, -1.0e308, 0.0), 1.0e308, 1.0, -3.92, None
            )
            .y,
            0.0
        );
        assert!(cart_push_gate(0.5, 0.0, 0.5));
        assert!(!cart_push_gate(0.9, 0.0, 0.0));
        assert!(!cart_push_gate(0.0, 1.2, 0.0));
        assert!(!cart_push_gate(f64::NAN, 0.0, 0.0));
        // The per-axis reject ahead of the squared test is
        // exact at its faces: 0.9 on either horizontal axis
        // (either sign) is out, one ulp inside it is in, a
        // diagonal inside both axes can still be out on the
        // squared sum, and corrupt/far separations on any
        // axis never shove.
        assert!(!cart_push_gate(0.0, 0.0, 0.9));
        assert!(!cart_push_gate(-0.9, 0.0, 0.0));
        assert!(cart_push_gate(
            f64::from_bits(0.9f64.to_bits() - 1),
            0.0,
            0.0
        ));
        assert!(!cart_push_gate(0.7, 0.0, 0.7));
        assert!(cart_push_gate(0.63, 0.0, 0.63));
        assert!(!cart_push_gate(0.0, f64::NAN, 0.0));
        assert!(!cart_push_gate(0.0, 0.0, f64::INFINITY));
        assert!(!cart_push_gate(1.0e308, 0.0, 1.0e308));
        assert_eq!(push_quarter((0.4, -0.8)), (0.1, -0.2));
        assert_eq!(push_quarter((f64::NAN, 0.8)), (0.0, 0.2));
        let near = NearCarts {
            area: Aabb::new(Vec3::ZERO, Vec3::new(4.0, 4.0, 4.0)),
            boxes: vec![Aabb::new(Vec3::new(1.0, 0.0, 1.0), Vec3::new(2.0, 1.0, 2.0))],
        };
        assert_eq!(
            near.meeting(Aabb::new(Vec3::ZERO, Vec3::new(1.5, 1.0, 1.5)))
                .map(|b| b.len()),
            Some(1)
        );
        assert!(near
            .meeting(Aabb::new(Vec3::new(9.0, 0.0, 9.0), Vec3::new(10.0, 1.0, 10.0)))
            .is_none());
        assert!(Minecart::from_nbt(
            &horizon_core::nbt::Tag::Int(0),
            1,
            CartKind::Rideable
        )
        .is_none());
        // `HasTicked` is firstTick negated, both ways: a fresh cart
        // (first_tick) saves 0 and loads back first_tick, a ticked
        // cart saves 1, a vanilla HasTicked=1 loads as already
        // ticked, and an absent key reads as never ticked.
        let fresh = Minecart::new(3, CartKind::Rideable, Vec3::new(0.5, 64.0, 0.5));
        assert!(fresh.first_tick);
        let saved = fresh.to_nbt([0; 4], None);
        assert_eq!(
            saved.get("HasTicked"),
            Some(&horizon_core::nbt::Tag::Byte(0))
        );
        assert!(
            Minecart::from_nbt(&saved, 3, CartKind::Rideable)
                .unwrap()
                .first_tick
        );
        let mut ticked = fresh.clone();
        ticked.first_tick = false;
        let saved = ticked.to_nbt([0; 4], None);
        assert_eq!(
            saved.get("HasTicked"),
            Some(&horizon_core::nbt::Tag::Byte(1))
        );
        assert!(
            !Minecart::from_nbt(&saved, 3, CartKind::Rideable)
                .unwrap()
                .first_tick
        );
        let mut absent = saved.clone();
        if let horizon_core::nbt::Tag::Compound(map) = &mut absent {
            map.remove(&"HasTicked".into());
        }
        assert!(
            Minecart::from_nbt(&absent, 3, CartKind::Rideable)
                .unwrap()
                .first_tick
        );
        // Kind-foreign subclass keys neither load nor re-save: a
        // rideable cart handed a raw tag with a hopper's `Enabled`,
        // a furnace's `Fuel`/`PushX`/`PushZ` and a TNT cart's
        // `fuse` keeps its defaults and drops the keys, while the
        // owning kinds still read and write theirs.
        let plain = Minecart::new(3, CartKind::Rideable, Vec3::new(0.5, 64.0, 0.5));
        let mut raw = plain.to_nbt([0; 4], None);
        if let horizon_core::nbt::Tag::Compound(map) = &mut raw {
            for (key, value) in [
                ("Enabled", horizon_core::nbt::Tag::Byte(0)),
                ("Fuel", horizon_core::nbt::Tag::Short(100)),
                ("PushX", horizon_core::nbt::Tag::Double(1.0f64.to_bits())),
                ("PushZ", horizon_core::nbt::Tag::Double(2.0f64.to_bits())),
                ("fuse", horizon_core::nbt::Tag::Int(5)),
            ] {
                map.insert(key.into(), value);
            }
        }
        let loaded = Minecart::from_nbt(&raw, 3, CartKind::Rideable).unwrap();
        assert!(loaded.enabled);
        assert_eq!(loaded.fuel, 0);
        assert_eq!(loaded.push, Vec3::ZERO);
        assert_eq!(loaded.fuse, -1);
        let saved = plain.to_nbt([0; 4], Some(&raw));
        for key in ["Enabled", "Fuel", "PushX", "PushZ", "fuse"] {
            assert!(saved.get(key).is_none(), "foreign key {key} re-saved");
        }
        let furnace = Minecart::from_nbt(&raw, 4, CartKind::Furnace).unwrap();
        assert_eq!(furnace.fuel, 100);
        assert_eq!(furnace.push, Vec3::new(1.0, 0.0, 2.0));
        assert!(furnace.to_nbt([0; 4], Some(&raw)).get("Fuel").is_some());
        let tnt = Minecart::from_nbt(&raw, 5, CartKind::Tnt).unwrap();
        assert_eq!(tnt.fuse, 5);
        assert!(tnt.to_nbt([0; 4], Some(&raw)).get("fuse").is_some());
        // A corrupt saved NaN explosion power/factor reads as
        // the default (clamp alone passes NaN through) and is
        // not re-saved; an infinite one still clamps to 128.
        let mut nan_raw = raw.clone();
        if let horizon_core::nbt::Tag::Compound(map) = &mut nan_raw {
            map.insert(
                "explosion_power".into(),
                horizon_core::nbt::Tag::Float(f32::NAN.to_bits()),
            );
            map.insert(
                "explosion_speed_factor".into(),
                horizon_core::nbt::Tag::Double(f64::NAN.to_bits()),
            );
        }
        let tnt = Minecart::from_nbt(&nan_raw, 5, CartKind::Tnt).unwrap();
        assert_eq!(tnt.explosion_power, DEFAULT_EXPLOSION_POWER);
        assert_eq!(
            tnt.explosion_speed_factor,
            DEFAULT_EXPLOSION_SPEED_FACTOR
        );
        let saved = tnt.to_nbt([0; 4], Some(&nan_raw));
        assert!(saved.get("explosion_power").is_none());
        assert!(saved.get("explosion_speed_factor").is_none());
        let mut inf_raw = raw.clone();
        if let horizon_core::nbt::Tag::Compound(map) = &mut inf_raw {
            map.insert(
                "explosion_power".into(),
                horizon_core::nbt::Tag::Float(f32::INFINITY.to_bits()),
            );
        }
        let tnt = Minecart::from_nbt(&inf_raw, 5, CartKind::Tnt).unwrap();
        assert_eq!(tnt.explosion_power, 128.0);
        let hopper = Minecart::from_nbt(&raw, 6, CartKind::Hopper).unwrap();
        assert!(!hopper.enabled);
        assert!(hopper.to_nbt([0; 4], Some(&raw)).get("Enabled").is_some());
        // Command-block and spawner subclass keys likewise: a
        // plain cart handed a raw tag carrying them keeps its
        // defaults and drops every one (block-only flags
        // included), while the owning kinds still read and
        // write theirs -- minus the block-only flags, which no
        // cart saves, and a stale `SpawnData` the spawner's
        // save would not write (no next spawn set).
        let mut raw2 = raw.clone();
        if let horizon_core::nbt::Tag::Compound(map) = &mut raw2 {
            for (key, value) in [
                (
                    "Command",
                    horizon_core::nbt::Tag::String("say hi".into()),
                ),
                ("SuccessCount", horizon_core::nbt::Tag::Int(3)),
                ("TrackOutput", horizon_core::nbt::Tag::Byte(1)),
                ("UpdateLastExecution", horizon_core::nbt::Tag::Byte(1)),
                ("powered", horizon_core::nbt::Tag::Byte(1)),
                ("conditionMet", horizon_core::nbt::Tag::Byte(1)),
                ("auto", horizon_core::nbt::Tag::Byte(1)),
                ("Delay", horizon_core::nbt::Tag::Short(7)),
                ("MinSpawnDelay", horizon_core::nbt::Tag::Short(1)),
                ("SpawnData", horizon_core::nbt::Tag::Int(1)),
                (
                    "SpawnPotentials",
                    horizon_core::nbt::Tag::List(Vec::new()),
                ),
            ] {
                map.insert(key.into(), value);
            }
        }
        let loaded = Minecart::from_nbt(&raw2, 3, CartKind::Rideable).unwrap();
        assert!(loaded.command.command.is_empty());
        assert!(loaded.spawner.is_none());
        let saved = plain.to_nbt([0; 4], Some(&raw2));
        for key in [
            "Command",
            "SuccessCount",
            "TrackOutput",
            "UpdateLastExecution",
            "powered",
            "conditionMet",
            "auto",
            "Delay",
            "MinSpawnDelay",
            "SpawnData",
            "SpawnPotentials",
        ] {
            assert!(saved.get(key).is_none(), "foreign key {key} re-saved");
        }
        let command =
            Minecart::from_nbt(&raw2, 7, CartKind::CommandBlock).unwrap();
        assert_eq!(command.command.command, "say hi");
        let saved = command.to_nbt([0; 4], Some(&raw2));
        assert!(saved.get("Command").is_some());
        assert!(saved.get("SuccessCount").is_some());
        for key in ["powered", "conditionMet", "auto", "Delay", "SpawnData"] {
            assert!(saved.get(key).is_none(), "foreign key {key} re-saved");
        }
        // `CustomName` is the command cart's only name owner:
        // a name set in memory saves even with no raw tag
        // carrying one, a cleared name does not resurrect the
        // stale raw one, and a plain cart keeps its entity
        // `CustomName` from the raw tag untouched.
        let mut named_raw = raw2.clone();
        if let horizon_core::nbt::Tag::Compound(map) = &mut named_raw {
            map.insert(
                "CustomName".into(),
                horizon_core::nbt::Tag::String("stale".into()),
            );
        }
        let mut named = command.clone();
        named.command.custom_name =
            Some(horizon_core::nbt::Tag::String("named".into()));
        assert_eq!(
            named.to_nbt([0; 4], None).get("CustomName"),
            Some(&horizon_core::nbt::Tag::String("named".into()))
        );
        named.command.custom_name = None;
        assert!(
            named
                .to_nbt([0; 4], Some(&named_raw))
                .get("CustomName")
                .is_none()
        );
        assert_eq!(
            plain.to_nbt([0; 4], Some(&named_raw)).get("CustomName"),
            Some(&horizon_core::nbt::Tag::String("stale".into()))
        );
        let spawner = Minecart::from_nbt(&raw2, 8, CartKind::Spawner).unwrap();
        assert!(spawner.spawner.is_some());
        let saved = spawner.to_nbt([0; 4], Some(&raw2));
        assert!(saved.get("Delay").is_some());
        assert!(saved.get("SpawnPotentials").is_some());
        for key in ["Command", "powered", "SpawnData"] {
            assert!(saved.get(key).is_none(), "foreign key {key} re-saved");
        }
        // The reset also covers subclass state already in memory
        // on a non-owning kind, not only foreign keys in the tag:
        // a plain cart carrying stale items, explosion powers, a
        // command with its synced strings and a spawner loads
        // back to the constructor defaults (raw, all of it
        // survived the load while `to_nbt` stripped its keys).
        let mut stale = Minecart::new(3, CartKind::Rideable, Vec3::new(0.5, 64.0, 0.5));
        stale.items = vec![None; 3];
        stale.explosion_power = 99.0;
        stale.explosion_speed_factor = 99.0;
        stale.command.command = "say stale".into();
        stale.synced_command = "say stale".into();
        stale.synced_output = "stale".into();
        stale.spawner = Some(Default::default());
        assert_eq!(stale.load(&raw2), Some(()));
        assert!(stale.items.is_empty());
        assert!(stale.loot.is_none());
        assert_eq!(stale.explosion_power, DEFAULT_EXPLOSION_POWER);
        assert_eq!(
            stale.explosion_speed_factor,
            DEFAULT_EXPLOSION_SPEED_FACTOR
        );
        assert!(stale.command.command.is_empty());
        assert!(stale.synced_command.is_empty());
        assert!(stale.synced_output.is_empty());
        assert!(stale.spawner.is_none());
        // The pending-loot overlay is a container subclass's
        // save arm too: a stale unrolled loot table left in
        // memory on a plain cart must not re-save its
        // `LootTable`/`LootTableSeed` (raw, it did -- the one
        // subclass arm with no kind guard), while a chest
        // cart still saves its pending table and seed.
        let loot_tag = horizon_core::nbt::Tag::compound([
            (
                "LootTable",
                horizon_core::nbt::Tag::String(
                    "minecraft:chests/simple_dungeon".into(),
                ),
            ),
            ("LootTableSeed", horizon_core::nbt::Tag::Long(7)),
        ]);
        let pending =
            horizon_client::save::PendingContainerLoot::from_tag(&loot_tag)
                .unwrap();
        let mut plain_loot =
            Minecart::new(3, CartKind::Rideable, Vec3::new(0.5, 64.0, 0.5));
        plain_loot.loot = Some(pending.clone());
        let saved = plain_loot.to_nbt([0; 4], Some(&loot_tag));
        assert!(saved.get("LootTable").is_none());
        assert!(saved.get("LootTableSeed").is_none());
        let mut chest_loot =
            Minecart::new(3, CartKind::Chest, Vec3::new(0.5, 64.0, 0.5));
        chest_loot.loot = Some(pending);
        let saved = chest_loot.to_nbt([0; 4], None);
        assert_eq!(
            saved.get("LootTable"),
            Some(&horizon_core::nbt::Tag::String(
                "minecraft:chests/simple_dungeon".into()
            ))
        );
        assert_eq!(
            saved.get("LootTableSeed"),
            Some(&horizon_core::nbt::Tag::Long(7))
        );
        let mut spinning = Minecart::new(1, CartKind::Rideable, Vec3::ZERO);
        spinning.accumulate_rotation();
        let mut yaw = 10.0f32;
        spinning.rotate_passenger(&mut yaw);
        assert_eq!(yaw, 10.0);
        // A corrupt yaw while moving is no turn and does not
        // poison the accumulated offset: the next finite turn
        // still accumulates, and the passenger eases by half
        // of it instead of taking a NaN yaw.
        spinning.position = Vec3::new(1.0, 0.0, 0.0);
        spinning.yaw = f32::NAN;
        spinning.accumulate_rotation();
        assert_eq!(spinning.rotation_offset, 0.0);
        spinning.yaw = 90.0;
        spinning.previous_yaw = f32::INFINITY;
        spinning.accumulate_rotation();
        assert_eq!(spinning.rotation_offset, 0.0);
        spinning.previous_yaw = 0.0;
        spinning.accumulate_rotation();
        assert_eq!(spinning.rotation_offset, 90.0);
        spinning.rotate_passenger(&mut yaw);
        assert_eq!(yaw, -35.0);
        assert_eq!(spinning.passenger_yaw_delta, -45.0);
        // A corrupt stored offset resyncs without turning the
        // passenger, and a corrupt accumulated offset restarts
        // from 0 on the next finite turn.
        spinning.player_rotation_offset = f32::NAN;
        spinning.rotate_passenger(&mut yaw);
        assert_eq!(yaw, -35.0);
        assert_eq!(spinning.player_rotation_offset, 90.0);
        assert_eq!(spinning.passenger_yaw_delta, 0.0);
        spinning.rotation_offset = f32::NAN;
        spinning.rotate_passenger(&mut yaw);
        assert_eq!(yaw, -35.0);
        assert_eq!(spinning.player_rotation_offset, 0.0);
        spinning.accumulate_rotation();
        assert_eq!(spinning.rotation_offset, 90.0);
    }

    #[test]
    fn a_carts_horizontal_speed_is_the_square_root_of_the_summed_squares() {
        let mut cart = Minecart::new(1, CartKind::Rideable, Vec3::ZERO);
        let (x, z) = (0.9948098104480063_f64, 1.1936488591464942_f64);
        cart.velocity = Vec3::new(x, 0.0, z);
        assert_eq!(
            cart.horizontal().to_bits(),
            (x * x + z * z).sqrt().to_bits()
        );
        assert_eq!(cart.horizontal(), 1.5538481772378294);
    }

    #[test]
    fn hopper_cart_suck_faces_and_unknown_passes_stay_strict() {
        use super::*;
        let cart = Vec3::new(10.5, 64.0625, -3.5);
        // Exact faces meet neither pass (strict intersection)
        // on any axis; just inside the pass-0 x face does.
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(11.125, 65.0, -3.5),
            0
        ));
        assert!(hopper_cart_can_suck(
            cart,
            Vec3::new(11.124, 65.0, -3.5),
            0
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, 65.0, -2.875),
            0
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, cart.y + 11.0 / 16.0 - 0.25, -3.5),
            0
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, cart.y + HEIGHT, -3.5),
            1
        ));
        assert!(!hopper_cart_can_suck(
            cart,
            Vec3::new(10.5, cart.y - 0.25, -3.5),
            1
        ));
        // Unknown passes suck nothing, even an item inside
        // both real boxes, and a far item meets neither pass.
        for pass in [2, usize::MAX] {
            assert!(!hopper_cart_can_suck(
                cart,
                Vec3::new(10.5, 65.0, -3.5),
                pass
            ));
        }
        for pass in [0, 1] {
            assert!(!hopper_cart_can_suck(
                cart,
                Vec3::new(1000.5, 65.0, -3.5),
                pass
            ));
        }
    }
}

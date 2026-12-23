//! `AbstractBoat`'s state and the rules that need no game: water, land and air status, seats,
//! the bubble-column wobble, saving to NBT and the wood of a boat or raft item.
//!
//! Bedrock status (partial, not a fully-live claim): the Bedrock
//! server does not construct the `Boat` entity body, because its
//! tick/seats/NBT need the Java-shaped horizon-client
//! world/registry/leash surface, which the Bedrock server does
//! not have. That body (`Boat`, `Status`, its impls and
//! `put_ticks_frozen`) is therefore honestly demoted to
//! `cfg(any(test, feature = "test-support"))` and `pub(crate)`
//! — fields and methods included, not bare `pub` (grep of
//! `src/`+`crates/` finds no caller outside this file,
//! test or production): zero production callers, out of the
//! production build and out of the crate's public surface until
//! a real Bedrock path can drive it. The same grep demotes the
//! other file-only surfaces to private, compile-enforced:
//! `TYPE_BUILDS` (written by `entity_type`, read nowhere in the
//! tree despite the stale `Cargo.toml` test-support comment),
//! `BUBBLE_DOWN_EVENT`/`BUBBLE_UP_EVENT`, `saved_fire`/
//! `saved_ticks_frozen`/`put_ticks_frozen`. Every remaining
//! `pub` item has a named production caller in `src/` (server/entities/
//! containers/gameplay/player/horizon_adapter); `LeashAction`
//! stays `pub` because it is the return/parameter type of the
//! production-called `leash_interact`/`interact` pair. What IS
//! production-wired as the single
//! owner is the pure decision core the local Bedrock boat tick
//! duplicated: [`tick_motion`] (steering toward the driver,
//! strafe turn, forward thrust, water/land drag, speed cap,
//! buoyancy vs gravity fall) and [`seat_position`]/
//! [`SEAT_HEIGHT`]/[`DRIVER_SEAT_BACK`] (rider seat sync in
//! `server::tick_one_vehicle`, seat-offset metadata in
//! `entities`), plus `any_boat_wood` (entities/gameplay),
//! `clamp_rider_yaw` (entities/player/gameplay, reached from
//! the server vehicle tick), `WIDTH`/`HEIGHT` (entities),
//! `max_passengers` (server mount gate) and `CHEST_SLOTS`
//! (`containers` chest-boat slot count/sub-container). The
//! local parallel physics/seat literals in `tick_one_vehicle`
//! and the entities seat metadata are deleted; the adapter
//! only supplies the water-surface column scan, rider/input
//! gathering, the collision move, hit zeroing shared with
//! minecarts, and Bedrock packets/events. Bubble columns
//! are live too: [`BubbleColumn`] is the single owner of the
//! `onAboveBubbleColumn`/`tickBubbleColumn` countdown the
//! Bedrock adapter stores on its boat actor (`Mob::boat_bubble`)
//! and ticks in `server::tick_one_vehicle`, which scans the
//! hull column for a `bubble_column` cell (now also counted
//! as water surface for buoyancy), feeds its drag direction
//! in, and applies Horizon's asymmetric launch
//! ([`bubble_launch_vy`]: up sets vy 0.6, down adds -0.7
//! and ejects the riders) on the firing tick;
//! the test-only `horizon_adapter` bubble wrappers are
//! deleted, and the Java `EntityEvent` 71/72 ids
//! (`BUBBLE_DOWN_EVENT`/`BUBBLE_UP_EVENT`, no Bedrock
//! actor-event equivalent) are demoted with the `Boat`
//! body instead of sitting in the production build dead.
//! Hurt and leash are live too (second pass):
//! [`BoatHurt`] is the single owner of `AbstractBoat`'s
//! hurt wobble/damage accumulation (stored on `Mob::boat_hurt`,
//! worn off in `tick_one_vehicle`, fed by the server attack
//! path — a survival hit no longer pops the boat instantly;
//! it breaks only past the vanilla damage threshold or in
//! creative), and [`leash_interact`]/[`leash_pull`] own the
//! lead attach/detach decision and elastic pull the server
//! interact/vehicle tick apply (the saved holder already
//! resolved through `leads::saved_leash`). Still not
//! completely fully live: the Java entity struct itself has
//! no Bedrock owner (the actor is a local `Mob` carrying the
//! `BubbleColumn`/`BoatHurt` slices), and its Java NBT form
//! (`Boat::to_nbt`, `saved_fire`, `saved_ticks_frozen`) stays
//! demoted — Bedrock persistence is the generic
//! `EntityRecord` (kind/position/velocity/yaw, wood in
//! `motive`, leash, fire/freeze), not that compound. Paddle/rowing state is live: the private `paddling`
//! helper is Horizon's `controlBoat` paddle formula copied
//! verbatim (`[left_paddle, right_paddle]`: steering right
//! rows the left oar) and [`rowing_cue`] harmonizes it to the
//! Bedrock driver's analog input (paddle-force mode: any
//! nonzero forward axis, reverse included, rows both oars),
//! owning the stroke side, throttle and cue
//! duration the auth-input handler in `server` used to decide
//! inline (that duplicate is deleted); the adapter only
//! checks the rider is in a boat and sends the Animate cue.
//! Dismount is live too: [`dismount_position`]/
//! [`DISMOUNT_HOP_VY`] own the Bedrock boat step-out
//! (sideways by rider yaw, raised, small hop) that
//! `server::dismount_vehicle` ran inline for boats while
//! carts used `vehicle_teleport::cart_dismount`; that local
//! duplicate is deleted. The production core
//! also recovers corrupt non-finite adapter state/input
//! (client-fed driver input, stored yaw/velocity, bubble
//! countdown) to neutral instead of poisoning the actor,
//! and `leash_pull` keeps its output finite (a separation
//! past the f64 range still pulls at the cap, a stored
//! velocity near `f64::MAX` is not overflowed to infinity),
//! and caps the vertical speed at the terminal magnitude
//! both ways so deep-water buoyancy or a corrupt stored
//! `vy` cannot launch the hull unbounded. Submersion is
//! live too: [`Submersion`] is the single owner of
//! `outOfControlTicks` (stored on `Mob::boat_submersion`,
//! ticked in `server::tick_one_vehicle` from the same
//! water-surface scan, hull top under the surface =
//! under water); at 60 consecutive underwater ticks the
//! adapter ejects the riders, where before only the
//! demoted `Boat::tick_submersion` counted and a submerged
//! boat kept its riders forever. That demoted method now
//! delegates to the slice, so the counting rule has one
//! owner. Chest-boat interact is live too: [`interact`]
//! is Horizon's `AbstractBoat.interact`/`ChestBoat.interact`
//! order (lead first, then the chest whenever boarding
//! passes — sneak, a full seat, or out of control — and
//! no boarding in those cases) and
//! `server::interact_mob` applies it —
//! before, a chest boat only ever mounted, so its modeled
//! 27-slot `ChestBoat` container (window type, sub-
//! container, spill on break) had no production opener.
//! Not phone-proven.
#[cfg(any(test, feature = "test-support"))]
use horizon_client::{
    entity_rules::EntityRules,
    items::ItemStack,
    mobs::{
        leash::{Holder, Pending},
        riders,
    },
};
#[cfg(any(test, feature = "test-support"))]
use horizon_core::nbt::Tag;
#[cfg(any(test, feature = "test-support"))]
use horizon_core::{geometry::Aabb, random::EntityRandom};
use horizon_core::geometry::Vec3;
#[cfg(any(test, feature = "test-support"))]
use std::{f32::consts::PI, sync::Arc};

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Counts `Boat::entity_type` calls. No reader anywhere in
    /// `src/`+`crates/` (grep-verified), so private, not `pub`.
    static TYPE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    InWater,
    UnderWater,
    UnderFlowingWater,
    OnLand,
    InAir,
}
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub(crate) struct Boat {
    /// `Entity.xRot`: kept for `/tp` and `Rotation`; the kind turns only in yaw.
    pub(crate) pitch: f32,
    /// When it joined its list (`horizon_client::join_seq`); set by the list.
    pub(crate) join: horizon_client::join_seq::JoinSeq,
    pub(crate) attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    pub(crate) id: u32,
    /// Wood type (`oak`, `bamboo` for the raft).
    pub(crate) wood: Arc<str>,
    pub(crate) position: Vec3,
    pub(crate) previous: Vec3,
    pub(crate) velocity: Vec3,
    pub(crate) yaw: f32,
    pub(crate) previous_yaw: f32,
    pub(crate) delta_rotation: f32,
    pub(crate) status: Status,
    pub(crate) old_status: Status,
    /// `AbstractBoat.oldStatus` is null until the first tick has set a status.
    pub(crate) status_known: bool,
    pub(crate) water_level: f64,
    pub(crate) land_friction: f32,
    pub(crate) out_of_control: f32,
    /// `AbstractBoat.DATA_ID_BUBBLE_TIME` (synched): the ticks of `BUBBLE_TIME`
    /// left before a bubble column lifts or drags the boat; 0 when it is not
    /// over one.
    pub(crate) bubble_time: i32,
    /// `AbstractBoat.isAboveBubbleColumn`, set by `onAboveBubbleColumn` and
    /// cleared by `tickBubbleColumn` (the server's).
    pub(crate) above_bubble_column: bool,
    /// `AbstractBoat.bubbleColumnDirectionIsDown`.
    pub(crate) bubble_down: bool,
    /// The server asked a rider whose client moves it (a player) to get out:
    /// `guest_vehicle_tick` honors it (`Entity.ejectPassengers`).
    pub(crate) eject_riders: bool,
    /// `Entity.tickCount`, counted where the wobble is (a client's tick).
    pub(crate) tick_count: i32,
    /// Server tick in which the boat last moved under its own tick.
    pub(crate) last_tick: Option<u64>,
    /// `AbstractBoat.bubbleMultiplier`, `bubbleAngle` and `bubbleAngleO`
    /// (a client's).
    pub(crate) bubble_multiplier: f32,
    pub(crate) bubble_angle: f32,
    pub(crate) bubble_angle_old: f32,
    pub(crate) hurt_time: i32,
    pub(crate) hurt_dir: i32,
    pub(crate) damage: f32,
    /// `Entity.remainingFireTicks` (`Fire` in its save): burning while
    /// positive, a fire block's cooldown while negative.
    pub(crate) fire_ticks: i32,
    /// `Entity.ticksFrozen` (`TicksFrozen` in its save): powder snow builds
    /// it up (`InsideBlockEffectType.FREEZE`); only a living entity melts it.
    pub(crate) ticks_frozen: i32,
    /// `Entity.noGravity` (`NoGravity` in its save).
    pub(crate) no_gravity: bool,
    pub(crate) paddles: [f32; 2],
    pub(crate) paddling: [bool; 2],
    /// Whether this boat has a player controlling its paddles.
    pub(crate) paddle_controller: bool,
    /// `getPassengers` in the order a server's last `SetPassengers` listed
    /// them (a server's client); empty where this game seats them itself.
    pub(crate) listed_passengers: Vec<u32>,
    /// left, right, up, down
    pub(crate) input: [bool; 4],
    pub(crate) on_ground: bool,
    /// `Entity.fallDistance`: counted by `AbstractBoat.checkFallDamage`, saved
    /// and loaded (`fall_distance`).
    pub(crate) fall_distance: f64,
    /// `AbstractBoat.lastYd`: the vertical velocity `checkFallDamage` saw,
    /// before the move's collisions zeroed it; `getWaterLevelAbove` scans with it.
    pub(crate) last_yd: f64,
    /// `Entity.stuckSpeedMultiplier`: set where the boat sits in powder snow
    /// (`PowderSnowBlock.entityInside`) or a cobweb (`WebBlock.entityInside`),
    /// spent by the next move.
    pub(crate) stuck: Vec3,
    /// `ChestBoat`: a chest with 27 slots in the back seat.
    pub(crate) chest: bool,
    pub(crate) items: Vec<Option<ItemStack>>,
    /// `AbstractBoat.leashData`: who holds its lead (`boat_leads.rs`).
    pub(crate) leash: Option<Holder>,
    /// The player a `Holder::Player` lead is tied to (their UUID).
    pub(crate) leash_player: Option<[i32; 4]>,
    /// A holder read from a save that is not in the world yet.
    pub(crate) leash_pending: Option<Pending>,
    /// `LeashData.angularMomentum`.
    pub(crate) leash_spin: f64,
    /// `Entity.tickCount`, for the 100 ticks a saved holder is waited for.
    pub(crate) age: i32,
    pub(crate) random: EntityRandom,
}
/// `ChestBoat.CONTAINER_SIZE`.
pub const CHEST_SLOTS: usize = 27;
/// `AbstractBoat.BUBBLE_TIME`: the ticks over a bubble column before it
/// lifts or drags the boat.
const BUBBLE_TIME: i32 = 60;
/// `EntityEvent` 71 and 72, which `AbstractBoat.tickBubbleColumn` broadcasts
/// for a down and an up column. Java-shaped only: no production
/// caller (the Bedrock bubble launch in `server::tick_one_vehicle`
/// applies [`bubble_launch_vy`] without a Bedrock actor-event
/// equivalent), so like the `Boat` body they are demoted out of
/// the production build instead of sitting in it as dead copied
/// surface; the live Bedrock output is the launch velocity.
#[cfg(any(test, feature = "test-support"))]
const BUBBLE_DOWN_EVENT: i8 = 71;
#[cfg(any(test, feature = "test-support"))]
const BUBBLE_UP_EVENT: i8 = 72;
/// `AbstractBoat.handleBubbleColumnEffect` on the firing
/// tick, copied from Horizon: an up column (soul sand)
/// *sets* the vertical velocity to [`BUBBLE_UP_VY`], a down
/// column (magma) *adds* [`BUBBLE_DOWN_DVY`] to it. The two
/// are not symmetric — the adapter used to add ±0.7 both
/// ways, overshooting the launch and keeping any upward
/// velocity the hull already had.
const BUBBLE_UP_VY: f64 = 0.6;
const BUBBLE_DOWN_DVY: f64 = -0.7;
/// Vertical velocity after the bubble column fires:
/// `down` drags by [`BUBBLE_DOWN_DVY`], up launches at
/// exactly [`BUBBLE_UP_VY`]. Production caller:
/// `server::tick_one_vehicle`, which also ejects the
/// riders on a down firing (Horizon's
/// `tick_boat_bubble_column` lets them out first).
pub fn bubble_launch_vy(down: bool, vy: f64) -> f64 {
    if down {
        // Bedrock boundary, as in `tick_motion`: a corrupt
        // non-finite stored `vy` recovers to neutral before
        // the drag instead of poisoning the actor, and a
        // huge finite one is held to the same terminal
        // magnitude `tick_motion` caps vertical speed at
        // before the drag is added — otherwise it passed
        // through unbounded (`1e308 + -0.7`) and the adapter
        // moved the hull by it that tick, bypassing the
        // cap. Every velocity `tick_motion` can hand in
        // (already within the terminal magnitude) keeps the
        // exact vanilla add, down to
        // `FALL_TERMINAL_VELOCITY + BUBBLE_DOWN_DVY`.
        finite_or(vy, 0.0)
            .clamp(FALL_TERMINAL_VELOCITY, RISE_TERMINAL_VELOCITY)
            + BUBBLE_DOWN_DVY
    } else {
        BUBBLE_UP_VY
    }
}

/// `AbstractBoat`'s bubble-column state without a `Boat` body:
/// `DATA_ID_BUBBLE_TIME`, `isAboveBubbleColumn` and
/// `bubbleColumnDirectionIsDown`, ticked by the Bedrock adapter
/// that owns the actor. Production caller:
/// `server::tick_one_vehicle` (state stored on `Mob::boat_bubble`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BubbleColumn {
    /// Ticks of `BUBBLE_TIME` left before the column launches
    /// or drags the boat; 0 when it is not over one.
    time: i32,
    /// Set by `onAboveBubbleColumn`, cleared by each tick.
    above: bool,
    /// `bubbleColumnDirectionIsDown`.
    down: bool,
}

impl BubbleColumn {
    /// One server tick over (`Some(down)`, the column's drag
    /// direction) or off (`None`) a bubble column, in
    /// `onAboveBubbleColumn` then `tickBubbleColumn` order:
    /// entering arms `BUBBLE_TIME` (only from 0, so staying
    /// over the column does not re-arm), leaving resets the
    /// countdown, and the tick it runs out returns
    /// `Some(down)` — the adapter runs the boat's vertical
    /// velocity through [`bubble_launch_vy`] (and ejects
    /// the riders when `down`).
    pub fn tick(&mut self, above: Option<bool>) -> Option<bool> {
        // Bedrock boundary: the countdown is adapter-stored
        // state; a corrupt negative value would never re-arm
        // (only 0 arms) and an over-long one would delay the
        // launch past BUBBLE_TIME, so normalize it first.
        self.time = self.time.clamp(0, BUBBLE_TIME);
        match above {
            Some(down) => {
                self.above = true;
                self.down = down;
                if self.time == 0 {
                    self.time = BUBBLE_TIME;
                }
            }
            None => {
                self.above = false;
                self.time = 0;
                return None;
            }
        }
        // `time` is 1..=BUBBLE_TIME here (clamped above, and
        // the `Some` arm re-arms 0), so the decrement cannot
        // underflow and fires exactly when it reaches 0.
        self.time -= 1;
        let fired = (self.time == 0).then_some(self.down);
        self.above = false;
        fired
    }
}
/// `AbstractBoat` hurt state without a `Boat` body:
/// `DATA_ID_HURT`/`DATA_ID_HURTDIR` and the accumulated
/// `damage`. Production caller: stored on `Mob::boat_hurt`,
/// fed by the server attack path, worn off in
/// `server::tick_one_vehicle`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoatHurt {
    time: i32,
    dir: i32,
    damage: f32,
}
impl Default for BoatHurt {
    fn default() -> Self { Self { time: 0, dir: 1, damage: 0.0 } }
}
/// `AbstractBoat.hurtServer`: damage past this breaks the boat.
const HURT_BREAK_DAMAGE: f32 = 40.0;
/// `AbstractBoat.hurtServer`: the hurt wobble a hit sets, in
/// ticks; wear-off only ever counts it down from here.
const HURT_TIME_TICKS: i32 = 10;
impl BoatHurt {
    /// One hit of `amount` (vanilla: flip hurt direction,
    /// hurt time 10, `damage += amount * 10`); returns true
    /// when the boat breaks (past [`HURT_BREAK_DAMAGE`], or
    /// any creative hit). A non-positive/non-finite amount
    /// is no hit at all in survival.
    pub fn hurt(&mut self, amount: f32, creative: bool) -> bool {
        if creative { return true; }
        if !amount.is_finite() || amount <= 0.0 { return false; }
        self.dir = -self.dir.signum().max(-1).min(1);
        if self.dir == 0 { self.dir = -1; }
        self.time = HURT_TIME_TICKS;
        // Vanilla wear-off (below) can leave `damage`
        // negative (down to just above -1) after a
        // fractional hit, and the next hit accumulates
        // from there; clamping the stored value to 0 here
        // (and in `wear_off`) erased that credit, so a
        // boat worn past zero broke one hit sooner than
        // vanilla. A corrupt stored value below -1 keeps
        // only the most credit vanilla can hold, NaN/-inf
        // recover to neutral, and +inf still breaks.
        let base = if self.damage.is_finite() {
            self.damage.max(-1.0)
        } else if self.damage > 0.0 {
            f32::MAX
        } else {
            0.0
        };
        self.damage = (base + amount * 10.0).min(f32::MAX);
        self.damage > HURT_BREAK_DAMAGE
    }
    /// `AbstractBoat.tick`: hurt wobble and damage wear off.
    /// Vanilla decrements `damage` only while it is
    /// positive, so a fractional remainder wears past zero
    /// to a negative credit (above -1) the next hit
    /// accumulates from, instead of stopping at 0.
    pub fn wear_off(&mut self) {
        // The wobble time is only ever set to
        // `HURT_TIME_TICKS` and counted down, so hold a
        // corrupt stored value (the demoted `Boat` body
        // feeds its raw field in) to that range first, as
        // `BubbleColumn::tick` holds its countdown: an
        // over-long time otherwise kept the hull wobbling
        // for that many ticks — at `i32::MAX`, effectively
        // forever — instead of wearing off. The clamp also
        // covers the negative end, so the decrement below
        // cannot underflow.
        self.time = (self.time.clamp(0, HURT_TIME_TICKS) - 1).max(0);
        // The wobble direction is only ever ±1 (the default
        // and `hurt`'s flip); a corrupt stored value (the
        // demoted `Boat` body feeds its raw field in) would
        // otherwise persist through wear-off, since `hurt`
        // is the only other writer. Normalize it here, the
        // single owner, like time/damage below.
        self.dir = match self.dir.signum() {
            0 => 1,
            sign => sign,
        };
        // Only NaN/-inf recover to neutral: `+inf` is past
        // the break threshold (`hurt` treats it as a break,
        // and vanilla's `damage -= 1` leaves it infinite,
        // as it does a finite `f32::MAX`), so clearing it
        // here — wear-off ticks before the next hit in
        // production — silently saved a boat `hurt` would
        // have broken.
        if self.damage.is_nan() || self.damage == f32::NEG_INFINITY {
            self.damage = 0.0;
        } else if self.damage > 0.0 {
            self.damage -= 1.0;
        } else {
            // Already worn out: keep the negative credit,
            // bounded to what vanilla wear-off can leave.
            self.damage = self.damage.max(-1.0);
        }
    }
}

/// `AbstractBoat` submersion state without a `Boat` body:
/// `outOfControlTicks`, counted while the hull is under
/// water (`Status::UnderWater`/`UnderFlowingWater`) and
/// reset by any other status. Production caller: stored on
/// `Mob::boat_submersion`, ticked in
/// `server::tick_one_vehicle`, which ejects the riders on
/// the tick this reports out of control — before this slice
/// only the demoted `Boat::tick_submersion` counted it and
/// a submerged Bedrock boat kept its riders forever.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Submersion {
    /// Consecutive underwater ticks (`outOfControlTicks`).
    pub out_of_control: f32,
}
/// Ticks underwater before `AbstractBoat.tick` ejects its
/// passengers: vanilla ejects once the counter reaches 60,
/// the same threshold at which `interact` stops boarding
/// (`outOfControlTicks < 60` boards). The tick used to
/// require passing 60, so at exactly 60 boarding already
/// refused (a chest boat opened) while the riders stayed
/// aboard one extra tick.
const SUBMERSION_EJECT_TICKS: f32 = 60.0;
impl Submersion {
    /// One tick with the hull under water or not; returns
    /// true when the passengers lose control and are
    /// ejected (counter reaching [`SUBMERSION_EJECT_TICKS`]).
    /// A corrupt non-finite/negative stored counter recovers
    /// to 0 instead of ejecting (or never ejecting) forever,
    /// matching the other production slices' boundary guard.
    pub fn tick(&mut self, under_water: bool) -> bool {
        if !self.out_of_control.is_finite() || self.out_of_control < 0.0 {
            self.out_of_control = 0.0;
        }
        self.out_of_control =
            if under_water { self.out_of_control + 1.0 } else { 0.0 };
        self.out_of_control >= SUBMERSION_EJECT_TICKS
    }
    /// Whether the hull top at height `y` is under a water
    /// surface at `surface` (the Bedrock harmonization of
    /// `getStatus`'s under-water test: the adapter supplies
    /// the surface from its column scan, `None` = no water).
    pub fn hull_under_water(surface: Option<f64>, y: f64) -> bool {
        surface
            .filter(|s| s.is_finite() && y.is_finite())
            .map(|s| y + HEIGHT < s)
            .unwrap_or(false)
    }
}

/// What using an item on a boat does about its lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeashAction { Attach, Detach, Mount }
/// Lead decision for a boat interact (single owner; the
/// server vehicle interact used to mount unconditionally,
/// so a lead could never attach), in Horizon's
/// `Entity.interact` order (which `AbstractBoat.interact`
/// runs first): a lead on an unleashed boat attaches, and
/// the holder using the boat again detaches — with any
/// held item or an empty hand, not only while holding
/// another lead (that used to mount the holder instead,
/// so the lead could only come off by spending a second
/// lead click). Anything else (incl. another holder's
/// lead) mounts as before.
pub fn leash_interact(
    held_lead: bool, leashed_by_me: bool, leashed: bool,
) -> LeashAction {
    match (held_lead, leashed_by_me, leashed) {
        // Detach needs a lead actually on the boat: the
        // inconsistent holder-without-a-leash state must not
        // detach (the caller drops a lead item on Detach,
        // so it would duplicate one from nothing).
        (_, true, true) => LeashAction::Detach,
        (true, false, false) => LeashAction::Attach,
        _ => LeashAction::Mount,
    }
}

/// What using an item on a boat does, in Horizon's
/// `AbstractBoat.interact` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoatInteract {
    AttachLeash,
    DetachLeash,
    OpenChest,
    Mount,
    Pass,
}
/// Boat interact decision (single owner; the server used
/// to mount unconditionally past the lead check, so a
/// chest boat's container could never open and a sneaking
/// or out-of-control boat still took riders): the lead
/// (`Entity.interact`, via [`leash_interact`]) first, then
/// `ChestBoat.interact` opens the chest whenever
/// `AbstractBoat.interact` passes boarding: sneaking, the
/// seat full (`has_room` is Horizon's `boat_has_room`: a
/// free seat and the hull not under water), or out of
/// control ([`SUBMERSION_EJECT_TICKS`] reached — that case
/// used to fall through to `Pass` here and only opened in
/// production because the caller also folded the counter
/// into `has_room`, a second encoding of the same rule).
/// Production caller: `server::interact_mob`, which opens
/// the modeled `ChestBoat` container on `OpenChest`.
pub fn interact(
    chest: bool,
    sneaking: bool,
    has_room: bool,
    out_of_control: f32,
    leash: LeashAction,
) -> BoatInteract {
    match leash {
        LeashAction::Attach => return BoatInteract::AttachLeash,
        LeashAction::Detach => return BoatInteract::DetachLeash,
        LeashAction::Mount => {}
    }
    // Bedrock boundary: the counter is adapter-stored state.
    // A corrupt non-finite/negative value cannot prove the
    // hull is in control, so fail closed (no boarding; a
    // chest boat still opens) instead of letting NaN's false
    // comparisons fall through to `Mount` — production only
    // avoided that through the caller's separate
    // `out_of_control == 0.0` has-room encoding.
    let out_of_control = !out_of_control.is_finite()
        || out_of_control < 0.0
        || out_of_control >= SUBMERSION_EJECT_TICKS;
    if chest && (sneaking || !has_room || out_of_control) {
        return BoatInteract::OpenChest;
    }
    if sneaking || out_of_control || !has_room {
        return BoatInteract::Pass;
    }
    BoatInteract::Mount
}
/// Slack before a boat's lead starts pulling, and the
/// elastic pull per block past it (capped), harmonized to
/// the Bedrock vehicle tick (`Leashable` spring; the hull
/// speed cap in [`tick_motion`] still bounds the result
/// next tick). Production caller: `tick_one_vehicle`.
const LEASH_SLACK: f64 = 4.0;
const LEASH_PULL: f64 = 0.02;
const LEASH_PULL_MAX: f64 = 0.2;
/// Velocity after one tick of lead pull toward `holder`.
pub fn leash_pull(position: [f64; 3], holder: [f64; 3], mut velocity: Vec3) -> Vec3 {
    // Bedrock boundary, as in `tick_motion`: a corrupt
    // non-finite stored velocity recovers to neutral
    // instead of being written back into the actor.
    velocity.x = finite_or(velocity.x, 0.0);
    velocity.y = finite_or(velocity.y, 0.0);
    velocity.z = finite_or(velocity.z, 0.0);
    let d = [
        holder[0] - position[0],
        holder[1] - position[1],
        holder[2] - position[2],
    ];
    // No separate finite check of the six coordinates on
    // the common path: a non-finite coordinate makes its
    // difference NaN or infinite, so a finite `d` already
    // proves both endpoints finite. The coordinate check
    // runs only on the non-finite-`d` path below, where it
    // tells a corrupt infinite endpoint (no pull) from a
    // finite separation that overflowed `d` (capped pull);
    // a NaN difference is always the corrupt case. Every
    // leashed tick used to pay the six coordinate checks
    // on top of the three difference checks.
    // Fast path inside the slack, before those three
    // difference checks: the separation is at most
    // `sqrt(3) * m`, and `0.5773 < 1 / sqrt(3)`, so this
    // bound is strictly inside `LEASH_SLACK` and the exact
    // path below would return `velocity` unchanged — skip
    // its finite checks, divisions and square root for the
    // common holder-nearby tick (this also covers
    // `m == 0.0`). The conditional max is the true largest
    // component for a finite `d` (the only case `m` is
    // used below); `f64::max` here would pay its NaN-case
    // dance on every tick, since finiteness is not proven
    // yet. A NaN component cannot raise `m`: in the first
    // component it leaves `m` NaN and the bound fails, in a
    // later one the bound decides on the other components
    // alone — either way the outcome is the sanitized
    // `velocity` unchanged, here or in the corrupt branch
    // below, which is what the old finite-first order
    // returned. An infinite component raises `m` past the
    // bound, so no corrupt separation pulls or escapes
    // sanitizing.
    let (ax, ay, az) = (d[0].abs(), d[1].abs(), d[2].abs());
    let mut m = ax;
    if ay > m { m = ay; }
    if az > m { m = az; }
    if m <= LEASH_SLACK * 0.5773 { return velocity; }
    // Unit pull direction and separation. An ordinary
    // separation takes its length directly (below); only a
    // huge finite one scales by its largest component
    // first, since squaring it overflowed to infinity and
    // `d / inf` zeroed the direction. A separation past the
    // f64 range overflows `d` itself to infinity; that used
    // to return no pull at all, so scale the coordinates
    // first there (each scaled difference is in -2..2) and
    // let the capped pull below apply as for any far holder.
    let (unit, dist) = if d.iter().all(|c| c.is_finite()) {
        if m <= LEASH_SLACK {
            // Inside-slack check on the squared separation
            // before the square root: a holder past the
            // fast-path bound but still within the slack
            // (e.g. 3 blocks along one axis, the common
            // leashed tick) used to pay the direct path's
            // `sqrt`, reciprocal and unit multiplies only
            // for `dist <= LEASH_SLACK` below to return
            // `velocity` unchanged. This is the same
            // squared sum that path square-roots, in the
            // same order, so `dist_sq <= LEASH_SLACK^2`
            // holds exactly when its `dist <= LEASH_SLACK`
            // would; a pulling diagonal in this range
            // reuses `dist_sq` for its length instead of
            // recomputing the squares.
            let dist_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if dist_sq <= LEASH_SLACK * LEASH_SLACK {
                return velocity;
            }
            let dist = dist_sq.sqrt();
            let inv_dist = 1.0 / dist;
            (
                [d[0] * inv_dist, d[1] * inv_dist, d[2] * inv_dist],
                dist,
            )
        } else if m <= 1.0e150 {
            // Direct length, no scaling round-trip: `m` is
            // past the fast path, so the largest square is
            // past 5 and the length cannot underflow to 0,
            // and at `m <= 1e150` the squared length is at
            // most 3e300, far from overflow. Scaling by `m`
            // first (the branch below, kept for huge finite
            // separations) paid a second reciprocal and the
            // scale/unscale multiplies on every pulling
            // tick for a range already proven safe here;
            // the unit/dist differ from the scaled values
            // by a few ulp, pinned in the tests.
            let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let inv_dist = 1.0 / dist;
            (
                [d[0] * inv_dist, d[1] * inv_dist, d[2] * inv_dist],
                dist,
            )
        } else {
            // One reciprocal per scaling instead of a division
            // per component: `1.0 / m` is finite and nonzero
            // (subnormal at `m` near `f64::MAX`, still with
            // ~1e-15 relative precision), and each scaled
            // component differs from the direct division by
            // at most a few ulp — far below the pull's own
            // rounding, and pinned against the
            // direct-division values in the tests.
            let inv_m = 1.0 / m;
            let scaled = [d[0] * inv_m, d[1] * inv_m, d[2] * inv_m];
            // Each scaled component is in -1..=1 (one is ±1),
            // so the squared length is in 1..=3 and a plain
            // `sqrt` cannot overflow.
            let scaled_len = (scaled[0] * scaled[0]
                + scaled[1] * scaled[1]
                + scaled[2] * scaled[2])
                .sqrt();
            let inv_len = 1.0 / scaled_len;
            (
                [
                    scaled[0] * inv_len,
                    scaled[1] * inv_len,
                    scaled[2] * inv_len,
                ],
                m * scaled_len,
            )
        }
    } else if d.iter().any(|c| c.is_nan())
        || !position.iter().chain(&holder).all(|c| c.is_finite())
    {
        // Corrupt endpoint (see above): no pull, and the
        // sanitized velocity is what the caller stores.
        return velocity;
    } else {
        let m = position
            .iter()
            .chain(&holder)
            .fold(0.0f64, |a, c| a.max(c.abs()));
        // Differences of scaled coordinates cannot overflow.
        // `d` overflowed, so some coordinate pair is large
        // and opposite-signed and `m` is past `f64::MAX / 2`:
        // `1.0 / m` is nonzero (subnormal at the extreme,
        // as above) and the scaled difference of that pair
        // is ~1 or more, so `len` below cannot be 0.
        let inv_m = 1.0 / m;
        let scaled = [
            holder[0] * inv_m - position[0] * inv_m,
            holder[1] * inv_m - position[1] * inv_m,
            holder[2] * inv_m - position[2] * inv_m,
        ];
        // Scaled differences are in -2..2, so the squared
        // length is at most 12 and `sqrt` is overflow-safe
        // here too (see the finite branch above).
        let len = (scaled[0] * scaled[0]
            + scaled[1] * scaled[1]
            + scaled[2] * scaled[2])
            .sqrt();
        let inv_len = 1.0 / len;
        (
            [scaled[0] * inv_len, scaled[1] * inv_len, scaled[2] * inv_len],
            m * len,
        )
    };
    // No `dist <= LEASH_SLACK` re-check here: every branch
    // above either already returned inside the slack (the
    // fast path and the squared-separation check) or
    // guarantees `dist > LEASH_SLACK` (a component past the
    // slack, the scaled huge separation, or the overflowed
    // separation), and `dist` is never NaN (finite `d`, or
    // finite endpoints with a scaled length past zero), so
    // the capped pull below also covers an infinite `dist`
    // directly: `(inf - LEASH_SLACK) * LEASH_PULL` is `inf`
    // and `f64::min` caps it to `LEASH_PULL_MAX`, exactly
    // what the old finite/infinite branch selected.
    let pull = ((dist - LEASH_SLACK) * LEASH_PULL).min(LEASH_PULL_MAX);
    // A finite stored velocity near `f64::MAX` plus the
    // pull overflowed to infinity, which the caller writes
    // back into the actor; fall back to the stored
    // component, as `seat_position` does for its offset.
    Vec3::new(
        finite_or(velocity.x + unit[0] * pull, velocity.x),
        finite_or(velocity.y + unit[1] * pull * 0.5, velocity.y),
        finite_or(velocity.z + unit[2] * pull, velocity.z),
    )
}
/// `Entity.load`'s `Fire` (a short; 0 when absent). No caller
/// outside this file's tests (the `Boat` load path is not
/// wired); private and test-only until it is. A wider numeric
/// tag saturates to the short range instead of truncating:
/// `40000 as i16` wraps to a negative value, which loads a
/// burning boat as a fire-cooldown one (the same saturation
/// `Boat::to_nbt` applies when writing `Fire`).
#[cfg(test)]
fn saved_fire(tag: &Tag) -> i32 {
    let fire = horizon_client::save::number(tag.get("Fire"))
        .unwrap_or(0)
        .clamp(i64::from(i16::MIN), i64::from(i16::MAX));
    i32::from(fire as i16)
}
/// `Entity.load`'s `TicksFrozen` (an int; 0 when absent). No
/// caller outside this file's tests; private and test-only
/// until the `Boat` load path is wired. A wider numeric tag
/// saturates to the int range instead of truncating past it
/// to the opposite sign, as in `saved_fire`.
#[cfg(test)]
fn saved_ticks_frozen(tag: &Tag) -> i32 {
    horizon_client::save::number(tag.get("TicksFrozen"))
        .unwrap_or(0)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}
/// `Entity.saveWithoutId`: `TicksFrozen` is written only while positive.
#[cfg(any(test, feature = "test-support"))]
fn put_ticks_frozen(map: &mut horizon_core::nbt::Compound, ticks: i32) {
    if ticks > 0 {
        map.insert("TicksFrozen".into(), Tag::Int(ticks));
    } else {
        map.remove(&"TicksFrozen".into());
    }
}
/// `AbstractBoat.getMaxPassengers` without a `Boat` body: two, one
/// beside a chest (`AbstractChestBoat`). Production caller:
/// `src/server.rs` mount seat gate.
pub fn max_passengers(chest: bool) -> usize {
    if chest { 1 } else { 2 }
}
pub const WIDTH: f64 = 1.375;
pub const HEIGHT: f64 = 0.5625;

/// Bedrock boat-tick harmonization (the values the local
/// `server::tick_one_vehicle` boat branch ran, now owned here
/// like `tnt`'s water constants; Java `AbstractBoat` steers by
/// paddle impulses and fluid status instead, a surface the
/// Bedrock adapter does not have): look-steering rate while
/// rowing, its forward-input dead zone, and the direct A/D
/// strafe turn in degrees per tick.
const STEER_LOOK_RATE: f64 = 0.08;
const STEER_MIN_FWD: f64 = 0.05;
const STRAFE_TURN_DEG: f64 = 2.5;
/// Forward thrust per tick at full input, in water and on land.
const WATER_THRUST: f64 = 0.035;
const LAND_THRUST: f64 = 0.008;
/// Horizontal drag per tick: water is slippery, land is not.
const WATER_DRAG: f64 = 0.92;
const LAND_DRAG: f64 = 0.72;
/// Horizontal speed cap per tick (near vanilla's ~8 m/s).
const MAX_SPEED: f64 = 0.4;
/// Buoyancy: the hull settles this far below the water
/// surface, springing toward it and damping vertical motion.
const BUOYANCY_DEPTH: f64 = 0.35;
const BUOYANCY_SPRING: f64 = 0.12;
const BUOYANCY_DAMPING: f64 = 0.7;
/// How far above the surface the hull still counts as in
/// water (the adapter supplies the surface height itself).
const WATERLINE_TOLERANCE: f64 = 0.1;
/// Out-of-water fall: the Bedrock generic-entity gravity,
/// drag and terminal velocity the local tick applied.
const FALL_GRAVITY: f64 = 0.08;
const FALL_DRAG: f64 = 0.02;
const FALL_TERMINAL_VELOCITY: f64 = -3.92;
/// Upward counterpart of the fall terminal velocity: the
/// fastest the hull may rise in one tick, however deep
/// below the surface buoyancy finds it or however large a
/// stored vertical velocity the adapter hands in. Without
/// it the buoyancy spring is unbounded (a hull tens of
/// blocks under the surface, or a corrupt stored `vy`,
/// launched at many blocks per tick, where the horizontal
/// speed is already capped by [`MAX_SPEED`]); ordinary
/// surface buoyancy and falls never reach it.
const RISE_TERMINAL_VELOCITY: f64 = 3.92;
/// Rider seat above the boat origin, and how far behind it
/// the driver (seat 0) and the passenger sit; the entities
/// seat-offset metadata names the driver pair.
pub const SEAT_HEIGHT: f64 = 0.35;
pub const DRIVER_SEAT_BACK: f64 = -0.2;
const PASSENGER_SEAT_BACK: f64 = 0.55;

/// A corrupt (non-finite) adapter value recovered to
/// `fallback`, so one bad packet/state write cannot poison
/// the stored boat yaw/velocity/seat for good — the same
/// guard `clamp_rider_yaw` applies to rider yaw.
fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// Whether a hull at height `y` is in water whose surface is
/// at `surface` (`None`: no water in the column). A
/// non-finite surface or height is not water.
fn in_water(surface: Option<f64>, y: f64) -> bool {
    surface
        .filter(|s| s.is_finite() && y.is_finite())
        .map(|s| y < s + WATERLINE_TOLERANCE)
        .unwrap_or(false)
}

/// One boat tick's pure motion decision, in the local tick's
/// order: driver steering/thrust, horizontal drag, speed cap,
/// then buoyancy in water or gravity fall out of it. Returns
/// the new `(yaw, velocity)`; the adapter supplies the
/// water-surface scan, the shortest signed `driver_yaw_delta`
/// to the driver's look, and afterwards the collision move.
/// `driver` is `(forward, strafe)` input in -1..1.
pub fn tick_motion(
    yaw: f64,
    mut velocity: Vec3,
    y: f64,
    surface: Option<f64>,
    driver: Option<(f64, f64)>,
    driver_yaw_delta: f64,
) -> (f64, Vec3) {
    // Bedrock boundary: driver input is client-fed (a NaN
    // move vector survives the adapter's clamp) and yaw /
    // velocity are stored actor state. Recover non-finite
    // values to neutral and clamp input to its documented
    // -1..1 range instead of writing NaN back into the
    // actor, where it would stick forever; ordinary finite
    // values keep the exact arithmetic below.
    // A huge finite yaw would overflow `to_radians` to
    // infinity and NaN the thrust direction; fold only
    // out-of-range yaws so ordinary values stay exact.
    let yaw = finite_or(yaw, 0.0);
    let mut yaw = if yaw.abs() > 360.0 { yaw % 360.0 } else { yaw };
    velocity.x = finite_or(velocity.x, 0.0);
    velocity.y = finite_or(velocity.y, 0.0);
    velocity.z = finite_or(velocity.z, 0.0);
    // Keep only a surface the hull is actually in, decided
    // once: the finite/height test used to run here, again
    // inside `in_water`, and a third time as the buoyancy
    // branch's `surface.filter(|_| in_water)`. `surface`
    // being `Some` is now exactly "in water" for the thrust,
    // drag and buoyancy decisions below.
    let surface = surface.filter(|s| in_water(Some(*s), y));
    let in_water = surface.is_some();
    let driver = driver.map(|(fwd, strafe)| {
        (
            finite_or(fwd, 0.0).clamp(-1.0, 1.0),
            finite_or(strafe, 0.0).clamp(-1.0, 1.0),
        )
    });
    if let Some((input_fwd, input_strafe)) = driver {
        // Turn toward the driver's look while rowing, A/D
        // adds direct turning (Bedrock steering). The look
        // delta is sanitized/clamped only on this steering
        // path: a driverless or idle/strafe-only tick (the
        // common case) used to pay its finite guard and
        // clamp only to multiply the result by 0.0.
        if input_fwd.abs() > STEER_MIN_FWD {
            yaw += finite_or(driver_yaw_delta, 0.0).clamp(-180.0, 180.0)
                * STEER_LOOK_RATE;
        }
        yaw += input_strafe * STRAFE_TURN_DEG;
        // No forward input, no thrust: skip the heading
        // `sin_cos` for a seated-but-idle (or strafe-only)
        // driver instead of paying a transcendental pair
        // every tick to add `fwd * 0.0`. The velocity is
        // unchanged either way (adding ±0.0 only flips a
        // signed zero, which drag then preserves as zero);
        // the strafe turn above still applies.
        if input_fwd != 0.0 {
            let (sin, cos) = yaw.to_radians().sin_cos();
            let fwd = (-sin, cos);
            let thrust = if in_water { WATER_THRUST } else { LAND_THRUST };
            velocity.x += fwd.0 * input_fwd * thrust;
            velocity.z += fwd.1 * input_fwd * thrust;
        }
    }
    let drag = if in_water { WATER_DRAG } else { LAND_DRAG };
    velocity.x *= drag;
    velocity.z *= drag;
    // Fast path below the cap: a squared speed under
    // `MAX_SPEED^2` by a 1e-9 margin proves the true speed
    // is under the cap (the margin dwarfs the rounding of
    // both the squares and `hypot`), so the common
    // idle/slow tick skips `hypot` entirely and keeps the
    // exact drag-only velocity. Near/over the cap — and
    // huge finite velocities, whose squares overflow to
    // infinity and fail the test — take the exact path:
    // `hypot`, not sqrt(x*x+z*z), which would overflow the
    // squares to infinity and zero the hull instead of
    // capping it to MAX_SPEED. `hypot` itself still
    // overflows when both components are near `f64::MAX`
    // (the true speed exceeds the f64 range), and
    // `MAX_SPEED / inf` would zero the hull the same way,
    // so that case caps through the normalized direction.
    let speed_sq = velocity.x * velocity.x + velocity.z * velocity.z;
    if !(speed_sq <= MAX_SPEED * MAX_SPEED * (1.0 - 1.0e-9)) {
        let speed = velocity.x.hypot(velocity.z);
        if speed > MAX_SPEED {
            if speed.is_finite() {
                velocity.x *= MAX_SPEED / speed;
                velocity.z *= MAX_SPEED / speed;
            } else {
                let m = velocity.x.abs().max(velocity.z.abs());
                let (nx, nz) = (velocity.x / m, velocity.z / m);
                let scale = MAX_SPEED / nx.hypot(nz);
                velocity.x = nx * scale;
                velocity.z = nz * scale;
            }
        }
    }
    if let Some(surface) = surface {
        // Buoyancy: settle with the hull in the water.
        let target = surface - BUOYANCY_DEPTH;
        velocity.y += (target - y) * BUOYANCY_SPRING;
        velocity.y *= BUOYANCY_DAMPING;
    } else {
        velocity.y = ((velocity.y - FALL_GRAVITY) * (1.0 - FALL_DRAG))
            .max(FALL_TERMINAL_VELOCITY);
    }
    // Cap the vertical speed at the terminal magnitude in
    // both directions (the fall branch already floors it;
    // buoyancy and a stored upward `vy` had no ceiling).
    // Clamp before the finite guard so an overflowed
    // buoyancy spring (`surface - y` past the f64 range)
    // rises at the cap instead of recovering to a stuck 0,
    // while a NaN still recovers to neutral.
    velocity.y = finite_or(
        velocity
            .y
            .clamp(FALL_TERMINAL_VELOCITY, RISE_TERMINAL_VELOCITY),
        0.0,
    );
    (yaw, velocity)
}

/// Where rider `seat`'s feet sit for a boat at `position`
/// heading `yaw` degrees (driver front, passenger behind),
/// before the adapter's packet/link sync.
pub fn seat_position(position: [f64; 3], yaw: f64, seat: usize) -> [f64; 3] {
    // Same corrupt-state guard as `tick_motion`: never hand
    // the adapter a NaN rider position to store/broadcast.
    let position = position.map(|c| finite_or(c, 0.0));
    let yaw = finite_or(yaw, 0.0);
    let yaw = if yaw.abs() > 360.0 { yaw % 360.0 } else { yaw };
    let back = if seat == 0 {
        DRIVER_SEAT_BACK
    } else {
        PASSENGER_SEAT_BACK
    };
    let (sin, cos) = yaw.to_radians().sin_cos();
    let fwd = (-sin, cos);
    // A finite position near `f64::MAX` still overflows the
    // seat offset to infinity, which the adapter would store
    // and broadcast as the rider position; fall back to the
    // hull component itself (ordinary positions are exact).
    [
        finite_or(position[0] - fwd.0 * back, position[0]),
        finite_or(position[1] + SEAT_HEIGHT, position[1]),
        finite_or(position[2] - fwd.1 * back, position[2]),
    ]
}
/// Bedrock boat dismount harmonization (the step-out the
/// local `server::dismount_vehicle` boat branch ran inline,
/// now owned here; carts use `vehicle_teleport::cart_dismount`,
/// whose safe-spot/top rule is the minecart rule, not a boat
/// rule): sideways from the hull by the rider's yaw, raised
/// above it, with a small hop so the rider clears the hull.
const DISMOUNT_SIDE_DISTANCE: f32 = 1.2;
const DISMOUNT_RISE: f32 = 0.6;
pub const DISMOUNT_HOP_VY: f32 = 0.25;

/// Where a rider stepping out of a boat at `position` lands,
/// facing `rider_yaw` degrees: `DISMOUNT_SIDE_DISTANCE` to
/// the rider's side and `DISMOUNT_RISE` up, in the adapter's
/// f32 position arithmetic. Production caller:
/// `server::dismount_vehicle`, which also applies
/// [`DISMOUNT_HOP_VY`] as the rider's vertical velocity.
pub fn dismount_position(position: [f64; 3], rider_yaw: f64) -> [f32; 3] {
    // Same corrupt-state guard as `seat_position`: a
    // non-finite stored hull position or rider yaw must not
    // hand the adapter a NaN rider position to store and
    // broadcast; a finite hull near the f32 range falls back
    // to the hull component instead of overflowing.
    let position = position.map(|c| finite_or(c, 0.0));
    let yaw = finite_or(rider_yaw, 0.0);
    let yaw = if yaw.abs() > 360.0 { yaw % 360.0 } else { yaw };
    let (sin, cos) = yaw.to_radians().sin_cos();
    let side = (cos, sin);
    let base = position.map(|c| c.clamp(-(f32::MAX as f64), f32::MAX as f64) as f32);
    let out = [
        base[0] + side.0 as f32 * DISMOUNT_SIDE_DISTANCE,
        base[1] + DISMOUNT_RISE,
        base[2] + side.1 as f32 * DISMOUNT_SIDE_DISTANCE,
    ];
    [
        if out[0].is_finite() { out[0] } else { base[0] },
        if out[1].is_finite() { out[1] } else { base[1] },
        if out[2].is_finite() { out[2] } else { base[2] },
    ]
}
#[cfg(any(test, feature = "test-support"))]
impl Boat {
    /// `AbstractBoat.tick`: the hurt wobble and the damage wear off, before
    /// `Entity.baseTick` can burn the boat.
    pub(crate) fn wear_off_hurt(&mut self) {
        // Single owner: the production `BoatHurt` slice.
        let mut hurt = BoatHurt {
            time: self.hurt_time, dir: self.hurt_dir, damage: self.damage,
        };
        hurt.wear_off();
        self.hurt_time = hurt.time;
        // Write the direction back too: `wear_off`
        // normalizes a corrupt stored `hurt_dir` to ±1,
        // which was lost when only time/damage returned.
        self.hurt_dir = hurt.dir;
        self.damage = hurt.damage;
    }
    /// `AbstractBoat.tick`: passengers lose control at 60 consecutive
    /// underwater ticks; any other status resets the counter.
    pub(crate) fn tick_submersion(&mut self) {
        // Single owner: the production `Submersion` slice.
        let mut submersion = Submersion {
            out_of_control: self.out_of_control,
        };
        let eject = submersion.tick(matches!(
            self.status,
            Status::UnderWater | Status::UnderFlowingWater
        ));
        self.out_of_control = submersion.out_of_control;
        // Vanilla `ejectPassengers` on the tick the counter
        // reaches 60: the slice's eject signal used to be
        // discarded here, so this body counted a submerged
        // boat to 60 and kept its riders forever (the
        // production adapter ejects on the same signal).
        // `eject_riders` is the pending-eject flag the guest
        // tick honors; surfacing afterwards resets the
        // counter but does not retract an eject already
        // asked for — clearing it is the consumer's job.
        if eject {
            self.eject_riders = true;
        }
    }

    pub(crate) fn new(id: u32, wood: Arc<str>, position: Vec3, yaw: f32) -> Self {
        Self {
            pitch: 0.0,
            join: Default::default(),
            attachment_lifetime: Default::default(),
            id,
            wood,
            position,
            previous: position,
            velocity: Vec3::ZERO,
            yaw,
            previous_yaw: yaw,
            delta_rotation: 0.0,
            status: Status::InAir,
            old_status: Status::InAir,
            status_known: false,
            water_level: 0.0,
            land_friction: 0.0,
            out_of_control: 0.0,
            bubble_time: 0,
            above_bubble_column: false,
            bubble_down: false,
            eject_riders: false,
            tick_count: 0,
            last_tick: None,
            bubble_multiplier: 0.0,
            bubble_angle: 0.0,
            bubble_angle_old: 0.0,
            hurt_time: 0,
            hurt_dir: 1,
            damage: 0.0,
            fire_ticks: 0,
            ticks_frozen: 0,
            no_gravity: false,
            paddles: [0.0; 2],
            paddling: [false; 2],
            paddle_controller: false,
            listed_passengers: Vec::new(),
            input: [false; 4],
            on_ground: false,
            fall_distance: 0.0,
            last_yd: 0.0,
            stuck: Vec3::ZERO,
            chest: false,
            items: Vec::new(),
            leash: None,
            leash_player: None,
            leash_pending: None,
            leash_spin: 0.0,
            age: 0,
            random: EntityRandom::own(horizon_client::random_source::entity()),
        }
    }
    /// A chest boat or chest raft.
    pub(crate) fn with_chest(mut self) -> Self {
        self.chest = true;
        // Resize, not replace: re-applying this to a boat
        // that already carries a chest (or whose loaded
        // slot list is short/long) must keep the contents
        // already in the slots, padding/truncating to
        // `CHEST_SLOTS` — replacing the vec wiped the
        // chest's items.
        self.items.resize_with(CHEST_SLOTS, || None);
        self
    }
    pub(crate) fn bounds(&self) -> Aabb {
        Self::bounds_at(self.position)
    }
    /// The box of a boat whose position is `p`.
    pub(crate) fn bounds_at(p: Vec3) -> Aabb {
        // Same corrupt-state guard as `seat_position`: a
        // non-finite stored position must not produce a
        // NaN/infinite box for collision scans to choke on.
        let p = Vec3::new(
            finite_or(p.x, 0.0),
            finite_or(p.y, 0.0),
            finite_or(p.z, 0.0),
        );
        let w = WIDTH / 2.0;
        Aabb::new(
            Vec3::new(p.x - w, p.y, p.z - w),
            Vec3::new(p.x + w, p.y + HEIGHT, p.z + w),
        )
    }
    /// `Entity.saveWithoutId` with `AbstractChestBoat`'s items: the loaded
    /// compound `raw` under the live fields.
    pub(crate) fn to_nbt(&self, uuid: [i32; 4], raw: Option<&Tag>) -> Tag {
        // Same corrupt-state guard as `seat`/`bounds_at`/
        // `take_movement`: a non-finite stored position,
        // velocity, angle or fall distance must not be
        // written into the save raw — a NaN `Pos` makes the
        // load side reject the boat outright
        // (`boat_from_nbt`), a NaN `Motion` loads back as a
        // NaN velocity, and the other outputs of this file
        // already recover those fields to neutral. A
        // negative fall distance is corrupt too (it only
        // ever accumulates upward from 0 while falling):
        // saved as-is it loaded back as fall-damage credit
        // offsetting the next fall's accumulation, so it
        // recovers to 0 like the non-finite case. Ordinary
        // finite values are saved exactly as before.
        let position = Vec3::new(
            finite_or(self.position.x, 0.0),
            finite_or(self.position.y, 0.0),
            finite_or(self.position.z, 0.0),
        );
        let velocity = Vec3::new(
            finite_or(self.velocity.x, 0.0),
            finite_or(self.velocity.y, 0.0),
            finite_or(self.velocity.z, 0.0),
        );
        let yaw = if self.yaw.is_finite() { self.yaw } else { 0.0 };
        let pitch = if self.pitch.is_finite() { self.pitch } else { 0.0 };
        let mut tag = horizon_client::entity_nbt::boat_to_nbt(
            &self.entity_type(),
            position,
            velocity,
            [yaw, pitch],
            (self.on_ground, finite_or(self.fall_distance, 0.0).max(0.0)),
            uuid,
            raw,
            // The chest container is exactly `CHEST_SLOTS`
            // (`with_chest` sizes it so); a longer loaded/
            // corrupt slot list passed whole wrote phantom
            // `Slot >= CHEST_SLOTS` entries no 27-slot load
            // can read back, so save only the real slots.
            // A shorter list needs no padding: empty slots
            // are omitted from the saved form either way.
            self.chest
                .then_some(&self.items[..self.items.len().min(CHEST_SLOTS)]),
        );
        horizon_client::entity_nbt::write_saved_flags(&mut tag, self.on_ground, self.no_gravity);
        if let Tag::Compound(map) = &mut tag {
            // `Fire` is a short in the save, but `fire_ticks`
            // is an int: saturate instead of truncating, or a
            // boat burning past `i16::MAX` ticks wraps to a
            // negative value and loads back as a fire
            // cooldown instead of still burning.
            let fire = self
                .fire_ticks
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
            map.insert("Fire".into(), Tag::Short(fire as i16));
            put_ticks_frozen(map, self.ticks_frozen);
            // The legacy boat split (datafix `boat_split`)
            // rewrites `minecraft:boat`/`chest_boat` to the
            // per-wood id but leaves the old `Type` wood key
            // in the loaded compound, and `entity_nbt`'s
            // legacy-key strip has no boat ids, so overlaying
            // `raw` carried `Type` into every fresh save.
            // A modern boat save encodes the wood in the id
            // alone (`entity_type`) and never writes `Type`;
            // drop it here, in the boat save writer, while
            // unowned raw keys stay untouched.
            map.remove(&"Type".into());
        }
        tag
    }
    /// The start of `Entity.move`: a boat made stuck since its last move goes its
    /// velocity times the multiplier, and its velocity and the multiplier are spent.
    pub(crate) fn take_movement(&mut self) -> Vec3 {
        // A corrupt non-finite velocity recovers to neutral
        // (as in `tick_motion`) instead of moving the hull
        // by NaN; ordinary finite values are exact.
        self.velocity = Vec3::new(
            finite_or(self.velocity.x, 0.0),
            finite_or(self.velocity.y, 0.0),
            finite_or(self.velocity.z, 0.0),
        );
        // A corrupt non-finite stuck multiplier (its
        // `length_squared` is NaN, which fails the `<=`
        // test below) must be discarded, not applied:
        // scaling the move by it would poison the position
        // with NaN. It also must not zero the velocity —
        // no real stuck move happened (the same guard
        // `tnt::take_stuck` applies).
        if !self.stuck.is_finite() {
            self.stuck = Vec3::ZERO;
            return self.velocity;
        }
        if self.stuck.length_squared() <= 1.0e-7 {
            return self.velocity;
        }
        let velocity = self.velocity;
        let movement = velocity.multiply(self.stuck);
        self.stuck = Vec3::ZERO;
        self.velocity = Vec3::ZERO;
        // A huge finite multiplier/velocity pair overflows
        // the product to infinity; fall back to the
        // unscaled component, as `leash_pull` does.
        Vec3::new(
            finite_or(movement.x, velocity.x),
            finite_or(movement.y, velocity.y),
            finite_or(movement.z, velocity.z),
        )
    }
    /// `isUnderWater`; it stands in for `canAddPassenger`'s
    /// `isEyeInFluid(WATER)` too.
    pub(crate) fn under_water(&self) -> bool {
        matches!(self.status, Status::UnderWater | Status::UnderFlowingWater)
    }
    /// `Entity.isInLiquid`, for `Leashable.angularFriction`.
    pub(crate) fn in_liquid(&self) -> bool {
        matches!(
            self.status,
            Status::InWater | Status::UnderWater | Status::UnderFlowingWater
        )
    }
    /// `getMaxPassengers`: two, one beside a chest.
    pub(crate) fn max_passengers(&self) -> usize {
        max_passengers(self.chest)
    }
    /// `rideHeight`: a third of a boat's height, 8/9 of a raft's.
    pub(crate) fn ride_height(&self) -> f64 {
        let height = HEIGHT as f32;
        f64::from(if &*self.wood == "bamboo" {
            height * 0.888_888_9
        } else {
            height / 3.0
        })
    }
    /// Where the passenger at `index` of `count` stands, at the boat's current
    /// (or, with `previous`, last) place: `getPassengerAttachmentPoint`
    /// turned with the boat, less the passenger's `rider_offset`.
    pub(crate) fn seat(
        &self,
        index: usize,
        count: usize,
        animal: bool,
        rider_offset: f64,
        previous: bool,
    ) -> Vec3 {
        let mut z = if self.chest { 0.15f32 } else { 0.0 };
        if count > 1 {
            z = if index == 0 { 0.2 } else { -0.6 };
            if animal {
                z += 0.2;
            }
        }
        let (at, yaw) = if previous {
            (self.previous, self.previous_yaw)
        } else {
            (self.position, self.yaw)
        };
        // Same corrupt-state guard as the production
        // `seat_position`: never hand back a NaN rider
        // position from a non-finite stored hull
        // position/yaw or rider offset. A huge finite yaw
        // overflowed the angle conversion in
        // `riders::seat` to infinity and NaN-ed the seat
        // the same way, so fold it to one turn like
        // `seat_position` folds its yaw; a huge finite
        // rider offset against a hull height at the
        // opposite extreme overflowed the seat height to
        // infinity, so fall back to the hull component
        // for any non-finite result component.
        let at = Vec3::new(
            finite_or(at.x, 0.0),
            finite_or(at.y, 0.0),
            finite_or(at.z, 0.0),
        );
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        let yaw = if yaw.abs() > 360.0 { yaw % 360.0 } else { yaw };
        let seat = riders::seat(
            [0.0, self.ride_height(), f64::from(z)],
            finite_or(rider_offset, 0.0),
            at,
            yaw,
        );
        Vec3::new(
            finite_or(seat.x, at.x),
            finite_or(seat.y, at.y),
            finite_or(seat.z, at.z),
        )
    }
    /// `AbstractBoat.getBubbleAngle`: the wobble, in degrees, `a` of the way
    /// from the last tick's to this one's.
    pub(crate) fn bubble_angle(&self, a: f32) -> f32 {
        // A corrupt non-finite interpolation factor or
        // stored angle recovers to neutral instead of
        // rendering a NaN wobble forever. The factor is a
        // partial tick, so clamp it to 0..1 like
        // `rowing_time` does: a huge finite factor
        // extrapolated the wobble to infinity (or NaN when
        // both angles matched). The stored angles are
        // `10 * sin(..) * multiplier` with the multiplier
        // clamped to 0..1 in `tick_bubble_wobble`, so hold
        // corrupt finite values to that same [-10, 10]
        // range — opposite extremes otherwise overflowed
        // `angle - old` to infinity even at `a = 0.5`.
        let a = if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 };
        let old = if self.bubble_angle_old.is_finite() {
            self.bubble_angle_old.clamp(-10.0, 10.0)
        } else {
            0.0
        };
        let angle = if self.bubble_angle.is_finite() {
            self.bubble_angle.clamp(-10.0, 10.0)
        } else {
            old
        };
        old + a * (angle - old)
    }
    /// `AbstractBoat.tickBubbleColumn`: on a client, the wobble grows by 0.05 a
    /// tick while the synched bubble time runs and fades by 0.1 otherwise.
    pub(crate) fn tick_bubble_wobble(&mut self) {
        // Saturating: a corrupt stored tick count at
        // `i32::MAX` must not overflow-panic the tick.
        self.tick_count = self.tick_count.saturating_add(1);
        // A NaN multiplier would survive the clamp below
        // (`f32::clamp` passes NaN through) and poison the
        // angle for good; recover it to neutral first. A
        // corrupt finite multiplier outside [0, 1] is held
        // to that range before the grow/fade step, like
        // `BoatHurt::wear_off` holds its wobble time:
        // clamping only after the step left a stored 2.0
        // at maximum wobble through a fading tick (2.0 -
        // 0.1 clamps to 1.0, not 0.9) and a stored -5.0
        // at zero through a growing one.
        self.bubble_multiplier = if self.bubble_multiplier.is_finite() {
            self.bubble_multiplier.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.bubble_time > 0 {
            self.bubble_multiplier += 0.05;
        } else {
            self.bubble_multiplier -= 0.1;
        }
        self.bubble_multiplier = self.bubble_multiplier.clamp(0.0, 1.0);
        self.bubble_angle_old = self.bubble_angle;
        self.bubble_angle =
            10.0 * (0.5 * f64::from(self.tick_count)).sin() as f32 * self.bubble_multiplier;
    }
    /// `AbstractBoat.tickBubbleColumn`'s countdown on the server: the bubble
    /// time drops while the boat stays over a column and resets when it leaves.
    /// `Some(down)` on the tick it runs out: the boat is thrown up (`false`) or
    /// pulled down (`true`).
    pub(crate) fn tick_bubble_countdown(&mut self) -> Option<bool> {
        // Single owner: the same `BubbleColumn` state machine
        // the Bedrock adapter ticks in production.
        let mut state = BubbleColumn {
            time: self.bubble_time,
            above: self.above_bubble_column,
            down: self.bubble_down,
        };
        let fired = state.tick(self.above_bubble_column.then_some(self.bubble_down));
        self.bubble_time = state.time;
        self.above_bubble_column = state.above;
        self.bubble_down = state.down;
        fired
    }
    /// `getRowingTime`.
    pub(crate) fn paddle_state(&self, side: usize) -> bool {
        // Only sides 0/1 exist (`[left, right]`); an
        // out-of-range side is not paddling instead of
        // panicking the tick on a bad caller index.
        self.paddling.get(side).copied().unwrap_or(false)
            && self.paddle_controller
    }
    pub(crate) fn rowing_time(&self, side: usize, a: f32) -> f32 {
        if self.paddle_state(side) {
            // A corrupt non-finite paddle angle or
            // interpolation factor recovers to neutral
            // (`f32::clamp` passes NaN through) instead of
            // rendering a NaN stroke.
            let current = self.paddles[side];
            let current = if current.is_finite() { current } else { 0.0 };
            let a = if a.is_finite() { a } else { 0.0 };
            let previous = current - PI / 8.0;
            previous + a.clamp(0.0, 1.0) * (current - previous)
        } else {
            0.0
        }
    }
}
#[cfg(any(test, feature = "test-support"))]
impl Boat {
    /// The vanilla entity type id (`oak_boat`, `bamboo_chest_raft`), also
    /// the item it drops.
    pub(crate) fn entity_type(&self) -> String {
        #[cfg(any(test, feature = "test-support"))]
        TYPE_BUILDS.with(|n| n.set(n.get() + 1));
        let chest = if self.chest { "chest_" } else { "" };
        if &*self.wood == "bamboo" {
            format!("minecraft:bamboo_{chest}raft")
        } else if valid_wood(&self.wood) {
            format!("minecraft:{}_{chest}boat", self.wood)
        } else {
            // Corrupt stored wood (empty, capitals, a foreign
            // namespace, or a marker-suffixed name like
            // `oak_chest`/`oak_boat`) spelled into the id
            // verbatim emitted an id `any_boat_wood` rejects
            // — or worse, a chest-boat id for a plain boat
            // (`oak_chest` + no chest), contradicting the
            // chest flag, `max_passengers` and the drop.
            // Recover to oak, the default boat wood, like
            // the other corrupt-state guards in this file,
            // so the emitted id always round-trips through
            // `any_boat_wood` with this boat's chest flag;
            // well-formed Horizon woods are unchanged.
            format!("minecraft:oak_{chest}boat")
        }
    }
}
/// The wood of a boat or chest boat item or entity type, and whether it
/// carries a chest.
pub fn any_boat_wood(item: &str) -> Option<(&str, bool)> {
    // Bedrock boundary: bare ids (`oak_boat`) parse too; the generic
    // aux-carrying `boat`/`chest_boat` carry the wood in aux/meta, so
    // they map to `None` instead of guessing a wood, and empty wood
    // (`_boat`, `_chest_raft`) is not a boat item. The raft form is
    // bamboo-only and bamboo has no boat form (`entity_type` spells
    // it `bamboo_*raft`), so invented spellings (`oak_raft`,
    // `bamboo_chest_boat`) are not boat items either; other woods
    // stay open for Horizon-added woods. The chest-boat wood gets
    // the same guard the plain-boat arm below applies: `chest`
    // itself and a `*_chest` wood (`chest_chest_boat`,
    // `oak_chest_chest_boat`) are a doubled chest marker, not a
    // wood, so they do not parse as a chest boat. The wood itself
    // must be a well-formed wood name (`valid_wood`): a foreign or
    // doubled namespace (`foo:oak_boat`), capitals, a leading digit
    // or underscore, `__`, a trailing `_`, or a doubled boat/raft
    // marker (`oak_boat_boat`, `boat_boat`) is an invented item id,
    // not a boat — the live caller (`gameplay::entity_place_item`)
    // would otherwise spawn and consume it as one. Well-formed
    // non-vanilla woods stay open for Horizon-added woods.
    // One dispatch on the last four bytes, compared as a
    // single `u32`, instead of four sequential
    // `strip_suffix` compares (`_chest_raft`,
    // `_chest_boat`, `_raft`, `_boat`): every non-boat item
    // the caller probes paid all four failing compares, and
    // a plain boat paid three failures before its arm (a
    // slice-pattern match on the tail measured slower than
    // the old compares; the `u32` compare measured faster
    // on non-boat, boat and mixed probe sets). The forms
    // are mutually exclusive in the tail, and the chest
    // marker is then one `_chest` strip off the rest, so
    // the accepted set is unchanged: `chest_boat` keeps
    // wood `chest` (no `_chest` suffix to strip) and fails
    // `valid_wood`, `_chest_boat` strips to empty wood and
    // fails it too, a doubled `*_chest_chest_boat` strips
    // once to a `*_chest` wood `valid_wood` rejects, and
    // the raft arm stays bamboo-only with or without chest
    // while bamboo has no boat form. Slicing at `len - 5`
    // is a char boundary: that byte is the ASCII `_` just
    // checked, and the four tail bytes are ASCII. The
    // dispatch runs on the full id before the `minecraft:`
    // prefix strip below, so a non-boat probe (the common
    // `entity_place_item` case) returns on the tail check
    // without paying the ten-byte prefix compare first; a
    // boat-shaped id pays that same compare on its rest,
    // so its cost is unchanged. The accepted set is the
    // same either way: the generic `minecraft:boat` has
    // `:` where the `_` separator must be, a doubled or
    // mid-id namespace (`minecraft:minecraft:oak_boat`,
    // `x_minecraft:oak_boat`) keeps its `:` in the rest
    // and fails `valid_wood`/the bamboo compare, and
    // `minecraft:chest_boat` strips to wood `chest`.
    let bytes = item.as_bytes();
    if bytes.len() < 5 || bytes[bytes.len() - 5] != b'_' {
        return None;
    }
    let tail = u32::from_le_bytes([
        bytes[bytes.len() - 4],
        bytes[bytes.len() - 3],
        bytes[bytes.len() - 2],
        bytes[bytes.len() - 1],
    ]);
    let raft = if tail == u32::from_le_bytes(*b"boat") {
        false
    } else if tail == u32::from_le_bytes(*b"raft") {
        true
    } else {
        return None;
    };
    let rest = &item[..item.len() - 5];
    let rest = rest.strip_prefix("minecraft:").unwrap_or(rest);
    let (wood, chest) = match rest.strip_suffix("_chest") {
        Some(wood) => (wood, true),
        None => (rest, false),
    };
    if raft {
        (wood == "bamboo").then_some((wood, chest))
    } else {
        // Vanilla-wood fast path: every listed wood already
        // passes `valid_wood` and is not bamboo, so matching
        // it directly (length dispatch + one compare) skips
        // the per-byte scan and the bamboo compare on the
        // boat ids production actually probes — measured at
        // roughly half the parse cost on a vanilla
        // boat/chest-boat/raft set in a standalone rustc
        // extraction. The accepted set is unchanged: an
        // unlisted wood (Horizon-added or invented) falls
        // through to the same `valid_wood` scan as before,
        // paying the failed match first, and a non-boat
        // probe still returns on the tail check above
        // without reaching here.
        let known = matches!(
            wood,
            "oak" | "spruce" | "birch" | "jungle" | "acacia"
                | "dark_oak" | "mangrove" | "cherry" | "pale_oak"
        );
        (known || (valid_wood(wood) && wood != "bamboo"))
            .then_some((wood, chest))
    }
}
/// A wood name as `entity_type` spells it into an id: lowercase
/// ASCII letters, digits and single underscores between them,
/// starting with a letter, and not itself a boat/raft/chest marker
/// or ending in one (a doubled marker, not a wood).
fn valid_wood(wood: &str) -> bool {
    // One pass over the name: the character class, the
    // leading-letter rule, single underscores, the
    // trailing-underscore rule and the marker tail are all
    // decided here (earlier forms re-scanned with
    // `contains("__")`, separate first/trailing-byte checks
    // and three `ends_with` tail compares after the scan,
    // on every boat-item parse). `segment_start` tracks the
    // last underscore-separated segment: the marker check
    // is that segment being exactly `boat`/`raft`/`chest`,
    // which is the same set as the whole name being a
    // marker or ending in `_boat`/`_raft`/`_chest` (a tail
    // segment equal to a marker is either the whole name
    // or preceded by its underscore). Semantics are
    // unchanged, digits after the first letter included
    // (`oak2`, `oak_2` stay open for Horizon-added woods,
    // as before).
    let mut prev_underscore = false;
    let mut segment_start = 0;
    for (i, b) in wood.bytes().enumerate() {
        match b {
            b'a'..=b'z' => prev_underscore = false,
            b'0'..=b'9' if i > 0 => prev_underscore = false,
            b'_' if i > 0 && !prev_underscore => {
                prev_underscore = true;
                segment_start = i + 1;
            }
            _ => return false,
        }
    }
    !wood.is_empty()
        && !prev_underscore
        && !matches!(&wood[segment_start..], "boat" | "raft" | "chest")
}
#[cfg(any(test, feature = "test-support"))]
impl EntityRules for Boat {
    fn is_no_gravity(&self) -> bool {
        self.no_gravity
    }
    /// `AbstractBoat.getDefaultGravity`.
    fn get_default_gravity(&self) -> f64 {
        0.04
    }
}
#[cfg(any(test, feature = "test-support"))]
horizon_client::impl_joined!(Boat);
#[cfg(any(test, feature = "test-support"))]
horizon_mod_runtime::impl_attachment_lifetime!(Boat);

/// `AbstractBoat.clampRotation` for a non-mob passenger (the player): wraps
/// the yaw offset with `Mth.wrapDegrees`, clamps to `[-105, 105]`, updates
/// `yaw` in vanilla's left-associative `(yRot + targetDelta) - delta` order,
/// and returns `targetDelta - delta` for `yRotO`.
pub fn clamp_rider_yaw(yaw: &mut f32, boat_yaw: f32) -> f32 {
    // Bedrock boundary: some production callers feed this directly
    // (`gameplay::boat_rider_yaw_clamp`, the entities adapter impl)
    // without the finite guard `player.rs`/`horizon_adapter.rs`
    // apply. A non-finite yaw or boat yaw would wrap/clamp to NaN
    // and write NaN back into the caller's stored rider yaw,
    // poisoning it for good; leave it untouched and report no
    // delta, matching those guarded callers. Every ordinary
    // finite in-turn pair keeps vanilla's exact f32 rounding
    // below.
    if !yaw.is_finite() || !boat_yaw.is_finite() {
        return 0.0;
    }
    // Vanilla `Mth.wrapDegrees`, not the camera shim's
    // `wrap_degrees`: Mth wraps to [-180, 180) (exact +180
    // becomes -180, so a rider facing exactly astern clamps
    // toward -105), while the shim wraps to (-180, 180] and
    // would clamp that rider toward +105 instead.
    fn wrap_degrees_mth(degrees: f32) -> f32 {
        // Fast path already inside Mth's [-180, 180) range
        // (the common tick: last tick's clamp left the rider
        // within ±105 of the hull): `degrees % 360.0` is
        // exactly `degrees` there and neither adjustment
        // below fires, so returning it directly is
        // bit-identical (signed zero included) and skips the
        // `fmodf` libcall on every rider tick. Exact +180
        // stays on the slow path and still becomes -180.
        if (-180.0..180.0).contains(&degrees) {
            return degrees;
        }
        let mut wrapped = degrees % 360.0;
        if wrapped >= 180.0 {
            wrapped -= 360.0;
        }
        if wrapped < -180.0 {
            wrapped += 360.0;
        }
        wrapped
    }
    // An unwrapped stored yaw (client-fed rider rotation can
    // arrive far outside one turn) is folded first, like
    // `tick_motion`/`seat_position`/`dismount_position` fold
    // theirs: at extreme magnitude the vanilla write-back
    // `(*yaw + target_delta) - delta` rounds the correction
    // away entirely, so the clamp silently never applied and
    // the huge yaw was stored/broadcast as-is. The folded
    // form is the same angle modulo one turn; ordinary
    // in-turn pairs keep vanilla's exact f32 rounding below.
    if yaw.abs() > 360.0 || boat_yaw.abs() > 360.0 {
        let folded = wrap_degrees_mth(*yaw);
        let delta = wrap_degrees_mth(folded - wrap_degrees_mth(boat_yaw));
        let target_delta = delta.clamp(-105.0, 105.0);
        *yaw = (folded + target_delta) - delta;
        return target_delta - delta;
    }
    // Both yaws are within one turn here, so the raw
    // difference cannot overflow (huge opposite pairs took
    // the folded branch above).
    let delta = wrap_degrees_mth(*yaw - boat_yaw);
    let target_delta = delta.clamp(-105.0, 105.0);
    *yaw = (*yaw + target_delta) - delta;
    target_delta - delta
}

/// `AbstractBoat.controlBoat`'s paddle state, copied from
/// Horizon (`setPaddleState(left, right)`): `input` is
/// `[left, right, up, down]` and the result is
/// `[left_paddle, right_paddle]` in `getPaddleState(side)`
/// order (side 0 = left, matching `Boat::paddling`) —
/// pressing right rows the *left* oar (that is what turns
/// the hull right), pressing left the right oar, and
/// pressing up rows both; down alone rows neither. The
/// result used to be labelled `[right, left]`, so the
/// Bedrock rowing cue below broadcast the wrong side's
/// Animate action for a single working oar.
fn paddling(input: [bool; 4]) -> [bool; 2] {
    let [left, right, up, _down] = input;
    [right && !left || up, left && !right || up]
}

/// Bedrock rowing cue harmonization: how often the stroke
/// cue may fire while rowing, and the rowing time it carries
/// (the values the server auth-input handler ran inline).
const ROWING_CUE_PERIOD_TICKS: u64 = 10;
const ROWING_CUE_MILLIS: u32 = 500;

/// One rowing-stroke cue decision for a Bedrock driver:
/// `forward`/`strafe` are the analog vehicle input in
/// -1..1 (strafe positive = right), `tick` the server tick.
/// Returns `(right, rowing_time_millis)` for the stroke to
/// broadcast, or `None` off-throttle / not rowing. Bedrock
/// paddle-force mode (Mojang protocol docs): the left oar
/// paddles when the move vector's forward axis is nonzero
/// or the driver steers right, the right oar when it is
/// nonzero or the driver steers left — so a single working
/// oar is the one opposite the steer direction, and
/// reverse input rows both oars like forward (Java's
/// `down` rows neither; that rule used to be copied here,
/// so backing up cued no stroke at all). Both oars
/// alternate per cue period. Production caller: the
/// server auth-input handler, which sends the Animate
/// 128 (row right) / 129 (row left) cue to seers.
pub fn rowing_cue(forward: f32, strafe: f32, tick: u64) -> Option<(bool, u32)> {
    // Idle fast path: the auth-input handler calls this for
    // every driver input packet, and a seated-but-idle
    // driver (both axes exactly zero, signed zero included)
    // cues no stroke on any tick — return before the
    // finite guards, the period modulo and the paddle
    // formula instead of paying them to reach the same
    // `None` through the `[false, false]` arm below.
    if forward == 0.0 && strafe == 0.0 {
        return None;
    }
    // Off-period ticks (nine of ten) cue no stroke whatever
    // the axes hold, so they return before the finite
    // guards below instead of paying them to reach the
    // same `None` after sanitizing.
    if tick % ROWING_CUE_PERIOD_TICKS != 0 {
        return None;
    }
    // Bedrock boundary: driver input is client-fed; a
    // non-finite axis recovers to neutral instead of
    // rowing forever, matching `tick_motion`'s guard.
    let forward = if forward.is_finite() { forward } else { 0.0 };
    let strafe = if strafe.is_finite() { strafe } else { 0.0 };
    // Axes that were only non-finite sanitize to the same
    // idle state and likewise skip the paddle work.
    if forward == 0.0 && strafe == 0.0 {
        return None;
    }
    // Horizon's `controlBoat` formula with Bedrock's
    // nonzero-forward-axis rule folded into `up`:
    // `[left_paddle, right_paddle]`.
    let input = [strafe < 0.0, strafe > 0.0, forward != 0.0, false];
    let right = match paddling(input) {
        [true, false] => false,
        [false, true] => true,
        // Both oars alternate per cue period. The period
        // gate above already proved `tick` is a multiple
        // of `ROWING_CUE_PERIOD_TICKS` (10), so with
        // `tick = 10 * k` the side is the parity of `k`,
        // and `tick >> 1` is `5 * k`, whose parity is
        // `k`'s: one shift-and-mask instead of the
        // double-period modulo `tick % 20` (a magic-number
        // multiply sequence) paid on every both-oars cue
        // (the common rowing stroke; ~10x cheaper for the
        // alternation expression in a standalone rustc
        // extraction, best 87ms -> 8ms per 20M on-period
        // ticks). Same side for every on-period tick,
        // `u64::MAX` end included; pinned in the tests.
        [true, true] => (tick >> 1) & 1 == 0,
        [false, false] => return None,
    };
    Some((right, ROWING_CUE_MILLIS))
}

#[cfg(test)]
mod tests {
    use super::{
        any_boat_wood, clamp_rider_yaw, saved_fire, saved_ticks_frozen, Boat, Status,
        CHEST_SLOTS,
    };
    use horizon_core::geometry::Vec3;
    use std::sync::Arc;
    use horizon_core::nbt::Tag;

    #[test]
    fn demoted_saved_helpers_still_behave() {
        let tag = Tag::compound([
            ("Fire", Tag::Short(-20)),
            ("TicksFrozen", Tag::Int(140)),
        ]);
        assert_eq!(saved_fire(&tag), -20);
        assert_eq!(saved_ticks_frozen(&tag), 140);
        let empty = Tag::Compound(Default::default());
        assert_eq!(saved_fire(&empty), 0);
        assert_eq!(saved_ticks_frozen(&empty), 0);
        // Wider numeric tags saturate instead of truncating
        // to the opposite sign: a `Fire` past the short range
        // is still burning (was: `40000 as i16` wrapped to a
        // negative fire cooldown), and a `TicksFrozen` past
        // the int range keeps its sign.
        let wide = Tag::compound([
            ("Fire", Tag::Int(40_000)),
            ("TicksFrozen", Tag::Long(i64::from(i32::MAX) + 1)),
        ]);
        assert_eq!(saved_fire(&wide), i32::from(i16::MAX));
        assert_eq!(saved_ticks_frozen(&wide), i32::MAX);
        let wide = Tag::compound([
            ("Fire", Tag::Long(-40_000)),
            ("TicksFrozen", Tag::Long(i64::from(i32::MIN) - 1)),
        ]);
        assert_eq!(saved_fire(&wide), i32::from(i16::MIN));
        assert_eq!(saved_ticks_frozen(&wide), i32::MIN);
    }

    #[test]
    fn demoted_boat_body_still_behaves() {
        // The `Boat` body has no production caller and is
        // test/test-support only; pin its core rules so the
        // demotion does not silently rot it before wiring.
        let mut boat = Boat::new(7, Arc::from("bamboo"), Vec3::new(1.0, 64.0, 2.0), 90.0)
            .with_chest();
        assert_eq!(boat.entity_type(), "minecraft:bamboo_chest_raft");
        assert_eq!(boat.items.len(), CHEST_SLOTS);
        assert_eq!(boat.max_passengers(), 1);
        assert!(boat.ride_height() > 0.49 && boat.ride_height() < 0.51);
        let b = boat.bounds();
        assert!((b.size().y - super::HEIGHT).abs() < 1e-9);
        boat.status = Status::UnderWater;
        boat.tick_submersion();
        assert_eq!(boat.out_of_control, 1.0);
        assert!(boat.under_water() && boat.in_liquid());
        boat.status = Status::InWater;
        boat.tick_submersion();
        assert_eq!(boat.out_of_control, 0.0);
        // At 60 consecutive underwater ticks the body asks
        // for the riders to be ejected (was: the slice's
        // eject signal was discarded and `eject_riders`
        // was never set, so a submerged boat kept its
        // riders forever); 59 ticks still hold them, and
        // surfacing after the eject tick resets the
        // counter without retracting the pending eject.
        boat.status = Status::UnderFlowingWater;
        boat.out_of_control = 58.0;
        boat.tick_submersion();
        assert_eq!(boat.out_of_control, 59.0);
        assert!(!boat.eject_riders);
        boat.tick_submersion();
        assert_eq!(boat.out_of_control, 60.0);
        assert!(boat.eject_riders);
        boat.status = Status::InWater;
        boat.tick_submersion();
        assert_eq!(boat.out_of_control, 0.0);
        assert!(boat.eject_riders);
        boat.hurt_time = 2;
        boat.damage = 0.5;
        boat.wear_off_hurt();
        assert_eq!((boat.hurt_time, boat.damage), (1, -0.5));
        boat.above_bubble_column = true;
        boat.bubble_down = true;
        boat.bubble_time = 1;
        assert_eq!(boat.tick_bubble_countdown(), Some(true));
        assert_eq!(boat.tick_bubble_countdown(), None);
        boat.bubble_time = 2;
        boat.tick_bubble_wobble();
        assert_eq!(boat.bubble_multiplier, 0.05);
    }

    #[test]
    fn demoted_boat_body_recovers_corrupt_state() {
        // Chest contents survive re-applying `with_chest`
        // (was: the slot vec was replaced, wiping items),
        // and a short loaded slot list pads to CHEST_SLOTS
        // keeping what it held.
        let mut boat = Boat::new(7, Arc::from("oak"), Vec3::ZERO, 0.0)
            .with_chest();
        boat.items[0] =
            Some(horizon_client::items::ItemStack::new("minecraft:stone", 3));
        let boat = boat.with_chest();
        assert_eq!(boat.items.len(), CHEST_SLOTS);
        let kept = boat.items[0].as_ref().expect("chest contents kept");
        assert_eq!((&*kept.item, kept.count), ("minecraft:stone", 3));
        let mut boat = Boat::new(7, Arc::from("oak"), Vec3::ZERO, 0.0);
        boat.items = vec![
            Some(horizon_client::items::ItemStack::new("minecraft:dirt", 1)),
        ];
        let boat = boat.with_chest();
        assert_eq!(boat.items.len(), CHEST_SLOTS);
        assert!(boat.items[0].is_some() && boat.items[1].is_none());
        // A slot list longer than the chest (loaded/corrupt)
        // saves only the real `CHEST_SLOTS` slots: the extra
        // stack used to be written as a phantom `Slot 27`
        // entry no 27-slot load can read back, while the
        // in-range stack still saves.
        let mut boat = Boat::new(7, Arc::from("oak"), Vec3::ZERO, 0.0)
            .with_chest();
        boat.items[0] =
            Some(horizon_client::items::ItemStack::new("minecraft:stone", 3));
        boat.items.push(
            Some(horizon_client::items::ItemStack::new("minecraft:dirt", 1)),
        );
        let tag = boat.to_nbt([0; 4], None);
        let Some(Tag::List(items)) = tag.get("Items") else {
            panic!("chest boat saves an Items list, got {tag:?}");
        };
        assert_eq!(items.len(), 1, "saved items {items:?}");
        assert_eq!(items[0].get("Slot"), Some(&Tag::Byte(0)));
        // A corrupt hurt direction normalizes through
        // wear-off and is written back to the body (was:
        // only time/damage returned, so 0/5 persisted).
        let mut boat = Boat::new(7, Arc::from("oak"), Vec3::ZERO, 0.0);
        boat.hurt_dir = 0;
        boat.wear_off_hurt();
        assert_eq!(boat.hurt_dir, 1);
        boat.hurt_dir = -5;
        boat.wear_off_hurt();
        assert_eq!(boat.hurt_dir, -1);
        // A corrupt raw wobble time likewise normalizes
        // through wear-off and is written back, instead of
        // counting down from `i32::MAX` in the body.
        boat.hurt_time = i32::MAX;
        boat.wear_off_hurt();
        assert_eq!(boat.hurt_time, 9);
        // Corrupt stored wood recovers to oak in
        // `entity_type` instead of emitting an id
        // `any_boat_wood` rejects — or a chest-boat id
        // for a plain boat (`oak_chest` wood, no chest).
        // The emitted id round-trips with the chest flag;
        // a well-formed Horizon wood is unchanged.
        for wood in ["", "oak_chest", "oak_boat", "Oak", "foo:oak"] {
            let boat = Boat::new(7, Arc::from(wood), Vec3::ZERO, 0.0);
            assert_eq!(boat.entity_type(), "minecraft:oak_boat", "{wood}");
            assert_eq!(
                any_boat_wood(&boat.entity_type()),
                Some(("oak", false)),
                "{wood}"
            );
            let boat = Boat::new(7, Arc::from(wood), Vec3::ZERO, 0.0)
                .with_chest();
            assert_eq!(
                boat.entity_type(),
                "minecraft:oak_chest_boat",
                "{wood}"
            );
            assert_eq!(
                any_boat_wood(&boat.entity_type()),
                Some(("oak", true)),
                "{wood}"
            );
        }
        let boat = Boat::new(7, Arc::from("willow"), Vec3::ZERO, 0.0);
        assert_eq!(boat.entity_type(), "minecraft:willow_boat");
        // Stuck move: ordinary multiplier scales and spends
        // both; a non-finite multiplier is discarded
        // without zeroing velocity or NaN-ing the move
        // (its length_squared is NaN, failing the `<=`
        // test); a non-finite velocity recovers to neutral;
        // an overflowing product falls back finite.
        let mut boat = Boat::new(7, Arc::from("oak"), Vec3::ZERO, 0.0);
        boat.velocity = Vec3::new(1.0, 2.0, 4.0);
        boat.stuck = Vec3::new(0.25, 0.05, 0.25);
        assert_eq!(boat.take_movement(), Vec3::new(0.25, 0.1, 1.0));
        assert_eq!((boat.velocity, boat.stuck), (Vec3::ZERO, Vec3::ZERO));
        boat.velocity = Vec3::new(1.0, 0.0, 0.0);
        boat.stuck = Vec3::new(f64::NAN, 0.0, 0.0);
        assert_eq!(boat.take_movement(), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(boat.velocity, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(boat.stuck, Vec3::ZERO);
        boat.velocity = Vec3::new(f64::INFINITY, f64::NAN, 1.0);
        assert_eq!(boat.take_movement(), Vec3::new(0.0, 0.0, 1.0));
        boat.velocity = Vec3::new(1.0e308, 0.0, 0.0);
        boat.stuck = Vec3::new(10.0, 0.0, 0.0);
        assert_eq!(boat.take_movement(), Vec3::new(1.0e308, 0.0, 0.0));
        // Bounds/seat never hand back NaN from corrupt
        // stored position/yaw/offset.
        let b = Boat::bounds_at(Vec3::new(f64::NAN, 64.0, f64::INFINITY));
        assert!(b.min_position().is_finite() && b.max_position().is_finite());
        let mut boat = Boat::new(
            7, Arc::from("oak"), Vec3::new(f64::NAN, 64.0, 10.0), f32::NAN);
        assert!(boat.seat(0, 1, false, f64::NAN, false).is_finite());
        // A huge finite stored yaw overflowed the angle
        // conversion in `riders::seat` to infinity and
        // NaN-ed the rider position (only non-finite yaw
        // was guarded); it folds to one turn like
        // `seat_position`. A huge finite rider offset
        // against a hull height at the opposite extreme
        // overflowed the seat height to infinity; it
        // falls back to the hull height instead.
        {
            let boat = Boat::new(
                7, Arc::from("oak"), Vec3::new(10.0, 64.0, 10.0), f32::MAX);
            let seat = boat.seat(0, 2, false, 0.0, false);
            assert!(seat.is_finite(), "seat {seat:?}");
            assert!((seat.x - 10.0).abs() < 1.0 && (seat.z - 10.0).abs() < 1.0,
                    "seat {seat:?}");
            for (hull_y, offset) in
                [(f64::MAX, -f64::MAX), (-f64::MAX, f64::MAX)]
            {
                let boat = Boat::new(
                    7, Arc::from("oak"), Vec3::new(10.0, hull_y, 10.0), 0.0);
                let seat = boat.seat(0, 1, false, offset, false);
                assert!(seat.is_finite(), "seat {seat:?}");
                assert_eq!(seat.y, hull_y);
            }
        }
        // Bubble wobble: NaN multiplier recovers instead of
        // surviving the clamp, tick count saturates, and
        // the interpolated angle stays finite.
        boat.bubble_multiplier = f32::NAN;
        boat.bubble_time = 2;
        boat.tick_count = i32::MAX;
        boat.tick_bubble_wobble();
        assert_eq!(boat.bubble_multiplier, 0.05);
        assert_eq!(boat.tick_count, i32::MAX);
        assert!(boat.bubble_angle(f32::NAN).is_finite());
        // A corrupt finite multiplier outside [0, 1] is
        // held to that range before the grow/fade step
        // (was: clamped only after it, so a stored 2.0
        // stayed at maximum wobble through a fading tick
        // and a stored -5.0 stayed at zero through a
        // growing one); in-range values are unchanged.
        boat.bubble_multiplier = 2.0;
        boat.bubble_time = 0;
        boat.tick_bubble_wobble();
        assert_eq!(boat.bubble_multiplier, 0.9);
        boat.bubble_multiplier = -5.0;
        boat.bubble_time = 2;
        boat.tick_bubble_wobble();
        assert_eq!(boat.bubble_multiplier, 0.05);
        boat.bubble_multiplier = 2.0;
        boat.tick_bubble_wobble();
        assert_eq!(boat.bubble_multiplier, 1.0);
        boat.bubble_angle_old = f32::NAN;
        boat.bubble_angle = f32::INFINITY;
        assert_eq!(boat.bubble_angle(0.5), 0.0);
        // A huge finite partial tick clamps to the current
        // angle instead of extrapolating to infinity/NaN,
        // a negative one to the previous angle, and corrupt
        // finite stored angles hold to the [-10, 10] wobble
        // range instead of overflowing their difference.
        boat.bubble_angle_old = 2.0;
        boat.bubble_angle = 6.0;
        assert_eq!(boat.bubble_angle(f32::MAX), 6.0);
        assert_eq!(boat.bubble_angle(-1.0), 2.0);
        boat.bubble_angle_old = -f32::MAX;
        boat.bubble_angle = f32::MAX;
        assert_eq!(boat.bubble_angle(0.5), 0.0);
        assert_eq!(boat.bubble_angle(1.0), 10.0);
        // Paddle sides beyond [left, right] do not panic,
        // and a NaN paddle angle/factor rows finite.
        boat.paddling = [true, false];
        boat.paddle_controller = true;
        boat.paddles = [f32::NAN, 0.0];
        assert!(boat.paddle_state(0) && !boat.paddle_state(2));
        assert!(boat.rowing_time(0, f32::NAN).is_finite());
        assert_eq!(boat.rowing_time(2, 0.5), 0.0);
    }

    #[test]
    fn boat_hurt_and_leash_rules() {
        use super::{leash_interact, leash_pull, BoatHurt, LeashAction};
        // Vanilla accumulation: bare-hand 1.0 hits add 10 each,
        // wear off 1/tick; breaks only past 40 (5th quick hit),
        // creative breaks at once, junk amounts never do.
        let mut hurt = BoatHurt::default();
        for _ in 0..4 { assert!(!hurt.hurt(1.0, false)); }
        assert_eq!((hurt.time, hurt.damage), (10, 40.0));
        assert!(hurt.hurt(1.0, false));
        assert_eq!(hurt.dir, -1);
        let mut hurt = BoatHurt::default();
        assert!(!hurt.hurt(0.0, false) && !hurt.hurt(f32::NAN, false));
        assert!(hurt.hurt(0.0, true));
        hurt.damage = 0.5; hurt.time = 2; hurt.wear_off();
        assert_eq!((hurt.time, hurt.damage), (1, -0.5));
        // A corrupt stored wobble time past the vanilla
        // maximum a hit sets (10) wears off from that
        // maximum instead of counting down from the stored
        // value (was: only the negative end was guarded, so
        // `i32::MAX` kept the hull wobbling effectively
        // forever); the negative end still lands on 0.
        for corrupt in [11, 10_000, i32::MAX] {
            let mut hurt = BoatHurt::default();
            hurt.time = corrupt;
            hurt.wear_off();
            assert_eq!(hurt.time, 9, "{corrupt}");
        }
        for corrupt in [-1, i32::MIN] {
            let mut hurt = BoatHurt::default();
            hurt.time = corrupt;
            hurt.wear_off();
            assert_eq!(hurt.time, 0, "{corrupt}");
        }
        // Vanilla negative credit: a fractional hit worn
        // past zero accumulates the next hit from below 0
        // (was: clamped to 0 in both wear-off and hurt, so
        // the hull broke a hit sooner than vanilla), and
        // further wear does not deepen the credit. A
        // corrupt stored value far below -1 keeps only
        // vanilla's most credit instead of near-immunity.
        let mut hurt = BoatHurt::default();
        assert!(!hurt.hurt(0.55, false));
        for _ in 0..6 { hurt.wear_off(); }
        assert_eq!(hurt.damage, -0.5);
        hurt.wear_off();
        assert_eq!(hurt.damage, -0.5);
        assert!(!hurt.hurt(1.0, false));
        assert_eq!(hurt.damage, 9.5);
        let mut hurt = BoatHurt::default();
        hurt.damage = -100.0;
        hurt.wear_off();
        assert_eq!(hurt.damage, -1.0);
        assert!(!hurt.hurt(1.0, false));
        assert_eq!(hurt.damage, 9.0);
        // `+inf` damage is past the break threshold and
        // wear-off must not clear it to neutral before the
        // next hit (was: any non-finite damage reset to 0,
        // so the production wear-off tick saved a boat
        // `hurt` treats as broken); NaN/-inf still recover.
        let mut hurt = BoatHurt::default();
        hurt.damage = f32::INFINITY;
        hurt.wear_off();
        assert_eq!(hurt.damage, f32::INFINITY);
        assert!(hurt.hurt(1.0, false));
        for corrupt in [f32::NAN, f32::NEG_INFINITY] {
            let mut hurt = BoatHurt::default();
            hurt.damage = corrupt;
            hurt.wear_off();
            assert_eq!(hurt.damage, 0.0, "{corrupt}");
        }
        // Lead: attach unleashed, detach by holder, else mount.
        // Horizon `Entity.interact`: the holder detaches by
        // using the boat again with any item or an empty
        // hand — holding a lead is only needed to attach
        // (was: empty-handed holder mounted instead).
        assert_eq!(leash_interact(true, false, false), LeashAction::Attach);
        assert_eq!(leash_interact(true, true, true), LeashAction::Detach);
        assert_eq!(leash_interact(true, false, true), LeashAction::Mount);
        assert_eq!(leash_interact(false, true, true), LeashAction::Detach);
        assert_eq!(leash_interact(false, false, true), LeashAction::Mount);
        // No lead on the boat: nothing to detach (Detach
        // drops a lead item in the caller).
        assert_eq!(leash_interact(true, true, false), LeashAction::Mount);
        // Horizon AbstractBoat/ChestBoat interact order:
        // lead first, chest on sneak/full, no boarding
        // while sneaking, out of control or full.
        use super::{interact, BoatInteract};
        let mount = LeashAction::Mount;
        assert_eq!(interact(true, true, true, 0.0, LeashAction::Attach),
                   BoatInteract::AttachLeash);
        assert_eq!(interact(true, true, false, 99.0, LeashAction::Detach),
                   BoatInteract::DetachLeash);
        assert_eq!(interact(true, true, true, 0.0, mount),
                   BoatInteract::OpenChest);
        assert_eq!(interact(true, false, false, 0.0, mount),
                   BoatInteract::OpenChest);
        assert_eq!(interact(true, false, true, 0.0, mount),
                   BoatInteract::Mount);
        // Out of control passes boarding in
        // AbstractBoat.interact, so ChestBoat.interact
        // falls through to the chest even with a free seat
        // (was: Pass, masked only by the caller's has_room
        // also encoding the submersion counter).
        assert_eq!(interact(true, false, true, 60.0, mount),
                   BoatInteract::OpenChest);
        assert_eq!(interact(true, false, true, 61.0, mount),
                   BoatInteract::OpenChest);
        assert_eq!(interact(false, true, true, 0.0, mount),
                   BoatInteract::Pass);
        assert_eq!(interact(false, false, false, 0.0, mount),
                   BoatInteract::Pass);
        assert_eq!(interact(false, false, true, 60.0, mount),
                   BoatInteract::Pass);
        assert_eq!(interact(false, false, true, 59.0, mount),
                   BoatInteract::Mount);
        // Corrupt stored counter fails closed: no boarding
        // on a plain boat, chest still opens (NaN used to
        // fall through both comparisons to Mount).
        for corrupt in [f32::NAN, f32::INFINITY, -1.0] {
            assert_eq!(interact(false, false, true, corrupt, mount),
                       BoatInteract::Pass, "{corrupt}");
            assert_eq!(interact(true, false, true, corrupt, mount),
                       BoatInteract::OpenChest, "{corrupt}");
        }
        // Pull: slack inside 4 blocks, elastic beyond, capped.
        let v = leash_pull([0.0, 64.0, 0.0], [3.0, 64.0, 0.0], Vec3::ZERO);
        assert_eq!(v, Vec3::ZERO);
        // Diagonal separation inside the slack (2.3 a side,
        // ~3.98 total) pulls nothing, and just past it
        // (2.31 a side, ~4.001 total) pulls a little toward
        // the holder on every axis: the inside-slack fast
        // path must not swallow a real pull.
        let v = leash_pull(
            [0.0, 64.0, 0.0], [2.3, 66.3, 2.3], Vec3::ZERO);
        assert_eq!(v, Vec3::ZERO);
        let v = leash_pull(
            [0.0, 64.0, 0.0], [2.31, 66.31, 2.31], Vec3::ZERO);
        assert!(v.x > 0.0 && v.x < 0.001 && v.y > 0.0 && v.z > 0.0,
                "v {v:?}");
        // Past the inside-slack fast-path bound but still
        // within the slack along one axis (3 blocks), the
        // squared-separation check returns the stored
        // velocity untouched instead of square-rooting
        // first; a diagonal in the same component range
        // past the slack (2.4 a side, ~4.16 total) still
        // pulls along its diagonal from the reused
        // squared separation.
        let stored = Vec3::new(0.1, -0.2, 0.3);
        let v = leash_pull([0.0, 64.0, 0.0], [3.0, 64.0, 0.0], stored);
        assert_eq!(v, stored);
        let v = leash_pull(
            [0.0, 64.0, 0.0], [2.4, 66.4, 2.4], Vec3::ZERO);
        let pull = (2.4 * 3.0f64.sqrt() - 4.0) * 0.02 / 3.0f64.sqrt();
        assert!((v.x - pull).abs() < 1e-12, "v {v:?}");
        assert!((v.y - pull * 0.5).abs() < 1e-12, "v {v:?}");
        assert_eq!(v.x, v.z);
        let v = leash_pull([0.0, 64.0, 0.0], [14.0, 64.0, 0.0], Vec3::ZERO);
        assert!((v.x - 0.2).abs() < 1e-12 && v.y == 0.0 && v.z == 0.0);
        let v = leash_pull([0.0, 64.0, 0.0], [f64::NAN, 64.0, 0.0], Vec3::ZERO);
        assert_eq!(v, Vec3::ZERO);
        // Every non-finite endpoint is no pull with the
        // sanitized velocity stored back, however the
        // difference spells it: NaN (a NaN endpoint, or
        // same-signed infinities) and infinite (one
        // infinite endpoint, or opposite infinities) alike.
        // The finite-endpoint check runs only on this
        // non-finite-difference path now — a finite
        // difference already proves both endpoints finite,
        // so the common leashed tick skips the six
        // coordinate checks — while the finite-overflow
        // separation below still pulls at the cap.
        for (position, holder) in [
            ([f64::NAN, 64.0, 0.0], [14.0, 64.0, 0.0]),
            ([0.0, 64.0, 0.0], [f64::INFINITY, 64.0, 0.0]),
            ([f64::INFINITY, 64.0, 0.0], [14.0, 64.0, 0.0]),
            ([f64::INFINITY, 64.0, 0.0], [f64::INFINITY, 64.0, 0.0]),
            ([f64::NEG_INFINITY, 64.0, 0.0], [f64::INFINITY, 64.0, 0.0]),
            ([0.0, f64::NEG_INFINITY, 0.0], [14.0, 64.0, 0.0]),
            // A NaN in a later component with the others
            // inside the slack bound: the inside-slack fast
            // path (now before the finite checks, on a
            // conditional max a NaN cannot raise) returns
            // the same sanitized velocity the corrupt
            // branch would, instead of pulling.
            ([0.0, 64.0, 0.0], [1.0, f64::NAN, 0.0]),
            ([0.0, 64.0, 0.0], [1.0, 64.0, f64::NAN]),
        ] {
            let v = leash_pull(
                position,
                holder,
                Vec3::new(0.25, f64::NAN, f64::INFINITY),
            );
            assert_eq!(v, Vec3::new(0.25, 0.0, 0.0),
                       "position {position:?} holder {holder:?}");
        }
        // A separation past the f64 range (holder and hull at
        // opposite extremes) still pulls at the cap toward
        // the holder instead of returning no pull, and a
        // stored velocity near f64::MAX is not overflowed to
        // infinity by the pull.
        let v = leash_pull(
            [-f64::MAX, 64.0, 0.0], [f64::MAX, 64.0, 0.0], Vec3::ZERO);
        assert!((v.x - 0.2).abs() < 1e-12 && v.y == 0.0 && v.z == 0.0,
                "v {v:?}");
        let v = leash_pull(
            [0.0, 64.0, 0.0], [14.0, 64.0, 0.0],
            Vec3::new(f64::MAX, 0.0, 0.0));
        assert_eq!(v.x, f64::MAX);
        assert!(v.y.is_finite() && v.z.is_finite());
        // The scaled-length `sqrt` (replacing chained
        // `hypot`s on components already bounded by the
        // scaling) keeps the pull exact on diagonals:
        // uncapped at separation sqrt(27) with unit
        // components 1/sqrt(3), and capped along the
        // diagonal when the separation itself overflows
        // f64 (the scaled-coordinate branch).
        let v = leash_pull(
            [0.0, 64.0, 0.0], [3.0, 67.0, 3.0], Vec3::ZERO);
        let pull = (27.0f64.sqrt() - 4.0) * 0.02 / 3.0f64.sqrt();
        assert!((v.x - pull).abs() < 1e-12, "v {v:?}");
        assert!((v.y - pull * 0.5).abs() < 1e-12, "v {v:?}");
        assert_eq!(v.x, v.z);
        let v = leash_pull(
            [-f64::MAX, 64.0, -f64::MAX],
            [f64::MAX, 64.0, f64::MAX],
            Vec3::ZERO,
        );
        let capped = 0.2 / std::f64::consts::SQRT_2;
        assert!((v.x - capped).abs() < 1e-12, "v {v:?}");
        assert_eq!(v.x, v.z);
        assert_eq!(v.y, 0.0);
        // The reciprocal scaling (one division per scaling
        // instead of one per component) keeps the pull on
        // the direct-division values: an asymmetric
        // uncapped separation (6, 4, 3), and an asymmetric
        // overflow-branch one whose scaled difference is
        // (2, 0, 1), so the capped pull splits 2:1 between
        // x and z instead of the symmetric diagonal above.
        let v = leash_pull([0.0, 64.0, 0.0], [6.0, 68.0, 3.0], Vec3::ZERO);
        let dist = 61.0f64.sqrt();
        let pull = (dist - 4.0) * 0.02;
        assert!((v.x - 6.0 / dist * pull).abs() < 1e-12, "v {v:?}");
        assert!((v.y - 4.0 / dist * pull * 0.5).abs() < 1e-12, "v {v:?}");
        assert!((v.z - 3.0 / dist * pull).abs() < 1e-12, "v {v:?}");
        let v = leash_pull(
            [-f64::MAX, 64.0, 0.0],
            [f64::MAX, 64.0, f64::MAX],
            Vec3::ZERO,
        );
        assert!((v.x - 0.4 / 5.0f64.sqrt()).abs() < 1e-12, "v {v:?}");
        assert_eq!(v.y, 0.0);
        assert!((v.z - 0.2 / 5.0f64.sqrt()).abs() < 1e-12, "v {v:?}");
        // The direct-length path (ordinary separations, no
        // scaling round-trip) keeps the slack boundary
        // exact on an axis — at the slack no pull, just
        // past it the elastic amount — and a huge finite
        // separation past the direct range still takes the
        // scaled branch and pulls at the cap along its
        // direction instead of overflowing the squares.
        let v = leash_pull([0.0, 64.0, 0.0], [4.0, 64.0, 0.0], Vec3::ZERO);
        assert_eq!(v, Vec3::ZERO);
        let v = leash_pull([0.0, 64.0, 0.0], [4.5, 64.0, 0.0], Vec3::ZERO);
        assert!((v.x - 0.01).abs() < 1e-12 && v.y == 0.0 && v.z == 0.0,
                "v {v:?}");
        let v = leash_pull(
            [0.0, 64.0, 0.0], [1.0e200, 64.0, 1.0e200], Vec3::ZERO);
        let capped = 0.2 / std::f64::consts::SQRT_2;
        assert!((v.x - capped).abs() < 1e-12, "v {v:?}");
        assert_eq!(v.x, v.z);
        assert_eq!(v.y, 0.0);
    }

    #[test]
    fn submersion_ejects_at_sixty_underwater_ticks() {
        use super::{Submersion, HEIGHT, SUBMERSION_EJECT_TICKS};
        assert_eq!(SUBMERSION_EJECT_TICKS, 60.0);
        // Hull top under the surface is under water; at or
        // above it (floating) is not, and no water is not.
        assert!(Submersion::hull_under_water(Some(64.875), 64.0));
        assert!(!Submersion::hull_under_water(
            Some(64.875), 64.875 - HEIGHT));
        assert!(!Submersion::hull_under_water(None, 64.0));
        assert!(!Submersion::hull_under_water(Some(f64::NAN), 64.0));
        // 59 underwater ticks still hold the riders; the
        // 60th ejects, at the same counter value where
        // `interact` already refuses boarding (was: eject
        // required passing 60, one tick late), and
        // surfacing resets the counter.
        let mut submersion = Submersion::default();
        for _ in 0..59 {
            assert!(!submersion.tick(true));
        }
        assert_eq!(submersion.out_of_control, 59.0);
        assert!(submersion.tick(true));
        assert_eq!(submersion.out_of_control, 60.0);
        assert!(!submersion.tick(false));
        assert_eq!(submersion.out_of_control, 0.0);
        // Corrupt stored counter recovers instead of
        // ejecting forever or never.
        let mut submersion = Submersion { out_of_control: f32::NAN };
        assert!(!submersion.tick(true));
        assert_eq!(submersion.out_of_control, 1.0);
        let mut submersion = Submersion { out_of_control: -5.0 };
        assert!(!submersion.tick(true));
        assert_eq!(submersion.out_of_control, 1.0);
    }

    #[test]
    fn bubble_column_fires_after_sixty_ticks_and_resets_on_leave() {
        use super::{
            bubble_launch_vy, BubbleColumn, BUBBLE_DOWN_DVY,
            BUBBLE_DOWN_EVENT, BUBBLE_TIME, BUBBLE_UP_EVENT, BUBBLE_UP_VY,
        };
        // Horizon `handleBubbleColumnEffect` is asymmetric:
        // up sets vy to 0.6 (whatever it was), down adds
        // -0.7; the old ±0.7 add overshot the launch.
        assert_eq!((BUBBLE_UP_VY, BUBBLE_DOWN_DVY), (0.6, -0.7));
        assert_eq!(bubble_launch_vy(false, 0.0), 0.6);
        assert_eq!(bubble_launch_vy(false, 2.5), 0.6);
        assert_eq!(bubble_launch_vy(false, -1.0), 0.6);
        assert_eq!(bubble_launch_vy(true, 0.0), -0.7);
        assert_eq!(bubble_launch_vy(true, 0.2), -0.5);
        assert_eq!(bubble_launch_vy(true, f64::NAN), -0.7);
        // A huge finite stored vy is held to tick_motion's
        // terminal magnitude before the drag (was: passed
        // through unbounded, bypassing the vertical cap);
        // a vy already at the fall terminal keeps the exact
        // vanilla add past it.
        assert_eq!(
            bubble_launch_vy(true, 1.0e308),
            super::RISE_TERMINAL_VELOCITY + BUBBLE_DOWN_DVY
        );
        assert_eq!(
            bubble_launch_vy(true, -1.0e308),
            super::FALL_TERMINAL_VELOCITY + BUBBLE_DOWN_DVY
        );
        assert_eq!(
            bubble_launch_vy(true, super::FALL_TERMINAL_VELOCITY),
            super::FALL_TERMINAL_VELOCITY + BUBBLE_DOWN_DVY
        );
        // Java EntityEvent ids, demoted with the `Boat` body:
        // no Bedrock actor-event equivalent is broadcast; the
        // production output is the launch velocity above.
        assert_eq!((BUBBLE_DOWN_EVENT, BUBBLE_UP_EVENT), (71, 72));
        // Staying over an up column: armed once, fires down=false
        // exactly on tick BUBBLE_TIME, then re-arms while staying.
        let mut bubble = BubbleColumn::default();
        for tick in 1..BUBBLE_TIME {
            assert_eq!(bubble.tick(Some(false)), None, "tick {tick}");
        }
        assert_eq!(bubble.tick(Some(false)), Some(false));
        assert_eq!(bubble.time, 0);
        assert_eq!(bubble.tick(Some(false)), None);
        assert_eq!(bubble.time, BUBBLE_TIME - 1);
        // Leaving resets the countdown; a down column fires down.
        assert_eq!(bubble.tick(None), None);
        assert_eq!(bubble.time, 0);
        for _ in 1..BUBBLE_TIME {
            assert_eq!(bubble.tick(Some(true)), None);
        }
        assert_eq!(bubble.tick(Some(true)), Some(true));
        // Off-column ticks never fire.
        assert_eq!(bubble.tick(None), None);
        assert_eq!(bubble.tick(None), None);
    }

    #[test]
    fn tick_motion_and_seat_match_local_bedrock_tick() {
        use super::{in_water, seat_position, tick_motion};
        assert!(in_water(Some(64.875), 64.5));
        assert!(!in_water(Some(64.875), 65.0));
        assert!(!in_water(None, 64.5));
        // Rowing in water: look-steer 8% of the delta plus
        // strafe turn, thrust along the new heading, water
        // drag, buoyancy toward surface - 0.35.
        let (yaw, v) = tick_motion(
            0.0,
            Vec3::ZERO,
            64.5,
            Some(64.875),
            Some((1.0, 0.5)),
            10.0,
        );
        assert_eq!(yaw, 10.0 * 0.08 + 0.5 * 2.5);
        let fwd = (-yaw.to_radians().sin(), yaw.to_radians().cos());
        assert_eq!(v.x, fwd.0 * 0.035 * 0.92);
        assert_eq!(v.z, fwd.1 * 0.035 * 0.92);
        assert_eq!(v.y, ((64.875 - 0.35 - 64.5) * 0.12) * 0.7);
        // No driver on land: land drag, speed cap, gravity fall.
        let (yaw, v) =
            tick_motion(90.0, Vec3::new(2.0, 0.0, 0.0), 64.0, None, None, 0.0);
        assert_eq!(yaw, 90.0);
        assert!((v.x - 0.4).abs() < 1e-12 && v.z == 0.0);
        assert_eq!(v.y, (0.0 - 0.08) * (1.0 - 0.02));
        // Below the cap the velocity is drag-only, exact
        // (the squared-speed fast path must not cap or
        // rescale a slow hull); a diagonal over the cap
        // still caps along its diagonal.
        let (_, v) = tick_motion(
            0.0, Vec3::new(0.1, 0.0, 0.1), 64.0, None, None, 0.0);
        assert_eq!(v.x, 0.1 * 0.72);
        assert_eq!(v.z, 0.1 * 0.72);
        let (_, v) = tick_motion(
            0.0, Vec3::new(0.5, 0.0, 0.5), 64.0, None, None, 0.0);
        let diagonal = 0.4 / std::f64::consts::SQRT_2;
        assert!((v.x - diagonal).abs() < 1e-12, "v.x {}", v.x);
        assert_eq!(v.x, v.z);
        // Dead-zone forward input does not look-steer.
        let (yaw, _) = tick_motion(
            0.0,
            Vec3::ZERO,
            64.0,
            None,
            Some((0.05, 0.0)),
            90.0,
        );
        assert_eq!(yaw, 0.0);
        // Seats: driver forward of origin, passenger behind,
        // both raised 0.35 (yaw 0 faces +z).
        assert_eq!(seat_position([10.0, 64.0, 10.0], 0.0, 0),
                   [10.0, 64.35, 10.2]);
        assert_eq!(seat_position([10.0, 64.0, 10.0], 0.0, 1),
                   [10.0, 64.35, 9.45]);
    }

    #[test]
    fn tick_motion_idle_driver_matches_no_driver() {
        use super::tick_motion;
        // A seated driver with no forward input adds no
        // thrust (the heading `sin_cos` is skipped on that
        // path): yaw and velocity match the driverless
        // tick exactly, look-steer dead zone included.
        let velocity = Vec3::new(0.1, -0.2, -0.05);
        let idle = tick_motion(
            30.0, velocity, 64.5, Some(64.875), Some((0.0, 0.0)), 90.0);
        let none = tick_motion(
            30.0, velocity, 64.5, Some(64.875), None, 90.0);
        assert_eq!(idle, none);
        // Strafe-only input still turns the hull in place,
        // with the same drag/buoyancy-only velocity.
        let (yaw, v) = tick_motion(
            30.0, velocity, 64.5, Some(64.875), Some((0.0, 1.0)), 90.0);
        assert_eq!(yaw, 32.5);
        assert_eq!(v, idle.1);
        // Nonzero forward input still thrusts (reverse
        // included): yaw 0 faces +z, so backing up in water
        // drives -z at thrust * drag.
        let (_, v) = tick_motion(
            0.0, Vec3::ZERO, 64.5, Some(64.875), Some((-1.0, 0.0)), 0.0);
        assert_eq!(v.x, 0.0);
        assert_eq!(v.z, -0.035 * 0.92);
    }

    #[test]
    fn any_boat_wood_bedrock_boundary() {
        assert_eq!(any_boat_wood("minecraft:oak_boat"), Some(("oak", false)));
        assert_eq!(any_boat_wood("oak_chest_boat"), Some(("oak", true)));
        assert_eq!(any_boat_wood("minecraft:bamboo_raft"), Some(("bamboo", false)));
        // Aux-carrying generic ids and empty wood are not guessed.
        assert_eq!(any_boat_wood("minecraft:boat"), None);
        assert_eq!(any_boat_wood("minecraft:chest_boat"), None);
        assert_eq!(any_boat_wood("minecraft:_boat"), None);
        assert_eq!(any_boat_wood("minecraft:_chest_raft"), None);
        assert_eq!(any_boat_wood("minecraft:apple"), None);
        // Raft is bamboo-only; bamboo has no boat form.
        assert_eq!(
            any_boat_wood("minecraft:bamboo_chest_raft"),
            Some(("bamboo", true))
        );
        assert_eq!(any_boat_wood("minecraft:oak_raft"), None);
        assert_eq!(any_boat_wood("minecraft:oak_chest_raft"), None);
        assert_eq!(any_boat_wood("minecraft:bamboo_boat"), None);
        assert_eq!(any_boat_wood("minecraft:bamboo_chest_boat"), None);
        // Chest guard: empty wood and a doubled chest marker are
        // not a chest boat (mirrors `boat_wood`'s plain-boat guard).
        assert_eq!(any_boat_wood("minecraft:_chest_boat"), None);
        assert_eq!(any_boat_wood("minecraft:chest_chest_boat"), None);
        assert_eq!(any_boat_wood("minecraft:oak_chest_chest_boat"), None);
        assert_eq!(any_boat_wood("minecraft:bamboo_chest_chest_boat"), None);
        // A real chest boat still parses.
        assert_eq!(
            any_boat_wood("minecraft:dark_oak_chest_boat"),
            Some(("dark_oak", true))
        );
        // Malformed or invented wood spellings are not boat items:
        // foreign/doubled namespace, capitals, leading digit or
        // underscore, `__`, trailing `_`, doubled boat/raft marker.
        for item in [
            "foo:oak_boat",
            "minecraft:minecraft:oak_boat",
            "minecraft:Oak_boat",
            "minecraft:9oak_boat",
            "minecraft:_oak_boat",
            "minecraft:oak__boat",
            "minecraft:oak__chest_boat",
            "minecraft:oak._boat",
            "minecraft:oak_boat_boat",
            "minecraft:boat_boat",
            "minecraft:raft_boat",
            "minecraft:oak_raft_boat",
            "minecraft:oak_boat_chest_boat",
            "minecraft:oak-boat_boat",
        ] {
            assert_eq!(any_boat_wood(item), None, "{item}");
        }
        // Every vanilla boat wood parses plain and chest
        // (the known-wood fast path in `any_boat_wood`
        // must accept exactly the woods the `valid_wood`
        // scan accepted for them, chest flag included).
        for wood in [
            "oak", "spruce", "birch", "jungle", "acacia",
            "dark_oak", "mangrove", "cherry", "pale_oak",
        ] {
            assert_eq!(
                any_boat_wood(&format!("minecraft:{wood}_boat")),
                Some((wood, false)),
                "{wood}"
            );
            assert_eq!(
                any_boat_wood(&format!("minecraft:{wood}_chest_boat")),
                Some((wood, true)),
                "{wood}"
            );
            assert_eq!(
                any_boat_wood(&format!("{wood}_boat")),
                Some((wood, false)),
                "{wood}"
            );
        }
        // A well-formed Horizon-added wood stays open.
        assert_eq!(
            any_boat_wood("minecraft:willow_boat"),
            Some(("willow", false))
        );
        assert_eq!(
            any_boat_wood("minecraft:willow_chest_boat"),
            Some(("willow", true))
        );
        // The single-pass `valid_wood` keeps the old
        // multi-scan semantics exactly: digits after the
        // first letter (including after an underscore) stay
        // a well-formed Horizon-added wood, while a leading
        // digit/underscore, a doubled underscore and a
        // trailing underscore still reject — and a wood that
        // merely starts with a marker word is not a marker.
        assert_eq!(
            any_boat_wood("minecraft:oak2_boat"),
            Some(("oak2", false))
        );
        assert_eq!(
            any_boat_wood("minecraft:oak_2_chest_boat"),
            Some(("oak_2", true))
        );
        assert_eq!(
            any_boat_wood("minecraft:chestnut_boat"),
            Some(("chestnut", false))
        );
        for item in [
            "minecraft:2oak_boat",
            "minecraft:_oak2_boat",
            "minecraft:oak__2_boat",
            "minecraft:oak2__boat",
            "minecraft:oak_2__chest_boat",
        ] {
            assert_eq!(any_boat_wood(item), None, "{item}");
        }
        // The plain raft/boat arms run on the already
        // prefix-stripped name (they used to re-strip
        // `minecraft:` in a helper): bare plain forms parse
        // exactly like the namespaced ones above, and bare
        // invented forms still reject.
        assert_eq!(any_boat_wood("oak_boat"), Some(("oak", false)));
        assert_eq!(any_boat_wood("bamboo_raft"), Some(("bamboo", false)));
        assert_eq!(
            any_boat_wood("bamboo_chest_raft"),
            Some(("bamboo", true))
        );
        assert_eq!(any_boat_wood("oak_raft"), None);
        assert_eq!(any_boat_wood("bamboo_boat"), None);
        // The marker check is the last segment only: a
        // segment merely starting with a marker word is a
        // wood, while an exact marker segment rejects in
        // the chest arm too (the three `ends_with` compares
        // this replaced rejected the same set).
        assert_eq!(
            any_boat_wood("minecraft:boat2_boat"),
            Some(("boat2", false))
        );
        assert_eq!(
            any_boat_wood("minecraft:oak_boats_chest_boat"),
            Some(("oak_boats", true))
        );
        assert_eq!(any_boat_wood("minecraft:oak_raft_chest_boat"), None);
        // The tail dispatch (last four bytes `boat`/`raft`
        // behind a `_`, then one `_chest` strip) accepts
        // exactly the four-suffix-compare set it replaced:
        // a generic `chest_raft` is no more a raft than
        // `chest_boat` is a boat, a tail merely ending in
        // the letters without the underscore separator is
        // not a boat/raft, a non-bamboo chest raft still
        // rejects, and the chest forms still parse with
        // the chest flag set.
        assert_eq!(any_boat_wood("minecraft:chest_raft"), None);
        assert_eq!(any_boat_wood("minecraft:oakboat"), None);
        assert_eq!(any_boat_wood("minecraft:bambooraft"), None);
        assert_eq!(any_boat_wood("minecraft:boat"), None);
        assert_eq!(any_boat_wood("minecraft:raft"), None);
        assert_eq!(any_boat_wood("minecraft:willow_chest_raft"), None);
        assert_eq!(any_boat_wood("minecraft:dark_oak_raft"), None);
        assert_eq!(
            any_boat_wood("minecraft:dark_oak_chest_boat"),
            Some(("dark_oak", true))
        );
        assert_eq!(
            any_boat_wood("minecraft:bamboo_chest_raft"),
            Some(("bamboo", true))
        );
        // The tail dispatch runs before the `minecraft:`
        // prefix strip (a non-boat probe skips the prefix
        // compare); that reorder accepts exactly the
        // strip-first set: a boat word that is not the tail
        // is not a boat, a namespace that is not at the
        // start of the id does not strip, and bare and
        // namespaced non-boats alike reject.
        for item in [
            "apple",
            "minecraft:boat_oak",
            "minecraft:oak_boatx",
            "x_minecraft:oak_boat",
            "x_minecraft:bamboo_raft",
        ] {
            assert_eq!(any_boat_wood(item), None, "{item}");
        }
    }

    #[test]
    fn production_core_recovers_corrupt_state() {
        use super::{in_water, seat_position, tick_motion, BubbleColumn};
        // NaN driver input / yaw delta and infinite stored
        // velocity recover to neutral; finite huge velocity
        // caps to MAX_SPEED instead of overflowing to zero.
        let (yaw, v) = tick_motion(
            f64::NAN,
            Vec3::new(f64::INFINITY, f64::NAN, 0.0),
            64.0,
            Some(f64::NAN),
            Some((f64::NAN, 99.0)),
            f64::INFINITY,
        );
        assert_eq!(yaw, 2.5); // strafe clamped to 1 * STRAFE_TURN_DEG
        assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
        let (_, v) = tick_motion(
            0.0,
            Vec3::new(1.0e308, 0.0, 0.0),
            64.0,
            None,
            None,
            0.0,
        );
        assert!((v.x - super::MAX_SPEED).abs() < 1e-12);
        // Both components near f64::MAX: the true speed
        // overflows hypot to infinity, which used to zero
        // the hull (MAX_SPEED / inf) instead of capping it
        // along its diagonal.
        let (_, v) = tick_motion(
            0.0,
            Vec3::new(f64::MAX, 0.0, -f64::MAX),
            64.0,
            None,
            None,
            0.0,
        );
        let diagonal = super::MAX_SPEED / std::f64::consts::SQRT_2;
        assert!((v.x - diagonal).abs() < 1e-12, "v.x {}", v.x);
        assert!((v.z + diagonal).abs() < 1e-12, "v.z {}", v.z);
        let (yaw, v) = tick_motion(1.0e308, Vec3::ZERO, 64.0, None, Some((1.0, 0.0)), 0.0);
        assert!(yaw.is_finite() && v.x.is_finite() && v.z.is_finite());
        // Vertical speed is capped at the terminal magnitude
        // both ways: deep-water buoyancy, a corrupt stored
        // upward velocity in air, and a stored plunge in
        // water all used to pass through unbounded (only the
        // horizontal speed had a cap).
        let (_, v) = tick_motion(0.0, Vec3::ZERO, 0.0, Some(64.875), None, 0.0);
        assert_eq!(v.y, super::RISE_TERMINAL_VELOCITY);
        let (_, v) =
            tick_motion(0.0, Vec3::new(0.0, 1.0e308, 0.0), 64.0, None, None, 0.0);
        assert_eq!(v.y, super::RISE_TERMINAL_VELOCITY);
        let (_, v) = tick_motion(
            0.0,
            Vec3::new(0.0, -1.0e308, 0.0),
            64.5,
            Some(64.875),
            None,
            0.0,
        );
        assert_eq!(v.y, super::FALL_TERMINAL_VELOCITY);
        // A buoyancy spring that overflows f64 rises at the
        // cap instead of recovering to a stuck 0.
        let (_, v) =
            tick_motion(0.0, Vec3::ZERO, -1.0e308, Some(1.0e308), None, 0.0);
        assert_eq!(v.y, super::RISE_TERMINAL_VELOCITY);
        // Ordinary buoyancy/fall values are unchanged by the cap.
        let (_, v) = tick_motion(0.0, Vec3::ZERO, 64.5, Some(64.875), None, 0.0);
        assert_eq!(v.y, ((64.875 - 0.35 - 64.5) * 0.12) * 0.7);
        assert!(!in_water(Some(f64::NAN), 64.0));
        assert!(!in_water(Some(64.875), f64::NAN));
        assert_eq!(
            seat_position([f64::NAN, 64.0, 10.0], f64::INFINITY, 0),
            [0.0, 64.35, 10.2]
        );
        // A finite hull position near f64::MAX overflows the
        // seat offset to infinity; the seat falls back to the
        // hull component instead of handing the adapter an
        // infinite rider position.
        let seat = seat_position([f64::MAX, 64.0, -f64::MAX], 90.0, 1);
        assert!(seat.iter().all(|c| c.is_finite()), "seat {seat:?}");
        assert_eq!(seat[0], f64::MAX);
        // A corrupt bubble countdown re-arms / clamps instead
        // of sticking below zero or past BUBBLE_TIME.
        let mut bubble = BubbleColumn { time: -5, above: false, down: false };
        assert_eq!(bubble.tick(Some(false)), None);
        assert_eq!(bubble.time, super::BUBBLE_TIME - 1);
        let mut bubble = BubbleColumn { time: 10_000, above: false, down: true };
        assert_eq!(bubble.tick(Some(true)), None);
        assert_eq!(bubble.time, super::BUBBLE_TIME - 1);
    }

    #[test]
    fn dismount_position_matches_local_bedrock_step_out() {
        use super::{dismount_position, DISMOUNT_HOP_VY};
        assert_eq!(DISMOUNT_HOP_VY, 0.25);
        // Yaw 0: side is +x; 1.2 out, 0.6 up (the deleted
        // server inline arithmetic, f32 for f32).
        assert_eq!(dismount_position([10.0, 64.0, 10.0], 0.0),
                   [11.2, 64.6, 10.0]);
        // Yaw 90: side rotates to +z.
        let p = dismount_position([10.0, 64.0, 10.0], 90.0);
        assert!((p[0] - 10.0).abs() < 1e-6 && (p[2] - 11.2).abs() < 1e-6, "{p:?}");
        // Corrupt stored state recovers instead of NaN-poisoning
        // the rider position.
        assert_eq!(dismount_position([f64::NAN, 64.0, 10.0], f64::INFINITY),
                   [1.2, 64.6, 10.0]);
        let p = dismount_position([f64::MAX, 64.0, -f64::MAX], 0.0);
        assert!(p.iter().all(|c| c.is_finite()), "{p:?}");
    }

    #[test]
    fn paddling_and_rowing_cue_match_horizon() {
        use super::{paddling, rowing_cue};
        // Horizon controlBoat: [left, right, up, down] ->
        // [left paddle, right paddle] (`setPaddleState(left,
        // right)`); pressing right rows the left oar, up
        // rows both, down alone neither, left+right cancel
        // without up.
        assert_eq!(paddling([false, false, false, false]), [false, false]);
        assert_eq!(paddling([true, false, false, false]), [false, true]);
        assert_eq!(paddling([false, true, false, false]), [true, false]);
        assert_eq!(paddling([false, false, true, false]), [true, true]);
        assert_eq!(paddling([false, false, false, true]), [false, false]);
        assert_eq!(paddling([true, true, false, false]), [false, false]);
        assert_eq!(paddling([true, true, true, false]), [true, true]);
        // Bedrock cue (paddle-force mode): throttled to
        // every 10 ticks; steering right strokes the left
        // oar and steering left the right oar; any nonzero
        // forward axis — reverse included — rows both oars
        // alternating sides; idle cues nothing.
        assert_eq!(rowing_cue(1.0, 0.0, 1), None);
        assert_eq!(rowing_cue(1.0, 0.0, 0), Some((true, 500)));
        assert_eq!(rowing_cue(1.0, 0.0, 10), Some((false, 500)));
        assert_eq!(rowing_cue(1.0, 0.0, 20), Some((true, 500)));
        assert_eq!(rowing_cue(0.0, 1.0, 10), Some((false, 500)));
        assert_eq!(rowing_cue(0.0, -1.0, 10), Some((true, 500)));
        assert_eq!(rowing_cue(-1.0, 0.0, 0), Some((true, 500)));
        assert_eq!(rowing_cue(-1.0, 0.0, 10), Some((false, 500)));
        assert_eq!(rowing_cue(-1.0, 1.0, 10), Some((false, 500)));
        assert_eq!(rowing_cue(0.0, 0.0, 10), None);
        // Idle fast path: exact-zero axes (signed zero
        // included) cue nothing on period and off-period
        // ticks alike, and the period gate still applies to
        // a rowing driver after it.
        assert_eq!(rowing_cue(0.0, 0.0, 1), None);
        assert_eq!(rowing_cue(0.0, 0.0, 9), None);
        assert_eq!(rowing_cue(-0.0, -0.0, 10), None);
        assert_eq!(rowing_cue(0.0, 1.0, 1), None);
        assert_eq!(rowing_cue(1.0, 0.0, 9), None);
        // Corrupt client input recovers to neutral.
        assert_eq!(rowing_cue(f32::NAN, f32::INFINITY, 10), None);
        assert_eq!(rowing_cue(f32::NAN, f32::NAN, 1), None);
        assert_eq!(rowing_cue(f32::NAN, -1.0, 10), Some((true, 500)));
        // Both-oars alternation holds over many periods
        // and at the top of the tick range: the largest
        // on-period tick below `u64::MAX` is an odd period
        // (left oar), the one before it even (right oar).
        for period in 0..50u64 {
            assert_eq!(
                rowing_cue(1.0, 0.0, period * 10),
                Some((period % 2 == 0, 500)),
                "period {period}",
            );
        }
        let top = u64::MAX - (u64::MAX % 10);
        assert_eq!(rowing_cue(1.0, 0.0, top), Some((false, 500)));
        assert_eq!(rowing_cue(1.0, 0.0, top - 10), Some((true, 500)));
        assert_eq!(rowing_cue(1.0, 0.0, top - 1), None);
        // The shift-and-mask alternation (parity of
        // `tick >> 1` on an on-period tick) keeps the
        // period parity at the very top of the tick range
        // too, for both rowing directions: the last few
        // whole periods below `u64::MAX` alternate exactly
        // like the first fifty above.
        let max_period = u64::MAX / 10;
        for period in max_period - 3..=max_period {
            assert_eq!(
                rowing_cue(1.0, 0.0, period * 10),
                Some((period % 2 == 0, 500)),
                "period {period}",
            );
            assert_eq!(
                rowing_cue(-1.0, 0.5, period * 10),
                Some((period % 2 == 0, 500)),
                "period {period}",
            );
        }
    }

    #[test]
    fn clamp_rider_yaw_matches_vanilla_f32_rounding() {
        // Expected f32 bit patterns from vanilla AbstractBoat.clampRotation:
        //   delta = Mth.wrapDegrees(yRot - boatYRot)
        //   targetDelta = Mth.clamp(delta, -105.0F, 105.0F)
        //   yRot = (yRot + targetDelta) - delta
        //   return targetDelta - delta
        let cases: &[(f32, f32, u32, u32)] = &[
            // Just past +105°: (yaw + g) - f rounds in [128, 256) to 0x42d1ffff,
            // whereas yaw + (g - f) gives 105.0 (0x42d20000) and rem_euclid gives 0x42d20001.
            (105.0001_f32, 0.0_f32, 0x42d1_ffff, 0xb8d0_0000),
            // Mth.wrapDegrees avoids the +180/-180 precision loss of rem_euclid.
            (120.3_f32, 0.1_f32, 0x42d2_3333, 0xc173_3338),
            // Inside [-105°, 105°] with |yaw| << |delta|: g - f == 0, yet
            // (yaw + g) - f still drops low mantissa bits of yaw as vanilla does.
            (0.0001_f32, -100.0_f32, 0x38d0_0000, 0x0000_0000),
            // Exact +180° wraps to -180° in Mth.wrapDegrees, clamping toward -105°.
            (180.0_f32, 0.0_f32, 0x437f_0000, 0x4296_0000),
        ];

        for &(initial_yaw, boat_yaw, expected_yaw_bits, expected_delta_bits) in cases {
            let mut yaw = initial_yaw;
            let y_delta = clamp_rider_yaw(&mut yaw, boat_yaw);
            assert_eq!(
                yaw.to_bits(),
                expected_yaw_bits,
                "yaw mismatch for initial={initial_yaw} boat={boat_yaw}: got {yaw} (0x{:08x})",
                yaw.to_bits()
            );
            assert_eq!(
                y_delta.to_bits(),
                expected_delta_bits,
                "y_delta mismatch for initial={initial_yaw} boat={boat_yaw}: got {y_delta} (0x{:08x})",
                y_delta.to_bits()
            );
        }
    }

    #[test]
    fn clamp_rider_yaw_wrap_fast_path_boundaries() {
        // The in-range wrap fast path ([-180, 180), skipping
        // `fmodf`) is bit-identical to Mth.wrapDegrees at
        // both boundaries and inside the clamp: exact -180
        // is already wrapped and clamps toward -105 (like
        // exact +180 on the slow path, pinned above, but
        // without the +360 yaw representation), just inside
        // ±180 clamps toward that side, and an in-clamp
        // offset is left exactly as stored.
        let mut yaw = -180.0;
        assert_eq!(clamp_rider_yaw(&mut yaw, 0.0), 75.0);
        assert_eq!(yaw, -105.0);
        let mut yaw = 179.5;
        assert_eq!(clamp_rider_yaw(&mut yaw, 0.0), -74.5);
        assert_eq!(yaw, 105.0);
        let mut yaw = -179.5;
        assert_eq!(clamp_rider_yaw(&mut yaw, 0.0), 74.5);
        assert_eq!(yaw, -105.0);
        let mut yaw = 30.0;
        assert_eq!(clamp_rider_yaw(&mut yaw, 10.0), 0.0);
        assert_eq!(yaw, 30.0);
        // A delta landing in range through the folded
        // branch's inner wrap (both yaws unwrapped by the
        // same turns) also keeps the exact offset.
        let mut yaw = 750.0;
        assert_eq!(clamp_rider_yaw(&mut yaw, 720.0), 0.0);
        assert_eq!(yaw, 30.0);
    }

    #[test]
    fn clamp_rider_yaw_never_writes_nan() {
        // Non-finite input: yaw untouched, no delta (the guarded
        // callers' semantics, now in the function itself).
        for (initial, boat) in [
            (f32::NAN, 0.0),
            (30.0, f32::NAN),
            (f32::INFINITY, 0.0),
            (30.0, f32::NEG_INFINITY),
            (f32::INFINITY, f32::INFINITY),
        ] {
            let mut yaw = initial;
            assert_eq!(clamp_rider_yaw(&mut yaw, boat), 0.0);
            assert_eq!(yaw.to_bits(), initial.to_bits());
        }
        // Unwrapped stored yaw folds to the same angle in
        // one turn (900 = 180 astern, clamping toward -105
        // like the exact-180 case above), and a huge finite
        // client-fed yaw actually clamps instead of rounding
        // the correction away in the write-back.
        let mut yaw = 900.0;
        assert_eq!(clamp_rider_yaw(&mut yaw, 0.0), 75.0);
        assert_eq!(yaw, -105.0);
        let mut yaw = 400.0;
        assert_eq!(clamp_rider_yaw(&mut yaw, 400.0), 0.0);
        assert_eq!(yaw, 40.0);
        for initial in [1.0e38, -1.0e38, f32::MAX, -f32::MAX] {
            let mut yaw = initial;
            let delta = clamp_rider_yaw(&mut yaw, 0.0);
            assert!(yaw.is_finite() && yaw.abs() <= 105.0,
                    "huge yaw {initial} clamped to {yaw}");
            assert!(delta.is_finite() && delta.abs() <= 285.0);
        }
        // Finite but huge opposite yaws: the raw difference
        // overflows to infinity and used to wrap to NaN, which
        // was written back into the rider yaw. Now both the
        // stored yaw and the returned delta stay finite, and the
        // delta is a real clamp correction (within 180 + 105).
        for (initial, boat) in [
            (f32::MAX, -f32::MAX),
            (-f32::MAX, f32::MAX),
            (1.0e38, -1.0e38),
            (-1.0e38, 1.0e38),
        ] {
            let mut yaw = initial;
            let delta = clamp_rider_yaw(&mut yaw, boat);
            assert!(yaw.is_finite(), "yaw poisoned for {initial}/{boat}");
            assert!(delta.is_finite() && delta.abs() <= 285.0);
        }
    }

    #[test]
    fn demoted_boat_to_nbt_never_saves_non_finite_state() {
        // A corrupt stored position/velocity/angle/fall
        // distance used to be written into the save raw:
        // a NaN `Pos` makes the load side reject the boat
        // outright and a NaN `Motion` loads back as a NaN
        // velocity, while `seat`/`bounds_at`/`take_movement`
        // already recover those same fields to neutral.
        let doubles = |tag: &Tag, key: &str| -> Vec<f64> {
            let Some(Tag::List(items)) = tag.get(key) else {
                panic!("{key} is a list, got {:?}", tag.get(key));
            };
            items
                .iter()
                .map(|item| match item {
                    Tag::Double(bits) => f64::from_bits(*bits),
                    other => panic!("{key} entry is a double, got {other:?}"),
                })
                .collect()
        };
        let mut boat = Boat::new(
            7,
            Arc::from("oak"),
            Vec3::new(f64::NAN, 64.0, f64::INFINITY),
            f32::NAN,
        );
        boat.velocity = Vec3::new(0.25, f64::NEG_INFINITY, f64::NAN);
        boat.pitch = f32::INFINITY;
        boat.fall_distance = f64::NAN;
        let tag = boat.to_nbt([0; 4], None);
        assert_eq!(doubles(&tag, "Pos"), vec![0.0, 64.0, 0.0]);
        assert_eq!(doubles(&tag, "Motion"), vec![0.25, 0.0, 0.0]);
        let Some(Tag::List(rotation)) = tag.get("Rotation") else {
            panic!("Rotation is a list, got {:?}", tag.get("Rotation"));
        };
        let rotation: Vec<f32> = rotation
            .iter()
            .map(|item| match item {
                Tag::Float(bits) => f32::from_bits(*bits),
                other => panic!("Rotation entry is a float, got {other:?}"),
            })
            .collect();
        assert_eq!(rotation, vec![0.0, 0.0]);
        assert_eq!(
            tag.get("fall_distance"),
            Some(&Tag::Double(0.0f64.to_bits()))
        );
        // Ordinary finite state is saved exactly as before.
        let mut boat = Boat::new(
            7, Arc::from("oak"), Vec3::new(1.5, 64.0, -2.5), 90.0);
        boat.velocity = Vec3::new(0.25, -0.5, 0.125);
        boat.pitch = -12.5;
        boat.fall_distance = 3.25;
        let tag = boat.to_nbt([0; 4], None);
        assert_eq!(doubles(&tag, "Pos"), vec![1.5, 64.0, -2.5]);
        assert_eq!(doubles(&tag, "Motion"), vec![0.25, -0.5, 0.125]);
        assert_eq!(
            tag.get("fall_distance"),
            Some(&Tag::Double(3.25f64.to_bits()))
        );
        // A negative fall distance is corrupt (it only
        // accumulates upward from 0 while falling) and
        // recovers to 0 on save instead of loading back
        // as fall-damage credit offsetting the next
        // fall; the positive value above is unchanged.
        boat.fall_distance = -3.25;
        let tag = boat.to_nbt([0; 4], None);
        assert_eq!(
            tag.get("fall_distance"),
            Some(&Tag::Double(0.0f64.to_bits()))
        );
        // `Fire` saturates to the short range on save: a
        // boat burning past `i16::MAX` ticks used to wrap to
        // a negative value and load back as a fire cooldown
        // instead of still burning (and the mirror image
        // for a long cooldown).
        boat.fire_ticks = 40_000;
        let tag = boat.to_nbt([0; 4], None);
        assert_eq!(tag.get("Fire"), Some(&Tag::Short(i16::MAX)));
        boat.fire_ticks = -40_000;
        let tag = boat.to_nbt([0; 4], None);
        assert_eq!(tag.get("Fire"), Some(&Tag::Short(i16::MIN)));
        // A legacy loaded compound still carries the old
        // `Type` wood key (the datafix boat split rewrites
        // the id to the per-wood form but leaves `Type`
        // behind): the fresh save must not carry it on,
        // since the wood now lives in the id alone, while
        // unowned raw keys survive the overlay.
        let raw = Tag::compound([
            ("Type", Tag::String("spruce".into())),
            ("CustomData", Tag::Int(7)),
        ]);
        let tag = boat.to_nbt([0; 4], Some(&raw));
        assert_eq!(tag.get("Type"), None, "saved tag {tag:?}");
        assert_eq!(
            tag.get("id"),
            Some(&Tag::String("minecraft:oak_boat".into()))
        );
        assert_eq!(tag.get("CustomData"), Some(&Tag::Int(7)));
        // Same for a chest raft, whose legacy form was a
        // `chest_boat` with `Type: bamboo`.
        let boat = Boat::new(
            7, Arc::from("bamboo"), Vec3::ZERO, 0.0).with_chest();
        let raw = Tag::compound([
            ("Type", Tag::String("bamboo".into())),
        ]);
        let tag = boat.to_nbt([0; 4], Some(&raw));
        assert_eq!(tag.get("Type"), None, "saved tag {tag:?}");
        assert_eq!(
            tag.get("id"),
            Some(&Tag::String("minecraft:bamboo_chest_raft".into()))
        );
    }
}

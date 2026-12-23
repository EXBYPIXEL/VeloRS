//! Primed TNT (`PrimedTnt`): 80-tick fuse, gravity and drag, and the move and
//! effect rules of one tick. The `Game` side (priming, explosion, rendering)
//! stays in `horizon-client`.
//!
//! Bedrock status (partial, not a fully-live claim): the Bedrock
//! server does not construct this entity body, because
//! `PrimedTnt::tick` needs the Java-shaped horizon-client
//! world/collision/assets/fluid surface, which the Bedrock
//! server does not have. That entity body (`tick`/`tick_among`
//! and its helpers, the struct fields, `block_state_nbt`, `clamp_power`,
//! `bounds`, `EYE_HEIGHT`, and the Joined/EntityRules/attachment
//! impls) is therefore honestly demoted `#[cfg(test)]` below:
//! zero production callers in the tree, test-only until a real
//! Bedrock path can drive it. What IS production-wired as the
//! single owner is the pure tick decision core the Bedrock
//! adapter (`entities::tick_primed_tnt`) now drives every tick:
//! [`PrimedTnt::tick_velocity`] (gravity / water sink+drag),
//! [`PrimedTnt::after_move_velocity`] (air drag, ground
//! friction/bounce, wall-hit zeroing), [`PrimedTnt::next_fuse`],
//! [`PrimedTnt::metadata_due`], and the render rule the
//! metadata encoder drives ([`PrimedTnt::anim_scale`] as SCALE
//! key 38; [`PrimedTnt::flash_on`] is the matching
//! IGNITED/FUSE_LENGTH phase rule but has no production caller
//! yet -- only downstream tests -- so it stays `pub` for them),
//! plus the fuse/power/prime rules:
//! [`PrimedTnt::DEFAULT_FUSE`] (Mob::new, server prime,
//! items::tnt_prime, animations duration, metadata clamp),
//! [`PrimedTnt::DEFAULT_POWER`] (explosion event),
//! [`PrimedTnt::clamp_fuse`] (`prime_tnt_entity`,
//! spawn_mob size-as-fuse), [`PrimedTnt::chain_fuse_from_roll`]
//! (explosion chain-prime, items::tnt_prime), [`PrimedTnt::prime_velocity`]
//! (prime + chain-prime hop), and [`PrimedTnt::SIZE`]
//! (size metadata, collision move). The local parallel tick logic and duplicates
//! (`TNT_FUSE_TICKS`/`TNT_POWER`/`TNT_CHAIN_FUSE_MIN`/`MAX` in
//! entities/items/animations, `tnt_prime_velocity`, `tnt_chain_fuse`,
//! `primed_tnt_velocity`, and the fuse/gravity/water/drag/metadata
//! literals and bounds formula in `tick_primed_tnt`) are deleted;
//! the adapter only supplies the centre-block water lookup, the
//! collision move, and Bedrock event construction. Still not
//! completely fully live: the entity struct state itself has no
//! Bedrock owner (the actor is a local `Mob`), and explosion
//! execution remains local Bedrock code. Not phone-proven.
//!
//! API surface: only the production-wired items above stay
//! `pub` for production. Three more stay `pub` with NO
//! production output effect, grep-verified: `flash_on` and
//! [`PrimedTnt::bounds_at`] are called only from downstream
//! tests (the entities `tnt_bounds`/`tnt_fuse_ticks`/`tnt_power`
//! trait methods and flash asserts, the animations flash
//! test), and [`PrimedTnt::CHAIN_FUSE_MIN`]/
//! [`PrimedTnt::CHAIN_FUSE_MAX`] only feed the unread
//! `animations::duration::TNT_CHAIN_FUSE_MIN`/`MAX`
//! re-exports. They cannot be demoted to `#[cfg(test)]` or
//! `pub(crate)` from this file alone: those downstream
//! cross-crate tests and re-exports compile this crate
//! without `cfg(test)`, so demotion would break them.
//! Exact blocker: the integrator must first delete or
//! repoint those downstream test/re-export callers. Every
//! other constant, helper, field, and the `#[cfg(test)]`
//! entity body are private (zero external callers), and
//! `#[non_exhaustive]` stops downstream code fabricating
//! the fieldless production struct as an empty entity.
#[cfg(test)]
use horizon_client::entity_rules::EntityRules;
#[cfg(test)]
use horizon_client::mobs::Who;
#[cfg(test)]
use horizon_client::{Result, collisions::SceneCollisions};
use horizon_core::geometry::{Aabb, Vec3};
#[cfg(test)]
use horizon_core::position::BlockPos;

#[derive(Clone, Debug)]
#[cfg_attr(test, allow(dead_code))]
#[non_exhaustive]
pub struct PrimedTnt {
    /// Entity-owned registration metadata; content clones are detached.
    #[cfg(test)]
    attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    /// `Entity.yRot` and `xRot` (`/tp`, `/data get ... Rotation`).
    #[cfg(test)]
    rotation: [f32; 2],
    /// When it joined its list (`horizon_client::join_seq`); set by the list.
    #[cfg(test)]
    join: horizon_client::join_seq::JoinSeq,
    /// The entity id a server tracks it by (0 until it is tracked).
    #[cfg(test)]
    id: u32,
    #[cfg(test)]
    position: Vec3,
    #[cfg(test)]
    previous: Vec3,
    #[cfg(test)]
    velocity: Vec3,
    /// Ticks lived, independent of the initial or synchronized fuse.
    #[cfg(test)]
    ticks: u32,
    #[cfg(test)]
    fuse: i32,
    #[cfg(test)]
    on_ground: bool,
    /// `Entity.fallDistance` (`fall_distance` in its save).
    #[cfg(test)]
    fall_distance: f64,
    /// `Entity.stuckSpeedMultiplier`: set by powder snow or a cobweb it is
    /// in, it scales the next move, which then starts from rest.
    #[cfg(test)]
    stuck: Vec3,
    /// `Entity.wasTouchingWater`, from its last immersion update.
    #[cfg(test)]
    in_water: bool,
    /// `Entity.doWaterSplashEffect` fired on this tick's fluid step
    /// (water entry after the first tick); the Bedrock adapter emits
    /// the splash particle/sound from this verdict. False when no
    /// fluid step ran this tick (spent fuse), never a stale verdict
    /// carried over from the previous tick.
    #[cfg(test)]
    water_splash: bool,
    #[cfg(test)]
    owner: Option<Who>,
    #[cfg(test)]
    guest: Option<u32>,
    /// `Entity.noGravity` (`NoGravity` in its save).
    #[cfg(test)]
    no_gravity: bool,
    /// `PrimedTnt.explosionPower`: 4 by default, saved as `explosion_power`
    /// and clamped to 0..128 when read back.
    #[cfg(test)]
    power: f32,
    /// `PrimedTnt.teleport`: set on the recreated entity, never saved to NBT.
    #[cfg(test)]
    used_portal: bool,
    /// PrimedTnt.DATA_BLOCK_STATE_ID; None is the default TNT state.
    #[cfg(test)]
    block_state: Option<horizon_world::registry::BlockStateId>,
}
impl PrimedTnt {
    /// The live state encoded for each existing save view.
    /// Zero production callers (no Bedrock save path reads it);
    /// test-only until the entity body is wired.
    #[cfg(test)]
    #[allow(dead_code)]
    fn block_state_nbt(
        &self,
        registry: &horizon_world::registry::BlockRegistry,
    ) -> horizon_core::nbt::Tag {
        self.block_state.map_or_else(
            || horizon_core::nbt::Tag::String("minecraft:tnt".into()),
            |state| horizon_client::entity_nbt::state_to_nbt(registry, state),
        )
    }

    /// `EntityTypes.TNT`'s `sized(0.98F, 0.98F)`, widened from the float.
    pub const SIZE: f64 = 0.98_f32 as f64;
    /// `PrimedTnt`'s default fuse: 80 ticks (Bedrock agrees).
    pub const DEFAULT_FUSE: i32 = 80;
    /// `PrimedTnt.explosionPower`'s default (Bedrock agrees).
    pub const DEFAULT_POWER: f32 = 4.0;
    /// `PrimedTnt.getDefaultGravity` (Bedrock agrees).
    const GRAVITY: f64 = 0.04;
    /// Ground friction in `PrimedTnt.tick`: horizontal velocity is
    /// scaled by this once it is on the ground (Bedrock agrees).
    const GROUND_FRICTION: f64 = 0.7;
    /// Ground bounce in `PrimedTnt.tick`: vertical velocity is
    /// scaled by this once it is on the ground (Bedrock agrees).
    const GROUND_BOUNCE: f64 = -0.5;
    /// Bedrock settle threshold: a ground bounce weaker than this
    /// is zeroed instead of micro-bouncing forever (the local
    /// `entities::tick_primed_tnt` rule, now owned here).
    const GROUND_SETTLE_VY: f64 = 0.01;
    /// One on-ground tick's velocity: horizontal friction, the
    /// vertical bounce, and the settle threshold above. Wired
    /// (via `ground_motion_healed`) in `entities::tick_primed_tnt`
    /// in place of the local literals.
    /// Only a downward velocity bounces: an upward one is already
    /// leaving the ground (the prime hop, or a slime restitution
    /// the entity tick applied before this), and scaling it by
    /// `GROUND_BOUNCE` reversed it straight back into the floor,
    /// cancelling the hop / slime bounce. It keeps its velocity
    /// instead, still subject to the settle threshold below.
    /// A corrupt axis rests first, like every other velocity
    /// transform here: the demoted entity tick feeds this a
    /// velocity mutated after its tick-start heal
    /// (restitution, block-speed factor, block effects), and
    /// unhealed it frictioned/bounced the corruption into
    /// the stored velocity and the fluid step after it --
    /// NaN stayed NaN, a `-inf` fall bounced to `+inf`, and
    /// a `1e308` axis frictioned to a still-astronomical
    /// `7e307` instead of resting.
    fn ground_motion(velocity: Vec3) -> Vec3 {
        Self::ground_motion_healed(Self::finite_velocity(velocity))
    }
    /// [`Self::ground_motion`] for a velocity the caller
    /// already healed with `finite_velocity` and only shrank
    /// since (wall/ceiling zeroing, air drag): re-healing
    /// there was three redundant abs/cap compares per
    /// grounded tick, bit-exact to skip -- a healed axis is
    /// finite and within the cap, and zeroing it or scaling
    /// by `AIR_DRAG` (< 1) cannot push it back out.
    /// `after_move_velocity` is that caller; the entity tick
    /// keeps the healing wrapper above.
    fn ground_motion_healed(velocity: Vec3) -> Vec3 {
        let vy = if velocity.y < 0.0 {
            velocity.y * Self::GROUND_BOUNCE
        } else {
            velocity.y
        };
        Vec3::new(
            velocity.x * Self::GROUND_FRICTION,
            if vy.abs() < Self::GROUND_SETTLE_VY {
                0.0
            } else {
                vy
            },
            velocity.z * Self::GROUND_FRICTION,
        )
    }
    /// Air drag in `PrimedTnt.tick` (`Entity.scale(getAirDrag())`,
    /// 0.98F widened before it scales motion; Bedrock agrees).
    const AIR_DRAG: f64 = 0.98_f32 as f64;
    /// Bedrock water handling in the primed-TNT tick: buoyant
    /// sink per tick, its terminal sink, and water drag
    /// (horizontal, and vertical while rising). Java pushes by
    /// fluid instead; the Bedrock adapter has no fluid-push
    /// surface, so these harmonized values are owned here
    /// rather than as literals in the adapter.
    const WATER_SINK: f64 = 0.01;
    const WATER_TERMINAL_SINK: f64 = -0.1;
    const WATER_DRAG: f64 = 0.8;
    /// Metadata resync cadence while burning: every tick in the
    /// last `METADATA_FAST_FUSE` fuse ticks (fast flash + scale
    /// pulsation), every `METADATA_PERIOD` ticks before that.
    const METADATA_FAST_FUSE: i32 = 20;
    const METADATA_PERIOD: i32 = 5;
    /// Fuse after one tick: counts down to 0, where the actor
    /// explodes that same tick. A non-positive fuse (defensive:
    /// a 0-fuse actor still explodes once) also lands on 0.
    #[inline]
    pub fn next_fuse(fuse: i32) -> i32 {
        if fuse <= 0 { 0 } else { fuse - 1 }
    }
    /// Whether this tick runs the immersion/fluid update,
    /// given the fuse *before* this tick's decrement.
    /// Vanilla `PrimedTnt.tick` branches on the
    /// post-decrement test `fuse-- <= 0`: the else branch
    /// (immersion update) runs whenever the pre-decrement
    /// fuse is positive, including the tick that takes the
    /// fuse 1 -> 0, whose fluid push still shapes the final
    /// tick's move and explosion centre. Gating on the
    /// post-decrement fuse instead skipped that last update.
    /// Only the demoted entity tick reads it; test-only.
    #[cfg(test)]
    fn fluid_update_due(fuse_before: i32) -> bool {
        fuse_before > 0
    }
    /// Whether this tick resyncs fuse/scale/ignited metadata to
    /// clients (see `METADATA_FAST_FUSE`/`METADATA_PERIOD`).
    /// The slow cadence is phase-aligned with [`Self::flash_on`]:
    /// the flash phase flips when the fuse crosses into
    /// `fuse % 5 == 4` (79, 74, 69, ...), so the resync is due
    /// on that same tick, not at `fuse % 5 == 0` (75, 70, ...),
    /// which is the last tick of the phase the client was
    /// already showing -- a client deriving its flash from the
    /// last FUSE_LENGTH it received would then hold the stale
    /// phase for the first four ticks of every new phase and
    /// only catch up as the next flip arrived. A spent fuse
    /// (`<= 0`) is never due: the actor explodes and is removed
    /// that tick, so a resync would be spurious (the old
    /// `fuse <= METADATA_FAST_FUSE` arm alone made every
    /// spent/negative fuse due).
    #[inline]
    pub fn metadata_due(fuse: i32) -> bool {
        fuse > 0
            && (fuse <= Self::METADATA_FAST_FUSE
                || fuse % Self::METADATA_PERIOD
                    == Self::METADATA_PERIOD - 1)
    }
    /// Fuse ticks over which the render scale pulsates before
    /// detonation (vanilla `TntRenderer`: the last 10 ticks).
    const SCALE_PULSE_FUSE: i32 = 10;
    /// [`Self::anim_scale`]'s quartic for every fuse inside
    /// the pulse window, evaluated at compile time: the
    /// window is only `SCALE_PULSE_FUSE` values wide, so the
    /// per-tick metadata path is a table load instead of an
    /// f64 division plus the quartic multiplications. The
    /// entries are the formula's own results, bit for bit
    /// (pinned by the anim-scale test), not rounded literals.
    const SCALE_TABLE: [f64; 10] = {
        let mut table = [0.0; 10];
        let mut fuse = 0;
        while fuse < Self::SCALE_PULSE_FUSE {
            let g = 1.0 - fuse as f64 / Self::SCALE_PULSE_FUSE as f64;
            let g2 = g * g;
            table[fuse as usize] = 1.0 + g2 * g2 * 0.3;
            fuse += 1;
        }
        table
    };
    /// Render scale at `fuse` ticks remaining (vanilla
    /// `TntRenderer`): 1.0 until the last
    /// `SCALE_PULSE_FUSE` ticks, then
    /// `1 + (1 - fuse / 10)^4 * 0.3`, reaching 1.3 on the final
    /// tick. Bedrock harmonization: sent as SCALE metadata
    /// (key 38) by the entities metadata encoder; the collision
    /// box ([`Self::bounds_at`]) never grows. Single owner: the
    /// local `entities::tnt_anim_scale` (same quartic) and
    /// `animations::tnt_anim_scale` (a divergent linear curve)
    /// duplicates are deleted.
    #[inline]
    pub fn anim_scale(fuse: i32) -> f64 {
        if fuse >= Self::SCALE_PULSE_FUSE {
            return 1.0;
        }
        // The early return bounds `fuse < SCALE_PULSE_FUSE`
        // and `max(0)` bounds it below, so the index lies
        // in the table and a spent/negative fuse holds the
        // final 1.3 entry instead of overshooting past it.
        Self::SCALE_TABLE[fuse.max(0) as usize]
    }
    /// White-flash phase at `fuse` ticks remaining (vanilla
    /// `TntRenderer` overlay: on for 5 ticks, off for 5, driven
    /// by the fuse countdown; no flash once the fuse is spent).
    /// Bedrock harmonization: the client derives the flash from
    /// the IGNITED flag + FUSE_LENGTH metadata the encoder sends
    /// for a burning actor, so this is the shared phase rule
    /// those values must stay in step with. Single owner: the
    /// local `entities::tnt_flash_on` (same rule) and
    /// `animations::tnt_flash_white` (a divergent accelerating
    /// period) duplicates are deleted.
    #[inline]
    pub fn flash_on(fuse: i32) -> bool {
        // One remainder instead of a division plus a
        // remainder: for a positive fuse the 5-on/5-off
        // phase is exactly `fuse % 10 < 5` (fuse 1..=4,
        // 10..=14, ... on; 5..=9, 15..=19, ... off), and
        // the `fuse > 0` guard keeps spent/negative fuses
        // out of the modulo, where the equivalence would
        // not hold. Pinned exhaustively against the old
        // `(fuse / 5) % 2 == 0` formula in the tests.
        fuse > 0 && fuse % 10 < 5
    }
    /// Largest plausible prime angle: vanilla draws one
    /// random turn, and even an accumulated rotation stays
    /// orders of magnitude below this (~160k turns, where
    /// the f64 ulp is still ~1e-10 rad, so the direction
    /// is exact and `sin_cos` stays on its fast argument
    /// reduction). A finite-but-astronomical angle (e.g.
    /// 1e308) is corrupt state like an astronomical
    /// velocity/position axis: its ulp dwarfs a whole turn,
    /// so the nudge direction it encodes is meaningless,
    /// and `sin_cos` drops into slow multi-precision
    /// argument reduction for every chain-primed TNT that
    /// carries it. It recovers to 0, like a non-finite
    /// angle, instead of poisoning the hop direction.
    const MAX_PLAUSIBLE_ANGLE: f64 = 1.0e6;
    fn plausible_angle_or_zero(angle_rad: f64) -> f64 {
        // No separate `is_finite` check: `abs(NaN) <= cap`
        // is false and `abs(+-inf)` exceeds any finite cap,
        // so the cap comparison alone rejects the whole
        // corrupt class -- and stays branchless, where the
        // exponent test in `is_finite` added a branch to
        // every chain-primed TNT. Same pattern in
        // `finite_velocity`/`finite_position` below.
        if angle_rad.abs() <= Self::MAX_PLAUSIBLE_ANGLE {
            angle_rad
        } else {
            0.0
        }
    }
    /// Largest plausible per-tick velocity component. Even a
    /// TNT cannon stays orders of magnitude below this; a
    /// finite-but-astronomical stored axis (e.g. 1e308) is
    /// corrupt state, and letting it through would overflow
    /// the actor position to inf in a single collision move
    /// exactly like a non-finite axis, so it recovers to rest
    /// the same way.
    const MAX_PLAUSIBLE_VELOCITY: f64 = 1.0e6;
    fn finite_velocity(velocity: Vec3) -> Vec3 {
        let axis = |value: f64| {
            // Cap comparison alone (see
            // `plausible_angle_or_zero`): NaN/inf axes rest.
            if value.abs() <= Self::MAX_PLAUSIBLE_VELOCITY {
                value
            } else {
                0.0
            }
        };
        Vec3::new(axis(velocity.x), axis(velocity.y), axis(velocity.z))
    }
    /// Velocity the collision move is made with this tick:
    /// gravity in air (clamped at the adapter's terminal
    /// velocity), buoyant sink and drag in water. Water drag
    /// also opposes a rising TNT: without it an upward launch
    /// in water decayed only by the sink (0.01/tick, a quarter
    /// of air gravity), so it rose far longer submerged than
    /// in air. A fast plunge is drag-damped the same way: the
    /// excess over the terminal sink decays by `WATER_DRAG`
    /// per tick, so a TNT falling at air terminal velocity
    /// carries its momentum into the water and slows over
    /// several ticks instead of braking to the terminal sink
    /// in a single tick at the surface (vanilla momentum).
    /// Wired in `entities::tick_primed_tnt`.
    #[inline]
    pub fn tick_velocity(
        velocity: Vec3,
        in_water: bool,
        terminal_velocity: f64,
    ) -> Vec3 {
        let velocity = Self::finite_velocity(velocity);
        if in_water {
            let vy = if velocity.y > 0.0 {
                velocity.y * Self::WATER_DRAG - Self::WATER_SINK
            } else if velocity.y < Self::WATER_TERMINAL_SINK {
                Self::WATER_TERMINAL_SINK
                    + (velocity.y - Self::WATER_TERMINAL_SINK)
                        * Self::WATER_DRAG
            } else {
                (velocity.y - Self::WATER_SINK)
                    .max(Self::WATER_TERMINAL_SINK)
            };
            Vec3::new(
                velocity.x * Self::WATER_DRAG,
                vy,
                velocity.z * Self::WATER_DRAG,
            )
        } else {
            // A corrupt terminal bound must not break the fall
            // clamp: +inf would pin vy to +inf through `.max`,
            // and a finite zero/positive bound is just as
            // corrupt -- `(vy - GRAVITY).max(0.0)` would forbid
            // falling at all and a positive bound would launch
            // the TNT upward every tick. A bound slower than
            // one gravity tick (e.g. -0.001) is the same corrupt
            // class: from rest it forbids falling at even one
            // gravity increment (the TNT would hang in mid-air
            // for its whole fuse), and a fast plunge brakes to
            // near-hover in a single tick. Only a bound at or
            // past one gravity tick is a fall clamp; anything
            // else falls back to no clamp beyond gravity
            // itself. That fallback floor is
            // `-MAX_PLAUSIBLE_VELOCITY`, and a bound past it
            // (valid by the `<=` test but astronomical, e.g.
            // -1e308) is raised to it: gravity alone from an
            // at-cap fall would otherwise emit
            // `-MAX_PLAUSIBLE_VELOCITY - GRAVITY`, past the
            // cap `finite_velocity` enforces, so
            // `after_move_velocity` would rest that same
            // pre-move velocity to 0 and the TNT would stop
            // dead in mid-air. The cap floor keeps this
            // tick's output inside the invariant the
            // after-move core accepts; a real terminal bound
            // is far above it and unchanged. No separate
            // `is_finite` check: NaN and +inf fail the `<=`
            // test and take the fallback, while -inf passes
            // it and the `.max` below raises it to the same
            // fallback floor. The check lives in this
            // branch only: the water model above never reads
            // the bound, so a submerged TNT does not pay the
            // compare per tick for a value it discards.
            let terminal_velocity =
                if terminal_velocity <= -Self::GRAVITY {
                    terminal_velocity
                        .max(-Self::MAX_PLAUSIBLE_VELOCITY)
                } else {
                    -Self::MAX_PLAUSIBLE_VELOCITY
                };
            Vec3::new(
                velocity.x,
                (velocity.y - Self::GRAVITY).max(terminal_velocity),
                velocity.z,
            )
        }
    }
    /// Velocity carried into the next tick after the collision
    /// move, in `PrimedTnt.tick` order: wall hits zero their
    /// axis, a ceiling hit zeroes an upward vertical velocity
    /// (vanilla `Entity.restituteMovementAfterCollisions`: any
    /// vertical collision that is not a ground bounce zeroes Y,
    /// so a TNT launched into a ceiling falls back instead of
    /// pushing into it tick after tick) -- including when the
    /// same move also hit the ground (squeezed between floor
    /// and ceiling), where `ground_motion`'s upward-preserve
    /// would otherwise keep the launch velocity pressing into
    /// the ceiling; a downward velocity is not the ceiling's
    /// to cancel, so it keeps falling. Air drag scales motion (not
    /// in water), then an on-ground tick applies
    /// `ground_motion_healed` (the input was healed above,
    /// so the ground core does not heal it again). In water
    /// the floor bounce is damped
    /// to rest instead: the water model above caps sinking at
    /// `WATER_TERMINAL_SINK`, so an undamped `-0.5` bounce off
    /// a pool floor would launch a fast plunge (air terminal
    /// velocity carried into shallow water) straight back out
    /// of the water; a submerged TNT rests on the floor with
    /// only the horizontal ground friction. That rest is
    /// unconditional -- `ground_motion` on a downward velocity
    /// bounces it upward (or settles it to 0) and on an upward
    /// one preserves it (or settles it to 0), so the water
    /// zeroing after it always landed on exactly 0 -- hence
    /// the water-floor arm below writes the 0 directly and
    /// skips `ground_motion`'s vertical multiply/abs/settle
    /// work whose result was always discarded. Takes the pre-move
    /// velocity, which is what the Bedrock collision move
    /// reports hits against. Wired in `entities::tick_primed_tnt`.
    #[inline]
    pub fn after_move_velocity(
        velocity: Vec3,
        hit_down: bool,
        hit_up: bool,
        hit_x: bool,
        hit_z: bool,
        in_water: bool,
    ) -> Vec3 {
        let mut v = Self::finite_velocity(velocity);
        if hit_x {
            v.x = 0.0;
        }
        if hit_z {
            v.z = 0.0;
        }
        if hit_up && v.y > 0.0 {
            v.y = 0.0;
        }
        if !in_water {
            v = Vec3::new(
                v.x * Self::AIR_DRAG,
                v.y * Self::AIR_DRAG,
                v.z * Self::AIR_DRAG,
            );
        }
        if hit_down {
            v = if in_water {
                // Submerged floor rest (see above): the
                // vertical result is always exactly 0, so
                // only the horizontal ground friction runs.
                Vec3::new(
                    v.x * Self::GROUND_FRICTION,
                    0.0,
                    v.z * Self::GROUND_FRICTION,
                )
            } else {
                Self::ground_motion_healed(v)
            };
        }
        v
    }
    /// `EntityTypes.TNT`'s `eyeHeight(0.15F)`, widened from the float.
    /// Only the demoted entity tick reads it; test-only.
    #[cfg(test)]
    const EYE_HEIGHT: f64 = 0.15_f32 as f64;
    /// Chain-primed fuse bounds: TNT caught by another explosion is
    /// re-primed with `random.nextInt(fuse / 4) + fuse / 8` of the
    /// default fuse, i.e. 10..=29 ticks (Bedrock agrees).
    pub const CHAIN_FUSE_MIN: i32 = Self::DEFAULT_FUSE / 8;
    pub const CHAIN_FUSE_MAX: i32 =
        Self::DEFAULT_FUSE / 8 + Self::DEFAULT_FUSE / 4 - 1;
    /// `PrimedTnt.explosionPower` read back from a save is clamped
    /// to `0..=MAX_POWER`. Save-readback only (no Bedrock save
    /// path reads explosion power); test-only.
    #[cfg(test)]
    const MAX_POWER: f32 = 128.0;
    /// The chain-primed fuse for a uniform roll in
    /// `0..DEFAULT_FUSE / 4` (`random.nextInt(fuse / 4) + fuse / 8`);
    /// out-of-range rolls wrap into the range instead of escaping it.
    #[inline]
    pub fn chain_fuse_from_roll(roll: u32) -> i32 {
        Self::CHAIN_FUSE_MIN
            + (roll % (Self::DEFAULT_FUSE / 4) as u32) as i32
    }
    /// A fuse accepted at priming/spawn: at least one tick (a
    /// 0-fuse actor still explodes once) and never past the default.
    #[inline]
    pub fn clamp_fuse(fuse: i32) -> i32 {
        fuse.clamp(1, Self::DEFAULT_FUSE)
    }
    /// `explosionPower` as read back from a save (`0..=128`).
    /// Zero production callers; test-only (see `MAX_POWER`).
    #[cfg(test)]
    fn clamp_power(power: f32) -> f32 {
        // A corrupt non-finite saved power recovers to the
        // default: NaN would survive `clamp` unchanged and
        // poison the explosion, +inf would clamp up to the
        // maximum 128-power blast.
        if power.is_finite() {
            power.clamp(0.0, Self::MAX_POWER)
        } else {
            Self::DEFAULT_POWER
        }
    }
    /// Initial hop when a TNT block primes (vanilla `TntBlock`):
    /// a small random horizontal nudge at `angle_rad`, `vy = 0.2`,
    /// so it pops up and settles instead of sitting perfectly
    /// still in the cell it occupied as a block (Bedrock agrees).
    #[inline]
    pub fn prime_velocity(angle_rad: f64) -> Vec3 {
        let angle_rad = Self::plausible_angle_or_zero(angle_rad);
        // One `sin_cos` instead of separate `sin`/`cos`
        // calls: chain-priming runs this per TNT caught by
        // an explosion, and the pair shares one argument
        // reduction.
        let (sin, cos) = angle_rad.sin_cos();
        Vec3::new(-sin * 0.02, 0.2, -cos * 0.02)
    }
    /// A feet position with each corrupt axis recovered to
    /// 0, like a corrupt velocity axis: a non-finite axis
    /// would yield a NaN box (every collision comparison
    /// against it is false, so the TNT would fall through
    /// the world and poison any Aabb union/intersection it
    /// joins), and a finite-but-astronomical axis is corrupt
    /// the same way (at 1e308 the f64 ulp dwarfs SIZE, so
    /// `position +- SIZE / 2` rounds back to the position
    /// and the box collapses to a degenerate point that
    /// collides with nothing). No vanilla TNT exists past
    /// the world border (~3e7), so an axis beyond it
    /// recovers to 0 too; a border coordinate itself is
    /// kept.
    fn finite_position(position: Vec3) -> Vec3 {
        let axis = |value: f64| {
            // Cap comparison alone (see
            // `plausible_angle_or_zero`): NaN/inf axes rest.
            if value.abs() <= 3.0e7 {
                value
            } else {
                0.0
            }
        };
        Vec3::new(
            axis(position.x),
            axis(position.y),
            axis(position.z),
        )
    }
    /// The entity box at feet `position`, for callers that hold a
    /// position but no `PrimedTnt` (the Bedrock adapter's bounds).
    #[inline]
    pub fn bounds_at(position: Vec3) -> Aabb {
        let position = Self::finite_position(position);
        let h = Self::SIZE / 2.0;
        Aabb::new(
            Vec3::new(position.x - h, position.y, position.z - h),
            Vec3::new(position.x + h, position.y + Self::SIZE, position.z + h),
        )
    }
    /// Zero production callers (the adapter uses `bounds_at`);
    /// test-only until the entity body is wired.
    #[cfg(test)]
    fn bounds(&self) -> Aabb {
        Self::bounds_at(self.position)
    }
    /// A stored fall distance recovered like a corrupt
    /// position/velocity axis: vanilla `fallDistance` only
    /// ever accumulates downward steps from 0 and resets on
    /// landing, so a non-finite, negative, or astronomical
    /// value is corrupt state. Left raw, `+inf` lands as
    /// `Some(inf)` for the caller's fallOn/HIT_GROUND and
    /// makes powder snow solid forever, NaN silently
    /// swallows every later fall (it never compares `> 0`
    /// until a landing resets it), and a negative value
    /// offsets real falls so a landing after one reports
    /// no fall at all. The cap reuses the plausible
    /// per-tick displacement bound: the steps that
    /// accumulate a fall are capped there too. Only the
    /// demoted entity body reads it; test-only.
    #[cfg(test)]
    fn finite_fall_distance(value: f64) -> f64 {
        // No separate `is_finite` check: NaN is in no range
        // and the infinities lie outside this one, so the
        // range test alone rejects the whole corrupt class.
        if (0.0..=Self::MAX_PLAUSIBLE_VELOCITY).contains(&value) {
            value
        } else {
            0.0
        }
    }
    /// Largest component any vanilla stuck setter writes:
    /// powder snow's vertical 1.5 (cobweb peaks at 0.25).
    /// Only the demoted entity body reads it; test-only.
    #[cfg(test)]
    const MAX_STUCK_MULTIPLIER: f64 = 1.5;
    /// `Entity.move`: a pending stuck multiplier is used up by the next move,
    /// which starts from rest. Returns it, for a move that scales its step by it.
    #[cfg(test)]
    fn take_stuck(&mut self) -> Option<Vec3> {
        // A corrupt multiplier must be discarded, not
        // applied, and must not zero the velocity -- no real
        // stuck move happened. Non-finite components would
        // poison the position with NaN (their length_squared
        // is NaN, which fails the `<=` test below), but they
        // are not the only corrupt class: the only vanilla
        // setters are cobweb (0.25, 0.05, 0.25) and powder
        // snow (0.9, 1.5, 0.9), so every real component lies
        // in `0.0..=MAX_STUCK_MULTIPLIER`. A negative
        // component would reverse that axis of the move, and
        // one past the powder-snow maximum would amplify the
        // move instead of sticking it -- `stuck_scaled`'s
        // plausible-displacement cap cannot see either when
        // the product itself stays plausible (a wanted 0.01
        // under a multiplier of 100, or -0.25, moves a
        // plausible-looking 1.0, or backwards). The range
        // test subsumes the non-finite guard: NaN is in no
        // range and the infinities lie outside this one.
        let plausible = |value: f64| {
            (0.0..=Self::MAX_STUCK_MULTIPLIER).contains(&value)
        };
        if !plausible(self.stuck.x)
            || !plausible(self.stuck.y)
            || !plausible(self.stuck.z)
        {
            self.stuck = Vec3::ZERO;
            return None;
        }
        if self.stuck.length_squared() <= 1.0e-7 {
            return None;
        }
        self.velocity = Vec3::ZERO;
        Some(std::mem::replace(&mut self.stuck, Vec3::ZERO))
    }
    /// The stuck-scaled move: `wanted` scaled by a multiplier
    /// [`Self::take_stuck`] accepted. A huge finite multiplier
    /// (corrupt state `take_stuck`'s range guard now rejects
    /// up front, e.g. 1e308; this stays as the second line)
    /// overflows a scaled component to infinity, which would
    /// poison the position through the
    /// collision move; that component falls back to its
    /// unscaled value instead, as `boats::take_movement` and
    /// `fireworks::stuck_move` already do. Real cobweb /
    /// powder-snow multipliers scale exactly. A corrupt
    /// non-finite `wanted` component has no finite unscaled
    /// value to fall back to, so it rests instead of
    /// returning the same NaN/inf the guard exists to keep
    /// out of the position. A scaled component that stays
    /// finite but astronomical (multiplier 1e300 on a wanted
    /// 10 gives a finite 1e301) is the same corrupt state
    /// one step short of overflow: it bypasses the
    /// `MAX_PLAUSIBLE_VELOCITY` cap `finite_velocity` puts
    /// on every other per-tick displacement and would move
    /// the TNT that far in one collision move, so it falls
    /// back the same way, and an unscaled fallback past the
    /// cap rests instead of returning the astronomical
    /// `wanted` itself. The displacement cap alone still
    /// cannot see a reversing or amplifying multiplier
    /// whose product stays plausible (a wanted 0.01 under
    /// a multiplier of 100, or -0.25, moves a
    /// plausible-looking 1.0, or backwards), so the second
    /// line repeats `take_stuck`'s range guard per
    /// component: a multiplier outside
    /// `0.0..=MAX_STUCK_MULTIPLIER` -- which also excludes
    /// NaN and the infinities -- falls back unscaled
    /// instead of reversing or amplifying that axis.
    #[cfg(test)]
    fn stuck_scaled(wanted: Vec3, multiplier: Vec3) -> Vec3 {
        let scaled = wanted.multiply(multiplier);
        // Cap comparison alone: `abs(NaN) <= cap` is false
        // and `abs(+-inf)` exceeds any finite cap, so no
        // separate `is_finite` check is needed per component.
        let plausible = |value: f64| {
            value.abs() <= Self::MAX_PLAUSIBLE_VELOCITY
        };
        let finite_or = |scaled: f64, unscaled: f64, multiplier: f64| {
            if plausible(scaled)
                && (0.0..=Self::MAX_STUCK_MULTIPLIER)
                    .contains(&multiplier)
            {
                scaled
            } else if plausible(unscaled) {
                unscaled
            } else {
                0.0
            }
        };
        Vec3::new(
            finite_or(scaled.x, wanted.x, multiplier.x),
            finite_or(scaled.y, wanted.y, multiplier.y),
            finite_or(scaled.z, wanted.z, multiplier.z),
        )
    }
    /// PowderSnowBlock.getCollisionShape: a top that holds it once it has
    /// fallen more than 2.5 blocks, read with [`Self::collision_context`].
    #[cfg(test)]
    fn powder_snow_subject(&self) -> horizon_client::collisions::PowderSnowSubject<'static> {
        horizon_client::collisions::PowderSnowSubject {
            fall_distance: Self::finite_fall_distance(self.fall_distance),
            ..Default::default()
        }
    }
    #[cfg(test)]
    fn collision_context(&self) -> horizon_world::collision_context::CollisionContext<'static> {
        horizon_world::collision_context::CollisionContext::for_entity(
            horizon_world::collision_context::CollisionEntity {
                identity: horizon_world::entity_obstruction::EntityIdentity(u64::from(self.id)),
                kind: horizon_world::collision_context::EntityContextKind::Other,
                y: self.position.y,
                descending: false,
                main_hand: None,
            },
            false,
        )
    }
    /// Entity.checkFallDamage after a move that stepped `moved_y`: out of
    /// water, each step down is narrowed to a float before it adds to the
    /// fall; landing forgets it. Returns the fall it landed with, when the
    /// caller runs the block's fallOn and posts HIT_GROUND.
    #[cfg(test)]
    fn check_fall_damage(&mut self, moved_y: f64) -> Option<f64> {
        // Heal corrupt stored state before it can land as
        // `Some(inf)` or offset this tick's real fall.
        self.fall_distance =
            Self::finite_fall_distance(self.fall_distance);
        // The step itself needs the same recovery: a corrupt
        // `moved_y` of -inf (or a finite -1e308, which narrows
        // to -inf as f32) would add +inf here and land as
        // `Some(inf)` despite the stored-value heal above,
        // and a finite astronomical step bypasses the
        // plausible cap the same way. A corrupt step rests
        // (adds nothing), like a corrupt velocity axis; a
        // real step's sum is capped at the same bound so a
        // near-cap fall plus one more step cannot land past it.
        // Cap comparison alone rejects NaN/+-inf too
        // (`abs(NaN) <= cap` is false, `abs(+-inf)` is past
        // it), so no separate `is_finite` check here either.
        let moved_y = if moved_y.abs()
            <= Self::MAX_PLAUSIBLE_VELOCITY
        {
            moved_y
        } else {
            0.0
        };
        if !self.in_water && moved_y < 0.0 {
            self.fall_distance = (self.fall_distance
                - f64::from(moved_y as f32))
            .min(Self::MAX_PLAUSIBLE_VELOCITY);
        }
        // Water already forgot the fall (the fluid step
        // resets it, and the gate above adds nothing while
        // in water), so a positive fall read together with
        // `in_water` is inconsistent state -- a save-loaded
        // or externally written fall the fluid step has not
        // cleared yet, or one left behind when a spent fuse
        // skipped that step. Landing with it would post a
        // spurious fallOn/HIT_GROUND for a TNT resting in
        // water; the landing still resets it below, so the
        // inconsistency heals instead of landing.
        let landed = (!self.in_water
            && self.on_ground
            && self.fall_distance > 0.0)
            .then_some(self.fall_distance);
        if self.on_ground {
            self.fall_distance = 0.0;
        }
        landed
    }
    /// Entity.applyEffectsFromBlocks for a move from `from` to here
    /// (`original` the step it asked for, when the move was recorded): powder
    /// snow and cobwebs it went through make it stuck, a bubble column lifts or
    /// drags it, and slime it stands on slows it, first. Returns the columns it
    /// is at the top of, which send their surface particles.
    #[cfg(test)]
    fn apply_effects_from_blocks(
        &mut self,
        world: &horizon_client::world::World,
        assets: &horizon_client::assets::Assets,
        facts: &horizon_client::blocks::BlockFacts,
        collision: &horizon_world::block_collision::BlockCollisionRegistry<'_>,
        from: Vec3,
        original: Option<Vec3>,
    ) -> Vec<BlockPos> {
        if self.on_ground {
            // SlimeBlock.stepOn, before the blocks it is inside.
            let under = world.block(
                self.position.x.floor() as i32,
                (self.position.y - f64::from(0.2_f32)).floor() as i32,
                self.position.z.floor() as i32,
            );
            if &*facts.get(under).name == "minecraft:slime_block"
                && let Some(scale) = horizon_client::entities::slime_step_on_scale(self.velocity.y)
            {
                self.velocity.x *= scale;
                self.velocity.z *= scale;
            }
        }
        // Entity.checkInsideBlocks: a column pushes it from every block the
        // move went through, not only those its box ends in.
        let mut tops = Vec::new();
        let effects = horizon_client::falling_block::apply_effects_from_blocks(
            from,
            self.position,
            original,
            &mut self.velocity,
            &mut self.fall_distance,
            &mut tops,
            |p| {
                use horizon_client::falling_block::Inside;
                let state = world.block(p.x, p.y, p.z);
                // Plain air is none of them: the name and the column are not looked up.
                if state == world.air {
                    return Inside::Nothing;
                }
                match &*facts.get(state).name {
                    "minecraft:powder_snow" => Inside::PowderSnow,
                    "minecraft:cobweb" => Inside::Cobweb,
                    _ => horizon_client::motion::bubble_column_at(
                        world,
                        assets.registry,
                        facts,
                        collision,
                        p,
                    )
                    .map_or(Inside::Nothing, Inside::BubbleColumn),
                }
            },
        );
        if let Some(multiplier) = effects.stuck {
            self.stuck = multiplier;
        }
        tops
    }
    /// Record this tick's fluid-step splash verdict: `Some`
    /// when the step ran, `None` when it was skipped (spent
    /// fuse). The splash is a per-tick event, not state, so
    /// a skipped step clears it instead of leaving the
    /// previous tick's `true` to be read as firing again on
    /// a defensive re-tick of the exploded actor -- the
    /// same re-tick `next_fuse`/`fluid_update_due` already
    /// guard the countdown and the step itself against.
    /// (`in_water` is state and deliberately not cleared
    /// the same way: the fall verdict still reads it.)
    #[cfg(test)]
    fn record_water_splash(&mut self, splash: Option<bool>) {
        self.water_splash = splash.unwrap_or(false);
    }
    #[cfg(test)]
    fn tick(
        &mut self,
        world: &horizon_client::world::World,
        collision: &horizon_world::block_collision::BlockCollisionRegistry<'_>,
        assets: &horizon_client::assets::Assets,
        facts: &horizon_client::blocks::BlockFacts,
        fluids: &horizon_client::motion::FluidResources,
        context: &horizon_world::native_load_context::LoopContext,
        border: Option<&horizon_core::geometry::border::BorderGeometry>,
        blocks: Option<&horizon_world::movement_properties::BoundMovementProperties>,
    ) -> Result<Vec<BlockPos>> {
        self.tick_among(
            world,
            collision,
            assets,
            facts,
            fluids,
            context,
            border,
            blocks,
            &[],
        )
        .map(|(tops, _)| tops)
    }
    /// [`Self::tick`], its move also stopped by `entities`: the boxes of the
    /// entities that `canBeCollidedWith` it (`EntityGetter.getEntityCollisions`).
    /// Also gives the fall it landed with, if it landed after one.
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    fn tick_among(
        &mut self,
        world: &horizon_client::world::World,
        collision: &horizon_world::block_collision::BlockCollisionRegistry<'_>,
        assets: &horizon_client::assets::Assets,
        facts: &horizon_client::blocks::BlockFacts,
        fluids: &horizon_client::motion::FluidResources,
        context: &horizon_world::native_load_context::LoopContext,
        border: Option<&horizon_core::geometry::border::BorderGeometry>,
        blocks: Option<&horizon_world::movement_properties::BoundMovementProperties>,
        entities: &[Aabb],
    ) -> Result<(Vec<BlockPos>, Option<f64>)> {
        self.ticks = self.ticks.saturating_add(1);
        // Recover a corrupt stored position itself, not only
        // the box `bounds_at` derives from it: with the axis
        // left NaN/astronomical, the collision move below
        // resolves at the recovered box but `position + moved`
        // lands back on the corrupt axis, so the TNT stayed
        // NaN (falling through the world, grid point and
        // block lookups poisoned) or pinned at 1e308 forever
        // despite the bounds guard. Same recovery as the
        // velocity below; `previous` takes the recovered
        // position so interpolation never spans the corrupt
        // axis either.
        self.position = Self::finite_position(self.position);
        self.previous = self.position;
        // Same corrupt-velocity recovery as the production
        // tick core (`tick_velocity`): a non-finite or
        // astronomical axis rests instead of poisoning the
        // move, the restitution read, and the drag below.
        self.velocity = Self::finite_velocity(self.velocity);
        // Same recovery for the stored fall distance, so
        // the powder-snow subject and the landing verdict
        // below never read a corrupt value.
        self.fall_distance =
            Self::finite_fall_distance(self.fall_distance);
        self.velocity.y -= self.get_gravity();
        let wanted = self.velocity;
        // The TNT's Entity.move goes through the move gate (arismoko/horizon#2414), armed
        // before the stuck multiplier of the move itself; PR 1a records the
        // movement unchanged.
        let mut gate = horizon_client::move_gate::armed(
            context,
            self.id,
            "minecraft:tnt",
            horizon_world::entity_move::MoverType::SelfMovement,
            wanted,
        );
        let mut wanted = gate.delta();
        if let Some(multiplier) = self.take_stuck() {
            wanted = Self::stuck_scaled(wanted, multiplier);
        }
        let scene = SceneCollisions {
            world,
            binding: collision,
            subject: Some(self.powder_snow_subject()),
            exclusions: &horizon_world::collision_exclusions::NONE,
        };
        // Entity.collide: the world border's walls and the entities that
        // `canBeCollidedWith` it (a boat, a shulker) stop it too.
        let border = border.map(|b| (b, [self.position.x, self.position.z]));
        let mut collisions = horizon_client::collisions::EntityCollisions {
            blocks: scene,
            entities,
            border,
            exclusions: &horizon_world::collision_exclusions::NONE,
        };
        let moved = horizon_client::move_gate::entities_resolve_with_context(
            &mut gate,
            &mut collisions,
            self.bounds(),
            wanted,
            0.0,
            self.on_ground,
            self.collision_context(),
        )
        .unwrap_or(Vec3::ZERO);
        let from = self.position;
        let recorded = horizon_client::entities::move_applies(wanted, moved);
        if recorded {
            self.position = Vec3::new(
                self.position.x + moved.x,
                self.position.y + moved.y,
                self.position.z + moved.z,
            );
        }
        self.on_ground = wanted.y < 0.0 && moved.y != wanted.y;
        let landed = self.check_fall_damage(moved.y);
        if moved.x != wanted.x {
            self.velocity.x = 0.0;
        }
        if moved.z != wanted.z {
            self.velocity.z = 0.0;
        }
        if moved.y != wanted.y {
            // Entity.restituteMovementAfterCollisions: slime bounces it.
            let below = world.block(
                self.position.x.floor() as i32,
                (self.position.y - f64::from(1.0e-5_f32)).floor() as i32,
                self.position.z.floor() as i32,
            );
            // Restitution reads the velocity, at rest after a stuck move.
            // It must use the same gravity this tick applied
            // (`get_gravity`, zero under `NoGravity`), not the default:
            // vanilla `restituteMovementAfterCollisions` reads
            // `getGravity()`, so a no-gravity TNT bouncing on slime
            // must not get the default gravity added back.
            self.velocity.y = horizon_client::entities::vertical_collision_velocity(
                self.velocity.y,
                moved.y,
                self.get_gravity(),
                wanted.y < 0.0,
                &*facts.get(below).name == "minecraft:slime_block",
            );
        }
        // Entity.move's last step: soul sand and honey slow the TNT's
        // horizontal speed. `blocks` is None only for the isolated unit tests.
        if let Some(blocks) = blocks {
            let factor = horizon_client::motion::block_speed_factor_at(
                world,
                blocks,
                context,
                self.position,
                None,
            );
            self.velocity = horizon_world::entity_move::scale_by_block_speed(self.velocity, factor);
        }
        let tops = self.apply_effects_from_blocks(
            world,
            assets,
            facts,
            collision,
            from,
            recorded.then_some(wanted),
        );
        // Entity.scale(getAirDrag()): 0.98F, widened before it scales motion.
        self.velocity = horizon_client::entity_rules::scale_air_drag(self.velocity);
        if self.on_ground {
            self.velocity = Self::ground_motion(self.velocity);
        }
        // Same countdown as the production core: a spent
        // fuse stays at 0 (explodes once) instead of running
        // negative if this body is ticked again.
        let fuse_before = self.fuse;
        self.fuse = Self::next_fuse(self.fuse);
        if Self::fluid_update_due(fuse_before) {
            // PrimedTnt updates immersion after moving and decrementing its
            // fuse; water forgets the fall.
            // `Entity::push_by_fluid` for primed TNT (pushed by fluid, eye at
            // [`Self::EYE_HEIGHT`]); that trait stays in horizon-client.
            let (bounds, at, eye) = (
                self.bounds(),
                self.position,
                self.position.y + Self::EYE_HEIGHT,
            );
            // `Entity.baseTick`'s fluid step owns the immersion update,
            // the in-water fall reset, `wasTouchingWater` and both
            // current pushes; it writes them back into this entity.
            let (_, _, _, splash) = horizon_client::entities::update_entity_fluid_tick(
                bounds,
                at,
                eye,
                &mut self.velocity,
                &mut self.in_water,
                &mut self.fall_distance,
                self.ticks <= 1,
                world,
                fluids,
                context,
            );
            self.record_water_splash(Some(splash));
        } else {
            // Spent fuse: no fluid step ran this tick, so
            // no splash fired this tick either.
            self.record_water_splash(None);
        }
        Ok((tops, landed))
    }
}
#[cfg(test)]
impl horizon_client::join_seq::Joined for PrimedTnt {
    fn join_seq(&self) -> horizon_client::join_seq::JoinSeq {
        self.join
    }
    fn set_join_seq(&mut self, seq: horizon_client::join_seq::JoinSeq) {
        self.join = seq;
    }
    /// Primed TNT is found by box through its list's cell grid (`join_seq/grid.rs`).
    /// The point is the same recovered position the tick and
    /// `bounds_at` use: a corrupt non-finite/astronomical axis
    /// filed raw would land in a saturated (or NaN-cast) cell
    /// far from the recovered position, so box queries near
    /// where the TNT actually ticks and collides would miss
    /// it until a later dirty sync refiled it.
    fn grid_point(&self) -> Option<[f64; 3]> {
        let position = Self::finite_position(self.position);
        Some([position.x, position.y, position.z])
    }
}
#[cfg(test)]
horizon_mod_runtime::impl_attachment_lifetime!(PrimedTnt);
#[cfg(test)]
impl EntityRules for PrimedTnt {
    fn is_no_gravity(&self) -> bool {
        self.no_gravity
    }
    /// `PrimedTnt.getDefaultGravity`.
    fn get_default_gravity(&self) -> f64 {
        Self::GRAVITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_fuse_roll_covers_exactly_10_to_29() {
        assert_eq!(PrimedTnt::CHAIN_FUSE_MIN, 10);
        assert_eq!(PrimedTnt::CHAIN_FUSE_MAX, 29);
        let fuses: Vec<i32> = (0..20).map(PrimedTnt::chain_fuse_from_roll).collect();
        assert_eq!(fuses, (10..=29).collect::<Vec<_>>());
        // Out-of-range rolls wrap, never escape the vanilla range.
        assert_eq!(PrimedTnt::chain_fuse_from_roll(20), 10);
        assert_eq!(PrimedTnt::chain_fuse_from_roll(u32::MAX), 10 + (u32::MAX % 20) as i32);
    }

    #[test]
    fn fuse_and_power_clamps_match_priming_and_save_readback() {
        assert_eq!(PrimedTnt::clamp_fuse(0), 1);
        assert_eq!(PrimedTnt::clamp_fuse(-5), 1);
        assert_eq!(PrimedTnt::clamp_fuse(10), 10);
        assert_eq!(PrimedTnt::clamp_fuse(80), PrimedTnt::DEFAULT_FUSE);
        assert_eq!(PrimedTnt::clamp_fuse(10_000), PrimedTnt::DEFAULT_FUSE);
        assert_eq!(PrimedTnt::clamp_power(-1.0), 0.0);
        assert_eq!(PrimedTnt::clamp_power(PrimedTnt::DEFAULT_POWER), 4.0);
        assert_eq!(PrimedTnt::clamp_power(1_000.0), PrimedTnt::MAX_POWER);
        // Corrupt non-finite saved power recovers to the
        // default, never NaN or a clamped-up 128 blast.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                PrimedTnt::clamp_power(bad),
                PrimedTnt::DEFAULT_POWER,
                "power {bad}");
        }
    }

    #[test]
    fn prime_velocity_is_the_vanilla_hop() {
        let v = PrimedTnt::prime_velocity(0.0);
        assert_eq!((v.x, v.y, v.z), (0.0, 0.2, -0.02));
        let v = PrimedTnt::prime_velocity(std::f64::consts::FRAC_PI_2);
        assert!((v.x + 0.02).abs() < 1e-12 && v.y == 0.2 && v.z.abs() < 1e-12);
        // Horizontal speed is the 0.02 nudge at any angle.
        let v = PrimedTnt::prime_velocity(1.234);
        assert!((v.x.hypot(v.z) - 0.02).abs() < 1e-12);
        // Regression pin for the `sin_cos` pair: components
        // stay `-sin * 0.02` / `-cos * 0.02` (not swapped,
        // not sign-flipped) in every quadrant, past a full
        // turn, and for negative angles, with the hop exact.
        for angle in [0.3, 1.9, 3.4, 5.1, -0.7, -4.2,
                      std::f64::consts::TAU + 0.3, 100.0] {
            let v = PrimedTnt::prime_velocity(angle);
            assert!((v.x + angle.sin() * 0.02).abs() < 1e-15,
                "angle {angle} x {}", v.x);
            assert!((v.z + angle.cos() * 0.02).abs() < 1e-15,
                "angle {angle} z {}", v.z);
            assert_eq!(v.y, 0.2);
            assert!((v.x.hypot(v.z) - 0.02).abs() < 1e-12,
                "angle {angle}");
        }
        // Exactly at the plausible cap the angle is kept
        // exact, both signs; past it -- and for the
        // astronomical/non-finite corrupt class -- the hop
        // recovers to the angle-0 hop instead of taking a
        // meaningless direction through slow argument
        // reduction.
        for angle in [PrimedTnt::MAX_PLAUSIBLE_ANGLE,
                      -PrimedTnt::MAX_PLAUSIBLE_ANGLE] {
            let v = PrimedTnt::prime_velocity(angle);
            assert!((v.x + angle.sin() * 0.02).abs() < 1e-15,
                "angle {angle} x {}", v.x);
            assert!((v.z + angle.cos() * 0.02).abs() < 1e-15,
                "angle {angle} z {}", v.z);
            assert_eq!(v.y, 0.2);
        }
        for bad in [1_000_001.0, -1_000_001.0, 1.0e308, -1.0e308,
                    f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                PrimedTnt::prime_velocity(bad),
                PrimedTnt::prime_velocity(0.0),
                "angle {bad}");
        }
    }

    #[test]
    fn ground_motion_frictions_bounces_and_settles() {
        // A real fall bounces at -0.5, horizontals friction at 0.7.
        let v = PrimedTnt::ground_motion(Vec3::new(1.0, -0.4, -2.0));
        assert_eq!((v.x, v.y, v.z), (0.7, 0.2, -1.4));
        // A bounce weaker than the settle threshold rests instead
        // of micro-bouncing forever.
        let v = PrimedTnt::ground_motion(Vec3::new(0.0, -0.019, 0.0));
        assert_eq!(v.y, 0.0);
        // Exactly at the threshold it still bounces (strict <).
        let v = PrimedTnt::ground_motion(Vec3::new(0.0, -0.02, 0.0));
        assert_eq!(v.y, PrimedTnt::GROUND_SETTLE_VY);
    }

    #[test]
    fn ground_motion_never_reverses_an_upward_velocity() {
        // An upward velocity on the ground is already leaving
        // it (prime hop / slime restitution): it must not be
        // scaled by the -0.5 bounce back into the floor.
        // Horizontals still take the ground friction.
        let v = PrimedTnt::ground_motion(Vec3::new(1.0, 0.4, -2.0));
        assert_eq!((v.x, v.y, v.z), (0.7, 0.4, -1.4));
        // A weak upward velocity still settles to rest.
        let v = PrimedTnt::ground_motion(Vec3::new(0.0, 0.005, 0.0));
        assert_eq!(v.y, 0.0);
        // Through the production after-move core: a ground hit
        // with the prime hop's upward velocity keeps the hop
        // (air drag only), while the same hit in water still
        // rests on the pool floor.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, 0.2, -1.0), true, false, false, false, false);
        assert!((v.y - 0.2 * PrimedTnt::AIR_DRAG).abs() < 1e-12);
        assert!((v.x - PrimedTnt::AIR_DRAG * 0.7).abs() < 1e-12);
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, 0.2, -1.0), true, false, false, false, true);
        assert_eq!((v.x, v.y, v.z), (0.7, 0.0, -0.7));
    }

    #[test]
    fn ground_motion_recovers_corrupt_velocity_axes() {
        // The transform itself rests a corrupt axis (the
        // demoted entity tick can feed it a velocity mutated
        // after its tick-start heal), instead of
        // friction/bouncing the corruption into the stored
        // velocity: NaN stayed NaN, `-inf` bounced to
        // `+inf`, `1e308` frictioned to `7e307`. Plausible
        // axes in the same velocity keep their
        // friction/bounce exactly.
        assert_eq!(
            PrimedTnt::ground_motion(
                Vec3::new(1.0, f64::NAN, -2.0)),
            Vec3::new(0.7, 0.0, -1.4));
        assert_eq!(
            PrimedTnt::ground_motion(Vec3::new(
                f64::INFINITY, f64::NEG_INFINITY, 1.0e308)),
            Vec3::ZERO);
        assert_eq!(
            PrimedTnt::ground_motion(
                Vec3::new(1.0e308, -0.4, f64::NAN)),
            Vec3::new(0.0, 0.2, 0.0));
        // Exactly at the plausible cap the axis is kept
        // (then friction/bounce as usual); just past it,
        // it rests, matching `finite_velocity`.
        let cap = PrimedTnt::MAX_PLAUSIBLE_VELOCITY;
        assert_eq!(
            PrimedTnt::ground_motion(Vec3::new(cap, -cap, -cap)),
            Vec3::new(cap * 0.7, cap * 0.5, -cap * 0.7));
        assert_eq!(
            PrimedTnt::ground_motion(
                Vec3::new(cap + 1.0, -(cap + 1.0), 0.0)),
            Vec3::ZERO);
    }

    #[test]
    fn ceiling_hit_zeroes_only_upward_velocity_even_when_squeezed() {
        // Squeezed between floor and ceiling in one move: the
        // ceiling still cancels the upward launch instead of
        // `ground_motion` preserving it into the ceiling tick
        // after tick; horizontals take drag + ground friction.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, 0.5, -1.0), true, true, false, false, false);
        assert_eq!(v.y, 0.0);
        assert!((v.x - PrimedTnt::AIR_DRAG * 0.7).abs() < 1e-12);
        assert!((v.z + PrimedTnt::AIR_DRAG * 0.7).abs() < 1e-12);
        // Same squeeze in water rests vertically too.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, 0.5, -1.0), true, true, false, false, true);
        assert_eq!((v.x, v.y, v.z), (0.7, 0.0, -0.7));
        // A ceiling hit does not cancel a fall: downward
        // velocity keeps falling (air drag only), and with a
        // ground hit in the same move it still bounces.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(0.0, -0.5, 0.0), false, true, false, false, false);
        assert!((v.y + 0.5 * PrimedTnt::AIR_DRAG).abs() < 1e-12);
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(0.0, -0.5, 0.0), true, true, false, false, false);
        assert!((v.y - 0.5 * PrimedTnt::AIR_DRAG * 0.5).abs() < 1e-12);
    }

    #[test]
    fn after_move_water_floor_rest_is_bit_exact() {
        // Regression pin for the water-floor arm writing the
        // vertical rest directly instead of running
        // `ground_motion` and zeroing its result: across
        // every hit/water combination and velocities on both
        // sides of the settle threshold (plus corrupt axes),
        // the result must stay bit-for-bit the old
        // drag-then-`ground_motion`-then-water-zero formula.
        let oracle = |velocity: Vec3,
                      hit_down: bool,
                      hit_up: bool,
                      hit_x: bool,
                      hit_z: bool,
                      in_water: bool| {
            let mut v = PrimedTnt::finite_velocity(velocity);
            if hit_x {
                v.x = 0.0;
            }
            if hit_z {
                v.z = 0.0;
            }
            if hit_up && v.y > 0.0 {
                v.y = 0.0;
            }
            if !in_water {
                v = Vec3::new(
                    v.x * PrimedTnt::AIR_DRAG,
                    v.y * PrimedTnt::AIR_DRAG,
                    v.z * PrimedTnt::AIR_DRAG,
                );
            }
            if hit_down {
                v = PrimedTnt::ground_motion(v);
                if in_water && v.y > 0.0 {
                    v.y = 0.0;
                }
            }
            v
        };
        for velocity in [
            Vec3::new(1.0, -3.156, -1.0),
            Vec3::new(1.0, -0.5, -2.0),
            Vec3::new(-0.0, -0.02, 0.0),
            Vec3::new(0.5, -0.019, -0.5),
            Vec3::new(0.5, -0.005, -0.5),
            Vec3::new(-1.0, -0.0, 1.0),
            Vec3::new(-1.0, 0.0, 1.0),
            Vec3::new(2.0, 0.005, -2.0),
            Vec3::new(2.0, 0.2, -2.0),
            Vec3::new(1.0, 1.0, -1.0),
            Vec3::new(f64::NAN, f64::INFINITY, 1.0e308),
            Vec3::new(1.0e308, -1.0e308, f64::NAN),
        ] {
            for hit_down in [false, true] {
                for hit_up in [false, true] {
                    for hit_x in [false, true] {
                        for hit_z in [false, true] {
                            for in_water in [false, true] {
                                let got =
                                    PrimedTnt::after_move_velocity(
                                        velocity, hit_down, hit_up,
                                        hit_x, hit_z, in_water);
                                let want = oracle(
                                    velocity, hit_down, hit_up,
                                    hit_x, hit_z, in_water);
                                assert_eq!(
                                    (got.x.to_bits(), got.y.to_bits(),
                                     got.z.to_bits()),
                                    (want.x.to_bits(), want.y.to_bits(),
                                     want.z.to_bits()),
                                    "velocity {velocity:?} down {hit_down} \
                                     up {hit_up} x {hit_x} z {hit_z} \
                                     water {in_water}");
                                // The submerged floor rest itself:
                                // exactly +0.0 vertically, whatever
                                // the incoming velocity was.
                                if hit_down && in_water {
                                    assert_eq!(
                                        got.y.to_bits(),
                                        0.0_f64.to_bits(),
                                        "velocity {velocity:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn after_move_ground_hit_skips_redundant_heal_bit_exact() {
        // Regression pin for `ground_motion_healed`: the
        // production after-move core healed its input and
        // only zeroed/dragged it since, so skipping the
        // second heal inside the ground core must stay
        // bit-for-bit the old heal-then-drag-then-
        // `ground_motion` formula -- at and past the
        // plausible cap, on corrupt axes, on signed zeros
        // and subnormals, and across the settle threshold
        // the drag moves the bounce over.
        let cap = PrimedTnt::MAX_PLAUSIBLE_VELOCITY;
        for velocity in [
            Vec3::new(cap, -cap, cap),
            Vec3::new(cap + 1.0, -(cap + 1.0), f64::NAN),
            Vec3::new(f64::INFINITY, -1.0e308, 1.0e308),
            Vec3::new(-0.0, -0.0, 5.0e-324),
            Vec3::new(5.0e-324, -5.0e-324, -0.0),
            Vec3::new(1.0, -0.0205, -1.0),
            Vec3::new(1.0, -0.0203, -1.0),
            Vec3::new(1.0, 0.2, -1.0),
        ] {
            for hit_up in [false, true] {
                for hit_x in [false, true] {
                    for hit_z in [false, true] {
                        let mut want =
                            PrimedTnt::finite_velocity(velocity);
                        if hit_x {
                            want.x = 0.0;
                        }
                        if hit_z {
                            want.z = 0.0;
                        }
                        if hit_up && want.y > 0.0 {
                            want.y = 0.0;
                        }
                        want = Vec3::new(
                            want.x * PrimedTnt::AIR_DRAG,
                            want.y * PrimedTnt::AIR_DRAG,
                            want.z * PrimedTnt::AIR_DRAG,
                        );
                        // The skip invariant itself: on this
                        // healed-and-shrunk velocity the
                        // healed core and the healing wrapper
                        // agree bit for bit.
                        let healed =
                            PrimedTnt::ground_motion_healed(want);
                        let re_healed =
                            PrimedTnt::ground_motion(want);
                        assert_eq!(
                            (healed.x.to_bits(), healed.y.to_bits(),
                             healed.z.to_bits()),
                            (re_healed.x.to_bits(),
                             re_healed.y.to_bits(),
                             re_healed.z.to_bits()),
                            "velocity {velocity:?} up {hit_up} \
                             x {hit_x} z {hit_z}");
                        let got = PrimedTnt::after_move_velocity(
                            velocity, true, hit_up, hit_x, hit_z,
                            false);
                        assert_eq!(
                            (got.x.to_bits(), got.y.to_bits(),
                             got.z.to_bits()),
                            (re_healed.x.to_bits(),
                             re_healed.y.to_bits(),
                             re_healed.z.to_bits()),
                            "velocity {velocity:?} up {hit_up} \
                             x {hit_x} z {hit_z}");
                    }
                }
            }
        }
    }

    #[test]
    fn tick_core_fuse_velocity_and_metadata() {
        assert_eq!(PrimedTnt::next_fuse(80), 79);
        assert_eq!(PrimedTnt::next_fuse(1), 0);
        assert_eq!(PrimedTnt::next_fuse(0), 0);
        assert_eq!(PrimedTnt::next_fuse(-5), 0);
        // Vanilla `fuse-- <= 0` else branch: the immersion
        // update runs on the tick taking the fuse 1 -> 0
        // (pre-decrement fuse positive), not on a spent fuse.
        assert!(PrimedTnt::fluid_update_due(80));
        assert!(PrimedTnt::fluid_update_due(1));
        assert!(!PrimedTnt::fluid_update_due(0));
        assert!(!PrimedTnt::fluid_update_due(-5));
        assert!(PrimedTnt::metadata_due(20));
        // Slow cadence lands on each flash-phase flip
        // (79, 74, ..., 24), never on the phase's last tick
        // (75, 70, ...), so a client deriving its flash from
        // the last FUSE_LENGTH received is never a phase stale.
        assert!(PrimedTnt::metadata_due(79));
        assert!(PrimedTnt::metadata_due(74));
        assert!(PrimedTnt::metadata_due(24));
        assert!(!PrimedTnt::metadata_due(75));
        assert!(!PrimedTnt::metadata_due(70));
        assert!(!PrimedTnt::metadata_due(21));
        for fuse in 21..PrimedTnt::DEFAULT_FUSE {
            if PrimedTnt::flash_on(fuse)
                != PrimedTnt::flash_on(fuse + 1)
            {
                assert!(PrimedTnt::metadata_due(fuse),
                    "flash flip at fuse {fuse} must resync");
            }
        }
        // Spent fuse: actor explodes/removes, never a resync.
        assert!(!PrimedTnt::metadata_due(0));
        assert!(!PrimedTnt::metadata_due(-5));
        // Air: gravity only.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(1.0, 0.2, -1.0), false, -3.92);
        assert_eq!((v.x, v.z), (1.0, -1.0));
        assert!((v.y - 0.16).abs() < 1e-12);
        // Water: horizontal drag; a plunge faster than the
        // terminal sink keeps its momentum, the excess over
        // terminal decaying by water drag per tick instead of
        // braking to terminal in one tick at the surface.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(1.0, -1.0, 1.0), true, -3.92);
        assert_eq!((v.x, v.z), (0.8, 0.8));
        assert!((v.y + 0.82).abs() < 1e-12);
        // Iterating from air terminal velocity approaches the
        // water terminal sink monotonically from below, never
        // overshooting above it.
        let mut vy = -3.92;
        for _ in 0..60 {
            let next = PrimedTnt::tick_velocity(
                Vec3::new(0.0, vy, 0.0), true, -3.92).y;
            assert!(next > vy && next <= PrimedTnt::WATER_TERMINAL_SINK,
                "vy {vy} -> {next}");
            vy = next;
        }
        assert!((vy - PrimedTnt::WATER_TERMINAL_SINK).abs() < 1e-3);
        // Water: a rising TNT is drag-damped too (0.8x, then
        // sink), not left to decay by the sink alone; a gentle
        // sink still accelerates toward the terminal sink.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(0.0, 1.0, 0.0), true, -3.92);
        assert!((v.y - 0.79).abs() < 1e-12);
        let v = PrimedTnt::tick_velocity(
            Vec3::new(0.0, -0.05, 0.0), true, -3.92);
        assert!((v.y + 0.06).abs() < 1e-12);
        // After move: wall hit zeroes x, air drag, then ground
        // friction/bounce.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, -1.0, 2.0), true, false, true, false, false);
        assert_eq!(v.x, 0.0);
        assert!((v.y - 0.5 * PrimedTnt::AIR_DRAG).abs() < 1e-12);
        assert!((v.z - 2.0 * PrimedTnt::AIR_DRAG * 0.7).abs() < 1e-12);
        // Water: no air drag, no ground motion without a hit.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, -1.0, 1.0), false, false, false, false, true);
        assert_eq!((v.x, v.y, v.z), (1.0, -1.0, 1.0));
        // Water floor hit: no bounce launch. A plunge at air
        // terminal velocity carried into shallow water rests
        // on the pool floor (vy 0, horizontals take only the
        // ground friction) instead of bouncing back out at
        // half the plunge speed; the same hit in air bounces.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, -3.156, -1.0), true, false, false, false, true);
        assert_eq!((v.x, v.y, v.z), (0.7, 0.0, -0.7));
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(0.0, PrimedTnt::WATER_TERMINAL_SINK, 0.0),
            true, false, false, false, true);
        assert_eq!(v.y, 0.0);
        // Ceiling hit: upward velocity is zeroed (vanilla
        // vertical-collision restitution), horizontals only
        // take air drag; in water the zeroing still applies.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, 0.5, -1.0), false, true, false, false, false);
        assert_eq!(v.y, 0.0);
        assert!((v.x - PrimedTnt::AIR_DRAG).abs() < 1e-12);
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(1.0, 0.5, -1.0), false, true, false, false, true);
        assert_eq!((v.x, v.y, v.z), (1.0, 0.0, -1.0));
    }

    #[test]
    fn anim_scale_and_flash_match_tnt_renderer() {
        // No pulsation until the last 10 fuse ticks.
        assert_eq!(PrimedTnt::anim_scale(80), 1.0);
        assert_eq!(PrimedTnt::anim_scale(10), 1.0);
        // Quartic growth to 1.3 on the final tick.
        assert!(PrimedTnt::anim_scale(1) > 1.19);
        assert!((PrimedTnt::anim_scale(0) - 1.3).abs() < 1e-12);
        assert!(PrimedTnt::anim_scale(5) > 1.0);
        assert!(PrimedTnt::anim_scale(5) < PrimedTnt::anim_scale(1));
        // Regression pin for the clamp-free quartic: every
        // fuse matches `1 + (1 - fuse / 10)^4 * 0.3` inside
        // the pulse window, stays in `[1.0, 1.3]`, grows
        // monotonically as the fuse burns down, and a spent
        // or negative fuse holds the final 1.3 instead of
        // overshooting past it.
        let mut previous = 1.0;
        for fuse in (0..=PrimedTnt::DEFAULT_FUSE).rev() {
            let scale = PrimedTnt::anim_scale(fuse);
            let expected = if fuse >= PrimedTnt::SCALE_PULSE_FUSE {
                1.0
            } else {
                1.0 + (1.0 - fuse as f64 / 10.0).powi(4) * 0.3
            };
            assert!((scale - expected).abs() < 1e-12,
                "fuse {fuse} scale {scale}");
            assert!((1.0..=1.3).contains(&scale), "fuse {fuse}");
            assert!(scale >= previous, "fuse {fuse}");
            previous = scale;
        }
        for fuse in [-1, -5, i32::MIN] {
            assert!((PrimedTnt::anim_scale(fuse) - 1.3).abs() < 1e-12,
                "fuse {fuse}");
        }
        // Regression pin for the compile-time table: every
        // fuse returns the direct quartic formula's result
        // bit for bit (the table replaced an f64 division
        // plus multiplications on the metadata path, not
        // the values), inside and outside the pulse window.
        for fuse in (-5..=90).chain([i32::MIN, i32::MAX]) {
            let expected = if fuse >= PrimedTnt::SCALE_PULSE_FUSE {
                1.0
            } else {
                let g = 1.0 - fuse.max(0) as f64
                    / PrimedTnt::SCALE_PULSE_FUSE as f64;
                let g2 = g * g;
                1.0 + g2 * g2 * 0.3
            };
            assert_eq!(
                PrimedTnt::anim_scale(fuse).to_bits(),
                expected.to_bits(),
                "fuse {fuse}");
        }
        // White flash: 5 ticks on, 5 off, none once spent.
        assert!(PrimedTnt::flash_on(80));
        assert!(!PrimedTnt::flash_on(75));
        assert!(PrimedTnt::flash_on(70));
        assert!(PrimedTnt::flash_on(1));
        assert!(!PrimedTnt::flash_on(0));
        assert!(!PrimedTnt::flash_on(-5));
    }

    #[test]
    fn flash_on_single_modulo_matches_division_formula() {
        // Regression pin for the single-remainder form:
        // `fuse % 10 < 5` must agree with the old
        // `(fuse / 5) % 2 == 0` on every fuse, including
        // phase boundaries (multiples of 5 and 10), spent
        // and negative fuses, and the i32 extremes.
        let oracle = |fuse: i32| fuse > 0 && (fuse / 5) % 2 == 0;
        for fuse in (-1_000..=1_000)
            .chain([i32::MIN, i32::MIN + 1, i32::MAX - 1, i32::MAX])
        {
            assert_eq!(
                PrimedTnt::flash_on(fuse),
                oracle(fuse),
                "fuse {fuse}");
        }
        // The phase itself, spelled out over two full
        // periods from the default fuse down: on for 80,
        // 74..=70 and 64..=60 (`fuse % 10` in 0..=4), off
        // for 79..=75 and 69..=65.
        for fuse in std::iter::once(80).chain(70..=74).chain(60..=64) {
            assert!(PrimedTnt::flash_on(fuse), "fuse {fuse}");
        }
        for fuse in (75..=79).chain(65..=69) {
            assert!(!PrimedTnt::flash_on(fuse), "fuse {fuse}");
        }
    }

    #[test]
    fn corrupt_non_finite_velocity_recovers_to_rest() {
        // NaN/inf stored velocity must not poison the move:
        // each bad axis rests, finite axes keep their motion,
        // and gravity still applies in air.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(f64::NAN, f64::INFINITY, 1.0), false, -3.92);
        assert_eq!((v.x, v.z), (0.0, 1.0));
        assert!((v.y + PrimedTnt::GRAVITY).abs() < 1e-12);
        // In water a corrupt rising axis rests, then sinks.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(f64::NEG_INFINITY, f64::NAN, 0.0), true, -3.92);
        assert_eq!(v.x, 0.0);
        assert!((v.y + PrimedTnt::WATER_SINK).abs() < 1e-12);
        // A corrupt terminal bound never pins vy to +inf
        // or otherwise breaks the fall clamp. A finite
        // zero/positive bound is corrupt too: 0 would forbid
        // falling, a positive bound would launch the TNT up,
        // and a bound slower than one gravity tick (-0.001)
        // would hang it in mid-air the same way.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY,
                    0.0, 5.0, -0.001, -0.039] {
            let v = PrimedTnt::tick_velocity(
                Vec3::new(0.0, 0.0, 0.0), false, bad);
            assert!(v.y.is_finite(), "terminal {bad}");
            assert!((v.y + PrimedTnt::GRAVITY).abs() < 1e-12,
                "terminal {bad}");
        }
        // Regression pin for dropping the `is_finite`
        // pre-check on the bound: on a fast plunge, -inf
        // (kept by the `<=` test, then raised to the cap
        // floor) and NaN/+inf (rejected by it, taking the
        // cap-floor fallback) must all leave gravity
        // alone -- no clamp, no pin to +inf, no NaN --
        // while a valid bound still clamps the same plunge.
        for bad in [f64::NEG_INFINITY, f64::NAN, f64::INFINITY] {
            let v = PrimedTnt::tick_velocity(
                Vec3::new(0.0, -3.92, 0.0), false, bad);
            assert!((v.y + 3.96).abs() < 1e-12,
                "terminal {bad}");
        }
        let v = PrimedTnt::tick_velocity(
            Vec3::new(0.0, -3.92, 0.0), false, -3.92);
        assert_eq!(v.y, -3.92);
        // Regression pin for the cap floor on the bound:
        // gravity from an at-cap fall under a fallback or
        // astronomical terminal bound must not emit past
        // `MAX_PLAUSIBLE_VELOCITY`, or `after_move_velocity`
        // would rest that pre-move velocity to 0 in mid-air
        // instead of dragging it. A real terminal bound
        // still clamps the same at-cap fall.
        for bad in [f64::NEG_INFINITY, f64::NAN, f64::INFINITY,
                    0.0, -1.0e308, -1_000_000.01] {
            let v = PrimedTnt::tick_velocity(
                Vec3::new(
                    0.0,
                    -PrimedTnt::MAX_PLAUSIBLE_VELOCITY,
                    0.0),
                false, bad);
            assert_eq!(
                v.y, -PrimedTnt::MAX_PLAUSIBLE_VELOCITY,
                "terminal {bad}");
            let v = PrimedTnt::after_move_velocity(
                v, false, false, false, false, false);
            assert_eq!(
                v.y,
                -PrimedTnt::MAX_PLAUSIBLE_VELOCITY
                    * PrimedTnt::AIR_DRAG,
                "terminal {bad}");
        }
        assert_eq!(
            PrimedTnt::tick_velocity(
                Vec3::new(0.0, -999_999.99, 0.0),
                false, f64::NEG_INFINITY).y,
            -PrimedTnt::MAX_PLAUSIBLE_VELOCITY);
        assert_eq!(
            PrimedTnt::tick_velocity(
                Vec3::new(
                    0.0,
                    -PrimedTnt::MAX_PLAUSIBLE_VELOCITY,
                    0.0),
                false, -3.92).y,
            -3.92);
        // The water model never reads the terminal bound
        // (its validation now lives in the air branch only):
        // every corrupt bound above, and a valid one, give
        // the identical submerged velocity, rising, sinking,
        // and plunging alike.
        for velocity in [Vec3::new(1.0, 1.0, -1.0),
                         Vec3::new(1.0, -0.05, -1.0),
                         Vec3::new(1.0, -3.92, -1.0)] {
            let expected = PrimedTnt::tick_velocity(
                velocity, true, -3.92);
            for bad in [f64::NAN, f64::INFINITY,
                        f64::NEG_INFINITY, 0.0, 5.0, -0.001] {
                assert_eq!(
                    PrimedTnt::tick_velocity(velocity, true, bad),
                    expected,
                    "velocity {velocity:?} terminal {bad}");
            }
        }
        // A real negative bound still clamps the fall,
        // including one exactly at a single gravity tick.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(0.0, -10.0, 0.0), false, -3.92);
        assert_eq!(v.y, -3.92);
        let v = PrimedTnt::tick_velocity(
            Vec3::new(0.0, -10.0, 0.0), false,
            -PrimedTnt::GRAVITY);
        assert_eq!(v.y, -PrimedTnt::GRAVITY);
        // A near-zero bound does not brake a fast plunge to
        // near-hover in mid-air: gravity alone applies.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(0.0, -3.92, 0.0), false, -0.001);
        assert!((v.y + 3.96).abs() < 1e-12);
        // A finite-but-astronomical axis is corrupt state:
        // it rests instead of overflowing the position to
        // inf in one move; plausible cannon speeds pass.
        let v = PrimedTnt::tick_velocity(
            Vec3::new(1.0e308, -1.0e308, 50.0), false, -3.92);
        assert_eq!((v.x, v.z), (0.0, 50.0));
        assert!((v.y + PrimedTnt::GRAVITY).abs() < 1e-12);
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(0.0, 1.0e308, 0.0),
            false, false, false, false, true);
        assert_eq!(v.y, 0.0);
        // After-move and prime hop recover the same way.
        let v = PrimedTnt::after_move_velocity(
            Vec3::new(f64::NAN, 1.0, f64::INFINITY),
            false, false, false, false, false);
        assert_eq!((v.x, v.z), (0.0, 0.0));
        assert!((v.y - PrimedTnt::AIR_DRAG).abs() < 1e-12);
        assert_eq!(
            PrimedTnt::prime_velocity(f64::NAN),
            PrimedTnt::prime_velocity(0.0));
    }

    #[test]
    fn axis_cap_guard_alone_rejects_nan_and_inf() {
        // Regression pin for the branchless cap guards in
        // `finite_velocity`/`finite_position`/
        // `plausible_angle_or_zero`: the `abs() <= cap`
        // comparison alone (no `is_finite` pre-check) must
        // keep an axis exactly at the cap, rest one just
        // past it, and rest NaN/+-inf exactly as before.
        let cap = PrimedTnt::MAX_PLAUSIBLE_VELOCITY;
        assert_eq!(
            PrimedTnt::finite_velocity(Vec3::new(cap, -cap, 0.5)),
            Vec3::new(cap, -cap, 0.5));
        assert_eq!(
            PrimedTnt::finite_velocity(
                Vec3::new(cap + 1.0, -(cap + 1.0), 1.0e308)),
            Vec3::ZERO);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                PrimedTnt::finite_velocity(Vec3::new(bad, bad, bad)),
                Vec3::ZERO,
                "velocity {bad}");
            assert_eq!(
                PrimedTnt::finite_position(Vec3::new(bad, bad, bad)),
                Vec3::ZERO,
                "position {bad}");
            assert_eq!(
                PrimedTnt::plausible_angle_or_zero(bad), 0.0,
                "angle {bad}");
        }
        // A kept -0.0 stays -0.0 (bit-exact, as with the
        // old two-check guard), and the world-border axis
        // is kept while one past it rests.
        let v = PrimedTnt::finite_velocity(Vec3::new(-0.0, 0.0, -0.0));
        assert_eq!(v.x.to_bits(), (-0.0_f64).to_bits());
        assert_eq!(v.z.to_bits(), (-0.0_f64).to_bits());
        assert_eq!(
            PrimedTnt::finite_position(Vec3::new(3.0e7, -3.0e7, 0.5)),
            Vec3::new(3.0e7, -3.0e7, 0.5));
        assert_eq!(
            PrimedTnt::finite_position(
                Vec3::new(30_000_001.0, -30_000_001.0, 0.5)),
            Vec3::new(0.0, 0.0, 0.5));
        assert_eq!(
            PrimedTnt::plausible_angle_or_zero(
                PrimedTnt::MAX_PLAUSIBLE_ANGLE),
            PrimedTnt::MAX_PLAUSIBLE_ANGLE);
        assert_eq!(
            PrimedTnt::plausible_angle_or_zero(
                PrimedTnt::MAX_PLAUSIBLE_ANGLE + 1.0),
            0.0);
    }

    #[test]
    fn bounds_at_is_the_size_box_on_the_feet() {
        let pos = Vec3::new(0.5, 64.0, 0.5);
        let h = PrimedTnt::SIZE / 2.0;
        assert_eq!(
            PrimedTnt::bounds_at(pos),
            Aabb::new(
                Vec3::new(0.5 - h, 64.0, 0.5 - h),
                Vec3::new(0.5 + h, 64.0 + PrimedTnt::SIZE, 0.5 + h),
            )
        );
        assert_eq!(PrimedTnt::EYE_HEIGHT, f64::from(0.15_f32));
        // A corrupt non-finite position yields a finite box
        // (bad axis at 0), never a NaN box that collides
        // with nothing and poisons Aabb math.
        let b = PrimedTnt::bounds_at(
            Vec3::new(f64::NAN, 64.0, f64::INFINITY));
        assert_eq!(b, PrimedTnt::bounds_at(Vec3::new(0.0, 64.0, 0.0)));
        // A finite-but-astronomical axis recovers the same
        // way instead of collapsing the box to a point
        // (ulp at 1e308 dwarfs SIZE); a world-border
        // coordinate itself is kept, box width intact.
        let b = PrimedTnt::bounds_at(
            Vec3::new(1.0e308, -1.0e308, 0.5));
        assert_eq!(b, PrimedTnt::bounds_at(Vec3::new(0.0, 0.0, 0.5)));
        let b = PrimedTnt::bounds_at(Vec3::new(3.0e7, 64.0, -3.0e7));
        assert_eq!(
            b,
            Aabb::new(
                Vec3::new(3.0e7 - h, 64.0, -3.0e7 - h),
                Vec3::new(3.0e7 + h, 64.0 + PrimedTnt::SIZE, -3.0e7 + h),
            )
        );
    }

    #[test]
    fn finite_position_recovers_corrupt_axes_for_the_tick() {
        // The recovery `tick_among` applies to the stored
        // position before moving: corrupt axes rest at 0
        // (so `position + moved` can land somewhere real),
        // plausible and world-border axes are kept exactly,
        // and the box derived afterwards is the same box
        // `bounds_at` already produced for the raw input.
        for (raw, kept) in [
            (Vec3::new(f64::NAN, 64.0, f64::INFINITY),
             Vec3::new(0.0, 64.0, 0.0)),
            (Vec3::new(1.0e308, -1.0e308, 0.5),
             Vec3::new(0.0, 0.0, 0.5)),
            (Vec3::new(3.0e7, 64.0, -3.0e7),
             Vec3::new(3.0e7, 64.0, -3.0e7)),
            (Vec3::new(0.5, 64.0, -0.5),
             Vec3::new(0.5, 64.0, -0.5)),
        ] {
            assert_eq!(PrimedTnt::finite_position(raw), kept);
            assert_eq!(
                PrimedTnt::bounds_at(PrimedTnt::finite_position(raw)),
                PrimedTnt::bounds_at(raw));
        }
    }

    #[test]
    fn take_stuck_discards_reversing_or_amplifying_multiplier() {
        let tnt_stuck = |stuck: Vec3| PrimedTnt {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            id: 0,
            position: Vec3::ZERO,
            previous: Vec3::ZERO,
            velocity: Vec3::new(1.0, -1.0, 2.0),
            ticks: 0,
            fuse: PrimedTnt::DEFAULT_FUSE,
            on_ground: false,
            fall_distance: 0.0,
            stuck,
            in_water: false,
            water_splash: false,
            owner: None,
            guest: None,
            no_gravity: false,
            power: PrimedTnt::DEFAULT_POWER,
            used_portal: false,
            block_state: None,
        };
        // The real vanilla setters are accepted exactly,
        // spent, and zero the velocity for the stuck move:
        // cobweb, and powder snow at the 1.5 maximum.
        for real in [Vec3::new(0.25, 0.05, 0.25),
                     Vec3::new(0.9, PrimedTnt::MAX_STUCK_MULTIPLIER, 0.9)] {
            let mut tnt = tnt_stuck(real);
            assert_eq!(tnt.take_stuck(), Some(real));
            assert_eq!(tnt.stuck, Vec3::ZERO);
            assert_eq!(tnt.velocity, Vec3::ZERO);
        }
        // Corrupt multipliers no vanilla setter writes are
        // discarded like the non-finite ones: a negative
        // component would reverse that axis of the move, and
        // one past the powder-snow maximum would amplify it
        // (a wanted 0.01 under 100 still lands a
        // plausible-looking 1.0, so the displacement cap in
        // `stuck_scaled` alone cannot catch it). Discarding
        // clears the multiplier and keeps the velocity: no
        // real stuck move happened.
        for bad in [Vec3::new(-0.25, 0.05, 0.25),
                    Vec3::new(0.25, -1.5, 0.25),
                    Vec3::new(100.0, 0.05, 0.25),
                    Vec3::new(0.9, 1.500_001, 0.9),
                    Vec3::new(f64::NAN, 0.05, 0.25),
                    Vec3::new(0.25, f64::INFINITY, 0.25)] {
            let mut tnt = tnt_stuck(bad);
            assert_eq!(tnt.take_stuck(), None, "stuck {bad:?}");
            assert_eq!(tnt.stuck, Vec3::ZERO);
            assert_eq!(tnt.velocity, Vec3::new(1.0, -1.0, 2.0));
        }
    }

    #[test]
    fn stuck_scaled_overflow_falls_back_unscaled() {
        // Real cobweb / powder-snow multipliers scale exactly.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(1.0, -1.0, 2.0),
                Vec3::new(0.25, 0.05, 0.25)),
            Vec3::new(0.25, -0.05, 0.5));
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(1.0, -1.0, 1.0),
                Vec3::new(0.9, 1.5, 0.9)),
            Vec3::new(0.9, -1.5, 0.9));
        // A huge finite multiplier is corrupt state the
        // non-finite guard in `take_stuck` cannot see: it
        // overflows the scaled components to infinity, so
        // each overflowing component falls back to its
        // unscaled value instead of poisoning the position;
        // a component that scales finitely still scales, and
        // a zero component stays zero.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(10.0, 0.0, -2.0),
                Vec3::new(1.0e308, 1.0e308, 0.25)),
            Vec3::new(10.0, 0.0, -0.5));
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(-10.0, -10.0, 1.0),
                Vec3::new(1.0e308, 1.0e308, 1.0e308)),
            Vec3::new(-10.0, -10.0, 1.0));
    }

    #[test]
    fn stuck_scaled_non_finite_wanted_rests() {
        // A corrupt non-finite wanted component must not ride
        // the overflow fallback back into the move: the
        // fallback is the unscaled value, which is the same
        // NaN/inf, so that component rests instead. Finite
        // components still scale exactly, including a zero
        // multiplier on a finite component.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(f64::NAN, f64::INFINITY, 2.0),
                Vec3::new(0.25, 0.05, 0.25)),
            Vec3::new(0.0, 0.0, 0.5));
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(f64::NEG_INFINITY, 1.0, f64::NAN),
                Vec3::new(0.0, 0.0, 0.0)),
            Vec3::new(0.0, 0.0, 0.0));
    }

    #[test]
    fn stuck_scaled_finite_astronomical_falls_back() {
        // A huge finite multiplier whose product stays finite
        // (1e300 on a wanted 10 is a finite 1e301, not an
        // overflow) must not bypass the plausible-velocity
        // cap every other per-tick displacement obeys: that
        // component falls back to its unscaled value, while a
        // component scaling plausibly still scales exactly.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(10.0, 0.0, -2.0),
                Vec3::new(1.0e300, 1.0e300, 0.25)),
            Vec3::new(10.0, 0.0, -0.5));
        // An astronomical `wanted` scaled down by a real
        // cobweb multiplier is still astronomical, and its
        // unscaled fallback is the same corrupt value, so
        // that component rests; a plausible component in the
        // same move still scales.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(1.0e308, -1.0, 1.0e308),
                Vec3::new(0.25, 0.05, 1.0e308)),
            Vec3::new(0.0, -0.05, 0.0));
        // Exactly at the plausible cap the scaled move is
        // kept, matching `finite_velocity`.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(PrimedTnt::MAX_PLAUSIBLE_VELOCITY, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 1.0)),
            Vec3::new(PrimedTnt::MAX_PLAUSIBLE_VELOCITY, 0.0, 0.0));
    }

    #[test]
    fn stuck_scaled_reversing_or_amplifying_multiplier_falls_back() {
        // The second line in `stuck_scaled` repeats
        // `take_stuck`'s range guard: a reversing or
        // amplifying multiplier whose product stays
        // plausible (so the displacement cap cannot see
        // it) falls back to the unscaled component instead
        // of moving backwards or amplified, while a real
        // component in the same move still scales exactly.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(1.0, -1.0, 0.01),
                Vec3::new(-0.25, 0.05, 100.0)),
            Vec3::new(1.0, -0.05, 0.01));
        // Exactly at the powder-snow maximum it scales;
        // just past it, it falls back unscaled.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(2.0, 2.0, 2.0),
                Vec3::new(
                    PrimedTnt::MAX_STUCK_MULTIPLIER,
                    1.500_001,
                    0.25)),
            Vec3::new(3.0, 2.0, 0.5));
        // A non-finite multiplier component is outside
        // the range too and falls back the same way.
        assert_eq!(
            PrimedTnt::stuck_scaled(
                Vec3::new(1.0, 1.0, 1.0),
                Vec3::new(f64::NAN, 0.25, f64::INFINITY)),
            Vec3::new(1.0, 0.25, 1.0));
    }

    #[test]
    fn grid_point_files_the_recovered_position() {
        use horizon_client::join_seq::Joined;
        let tnt_at = |position: Vec3| PrimedTnt {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            id: 0,
            position,
            previous: position,
            velocity: Vec3::ZERO,
            ticks: 0,
            fuse: PrimedTnt::DEFAULT_FUSE,
            on_ground: false,
            fall_distance: 0.0,
            stuck: Vec3::ZERO,
            in_water: false,
            water_splash: false,
            owner: None,
            guest: None,
            no_gravity: false,
            power: PrimedTnt::DEFAULT_POWER,
            used_portal: false,
            block_state: None,
        };
        // A corrupt axis is filed where the tick/bounds
        // recovery puts the TNT (0), not in the saturated
        // cell the raw axis casts to.
        assert_eq!(
            tnt_at(Vec3::new(f64::NAN, 64.0, f64::INFINITY))
                .grid_point(),
            Some([0.0, 64.0, 0.0]));
        assert_eq!(
            tnt_at(Vec3::new(1.0e308, -1.0e308, 0.5)).grid_point(),
            Some([0.0, 0.0, 0.5]));
        // Plausible and world-border positions file exactly.
        assert_eq!(
            tnt_at(Vec3::new(3.0e7, 64.0, -3.0e7)).grid_point(),
            Some([3.0e7, 64.0, -3.0e7]));
        assert_eq!(
            tnt_at(Vec3::new(0.5, 64.0, -0.5)).grid_point(),
            Some([0.5, 64.0, -0.5]));
    }

    #[test]
    fn corrupt_fall_distance_recovers_before_landing() {
        // Plausible falls are kept exactly, up to the cap;
        // non-finite, negative, and astronomical stored
        // values are corrupt state and rest at 0.
        assert_eq!(PrimedTnt::finite_fall_distance(0.0), 0.0);
        // A kept -0.0 stays -0.0 and one past the cap rests,
        // exactly as with the old `is_finite` pre-check.
        assert_eq!(
            PrimedTnt::finite_fall_distance(-0.0).to_bits(),
            (-0.0_f64).to_bits());
        assert_eq!(
            PrimedTnt::finite_fall_distance(
                PrimedTnt::MAX_PLAUSIBLE_VELOCITY + 1.0),
            0.0);
        assert_eq!(PrimedTnt::finite_fall_distance(2.5), 2.5);
        assert_eq!(
            PrimedTnt::finite_fall_distance(
                PrimedTnt::MAX_PLAUSIBLE_VELOCITY),
            PrimedTnt::MAX_PLAUSIBLE_VELOCITY);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY,
                    -1.0, 1.0e308] {
            assert_eq!(
                PrimedTnt::finite_fall_distance(bad), 0.0,
                "fall {bad}");
        }
        let tnt_with_fall = |fall_distance: f64, on_ground: bool| {
            PrimedTnt {
                attachment_lifetime: Default::default(),
                rotation: [0.0, 0.0],
                join: Default::default(),
                id: 0,
                position: Vec3::ZERO,
                previous: Vec3::ZERO,
                velocity: Vec3::ZERO,
                ticks: 0,
                fuse: PrimedTnt::DEFAULT_FUSE,
                on_ground,
                fall_distance,
                stuck: Vec3::ZERO,
                in_water: false,
                water_splash: false,
                owner: None,
                guest: None,
                no_gravity: false,
                power: PrimedTnt::DEFAULT_POWER,
                used_portal: false,
                block_state: None,
            }
        };
        // A corrupt +inf fall must not land as `Some(inf)`
        // for the caller's fallOn/HIT_GROUND, and the
        // powder-snow subject must not read it as a fall
        // past the 2.5-block solidity threshold.
        let mut tnt = tnt_with_fall(f64::INFINITY, true);
        assert_eq!(tnt.powder_snow_subject().fall_distance, 0.0);
        assert_eq!(tnt.check_fall_damage(0.0), None);
        assert_eq!(tnt.fall_distance, 0.0);
        // A negative or NaN stored fall must not offset or
        // swallow this tick's real downward step.
        let mut tnt = tnt_with_fall(-100.0, false);
        assert_eq!(tnt.check_fall_damage(-1.0), None);
        assert_eq!(tnt.fall_distance, 1.0);
        let mut tnt = tnt_with_fall(f64::NAN, false);
        assert_eq!(tnt.check_fall_damage(-0.5), None);
        assert_eq!(tnt.fall_distance, 0.5);
        // A corrupt downward step must not re-poison the
        // healed fall: NaN/+-inf, a finite step that narrows
        // to -inf as f32, and a finite astronomical step all
        // add nothing, so no `Some(inf)`/astronomical landing
        // and the stored fall stays at its healed value.
        for bad in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN,
                    -1.0e308, -1.0e30] {
            let mut tnt = tnt_with_fall(0.0, true);
            assert_eq!(tnt.check_fall_damage(bad), None,
                "moved_y {bad}");
            assert_eq!(tnt.fall_distance, 0.0);
            let mut tnt = tnt_with_fall(2.5, false);
            assert_eq!(tnt.check_fall_damage(bad), None,
                "moved_y {bad}");
            assert_eq!(tnt.fall_distance, 2.5);
        }
        // A real step on a near-cap fall lands at the cap,
        // never past the plausible bound.
        let mut tnt = tnt_with_fall(
            PrimedTnt::MAX_PLAUSIBLE_VELOCITY, true);
        assert_eq!(
            tnt.check_fall_damage(-1.0),
            Some(PrimedTnt::MAX_PLAUSIBLE_VELOCITY));
        // A real fall still lands with its exact value and
        // is forgotten afterwards.
        let mut tnt = tnt_with_fall(3.0, true);
        assert_eq!(tnt.check_fall_damage(0.0), Some(3.0));
        assert_eq!(tnt.fall_distance, 0.0);
        // The same fall read while in water must not land:
        // water already forgot it, so a positive fall beside
        // `in_water` is inconsistent state, not a fallOn /
        // HIT_GROUND waiting to post on the pool floor. A
        // downward step in water still adds nothing and
        // keeps the stored fall until the landing reset
        // heals it; out of water the identical state above
        // lands `Some(3.0)`.
        let mut tnt = tnt_with_fall(3.0, false);
        tnt.in_water = true;
        assert_eq!(tnt.check_fall_damage(-1.0), None);
        assert_eq!(tnt.fall_distance, 3.0);
        tnt.on_ground = true;
        assert_eq!(tnt.check_fall_damage(-1.0), None);
        assert_eq!(tnt.fall_distance, 0.0);
    }

    #[test]
    fn spent_fuse_tick_clears_stale_water_splash() {
        let mut tnt = PrimedTnt {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            id: 0,
            position: Vec3::ZERO,
            previous: Vec3::ZERO,
            velocity: Vec3::ZERO,
            ticks: 0,
            fuse: 0,
            on_ground: false,
            fall_distance: 0.0,
            stuck: Vec3::ZERO,
            in_water: true,
            water_splash: true,
            owner: None,
            guest: None,
            no_gravity: false,
            power: PrimedTnt::DEFAULT_POWER,
            used_portal: false,
            block_state: None,
        };
        // A spent fuse skips the fluid step
        // (`fluid_update_due(0)` is false), so the tick
        // records `None`: last tick's splash must not
        // persist as if it fired again on the defensive
        // re-tick. `in_water` is state, not an event, and
        // stays for the fall verdict.
        assert!(!PrimedTnt::fluid_update_due(tnt.fuse));
        tnt.record_water_splash(None);
        assert!(!tnt.water_splash);
        assert!(tnt.in_water);
        // A fluid step that does run records its own
        // verdict exactly, both ways.
        tnt.record_water_splash(Some(true));
        assert!(tnt.water_splash);
        tnt.record_water_splash(Some(false));
        assert!(!tnt.water_splash);
    }
}

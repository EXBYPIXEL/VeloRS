//! Entity.move ordering around collision, support, landing and movement effects.
//!
//! Honest wiring state: `MoverType`, `horizontal_axis_blocked` and
//! `scale_by_block_speed` have live production callers (move_gate,
//! fireworks, tnt, player). The `move_entity` orchestrator with its
//! `EntityMoveWorld` provider trait, `CollisionFlags` and movement
//! history has no production caller yet (only the unit tests below),
//! so those items are `pub(crate)` until an integrator wires a real
//! caller; this module alone does not make entity movement live.
use crate::{movement_emission::MovementEmission, registry::BlockStateId};
use horizon_core::{geometry::Vec3, position::BlockPos};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoverType {
    SelfMovement,
    Player,
    Piston,
    ShulkerBox,
    Shulker,
}
#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)] // parked until integrator wires a production caller
pub(crate) struct CollisionFlags {
    pub horizontal: bool,
    pub vertical: bool,
    pub below: bool,
    pub minor: bool,
}
/// One recorded move: `from`/`to` are the positions actually travelled
/// between, while `original` is the movement handed to collision
/// (after piston limiting, the stuck multiplier and edge back-off,
/// before collision truncates it) -- `checkInsideBlocks` reads it
/// only for the axis step order, which must match the order collision
/// itself used. A merged pair in [`MovementHistory::add`] has no
/// single original movement left, so it carries `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // parked until integrator wires a production caller
pub(crate) struct MovementRecord {
    pub from: Vec3,
    pub to: Vec3,
    pub original: Option<Vec3>,
}
#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // parked until integrator wires a production caller
pub(crate) struct MovementHistory {
    records: VecDeque<MovementRecord>,
}
impl MovementHistory {
    pub fn records(&self) -> &VecDeque<MovementRecord> {
        &self.records
    }
    pub fn add(&mut self, record: MovementRecord) {
        if self.records.len() >= 100 {
            // Merge the oldest pair in place: drop the first record
            // and rewrite the new front (the former second) into the
            // merged one (`from` of the first, its own `to`, no
            // single `original`), with the remaining order untouched.
            // Popping both records and pushing the merged one back
            // copied three 80-byte records on every add once the
            // history sat at its cap, which is every move from then
            // on; this copies only the first record's `from`, and
            // `pop_front`/`front_mut` address the ring head directly
            // instead of paying the bounds-checked wrap arithmetic
            // of indexing `[0]` and `[1]` on that same hot path.
            // No observer can run between the pop and the rewrite
            // (plain `Copy` records, no callbacks), so the final
            // state is identical to rewriting before the pop.
            let first_from = self
                .records
                .pop_front()
                .expect("history at cap has a front record")
                .from;
            let second = self
                .records
                .front_mut()
                .expect("history at cap has a second record");
            second.from = first_from;
            second.original = None;
        }
        self.records.push_back(record);
    }
    pub fn clear(&mut self) {
        self.records.clear();
    }
}
/// The provider retains entity fields so callbacks can mutate them. Hooks below
/// are native phase boundaries; bind collision, support, landing, restitution
/// and emission hooks to their corresponding world modules.
#[allow(dead_code)] // parked until integrator wires a production caller
pub(crate) trait EntityMoveWorld {
    type Error;
    fn no_physics(&self) -> bool;
    fn position(&self) -> Vec3;
    fn set_position(&mut self, position: Vec3) -> Result<(), Self::Error>;
    /// `Entity.recordMovement`: the one recording path for every move,
    /// physics or not. The provider stores the record (its
    /// [`MovementHistory::add`]); `move_entity` never records twice.
    fn record_movement(
        &mut self,
        mover: MoverType,
        record: MovementRecord,
    ) -> Result<(), Self::Error>;
    fn collision_flags(&self) -> CollisionFlags;
    fn set_collision_flags(&mut self, flags: CollisionFlags);
    fn limit_piston_movement(&mut self, movement: Vec3) -> Result<Vec3, Self::Error>;
    fn stuck_multiplier(&self) -> Vec3;
    fn set_stuck_multiplier(&mut self, value: Vec3);
    fn velocity(&mut self) -> Result<Vec3, Self::Error>;
    fn set_velocity(&mut self, value: Vec3) -> Result<(), Self::Error>;
    fn back_off_edge(&mut self, movement: Vec3, mover: MoverType) -> Result<Vec3, Self::Error>;
    fn collide(&mut self, movement: Vec3) -> Result<Vec3, Self::Error>;
    fn fall_distance(&self) -> f64;
    /// FALLDAMAGE_RESETTING blocks and WATER fluids, entity collision context.
    /// Vanilla clips from the projected point ahead of the entity back
    /// to its current position (`from` is ahead, `to` is the position),
    /// not the other way round; voxel traversal is directional, so the
    /// reversed ray can hit a different block (or miss) when the segment
    /// starts inside a resetting block/fluid. Return true for non-MISS.
    fn fall_reset_clip(&mut self, from: Vec3, to: Vec3) -> Result<bool, Self::Error>;
    fn reset_fall_distance(&mut self) -> Result<(), Self::Error>;
    fn locally_authoritative(&mut self) -> Result<bool, Self::Error>;
    fn set_on_ground_with_movement(
        &mut self,
        below: bool,
        horizontal: bool,
        movement: Vec3,
    ) -> Result<(), Self::Error>;
    fn minor_horizontal_collision(&mut self, movement: Vec3) -> Result<bool, Self::Error>;
    fn legacy_on_position(&mut self) -> Result<BlockPos, Self::Error>;
    fn block_state(&mut self, p: BlockPos) -> Result<BlockStateId, Self::Error>;
    fn on_ground(&mut self) -> Result<bool, Self::Error>;
    fn check_fall_damage(
        &mut self,
        dy: f64,
        on_ground: bool,
        state: BlockStateId,
        p: BlockPos,
    ) -> Result<(), Self::Error>;
    fn removed(&mut self) -> Result<bool, Self::Error>;
    fn can_simulate(&mut self) -> Result<bool, Self::Error>;
    fn restitute(
        &mut self,
        state: BlockStateId,
        collided_x: bool,
        collided_z: bool,
        resolved: Vec3,
    ) -> Result<(), Self::Error>;
    fn client_side(&mut self) -> Result<bool, Self::Error>;
    fn movement_emission(&mut self) -> Result<MovementEmission, Self::Error>;
    fn passenger(&mut self) -> Result<bool, Self::Error>;
    fn apply_movement_emission(
        &mut self,
        emission: MovementEmission,
        resolved: Vec3,
        p: BlockPos,
        state: BlockStateId,
    ) -> Result<(), Self::Error>;
    fn block_speed_factor(&mut self) -> Result<f32, Self::Error>;
}
fn java_zero(v: Vec3) -> bool {
    // Java `movement.equals(Vec3.ZERO)` is `Double.compare` per
    // component, so -0.0 does NOT equal +0.0: a piston move limited to
    // (-0,-0,-0) proceeds through stuck consumption, collision, flags,
    // emission and block-speed scaling instead of returning early.
    // horizon-core's `Vec3: PartialEq` already has exactly those
    // semantics, so delegate to it rather than `== 0.0` per component.
    v == Vec3::ZERO
}
/// `Entity.move`: horizontal collision is the negation of `Mth.equal(double, double)`.
#[inline]
pub fn horizontal_axis_blocked(a: f64, b: f64) -> bool {
    // The double overload's epsilon is the double literal 1.0E-5;
    // widening the float overload's 1.0E-5F (9.999999747e-6) would
    // report a delta in between as blocked when Java calls it equal.
    // One comparison covers NaN too: `NaN < epsilon` is false, so
    // its negation reports blocked, exactly like the explicit
    // `delta >= epsilon || delta.is_nan()` form.
    !((b - a).abs() < 1.0e-5)
}
/// Release behavior; native IDE-only invalid-simulation assertions and profiler
/// callbacks do not form part of this gameplay transition.
#[allow(dead_code)] // parked until integrator wires a production caller
pub(crate) fn move_entity<W: EntityMoveWorld>(
    world: &mut W,
    mover: MoverType,
    mut movement: Vec3,
) -> Result<(), W::Error> {
    if world.no_physics() {
        let from = world.position();
        let to = from.add_vector(movement);
        world.set_position(to)?;
        world.record_movement(
            mover,
            MovementRecord {
                from,
                to,
                original: Some(movement),
            },
        )?;
        world.set_collision_flags(CollisionFlags::default());
        return Ok(());
    }
    if mover == MoverType::Piston {
        movement = world.limit_piston_movement(movement)?;
        if java_zero(movement) {
            return Ok(());
        }
    }
    // Vanilla spends `stuckSpeedMultiplier` only inside the length
    // gate: reset to ZERO and velocity zeroed solely when
    // lengthSqr > 1.0e-7 (the live boat/TNT copies of this step keep
    // the same shape). A sub-threshold multiplier therefore lingers
    // untouched into a later move instead of being silently dropped.
    let stuck = world.stuck_multiplier();
    if stuck.length_squared() > 1.0e-7 {
        if mover != MoverType::Piston {
            movement = movement.multiply(stuck);
        }
        world.set_stuck_multiplier(Vec3::ZERO);
        world.set_velocity(Vec3::ZERO)?;
    }
    movement = world.back_off_edge(movement, mover)?;
    let resolved = world.collide(movement)?;
    let length = resolved.length_squared();
    if length > 1.0e-7 || movement.length_squared() - length < 1.0e-7 {
        if world.fall_distance() != 0.0 && length >= 1.0 {
            // Vanilla reuses `d` -- the resolved movement's
            // lengthSqr, held in `length` here -- in
            // `Math.min(d, 8.0)`, it does not take the square root
            // first: a 2-block fall projects the clip start 4 blocks
            // ahead (past the landing point), and the 8-block cap is
            // already reached at a sqrt(8)-block move. Preserve that
            // quirk instead of scaling by `resolved.length()`.
            let distance = length.min(8.0);
            let position = world.position();
            let ahead = position.add_vector(resolved.normalize().scale(distance));
            // ClipContext(ahead, position, ...): the ray runs back
            // toward the entity, as in vanilla.
            if world.fall_reset_clip(ahead, position)? {
                world.reset_fall_distance()?;
            }
        }
        let from = world.position();
        let to = from.add_vector(resolved);
        // Vanilla order: setPos first, then recordMovement, and the
        // record's `original` is `movement` as handed to collision
        // (post piston-limit/stuck/back-off), not the resolved
        // displacement: `applyEffectsFromBlocks`/`checkInsideBlocks`
        // sweeps `from`->`to` in the axis step order of `original`,
        // matching collision's own ordering, and a collision that
        // truncates the larger horizontal axis would flip that order
        // if the resolved delta were recorded instead. The actual
        // displacement travelled is already carried by `from`/`to`;
        // only a merged pair in `MovementHistory::add` has `None`.
        world.set_position(to)?;
        world.record_movement(
            mover,
            MovementRecord {
                from,
                to,
                original: Some(movement),
            },
        )?;
    }
    let x = horizontal_axis_blocked(movement.x, resolved.x);
    let z = horizontal_axis_blocked(movement.z, resolved.z);
    let mut flags = world.collision_flags();
    flags.horizontal = x || z;
    // Vanilla refreshes `verticalCollision`/`verticalCollisionBelow`
    // unconditionally, alongside `horizontalCollision`; only the
    // `setOnGroundWithMovement` call below is gated. Gating the flag
    // refresh too would leave a stale vertical flag from an earlier
    // move in place on a zero-y, non-authoritative move, and the
    // restitution guard further down would then fire (or miss a
    // fresh step-up collision) on that stale value.
    flags.vertical = movement.y != resolved.y;
    flags.below = flags.vertical && movement.y < 0.0;
    world.set_collision_flags(flags);
    // Java `movement.y != 0.0`, not `abs() > 0.0`: a NaN y counts as
    // nonzero, so the onGround refresh still runs for a NaN-y move
    // that is not locally authoritative.
    if movement.y != 0.0 || world.locally_authoritative()? {
        world.set_on_ground_with_movement(flags.below, flags.horizontal, resolved)?;
    }
    // Vanilla gates `minorHorizontalCollision` on the
    // `horizontalCollision` field this move just set:
    // `setOnGroundWithMovement` writes that same value back and
    // `isHorizontalCollisionMinor` mutates no collision field, so
    // neither the gate nor the `minor` write below needs to re-ask
    // the provider. Re-reading twice per move only paid two extra
    // provider calls and let a torn read pair a stale horizontal
    // flag with this move's vertical/below flags. The restitution
    // guard further down still re-reads, because the fall-damage
    // and removal callbacks in between can mutate the fields.
    let minor = if flags.horizontal {
        world.minor_horizontal_collision(resolved)?
    } else {
        false
    };
    flags.minor = minor;
    world.set_collision_flags(flags);
    let p = world.legacy_on_position()?;
    let state = world.block_state(p)?;
    if world.locally_authoritative()? {
        let grounded = world.on_ground()?;
        world.check_fall_damage(resolved.y, grounded, state, p)?;
    }
    if world.removed()? {
        return Ok(());
    }
    // Horizon's guard reads the collision fields as they stand:
    // `verticalCollision` was refreshed unconditionally above, so a
    // zero-y move restitutes on a fresh step-up vertical collision
    // (resolved.y != 0) but never on a stale flag from an earlier
    // move. Gating on `movement.y != 0.0` here would skip the former.
    if world.can_simulate()? {
        // One snapshot for the guard: vanilla reads both collision
        // fields of the same entity state, so asking the provider
        // twice could pair a vertical flag from one state with a
        // horizontal flag from another, and costs a second provider
        // call on every vertical-false move.
        let flags = world.collision_flags();
        if flags.vertical || flags.horizontal {
            world.restitute(state, x, z, resolved)?;
        }
    }
    if !world.client_side()? || world.locally_authoritative()? {
        let emission = world.movement_emission()?;
        if emission.anything() && !world.passenger()? {
            world.apply_movement_emission(emission, resolved, p, state)?;
        }
    }
    let factor = world.block_speed_factor()?;
    let velocity = scale_by_block_speed(world.velocity()?, factor);
    world.set_velocity(velocity)
}
/// The last step of `Entity.move`: the horizontal velocity is multiplied by
/// `getBlockSpeedFactor()` (soul sand, honey), the vertical one is untouched.
/// Every kind of entity ends its move here, so the player and the mobs share
/// this one definition.
///
/// A block speed factor is a non-negative retention ratio (vanilla:
/// 0.4 on soul sand/honey, 0.9 on powder snow, 1.0 elsewhere; a
/// data-driven edit may legitimately exceed 1.0 for a fast block).
/// A negative or non-finite factor is corrupt table data, not a
/// slow block: left through, NaN/infinity poisoned the horizontal
/// velocity for every later move (the live TNT caller stores the
/// result straight back) and a negative factor reversed it. Corrupt
/// factors read as no slowing (1.0), the same fallback the stuck
/// scaling applies to a corrupt multiplier.
///
/// Speed: 1.0 is the overwhelmingly common factor (every block but
/// soul sand/honey/powder snow), so it returns the velocity
/// untouched instead of paying two multiplies per entity per move;
/// a corrupt factor reads as 1.0, so it takes the same untouched
/// return rather than multiplying through by 1.0. The general path
/// builds the result directly rather than multiplying y by 1.0,
/// which also keeps y bit-exact.
#[inline]
pub fn scale_by_block_speed(velocity: Vec3, factor: f32) -> Vec3 {
    if factor == 1.0 || !factor.is_finite() || factor < 0.0 {
        return velocity;
    }
    let factor = f64::from(factor);
    Vec3::new(velocity.x * factor, velocity.y, velocity.z * factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recording provider: every hook appends its name so the tests pin
    /// `Entity.move`'s phase ordering, not just its final position.
    struct Mock {
        no_physics: bool,
        authoritative: bool,
        pos: Vec3,
        vel: Vec3,
        flags: CollisionFlags,
        stuck: Vec3,
        history: MovementHistory,
        resolved: Vec3,
        events: Vec<&'static str>,
        ground_args: Option<(bool, bool)>,
        fall_dy: Option<f64>,
        restitute_args: Option<(bool, bool)>,
        fall_distance_value: f64,
        clip_args: Option<(Vec3, Vec3)>,
        clip_hit: bool,
        flag_reads: std::cell::Cell<usize>,
        torn_flags_on_read: Option<(usize, CollisionFlags)>,
    }
    impl Mock {
        fn new(resolved: Vec3) -> Self {
            Self {
                no_physics: false,
                authoritative: true,
                pos: Vec3::ZERO,
                vel: Vec3::new(2.0, 3.0, 4.0),
                flags: CollisionFlags::default(),
                stuck: Vec3::ZERO,
                history: MovementHistory::default(),
                resolved,
                events: Vec::new(),
                ground_args: None,
                fall_dy: None,
                restitute_args: None,
                fall_distance_value: 0.0,
                clip_args: None,
                clip_hit: false,
                flag_reads: std::cell::Cell::new(0),
                torn_flags_on_read: None,
            }
        }
    }
    impl EntityMoveWorld for Mock {
        type Error = ();
        fn no_physics(&self) -> bool { self.no_physics }
        fn position(&self) -> Vec3 { self.pos }
        fn set_position(&mut self, p: Vec3) -> Result<(), ()> {
            self.events.push("set_position"); self.pos = p; Ok(())
        }
        fn record_movement(&mut self, _: MoverType, record: MovementRecord)
            -> Result<(), ()> {
            self.events.push("record");
            self.history.add(record);
            Ok(())
        }
        fn collision_flags(&self) -> CollisionFlags {
            let read = self.flag_reads.get() + 1;
            self.flag_reads.set(read);
            match self.torn_flags_on_read {
                Some((on_read, flags)) if on_read == read => flags,
                _ => self.flags,
            }
        }
        fn set_collision_flags(&mut self, f: CollisionFlags) { self.flags = f; }
        fn limit_piston_movement(&mut self, m: Vec3) -> Result<Vec3, ()> {
            self.events.push("limit_piston"); Ok(m)
        }
        fn stuck_multiplier(&self) -> Vec3 { self.stuck }
        fn set_stuck_multiplier(&mut self, v: Vec3) { self.stuck = v; }
        fn velocity(&mut self) -> Result<Vec3, ()> { Ok(self.vel) }
        fn set_velocity(&mut self, v: Vec3) -> Result<(), ()> {
            self.events.push("set_velocity"); self.vel = v; Ok(())
        }
        fn back_off_edge(&mut self, m: Vec3, _: MoverType) -> Result<Vec3, ()> {
            self.events.push("back_off"); Ok(m)
        }
        fn collide(&mut self, _: Vec3) -> Result<Vec3, ()> {
            self.events.push("collide"); Ok(self.resolved)
        }
        fn fall_distance(&self) -> f64 { self.fall_distance_value }
        fn fall_reset_clip(&mut self, from: Vec3, to: Vec3) -> Result<bool, ()> {
            self.clip_args = Some((from, to));
            self.events.push("fall_clip"); Ok(self.clip_hit)
        }
        fn reset_fall_distance(&mut self) -> Result<(), ()> {
            self.events.push("reset_fall"); Ok(())
        }
        fn locally_authoritative(&mut self) -> Result<bool, ()> {
            Ok(self.authoritative)
        }
        fn set_on_ground_with_movement(&mut self, below: bool, horiz: bool, _: Vec3)
            -> Result<(), ()> {
            self.ground_args = Some((below, horiz));
            self.events.push("on_ground"); Ok(())
        }
        fn minor_horizontal_collision(&mut self, _: Vec3) -> Result<bool, ()> {
            self.events.push("minor"); Ok(true)
        }
        fn legacy_on_position(&mut self) -> Result<BlockPos, ()> { Ok(BlockPos::ZERO) }
        fn block_state(&mut self, _: BlockPos) -> Result<BlockStateId, ()> {
            Ok(BlockStateId(0))
        }
        fn on_ground(&mut self) -> Result<bool, ()> { Ok(true) }
        fn check_fall_damage(&mut self, dy: f64, grounded: bool, _: BlockStateId,
            _: BlockPos) -> Result<(), ()> {
            assert!(grounded);
            self.fall_dy = Some(dy);
            self.events.push("fall_damage"); Ok(())
        }
        fn removed(&mut self) -> Result<bool, ()> { Ok(false) }
        fn can_simulate(&mut self) -> Result<bool, ()> { Ok(true) }
        fn restitute(&mut self, _: BlockStateId, x: bool, z: bool, _: Vec3)
            -> Result<(), ()> {
            self.restitute_args = Some((x, z));
            self.events.push("restitute"); Ok(())
        }
        fn client_side(&mut self) -> Result<bool, ()> { Ok(false) }
        fn movement_emission(&mut self) -> Result<MovementEmission, ()> {
            Ok(MovementEmission::All)
        }
        fn passenger(&mut self) -> Result<bool, ()> { Ok(false) }
        fn apply_movement_emission(&mut self, _: MovementEmission, _: Vec3,
            _: BlockPos, _: BlockStateId) -> Result<(), ()> {
            self.events.push("emission"); Ok(())
        }
        fn block_speed_factor(&mut self) -> Result<f32, ()> { Ok(0.5) }
    }

    #[test]
    fn full_move_orders_phases_and_scales_horizontal_velocity_last() {
        // Asked (1,-1,0.25), collision resolves to (0,0,0.25): x and y blocked.
        let mut w = Mock::new(Vec3::new(0.0, 0.0, 0.25));
        w.stuck = Vec3::new(1.0, 1.0, 1.0);
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(1.0, -1.0, 0.25))
            .unwrap();
        assert_eq!(w.pos, Vec3::new(0.0, 0.0, 0.25));
        assert!(w.flags.horizontal && w.flags.vertical && w.flags.below && w.flags.minor);
        assert_eq!(w.stuck, Vec3::ZERO);
        // Stuck zeroed velocity, then block-speed factor 0.5 scales x/z only.
        assert_eq!(w.vel, Vec3::ZERO);
        assert_eq!(w.history.records().len(), 1);
        assert_eq!(
            *w.history.records().front().unwrap(),
            MovementRecord {
                from: Vec3::ZERO,
                to: Vec3::new(0.0, 0.0, 0.25),
                // The pre-collision movement collision was handed,
                // not the (0,0,0.25) displacement it resolved to.
                original: Some(Vec3::new(1.0, -1.0, 0.25)),
            }
        );
        assert_eq!(
            w.events,
            ["set_velocity", "back_off", "collide", "set_position", "record",
             "on_ground", "minor", "fall_damage", "restitute", "emission",
             "set_velocity"]
        );
        assert_eq!(w.ground_args, Some((true, true)));
        assert_eq!(w.fall_dy, Some(0.0));
        assert_eq!(w.restitute_args, Some((true, false)));
    }

    #[test]
    fn no_physics_move_records_once_and_clears_collision_flags() {
        // The no-physics branch goes through the same single
        // recordMovement path as a physics move: one history record,
        // no collision phases, all four flags cleared.
        let mut w = Mock::new(Vec3::ZERO);
        w.no_physics = true;
        w.flags = CollisionFlags {
            horizontal: true,
            vertical: true,
            below: true,
            minor: true,
        };
        move_entity(&mut w, MoverType::Player, Vec3::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(w.pos, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(w.events, ["set_position", "record"]);
        assert_eq!(w.history.records().len(), 1);
        assert_eq!(
            *w.history.records().front().unwrap(),
            MovementRecord {
                from: Vec3::ZERO,
                to: Vec3::new(1.0, 2.0, 3.0),
                original: Some(Vec3::new(1.0, 2.0, 3.0)),
            }
        );
        assert!(!w.flags.horizontal && !w.flags.vertical
            && !w.flags.below && !w.flags.minor);
    }

    #[test]
    fn sub_threshold_stuck_multiplier_is_retained_without_zeroing_velocity() {
        // lengthSqr = 1.0e-8 <= 1.0e-7: the gate never trips, so
        // vanilla leaves stuckSpeedMultiplier in place for a later
        // move and neither scales the movement nor zeroes velocity.
        // Collision resolves the full request, so the move records.
        let mut w = Mock::new(Vec3::new(1.0, -1.0, 0.0));
        w.stuck = Vec3::new(1.0e-4, 0.0, 0.0);
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(1.0, -1.0, 0.0))
            .unwrap();
        assert_eq!(w.stuck, Vec3::new(1.0e-4, 0.0, 0.0));
        // Velocity untouched by the stuck gate; only the final
        // block-speed factor (0.5) scales x/z.
        assert_eq!(w.vel, Vec3::new(1.0, 3.0, 2.0));
        assert_eq!(
            w.history.records().front().unwrap().original,
            Some(Vec3::new(1.0, -1.0, 0.0))
        );
        assert_eq!(w.events.first(), Some(&"back_off"));
    }

    #[test]
    fn recorded_original_is_the_pre_collision_movement_not_the_resolved() {
        // Asked (2,-2,0) with a 0.5 stuck multiplier: the move that
        // collides is (1,-1,0) and collision truncates x to 0.5, so
        // the history's original is the reshaped attempt handed to
        // collision (1,-1,0) -- neither the pre-stuck request
        // (2,-2,0) nor the displacement actually travelled (0.5,-1,0).
        let mut w = Mock::new(Vec3::new(0.5, -1.0, 0.0));
        w.stuck = Vec3::new(0.5, 0.5, 0.5);
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(2.0, -2.0, 0.0))
            .unwrap();
        assert_eq!(w.pos, Vec3::new(0.5, -1.0, 0.0));
        assert_eq!(
            *w.history.records().front().unwrap(),
            MovementRecord {
                from: Vec3::ZERO,
                to: Vec3::new(0.5, -1.0, 0.0),
                original: Some(Vec3::new(1.0, -1.0, 0.0)),
            }
        );
        // Flags compare the reshaped movement: x blocked, y not.
        assert!(w.flags.horizontal && !w.flags.vertical && !w.flags.below);
    }

    #[test]
    fn truncated_record_original_keeps_the_requested_movement() {
        // No stuck multiplier: asked (2,0,0), collision resolves to
        // (0.25,0,0). The record's `from`/`to` carry the actual
        // displacement, while `original` keeps the requested (2,0,0)
        // so checkInsideBlocks sweeps in collision's axis order.
        let mut w = Mock::new(Vec3::new(0.25, 0.0, 0.0));
        w.pos = Vec3::new(10.0, 64.0, -3.0);
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(2.0, 0.0, 0.0))
            .unwrap();
        let record = *w.history.records().front().unwrap();
        assert_eq!(record.from, Vec3::new(10.0, 64.0, -3.0));
        assert_eq!(record.to, Vec3::new(10.25, 64.0, -3.0));
        assert_eq!(record.original, Some(Vec3::new(2.0, 0.0, 0.0)));
    }

    #[test]
    fn piston_move_limited_to_zero_returns_before_collision() {
        let mut w = Mock::new(Vec3::ZERO);
        move_entity(&mut w, MoverType::Piston, Vec3::ZERO).unwrap();
        assert_eq!(w.events, ["limit_piston"]);
        assert_eq!(w.pos, Vec3::ZERO);
    }

    #[test]
    fn piston_move_limited_to_negative_zero_does_not_return_early() {
        // `Vec3.equals` is Double.compare, so (-0,-0,-0) != ZERO and
        // the move runs in full: the stuck multiplier is consumed
        // (velocity zeroed, movement itself unscaled for PISTON),
        // position is set/recorded, and emission + block-speed run.
        let mut w = Mock::new(Vec3::ZERO);
        w.stuck = Vec3::new(0.5, 0.5, 0.5);
        move_entity(&mut w, MoverType::Piston, Vec3::new(-0.0, -0.0, -0.0)).unwrap();
        assert_eq!(w.stuck, Vec3::ZERO);
        assert_eq!(w.vel, Vec3::ZERO);
        assert_eq!(w.history.records().len(), 1);
        assert_eq!(
            w.events,
            ["limit_piston", "set_velocity", "back_off", "collide",
             "set_position", "record", "on_ground", "fall_damage",
             "emission", "set_velocity"]
        );
    }

    #[test]
    fn nan_y_move_refreshes_vertical_flags_without_authority() {
        // Java `movement.y != 0.0` is true for NaN, so even a
        // non-authoritative NaN-y move refreshes verticalCollision
        // (NaN != 0.0 resolved), below stays false (NaN < 0 is false),
        // onGround is written, and restitution reads the fresh flag.
        // The position gate stays shut: lengthSqr is NaN, so neither
        // comparison trips and nothing is set or recorded.
        let mut w = Mock::new(Vec3::ZERO);
        w.authoritative = false;
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(0.0, f64::NAN, 0.0))
            .unwrap();
        assert_eq!(w.pos, Vec3::ZERO);
        assert!(w.history.records().is_empty());
        assert!(!w.flags.horizontal && w.flags.vertical
            && !w.flags.below && !w.flags.minor);
        assert_eq!(w.ground_args, Some((false, false)));
        assert_eq!(w.fall_dy, None);
        assert_eq!(w.restitute_args, Some((false, false)));
        assert_eq!(
            w.events,
            ["back_off", "collide", "on_ground", "restitute", "emission",
             "set_velocity"]
        );
        assert_eq!(w.vel, Vec3::new(1.0, 3.0, 2.0));
    }

    #[test]
    fn zero_y_move_with_fresh_vertical_collision_still_restitutes() {
        // Asked (0,0,0), collision resolves to (0,0.5,0) (step-up):
        // movement.y == 0 but the authoritative refresh sets
        // verticalCollision (0 != 0.5) with below=false, and Horizon's
        // restitution guard reads that field as-is -- no nonzero-y
        // precondition. Horizontal stays false, so minor is skipped.
        let mut w = Mock::new(Vec3::new(0.0, 0.5, 0.0));
        move_entity(&mut w, MoverType::SelfMovement, Vec3::ZERO).unwrap();
        assert_eq!(w.pos, Vec3::new(0.0, 0.5, 0.0));
        assert!(!w.flags.horizontal && w.flags.vertical
            && !w.flags.below && !w.flags.minor);
        assert_eq!(w.ground_args, Some((false, false)));
        assert_eq!(w.fall_dy, Some(0.5));
        assert_eq!(w.restitute_args, Some((false, false)));
        assert_eq!(
            w.events,
            ["back_off", "collide", "set_position", "record", "on_ground",
             "fall_damage", "restitute", "emission", "set_velocity"]
        );
        // Only the final block-speed factor (0.5) scales x/z.
        assert_eq!(w.vel, Vec3::new(1.0, 3.0, 2.0));
    }

    #[test]
    fn zero_y_non_authoritative_move_clears_stale_vertical_flags() {
        // Vanilla refreshes verticalCollision/verticalCollisionBelow
        // unconditionally; only setOnGroundWithMovement is gated on
        // `movement.y != 0.0 || isLocalInstanceAuthoritative()`. A
        // zero-y, non-authoritative move that collides with nothing
        // must therefore clear stale vertical/below flags left by an
        // earlier move, skip the onGround refresh, and not restitute
        // on the stale flag.
        let mut w = Mock::new(Vec3::new(1.0, 0.0, 0.0));
        w.authoritative = false;
        w.flags = CollisionFlags {
            horizontal: false,
            vertical: true,
            below: true,
            minor: false,
        };
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(1.0, 0.0, 0.0))
            .unwrap();
        assert_eq!(w.pos, Vec3::new(1.0, 0.0, 0.0));
        assert!(!w.flags.horizontal && !w.flags.vertical
            && !w.flags.below && !w.flags.minor);
        assert_eq!(w.ground_args, None);
        assert_eq!(w.fall_dy, None);
        assert_eq!(w.restitute_args, None);
        assert_eq!(
            w.events,
            ["back_off", "collide", "set_position", "record",
             "emission", "set_velocity"]
        );
    }

    #[test]
    fn fall_reset_clip_runs_from_projected_point_back_to_position() {
        // Falling 2 blocks from y=10 with fall distance banked:
        // vanilla builds ClipContext(position +
        // normalized*min(lengthSqr,8), position,
        // FALLDAMAGE_RESETTING, WATER, entity) -- the scale is the
        // squared length (min(4,8) = 4), not the length, so the ray
        // starts at the projected point (0,6,0), past the (0,8,0)
        // landing point, and runs back to the current position
        // (0,10,0) -- not position -> ahead. A hit resets fall
        // distance before the position is set.
        let mut w = Mock::new(Vec3::new(0.0, -2.0, 0.0));
        w.pos = Vec3::new(0.0, 10.0, 0.0);
        w.fall_distance_value = 5.0;
        w.clip_hit = true;
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(0.0, -2.0, 0.0))
            .unwrap();
        assert_eq!(
            w.clip_args,
            Some((Vec3::new(0.0, 6.0, 0.0), Vec3::new(0.0, 10.0, 0.0)))
        );
        assert_eq!(w.pos, Vec3::new(0.0, 8.0, 0.0));
        assert_eq!(
            w.events,
            ["back_off", "collide", "fall_clip", "reset_fall",
             "set_position", "record", "on_ground", "fall_damage",
             "emission", "set_velocity"]
        );
        // Cap: a 4-block fall has lengthSqr 16, so the scale is
        // min(16, 8) = 8 and the clip starts at y=2, even though
        // the entity itself only lands at y=6.
        let mut w = Mock::new(Vec3::new(0.0, -4.0, 0.0));
        w.pos = Vec3::new(0.0, 10.0, 0.0);
        w.fall_distance_value = 5.0;
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(0.0, -4.0, 0.0))
            .unwrap();
        assert_eq!(
            w.clip_args,
            Some((Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 10.0, 0.0)))
        );
        assert_eq!(w.pos, Vec3::new(0.0, 6.0, 0.0));
    }

    #[test]
    fn history_merges_oldest_pair_at_cap() {
        let mut h = MovementHistory::default();
        for i in 0..101 {
            let v = Vec3::new(f64::from(i), 0.0, 0.0);
            h.add(MovementRecord { from: v, to: v, original: Some(v) });
        }
        assert_eq!(h.records().len(), 100);
        let first = h.records().front().unwrap();
        assert_eq!(first.from.x, 0.0);
        assert_eq!(first.to.x, 1.0);
        assert!(first.original.is_none());
    }

    #[test]
    fn history_merge_keeps_remaining_order_across_repeated_merges() {
        // Distinguishable `from`/`to` per record, so a merge that
        // swapped them, dropped the wrong record, or disturbed the
        // records behind the merged pair would show. Record i runs
        // from x=i to x=1000+i; after 102 adds the cap merges have
        // folded records 0, 1 and 2 into the front record, record
        // 3 follows it untouched, and record 101 is the back.
        let mut h = MovementHistory::default();
        for i in 0..102 {
            let from = Vec3::new(f64::from(i), 0.0, 0.0);
            let to = Vec3::new(1000.0 + f64::from(i), 0.0, 0.0);
            h.add(MovementRecord { from, to, original: Some(from) });
        }
        assert_eq!(h.records().len(), 100);
        let front = h.records().front().unwrap();
        assert_eq!(front.from.x, 0.0);
        assert_eq!(front.to.x, 1002.0);
        assert!(front.original.is_none());
        let second = &h.records()[1];
        assert_eq!(second.from.x, 3.0);
        assert_eq!(second.to.x, 1003.0);
        assert_eq!(second.original, Some(Vec3::new(3.0, 0.0, 0.0)));
        let back = h.records().back().unwrap();
        assert_eq!(back.from.x, 101.0);
        assert_eq!(back.to.x, 1101.0);
    }

    #[test]
    fn history_merge_stays_correct_across_ring_buffer_wrap() {
        // 250 adds fold records 1..=150 into the front record one
        // merge at a time, advancing the VecDeque head past its
        // capacity so the ring wraps; the merged front, the record
        // behind it and the back must still be exactly the records
        // the pre-wrap merges produced, with no record lost,
        // duplicated or reordered at the wrap.
        let mut h = MovementHistory::default();
        for i in 0..250 {
            let from = Vec3::new(f64::from(i), 0.0, 0.0);
            let to = Vec3::new(1000.0 + f64::from(i), 0.0, 0.0);
            h.add(MovementRecord { from, to, original: Some(from) });
        }
        assert_eq!(h.records().len(), 100);
        let front = h.records().front().unwrap();
        assert_eq!(front.from.x, 0.0);
        assert_eq!(front.to.x, 1150.0);
        assert!(front.original.is_none());
        let second = &h.records()[1];
        assert_eq!(second.from.x, 151.0);
        assert_eq!(second.to.x, 1151.0);
        assert_eq!(second.original, Some(Vec3::new(151.0, 0.0, 0.0)));
        let back = h.records().back().unwrap();
        assert_eq!(back.from.x, 249.0);
        assert_eq!(back.to.x, 1249.0);
        // Every record behind the merged front is consecutive.
        for (i, record) in (151..250).zip(h.records().iter().skip(1)) {
            assert_eq!(record.from.x, f64::from(i));
            assert_eq!(record.to.x, 1000.0 + f64::from(i));
        }
    }

    #[test]
    fn horizontal_blocked_matches_mth_equal_negation() {
        assert!(!horizontal_axis_blocked(1.0, 1.0));
        assert!(!horizontal_axis_blocked(0.0, 5.0e-6));
        // Between the float epsilon 1.0E-5F widened to double
        // (9.999999747e-6) and the double epsilon 1.0E-5: Java's
        // double overload still calls this equal, so not blocked.
        // Exactly 1.0E-5 is blocked (`equal` is a strict `<`).
        assert!(!horizontal_axis_blocked(0.0, 9.9999999e-6));
        assert!(horizontal_axis_blocked(0.0, 1.0e-5));
        assert!(horizontal_axis_blocked(0.0, 1.0e-4));
        assert!(horizontal_axis_blocked(f64::NAN, 0.0));
        assert!(horizontal_axis_blocked(0.0, f64::INFINITY));
        // inf - inf is NaN, so even identical infinities block.
        assert!(horizontal_axis_blocked(f64::INFINITY, f64::INFINITY));
        assert_eq!(
            scale_by_block_speed(Vec3::new(2.0, 3.0, 4.0), 0.5),
            Vec3::new(1.0, 3.0, 2.0)
        );
    }

    #[test]
    fn corrupt_block_speed_factor_does_not_poison_or_reverse_velocity() {
        // Regression: the factor comes from the data-driven
        // movement-properties table (live TNT caller stores the
        // scaled velocity straight back), so a corrupt entry must
        // not turn the horizontal velocity NaN/infinite or reverse
        // it; it reads as no slowing. Legitimate factors keep
        // scaling exactly, including 0.0 (full stop) and a
        // fast-block factor above 1.0.
        let velocity = Vec3::new(2.0, 3.0, -4.0);
        for corrupt in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.4] {
            assert_eq!(scale_by_block_speed(velocity, corrupt), velocity);
        }
        // The corrupt-factor identity is bit-exact, like the 1.0
        // fast path: signed zeros and infinities pass through.
        let exotic = Vec3::new(-0.0, f64::INFINITY, -4.0);
        assert_eq!(scale_by_block_speed(exotic, f32::NAN), exotic);
        // -0.0 is not corrupt (it is finite and not < 0.0), so it
        // still scales: 2.0 * -0.0 = -0.0 and -4.0 * -0.0 = 0.0.
        assert_eq!(
            scale_by_block_speed(velocity, -0.0),
            Vec3::new(-0.0, 3.0, 0.0)
        );
        // `Vec3` equality is Double.compare, so the stopped z
        // component keeps its sign: -4.0 * 0.0 is -0.0, as in Java.
        assert_eq!(
            scale_by_block_speed(velocity, 0.0),
            Vec3::new(0.0, 3.0, -0.0)
        );
        assert_eq!(
            scale_by_block_speed(velocity, 1.5),
            Vec3::new(3.0, 3.0, -6.0)
        );
    }

    #[test]
    fn block_speed_factor_one_is_exact_identity() {
        // Regression guard for the 1.0 fast path (the common
        // no-slowing block): the velocity comes back bit-exact,
        // including signed zeros and infinities that a multiply
        // round-trip would also preserve only by luck of IEEE
        // rules, and y is never touched by any factor.
        let velocity = Vec3::new(-0.0, f64::INFINITY, 4.0);
        assert_eq!(scale_by_block_speed(velocity, 1.0), velocity);
        assert_eq!(
            scale_by_block_speed(velocity, 0.5),
            Vec3::new(-0.0, f64::INFINITY, 2.0)
        );
    }

    #[test]
    fn minor_collision_gate_uses_local_flags_without_rereading_provider() {
        // Asked (1,0,0), collision resolves to (0,0,0): horizontal
        // collision, so the minor check runs. The only provider
        // flag reads a move needs are the initial one (preserving
        // the previous `minor` until it is overwritten) and the
        // restitution snapshot after the fall-damage/removal
        // callbacks; the minor gate and write use the local flags
        // this move set, as vanilla's field reads do, instead of
        // re-asking the provider twice in between.
        let mut w = Mock::new(Vec3::ZERO);
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(1.0, 0.0, 0.0))
            .unwrap();
        assert!(w.flags.horizontal && w.flags.minor);
        assert!(w.events.contains(&"minor"));
        assert_eq!(w.flag_reads.get(), 2);
    }

    #[test]
    fn restitution_guard_reads_one_consistent_collision_flag_snapshot() {
        // Asked (1,0,0), collision resolves to (0,0,0): horizontal
        // collision only. The provider's flags change on the third
        // read -- the read the old guard used for `horizontal`
        // after reading `vertical` separately -- so a torn pair
        // (vertical from read 2, horizontal from read 3) would skip
        // restitution. The guard must snapshot once, like vanilla
        // reading both fields of the same entity state.
        let mut w = Mock::new(Vec3::ZERO);
        w.torn_flags_on_read = Some((3, CollisionFlags::default()));
        move_entity(&mut w, MoverType::SelfMovement, Vec3::new(1.0, 0.0, 0.0))
            .unwrap();
        assert_eq!(w.restitute_args, Some((true, false)));
        assert_eq!(w.flag_reads.get(), 2);
    }
}

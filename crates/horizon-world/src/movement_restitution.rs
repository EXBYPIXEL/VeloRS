//! Native post-collision restitution, including lazy bounce queries and effects.
//!
//! Horizon copy (`Entity.restituteMovementAfterCollisions`) harmonized to
//! Bedrock at the bottom of this file: the Bedrock server keeps entity
//! velocity and the landed-on block as plain values (no registry-bound
//! `BlockStateId` or movement-properties bundle on that path), so
//! [`bedrock_restitute_movement`] runs the copied ordering over those values
//! and [`bedrock_block_bounce_restitution`] owns the name-known vanilla
//! coefficients until the bundle is bound in production.
use crate::registry::BlockStateId;
use horizon_core::{geometry::Vec3, position::BlockPos};
use std::convert::Infallible;

pub struct RestitutionInput {
    pub block: BlockStateId,
    pub collided_x: bool,
    pub collided_z: bool,
    pub vertical_collision: bool,
    pub collision_below: bool,
    pub living: bool,
    pub resolved_movement: Vec3,
    pub fall_distance: f64,
}
pub trait RestitutionWorld {
    type Error;
    fn suppressing_bounce(&mut self) -> Result<bool, Self::Error>;
    fn entity_bounciness(&mut self) -> Result<f64, Self::Error>;
    fn velocity(&mut self) -> Result<Vec3, Self::Error>;
    fn effective_gravity(&mut self) -> Result<f64, Self::Error>;
    fn block_suppresses_bounce(&mut self, block: BlockStateId) -> Result<bool, Self::Error>;
    fn block_bounce_restitution(&mut self, block: BlockStateId) -> Result<f32, Self::Error>;
    fn air_drag(&mut self) -> Result<f32, Self::Error>;
    fn movement_support_position(&mut self) -> Result<BlockPos, Self::Error>;
    /// `Block.bounceOn`: the entity bounced off `block`; `movement` is what the bounce leaves
    /// it, and the answer is what it keeps (a block part may change it).
    fn bounce_on(
        &mut self,
        block: BlockStateId,
        position: BlockPos,
        fall_distance: f64,
        movement: Vec3,
    ) -> Result<Vec3, Self::Error>;
    fn bounce_event(&mut self) -> Result<(), Self::Error>;
    /// Native field write after bounce callbacks and before setting velocity.
    fn mark_position_for_sync(&mut self);
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Self::Error>;
}
/// A bounce coefficient is a restitution ratio: vanilla values lie in
/// `[0, 1]` and the entity attribute may legitimately exceed 1, but a
/// negative or non-finite coefficient is corrupt data, not a bounce.
/// Left through, NaN/infinity poisoned the reflected velocity forever
/// (`velocity.y = NaN` on an ordinary landing, since `java_max`
/// propagates NaN like `Math.max`) and a negative entity bounciness
/// reflected a wall hit back *into* the wall, amplified, without ever
/// emitting. Corrupt coefficients read as no bounce, so the collided
/// axis simply zeroes like an ordinary collision.
fn sanitize_bounce(coefficient: f64) -> f64 {
    if coefficient.is_finite() && coefficient > 0.0 {
        coefficient
    } else {
        0.0
    }
}
/// The gravity/drag terms of the vertical bounce get the same corrupt-data
/// treatment as the coefficients: vanilla effective gravity is a finite
/// attribute value (negative is legitimate reversed gravity and is kept)
/// and air drag is a retention factor in `[0, 1]`. Left through, a NaN
/// gravity or drag poisoned `velocity.y` with NaN on an ordinary slime
/// landing (the slow-landing comparison is false against NaN, so the
/// bounce proceeded into the NaN formula), an infinite gravity read as
/// "too slow to bounce" and zeroed every landing, and a negative or
/// above-1 drag flipped or amplified the reflected velocity. Corrupt
/// gravity reads as no gravity and corrupt drag as no drag, so the
/// reflection itself still happens at the sanitized coefficient.
fn sanitize_gravity(gravity: f64) -> f64 {
    if gravity.is_finite() {
        gravity
    } else {
        0.0
    }
}
fn sanitize_air_drag(drag: f32) -> f64 {
    if drag.is_finite() {
        f64::from(drag).clamp(0.0, 1.0)
    } else {
        1.0
    }
}
/// The incoming velocity gets the same corrupt-data treatment: a
/// non-finite component is not movement a collision can reflect or
/// stop — left through, `velocity.x = -NaN * 0.0` stayed NaN on an
/// ordinary wall hit (and `-inf * 0.0` became NaN), and a NaN/`-inf`
/// fall speed bypassed the slow-landing check and left
/// `velocity.y` NaN/infinite on a slime landing, so the poisoned
/// axis survived every later collision. A corrupt component reads
/// as no movement on that axis; finite components are untouched, so
/// the copied ordering and its queries are unchanged for real input.
fn sanitize_velocity_component(component: f64) -> f64 {
    if component.is_finite() {
        component
    } else {
        0.0
    }
}
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if b.is_nan() {
        b
    } else if a == 0.0 && b == 0.0 {
        f64::from_bits(a.to_bits() & b.to_bits())
    } else {
        a.max(b)
    }
}
/// Provider errors preserve already performed effects; no rollback is attempted.
/// Call only when Entity.move's simulation/collision guards request restitution.
pub fn restitute_movement<W: RestitutionWorld>(
    world: &mut W,
    input: RestitutionInput,
) -> Result<(), W::Error> {
    let mut bounce = if world.suppressing_bounce()? {
        0.0
    } else {
        sanitize_bounce(world.entity_bounciness()?)
    };
    let raw_old = world.velocity()?;
    let old = Vec3::new(
        sanitize_velocity_component(raw_old.x),
        sanitize_velocity_component(raw_old.y),
        sanitize_velocity_component(raw_old.z),
    );
    let mut velocity = old;
    if input.collided_x {
        velocity.x = -old.x * bounce;
    }
    if input.collided_z {
        velocity.z = -old.z * bounce;
    }
    let mut emit = bounce > 0.0 && (input.collided_x || input.collided_z);
    if input.vertical_collision {
        if input.collision_below {
            if -old.y <= sanitize_gravity(world.effective_gravity()?)
                || world.suppressing_bounce()?
                || world.block_suppresses_bounce(input.block)?
            {
                // Horizon/vanilla zeroes only the vertical bounce here:
                // a horizontal reflection already made above still emits
                // `bounceOn` + the bounce event + sync (the parity oracle
                // compares those queries), so `emit` is not reset.
                bounce = 0.0;
            } else {
                let mut block = world.block_bounce_restitution(input.block)?;
                if !input.living {
                    block *= 0.8f32;
                }
                bounce = java_max(bounce, sanitize_bounce(f64::from(block)));
            }
        }
        let (gravity, drag) = if bounce > 0.0 {
            // A real collision truncates the wanted movement, so this
            // ratio lies in [0, 1]. The Bedrock item caller instead
            // hands the snap-to-floor delta, which is opposite-signed
            // when the item started below the floor top and can exceed
            // the wanted move; unclamped that gave negative gravity,
            // drag above 1 (or negative), and `old.y == 0` poisoned
            // the velocity with NaN. Valid inputs are unchanged.
            let fraction = if old.y == 0.0 {
                0.0
            } else {
                let fraction = input.resolved_movement.y / old.y;
                if fraction.is_nan() {
                    0.0
                } else {
                    fraction.clamp(0.0, 1.0)
                }
            };
            let gravity = fraction * sanitize_gravity(world.effective_gravity()?);
            let drag = 1.0 + fraction * (sanitize_air_drag(world.air_drag()?) - 1.0);
            emit = true;
            (gravity, drag)
        } else {
            (0.0, 1.0)
        };
        velocity.y = (gravity - old.y) * drag * bounce;
    }
    if emit {
        let position = world.movement_support_position()?;
        velocity = world.bounce_on(input.block, position, input.fall_distance, velocity)?;
        world.bounce_event()?;
        world.mark_position_for_sync();
    }
    world.set_velocity(velocity)
}

/// Vanilla `bounceRestitution` for the blocks whose coefficient is known by
/// Bedrock name alone: slime blocks bounce at 1.0 (Bedrock spells the block
/// `minecraft:slime`, Java `minecraft:slime_block`), shelf mushrooms at
/// 0.75 (Horizon's `bounceRestitution`, the same coefficient
/// `movement_properties::bedrock_coefficients` carries — missing here, a
/// landing on one read as 0 and never bounced even though `block_landing`
/// already plays its bounce reaction), and beds at 0.75 (the
/// single Bedrock `minecraft:bed`, Java's sixteen per-colour beds; the
/// 0.5 in Horizon's bed properties is `fallDistanceReduction`, not the
/// bounce — read as the bounce here, a bed returned only half the
/// landing velocity instead of three quarters, disagreeing with the
/// coefficient `movement_properties::bedrock_coefficients` carries).
/// Every other block is 0 until the movement-properties bundle supplies its
/// frozen coefficient; a foreign namespace never matches. The coefficient
/// is the block's, not the state's, so an embedded Bedrock state
/// (`minecraft:bed[color=...]`, the `block_name_with_state` form the live
/// server hands out) is stripped before matching — without that, a bed
/// always read as 0 and never bounced. The name boundary is the one
/// `movement_properties::bedrock_short` and `block_landing` apply: an
/// empty namespace (`:slime`) is the vanilla shorthand, not foreign, and
/// whitespace around the name (or before `[`) is formatting, not
/// identity — unhandled here, `:slime` hit the foreign-namespace return
/// and `minecraft:bed ` missed every arm, so both landed at 0 while the
/// movement table and the landing reaction read the same names as the
/// vanilla blocks.
pub fn bedrock_block_bounce_restitution(name: &str) -> f32 {
    let name = name.split('[').next().unwrap_or(name).trim();
    let short = match name
        .strip_prefix("minecraft:")
        .or_else(|| name.strip_prefix(':'))
    {
        Some(short) if !short.contains(':') => short,
        Some(_) => return 0.0,
        None if name.contains(':') => return 0.0,
        None => name,
    };
    match short {
        "slime" | "slime_block" => 1.0,
        "shelf_mushroom" => 0.75,
        "bed"
        | "white_bed"
        | "orange_bed"
        | "magenta_bed"
        | "light_blue_bed"
        | "yellow_bed"
        | "lime_bed"
        | "pink_bed"
        | "gray_bed"
        | "light_gray_bed"
        | "cyan_bed"
        | "purple_bed"
        | "blue_bed"
        | "brown_bed"
        | "green_bed"
        | "red_bed"
        | "black_bed" => 0.75,
        _ => 0.0,
    }
}

/// Plain-value Bedrock inputs for [`bedrock_restitute_movement`]: the
/// velocity the collision move was made with, how far it actually got, and
/// the landed-on block's already-resolved bounce facts.
#[derive(Clone, Copy, Debug)]
pub struct BedrockRestitution {
    pub velocity: Vec3,
    pub resolved_movement: Vec3,
    pub collided_x: bool,
    pub collided_z: bool,
    pub vertical_collision: bool,
    pub collision_below: bool,
    pub living: bool,
    /// `Entity.isSuppressingBounce` (sneaking, for a living entity).
    pub suppressing_bounce: bool,
    /// `Entity.getBounciness` (the `minecraft:bounciness` attribute).
    pub entity_bounciness: f64,
    /// `Block.getBounceRestitution` of the landed-on block; see
    /// [`bedrock_block_bounce_restitution`] for the name-known table.
    pub block_bounce_restitution: f32,
    /// The landed-on block is in `#minecraft:suppresses_bounce`.
    pub block_suppresses_bounce: bool,
    pub effective_gravity: f64,
    pub air_drag: f32,
}

/// Outcome of [`bedrock_restitute_movement`]: the velocity to carry on, and
/// whether a bounce actually emitted (`bounceOn` + the bounce event), which
/// is what a caller keys its sync/grounded handling on.
#[derive(Clone, Copy, Debug)]
pub struct BedrockRestituted {
    pub velocity: Vec3,
    pub bounced: bool,
}

struct PlainRestitutionWorld {
    input: BedrockRestitution,
    velocity: Vec3,
    bounced: bool,
}
impl RestitutionWorld for PlainRestitutionWorld {
    type Error = Infallible;
    fn suppressing_bounce(&mut self) -> Result<bool, Infallible> {
        Ok(self.input.suppressing_bounce)
    }
    fn entity_bounciness(&mut self) -> Result<f64, Infallible> {
        Ok(self.input.entity_bounciness)
    }
    fn velocity(&mut self) -> Result<Vec3, Infallible> {
        Ok(self.input.velocity)
    }
    fn effective_gravity(&mut self) -> Result<f64, Infallible> {
        Ok(self.input.effective_gravity)
    }
    fn block_suppresses_bounce(&mut self, _: BlockStateId) -> Result<bool, Infallible> {
        Ok(self.input.block_suppresses_bounce)
    }
    fn block_bounce_restitution(&mut self, _: BlockStateId) -> Result<f32, Infallible> {
        Ok(self.input.block_bounce_restitution)
    }
    fn air_drag(&mut self) -> Result<f32, Infallible> {
        Ok(self.input.air_drag)
    }
    fn movement_support_position(&mut self) -> Result<BlockPos, Infallible> {
        // No block part answers `bounceOn` on the plain-value Bedrock path,
        // so the support position is never observed.
        Ok(BlockPos::default()) // origin; ZERO is test-support-only
    }
    fn bounce_on(
        &mut self,
        _: BlockStateId,
        _: BlockPos,
        _: f64,
        movement: Vec3,
    ) -> Result<Vec3, Infallible> {
        Ok(movement)
    }
    fn bounce_event(&mut self) -> Result<(), Infallible> {
        self.bounced = true;
        Ok(())
    }
    fn mark_position_for_sync(&mut self) {}
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Infallible> {
        self.velocity = velocity;
        Ok(())
    }
}

/// Run Horizon's `restituteMovementAfterCollisions` ordering over plain
/// Bedrock values. This is the single restitution owner for the Bedrock
/// paths that have no registry-bound world; callers must not re-derive the
/// bounce formula locally.
pub fn bedrock_restitute_movement(input: BedrockRestitution) -> BedrockRestituted {
    let mut world = PlainRestitutionWorld {
        input,
        velocity: input.velocity,
        bounced: false,
    };
    let _ = restitute_movement(
        &mut world,
        RestitutionInput {
            // The plain world answers every block query from `input`, so the
            // state id itself is never observed.
            block: BlockStateId(0),
            collided_x: input.collided_x,
            collided_z: input.collided_z,
            vertical_collision: input.vertical_collision,
            collision_below: input.collision_below,
            living: input.living,
            resolved_movement: input.resolved_movement,
            fall_distance: 0.0,
        },
    );
    BedrockRestituted {
        velocity: world.velocity,
        bounced: world.bounced,
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn falling(block: f32, living: bool) -> BedrockRestitution {
        BedrockRestitution {
            velocity: Vec3::new(0.0, -1.0, 0.0),
            resolved_movement: Vec3::new(0.0, -0.5, 0.0),
            collided_x: false,
            collided_z: false,
            vertical_collision: true,
            collision_below: true,
            living,
            suppressing_bounce: false,
            entity_bounciness: 0.0,
            block_bounce_restitution: block,
            block_suppresses_bounce: false,
            effective_gravity: 0.04,
            air_drag: 0.98,
        }
    }

    #[test]
    fn bedrock_names_carry_the_vanilla_coefficients() {
        assert_eq!(bedrock_block_bounce_restitution("minecraft:slime"), 1.0);
        assert_eq!(bedrock_block_bounce_restitution("slime_block"), 1.0);
        assert_eq!(bedrock_block_bounce_restitution("minecraft:bed"), 0.75);
        assert_eq!(bedrock_block_bounce_restitution("minecraft:white_bed"), 0.75);
        assert_eq!(bedrock_block_bounce_restitution("minecraft:stone"), 0.0);
        assert_eq!(bedrock_block_bounce_restitution("mod:slime_block"), 0.0);
        // Horizon's shelf mushroom bounces at 0.75, state form included;
        // a foreign namespace never matches.
        assert_eq!(
            bedrock_block_bounce_restitution("minecraft:shelf_mushroom"),
            0.75
        );
        assert_eq!(
            bedrock_block_bounce_restitution("minecraft:shelf_mushroom[size=large]"),
            0.75
        );
        assert_eq!(bedrock_block_bounce_restitution("mod:shelf_mushroom"), 0.0);
        // Embedded Bedrock state is the state's, not the block's: a bed
        // handed out as `minecraft:bed[...]` still bounces at 0.75.
        assert_eq!(
            bedrock_block_bounce_restitution(
                "minecraft:bed[color=14,head_piece_bit=1,occupied_bit=0]"
            ),
            0.75
        );
        assert_eq!(bedrock_block_bounce_restitution("minecraft:slime[]"), 1.0);
        assert_eq!(bedrock_block_bounce_restitution("mod:bed[color=0]"), 0.0);
        // Only the sixteen vanilla beds bounce; any other `*_bed` is 0.
        assert_eq!(bedrock_block_bounce_restitution("minecraft:black_bed"), 0.75);
        assert_eq!(bedrock_block_bounce_restitution("minecraft:flower_bed"), 0.0);
        // The shared name boundary: an empty namespace is the vanilla
        // shorthand and surrounding whitespace is formatting, exactly
        // as `movement_properties::bedrock_short` reads them; a second
        // colon is still not a vanilla name.
        assert_eq!(bedrock_block_bounce_restitution(":slime"), 1.0);
        assert_eq!(bedrock_block_bounce_restitution(" :bed[color=0]"), 0.75);
        assert_eq!(bedrock_block_bounce_restitution("minecraft:slime "), 1.0);
        assert_eq!(
            bedrock_block_bounce_restitution(" minecraft:shelf_mushroom [size=large]"),
            0.75
        );
        assert_eq!(bedrock_block_bounce_restitution("::slime"), 0.0);
        assert_eq!(bedrock_block_bounce_restitution("minecraft:mod:slime"), 0.0);
        assert_eq!(bedrock_block_bounce_restitution("mod:slime "), 0.0);
    }

    #[test]
    fn item_landing_on_a_state_named_bed_bounces() {
        // The production item path feeds the landed-on block's name
        // through the table above: a state-named bed must reach the
        // copied ordering as 0.75 (non-living: 0.6 effective), not 0.
        let input = falling(
            bedrock_block_bounce_restitution("minecraft:bed[color=14]"),
            false,
        );
        let out = bedrock_restitute_movement(input);
        assert!(out.bounced);
        assert!(out.velocity.y > 0.0);
        // Same path onto a shelf mushroom: 0.75 (non-living: 0.6
        // effective) must reach the ordering, not 0.
        let input = falling(
            bedrock_block_bounce_restitution("minecraft:shelf_mushroom"),
            false,
        );
        let out = bedrock_restitute_movement(input);
        assert!(out.bounced);
        let expected = (0.5 * 0.04 + 1.0)
            * (1.0 + 0.5 * (f64::from(0.98_f32) - 1.0))
            * f64::from(0.75_f32 * 0.8_f32);
        assert!((out.velocity.y - expected).abs() < 1e-12);
    }

    #[test]
    fn bed_bounce_is_three_quarters_not_the_fall_reduction_half() {
        // Regression: Horizon's bed properties carry bounceRestitution
        // 0.75 and fallDistanceReduction 0.5 (the pair
        // `movement_properties::bedrock_coefficients` returns); this
        // table read the 0.5 as the bounce, so a bed returned only
        // half the landing velocity instead of three quarters.
        for name in ["bed", "minecraft:white_bed", "minecraft:bed[color=14]"] {
            assert_eq!(bedrock_block_bounce_restitution(name), 0.75, "{name}");
        }
        // Non-living landing, half the tick resolved: effective
        // coefficient 0.75 * 0.8, not 0.5 * 0.8.
        let out = bedrock_restitute_movement(falling(
            bedrock_block_bounce_restitution("minecraft:bed"),
            false,
        ));
        let expected = (0.5 * 0.04 + 1.0)
            * (1.0 + 0.5 * (f64::from(0.98_f32) - 1.0))
            * f64::from(0.75_f32 * 0.8_f32);
        assert!(out.bounced);
        assert!((out.velocity.y - expected).abs() < 1e-12);
    }

    #[test]
    fn non_living_slime_bounce_is_scaled_and_emits() {
        // Item on slime: restitution 1.0 * 0.8, half the tick resolved, so
        // gravity/drag come back for the other half: (0.5*0.04 + 1) *
        // (1 + 0.5*(0.98-1)) * 0.8.
        let out = bedrock_restitute_movement(falling(1.0, false));
        let expected = (0.5 * 0.04 + 1.0) * (1.0 + 0.5 * (f64::from(0.98_f32) - 1.0)) * f64::from(1.0_f32 * 0.8_f32);
        assert!(out.bounced);
        assert!((out.velocity.y - expected).abs() < 1e-12);
        // Living entities keep the full block coefficient.
        let living = bedrock_restitute_movement(falling(1.0, true));
        assert!(living.bounced && living.velocity.y > out.velocity.y);
    }

    #[test]
    fn ordinary_suppressed_and_slow_landings_zero_y_without_emitting() {
        let stone = bedrock_restitute_movement(falling(0.0, false));
        assert_eq!(stone.velocity.y, 0.0);
        assert!(!stone.bounced);
        let mut suppressed = falling(1.0, true);
        suppressed.suppressing_bounce = true;
        let out = bedrock_restitute_movement(suppressed);
        assert_eq!(out.velocity.y, 0.0);
        assert!(!out.bounced);
        let mut slow = falling(1.0, false);
        slow.velocity.y = -0.04;
        slow.resolved_movement.y = -0.02;
        let out = bedrock_restitute_movement(slow);
        assert_eq!(out.velocity.y, 0.0);
        assert!(!out.bounced);
    }

    #[test]
    fn entity_bounciness_reflects_horizontal_collisions() {
        let mut input = falling(0.0, true);
        input.vertical_collision = false;
        input.collision_below = false;
        input.collided_x = true;
        input.velocity = Vec3::new(2.0, -1.0, 3.0);
        input.entity_bounciness = 0.5;
        let out = bedrock_restitute_movement(input);
        assert_eq!(out.velocity, Vec3::new(-1.0, -1.0, 3.0));
        assert!(out.bounced);
    }

    #[test]
    fn wall_hit_with_a_zeroed_landing_bounce_still_emits() {
        // Horizon/vanilla: entity bounciness reflects the wall hit and
        // the slow landing zeroes only the vertical bounce; the
        // horizontal bounce still emits bounceOn/event/sync.
        let mut input = falling(1.0, true);
        input.collided_x = true;
        input.entity_bounciness = 0.5;
        input.velocity = Vec3::new(2.0, -0.04, 0.0);
        input.resolved_movement = Vec3::new(1.0, -0.02, 0.0);
        let out = bedrock_restitute_movement(input);
        assert_eq!(out.velocity, Vec3::new(-1.0, 0.0, 0.0));
        assert!(out.bounced);
    }

    #[test]
    fn out_of_range_resolved_fraction_is_clamped_not_poisonous() {
        // Snap-to-floor from below the floor top: resolved movement
        // is opposite-signed, fraction clamps to 0 (full reflection
        // of the non-living slime bounce), not negative gravity.
        let mut input = falling(1.0, false);
        input.resolved_movement.y = 0.4;
        let out = bedrock_restitute_movement(input);
        assert!(out.bounced);
        assert_eq!(out.velocity.y, f64::from(1.0_f32 * 0.8_f32));
        // Resolved longer than the wanted move clamps to the whole
        // tick: gravity and drag come back in full.
        input.resolved_movement.y = -2.0;
        let out = bedrock_restitute_movement(input);
        let expected = (0.04 + 1.0) * f64::from(0.98_f32) * f64::from(1.0_f32 * 0.8_f32);
        assert!(out.bounced);
        assert!((out.velocity.y - expected).abs() < 1e-12);
        // No vertical velocity at all: no NaN, no invented bounce.
        let mut input = falling(0.0, true);
        input.collision_below = false;
        input.entity_bounciness = 0.5;
        input.velocity.y = 0.0;
        input.resolved_movement.y = 0.25;
        let out = bedrock_restitute_movement(input);
        assert_eq!(out.velocity.y, 0.0);
    }

    #[test]
    fn corrupt_bounce_coefficients_zero_the_axis_instead_of_poisoning_it() {
        // NaN block restitution on a fast landing: `java_max` propagates
        // NaN, so unsanitized this left `velocity.y = NaN` permanently.
        for block in [f32::NAN, f32::INFINITY, -0.5] {
            let out = bedrock_restitute_movement(falling(block, false));
            assert_eq!(out.velocity.y, 0.0, "block coefficient {block}");
            assert!(!out.bounced, "block coefficient {block}");
        }
        // NaN/negative entity bounciness on a wall hit: unsanitized the
        // NaN poisoned x and the negative reflected it back into the
        // wall amplified; both now read as an ordinary collision.
        for bounciness in [f64::NAN, f64::INFINITY, -0.5] {
            let mut input = falling(0.0, true);
            input.vertical_collision = false;
            input.collision_below = false;
            input.collided_x = true;
            input.velocity = Vec3::new(2.0, -1.0, 3.0);
            input.entity_bounciness = bounciness;
            let out = bedrock_restitute_movement(input);
            assert_eq!(
                out.velocity,
                Vec3::new(0.0, -1.0, 3.0),
                "entity bounciness {bounciness}"
            );
            assert!(!out.bounced, "entity bounciness {bounciness}");
        }
        // A legitimate above-1 entity bounciness is not clamped away.
        let mut input = falling(0.0, true);
        input.vertical_collision = false;
        input.collision_below = false;
        input.collided_x = true;
        input.velocity = Vec3::new(2.0, -1.0, 0.0);
        input.entity_bounciness = 1.5;
        let out = bedrock_restitute_movement(input);
        assert_eq!(out.velocity.x, -3.0);
        assert!(out.bounced);
    }

    #[test]
    fn corrupt_gravity_and_drag_do_not_poison_or_cancel_the_bounce() {
        // Non-living slime landing, half the tick resolved: the clean
        // bounce is (0.5*0.04 + 1) * 0.99 * 0.8 (see the scaled-bounce
        // test). Corrupt gravity/drag must degrade to no-gravity/no-drag
        // terms, never to a NaN velocity or a cancelled bounce.
        for gravity in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut input = falling(1.0, false);
            input.effective_gravity = gravity;
            let out = bedrock_restitute_movement(input);
            // Unsanitized, NaN gravity left velocity.y = NaN and
            // +infinity read as a slow landing and zeroed the bounce.
            assert!(out.bounced, "gravity {gravity}");
            let expected = 1.0 * (1.0 + 0.5 * (f64::from(0.98_f32) - 1.0)) * f64::from(1.0_f32 * 0.8_f32);
            assert!(
                (out.velocity.y - expected).abs() < 1e-12,
                "gravity {gravity}: {}",
                out.velocity.y
            );
        }
        for drag in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 2.0] {
            let mut input = falling(1.0, false);
            input.air_drag = drag;
            let out = bedrock_restitute_movement(input);
            // Unsanitized, NaN/infinite drag poisoned velocity.y and a
            // drag above 1 amplified the reflection past the impact.
            assert!(out.bounced, "air drag {drag}");
            let expected = (0.5 * 0.04 + 1.0) * f64::from(1.0_f32 * 0.8_f32);
            assert!(
                (out.velocity.y - expected).abs() < 1e-12,
                "air drag {drag}: {}",
                out.velocity.y
            );
        }
        // A negative drag clamps to full drag for the resolved fraction
        // instead of flipping the bounce back downward.
        let mut input = falling(1.0, false);
        input.air_drag = -1.0;
        let out = bedrock_restitute_movement(input);
        assert!(out.bounced);
        assert!((out.velocity.y - (0.5 * 0.04 + 1.0) * 0.5 * f64::from(1.0_f32 * 0.8_f32)).abs() < 1e-12);
        // Finite reversed gravity is legitimate and is not sanitized
        // away: it subtracts from the reflected velocity.
        let mut input = falling(1.0, false);
        input.effective_gravity = -0.04;
        let out = bedrock_restitute_movement(input);
        assert!(out.bounced);
        let expected = (0.5 * -0.04 + 1.0) * (1.0 + 0.5 * (f64::from(0.98_f32) - 1.0)) * f64::from(1.0_f32 * 0.8_f32);
        assert!((out.velocity.y - expected).abs() < 1e-12);
    }

    #[test]
    fn corrupt_velocity_components_zero_instead_of_surviving_the_collision() {
        for corrupt in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            // Ordinary wall hit (no bounciness): unsanitized,
            // `-corrupt * 0.0` is NaN, so the collided axis stayed
            // poisoned instead of stopping; the other axes are
            // finite movement and pass through untouched.
            let mut input = falling(0.0, true);
            input.vertical_collision = false;
            input.collision_below = false;
            input.collided_x = true;
            input.velocity = Vec3::new(corrupt, -1.0, 3.0);
            let out = bedrock_restitute_movement(input);
            assert_eq!(
                out.velocity,
                Vec3::new(0.0, -1.0, 3.0),
                "velocity.x {corrupt}"
            );
            assert!(!out.bounced, "velocity.x {corrupt}");
            // Slime landing at a corrupt fall speed: unsanitized, NaN
            // and -inf bypassed the slow-landing check and left
            // velocity.y NaN/infinite, +inf zeroed the bounce into
            // NaN. A corrupt component reads as no fall, so this is
            // the ordinary slow landing: y zeroes, nothing emits.
            let mut input = falling(1.0, false);
            input.velocity.y = corrupt;
            let out = bedrock_restitute_movement(input);
            assert_eq!(out.velocity.y, 0.0, "velocity.y {corrupt}");
            assert!(!out.bounced, "velocity.y {corrupt}");
        }
    }
}

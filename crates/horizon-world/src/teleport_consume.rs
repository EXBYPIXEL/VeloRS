//! Random teleport consumable: candidate draws, bounds and success effects.
//!
//! The `TeleportConsume` kernel below is Horizon's copy
//! (`TeleportRandomlyConsumeEffect.apply`: 16 attempts, diameter
//! draws on every axis, logical-height clamp, stop riding before
//! each attempt, success event/sound/particles, fall and impulse
//! reset). The Bedrock harmonization is the adapter at the bottom:
//! a plain-data host supplies the live player/world facts and
//! performs the Bedrock outputs (move packet, teleport cues,
//! sculk vibration), while candidate/landing decisions — border
//! clamp, loaded-chunk gate, downward ground search,
//! `checkPositionAndTeleport` collision/liquid/forbidden checks —
//! stay in this module as the single owner.
//!
//! Production caller: `src/server.rs::apply_consume_effects`
//! (`ConsumeEffect::TeleportRandomly` arm) wraps the player in a
//! `BedrockTeleportHost` and calls [`BedrockWorld::apply`]; the
//! decoded [`TeleportConsume`] itself comes from horizon-items'
//! `parse_consume_effect` and round-trips through
//! `ingredient_defaults`. The kernel trait and its draw source
//! below have no caller outside this module, so they are
//! crate-private; only the effect data, the host trait and
//! [`BedrockWorld`] are public. Host facts with defaults
//! (forbidden tags, fox identity, pre-attempt refusal) read as
//! vanilla-empty/false/allowed unless a host supplies them —
//! the current server host does not, so a datapack-filled
//! forbidden tag is not yet consulted in production.
use horizon_core::{
    geometry::Vec3,
    java_hash_map::{java_string_hash, java_string_hash_utf16},
    position::BlockPos,
    random::{InvalidBound, PositionalRandom, RandomSource, position_seed},
};
#[derive(Clone, Copy, Debug)]
pub struct TeleportConsume {
    pub diameter: f32,
    pub directional_particles: bool,
}
impl PartialEq for TeleportConsume {
    fn eq(&self, other: &Self) -> bool {
        let bits = |v: f32| if v.is_nan() { 0x7fc00000 } else { v.to_bits() };
        bits(self.diameter) == bits(other.diameter)
            && self.directional_particles == other.directional_particles
    }
}
pub(crate) trait TeleportConsumeWorld {
    type Error;
    type Level: Copy;
    type Random: Copy;
    type Source: RandomSource;
    fn position_field(&self) -> Vec3;
    fn get_random(&mut self) -> Result<Self::Random, Self::Error>;
    fn random_source(&mut self, random: Self::Random) -> &mut Self::Source;
    fn min_y(&mut self, level: Self::Level) -> Result<i32, Self::Error>;
    /// Native execution casts the supplied level to ServerLevel here.
    fn logical_height(&mut self, level: Self::Level) -> Result<i32, Self::Error>;
    fn is_passenger(&mut self) -> Result<bool, Self::Error>;
    fn stop_riding(&mut self) -> Result<(), Self::Error>;
    fn position(&mut self) -> Result<Vec3, Self::Error>;
    /// Horizon's mods (NeoForge's `EntityTeleportEvent.ItemConsumption`): before
    /// each attempt, after the user stopped riding. They may move `target`;
    /// false stops the effect without teleporting and without more draws.
    fn teleport_allowed(&mut self, target: &mut Vec3) -> Result<bool, Self::Error> {
        let _ = target;
        Ok(true)
    }
    /// showParticles=true and forbidden tag=CONSUMABLE_DOES_NOT_TELEPORT_TO.
    fn random_teleport(&mut self, position: Vec3) -> Result<bool, Self::Error>;
    /// Level TELEPORT event, old position, context containing this actor.
    fn teleport_event(&mut self, level: Self::Level, old_position: Vec3)
    -> Result<(), Self::Error>;
    fn is_fox(&self) -> bool;
    /// Fox sound/NEUTRAL when fox=true; chorus-fruit sound/PLAYERS otherwise.
    /// Native excluded entity is null and default volume/pitch are one.
    fn teleport_sound(
        &mut self,
        level: Self::Level,
        position: Vec3,
        fox: bool,
    ) -> Result<(), Self::Error>;
    fn block_position(&mut self) -> Result<BlockPos, Self::Error>;
    /// Native level event 2017, at the origin, carrying the packed offset.
    fn directional_particles(
        &mut self,
        level: Self::Level,
        origin: BlockPos,
        offset: i32,
    ) -> Result<(), Self::Error>;
    fn reset_fall_distance(&mut self) -> Result<(), Self::Error>;
    fn reset_impulse(&mut self) -> Result<(), Self::Error>;
}
fn clamp(v: f64, low: f64, high: f64) -> f64 {
    if v < low {
        low
    } else if v.is_nan() || high.is_nan() {
        f64::NAN
    } else if v == 0.0 && high == 0.0 {
        f64::from_bits(v.to_bits() | high.to_bits())
    } else {
        v.min(high)
    }
}
fn packed_offset(a: BlockPos, b: BlockPos) -> i32 {
    let axis = |a: i32, b: i32| b.wrapping_sub(a).clamp(-127, 127) + 127;
    (axis(a.x, b.x) << 16) | (axis(a.y, b.y) << 8) | axis(a.z, b.z)
}
impl TeleportConsume {
    pub(crate) fn apply<W: TeleportConsumeWorld>(
        &self,
        world: &mut W,
        level: W::Level,
    ) -> Result<bool, W::Error> {
        for _ in 0..16 {
            let x = world.position_field().x;
            let r = world.get_random()?;
            let x = x + (world.random_source(r).next_double() - 0.5) * f64::from(self.diameter);
            let y = world.position_field().y;
            let r = world.get_random()?;
            let y = y + (world.random_source(r).next_double() - 0.5) * f64::from(self.diameter);
            let low = world.min_y(level)?;
            let min = world.min_y(level)?;
            let height = world.logical_height(level)?;
            let high = min.wrapping_add(height).wrapping_sub(1);
            let y = clamp(y, f64::from(low), f64::from(high));
            let z = world.position_field().z;
            let r = world.get_random()?;
            let z = z + (world.random_source(r).next_double() - 0.5) * f64::from(self.diameter);
            if world.is_passenger()? {
                world.stop_riding()?;
            }
            let old = world.position()?;
            let mut target = Vec3::new(x, y, z);
            if !world.teleport_allowed(&mut target)? {
                return Ok(false);
            }
            if world.random_teleport(target)? {
                world.teleport_event(level, old)?;
                let fox = world.is_fox();
                world.teleport_sound(level, world.position_field(), fox)?;
                if self.directional_particles {
                    let origin = BlockPos::new(
                        old.x.floor() as i32,
                        old.y.floor() as i32,
                        old.z.floor() as i32,
                    );
                    let destination = world.block_position()?;
                    world.directional_particles(
                        level,
                        origin,
                        packed_offset(origin, destination),
                    )?;
                }
                world.reset_fall_distance()?;
                world.reset_impulse()?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Live Bedrock facts/outputs for one teleport-consume user.
/// The host only answers and performs; every decision (attempt
/// count, draw order, landing search, success ordering) is the
/// Horizon kernel's / this adapter's.
pub trait BedrockTeleportHost {
    /// Current feet position.
    fn position(&self) -> Vec3;
    /// One uniform draw in `[0, 1)` from the server stream.
    fn next_double(&mut self) -> f64;
    fn min_y(&self) -> i32;
    fn logical_height(&self) -> i32;
    /// World-border bounds `[min_x, min_z, max_x, max_z]`.
    fn border_bounds(&self) -> [f64; 4];
    /// Whether the chunk holding this block column is loaded.
    fn chunk_loaded(&mut self, block_x: i32, block_z: i32) -> bool;
    /// `#minecraft:entities_can_teleport_to` (blocks motion).
    fn can_teleport_to(&mut self, cell: BlockPos) -> bool;
    /// `#minecraft:consumable_does_not_teleport_to` on the ground
    /// cell. Empty in vanilla; a datapack may fill it.
    fn forbidden(&mut self, cell: BlockPos) -> bool {
        let _ = cell;
        false
    }
    /// The same forbidden tag anywhere inside the user bounds at
    /// `at` (Horizon checks the whole box, not only the ground).
    fn forbidden_in_bounds(&mut self, at: Vec3) -> bool {
        let _ = at;
        false
    }
    /// User bounds at `at` intersect block collision.
    fn collides(&mut self, at: Vec3) -> bool;
    /// User bounds at `at` contain any liquid.
    fn contains_liquid(&mut self, at: Vec3) -> bool;
    fn is_passenger(&mut self) -> bool;
    fn stop_riding(&mut self);
    /// Whether the user is a fox (selects the fox teleport
    /// sound). Players are not; a fox user host overrides this.
    fn is_fox(&self) -> bool {
        false
    }
    /// Pre-attempt refusal hook (Horizon's mod teleport event):
    /// may move `target`; false ends the effect without
    /// teleporting. Runs after `stop_riding`, as in Horizon.
    fn teleport_allowed(&mut self, target: &mut Vec3) -> bool {
        let _ = target;
        true
    }
    /// Perform the move (packets included). False when a plugin
    /// cancelled it, so the kernel tries the next candidate.
    fn teleport_to(&mut self, at: Vec3) -> bool;
    /// Level TELEPORT vibration at the old position.
    fn teleport_event(&mut self, old_position: Vec3);
    /// Teleport particles + chorus/fox sound at the destination
    /// (Bedrock cue; `fox` selects the fox sound).
    fn teleport_cues(&mut self, at: Vec3, fox: bool);
    /// Directional particles (level event 2017). Bedrock has no
    /// equivalent packet; the destination teleport cue above is
    /// the projected output, so hosts may leave this inert.
    fn directional_particles(&mut self, origin: BlockPos, offset: i32) {
        let _ = (origin, offset);
    }
    fn reset_fall_distance(&mut self);
    fn reset_impulse(&mut self);
}

/// One server draw exposed as a Horizon `RandomSource`; only
/// `next_double` is reachable from `TeleportConsume::apply`
/// (which re-seeds it from the host before every axis, so the
/// first draw back is the server draw exactly), but the rest
/// of the trait must still behave as a stream instead of
/// panicking or collapsing to that one value: every draw
/// advances the state through [`hashed_unit`], forks draw
/// from the parent, and positional derivations mix in their
/// position/seed/name. Without the advance, repeated draws
/// repeat forever (`triangle` would always return its mean)
/// and every positional derivation would be identical.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DoubleDraw(f64);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DoubleDrawPositional(f64);

/// SplitMix64 finalizer mapped to `[0, 1)`: derives the
/// non-`next_double` answers from a seed/draw deterministically
/// instead of collapsing them to a constant.
fn hashed_unit(seed: u64) -> f64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

impl DoubleDraw {
    /// The current draw, advancing the state so the next draw
    /// differs. The first value back is the seeded/server draw
    /// exactly; every later state is in `[0, 1)` even when the
    /// seeded draw was not.
    fn draw(&mut self) -> f64 {
        let current = self.0;
        self.0 = hashed_unit(current.to_bits() ^ 0xD1B5_4A32_D192_ED03);
        current
    }
}

impl DoubleDrawPositional {
    /// A fresh source from the factory draw and one derivation
    /// input; the domain word keeps `at`/`from_seed`/
    /// `from_hash_of` apart when their numeric seeds coincide.
    fn derive(&self, seed: u64, domain: u64) -> DoubleDraw {
        DoubleDraw(hashed_unit(self.0.to_bits() ^ seed ^ domain))
    }
}

impl PositionalRandom for DoubleDrawPositional {
    type Source = DoubleDraw;
    fn at(&self, position: BlockPos) -> DoubleDraw {
        self.derive(position_seed(position) as u64, 0xA24B_AED4_963E_E407)
    }
    fn from_seed(&self, seed: i64) -> DoubleDraw {
        self.derive(seed as u64, 0x9FB2_1C65_1E98_DF25)
    }
    fn from_hash_of(&self, name: &str) -> DoubleDraw {
        self.derive(
            i64::from(java_string_hash(name)) as u64,
            0xC2B2_AE3D_27D4_EB4F,
        )
    }
    fn from_hash_of_utf16(&self, name: &[u16]) -> DoubleDraw {
        // Same Java hash and domain as `from_hash_of`, so the
        // UTF-16 form derives the identical stream.
        self.derive(
            i64::from(java_string_hash_utf16(name.iter().copied())) as u64,
            0xC2B2_AE3D_27D4_EB4F,
        )
    }
}

impl RandomSource for DoubleDraw {
    type Positional = DoubleDrawPositional;
    fn set_seed(&mut self, seed: i64) {
        self.0 = hashed_unit(seed as u64);
    }
    fn next_int(&mut self) -> i32 {
        (self.draw() * f64::from(i32::MAX)) as i32
    }
    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        if bound <= 0 {
            // Rejected before drawing, so the stream is untouched.
            return Err(InvalidBound);
        }
        Ok(((self.draw() * f64::from(bound)) as i32)
            .min(bound - 1)
            .max(0))
    }
    fn next_long(&mut self) -> i64 {
        (self.draw() * i64::MAX as f64) as i64
    }
    fn next_boolean(&mut self) -> bool {
        self.draw() < 0.5
    }
    fn next_float(&mut self) -> f32 {
        self.draw() as f32
    }
    fn next_double(&mut self) -> f64 {
        self.draw()
    }
    fn next_gaussian(&mut self) -> f64 {
        // Box-Muller over two hashed derivations of the draw;
        // drawing first advances the state, so the next
        // gaussian is a fresh pair instead of the same value.
        let current = self.draw();
        let u1 = hashed_unit(current.to_bits() ^ 1);
        let u2 = hashed_unit(current.to_bits() ^ 2);
        (-2.0 * (1.0 - u1).ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
    fn fork_positional(&mut self) -> DoubleDrawPositional {
        // Vanilla factories are seeded by drawing from the
        // parent, which advances it.
        DoubleDrawPositional(self.draw())
    }
    fn fork(&mut self) -> Self {
        // Seeded by a parent draw (advancing the parent), in
        // its own hash domain so the child stream differs
        // from the parent's continuation and from other forks.
        DoubleDraw(hashed_unit(
            self.draw().to_bits() ^ 0x1656_6679_19E3_7701,
        ))
    }
}

/// `TeleportConsumeWorld` over a [`BedrockTeleportHost`]: the
/// production caller wraps its player/server state in a host and
/// applies each decoded effect through here, so no caller
/// re-derives the attempt loop or the landing search.
pub struct BedrockWorld<'a, H: ?Sized> {
    host: &'a mut H,
    draw: DoubleDraw,
}

/// Whether a border has an inside a candidate could land in:
/// finite bounds with room for the 1.0E-5F inset from the far
/// edge. An inverted or sub-epsilon border has no inside.
fn border_valid([min_x, min_z, max_x, max_z]: [f64; 4]) -> bool {
    min_x.is_finite()
        && min_z.is_finite()
        && max_x.is_finite()
        && max_z.is_finite()
        && max_x - f64::from(1.0e-5_f32) >= min_x
        && max_z - f64::from(1.0e-5_f32) >= min_z
}

impl<'a, H: ?Sized + BedrockTeleportHost> BedrockWorld<'a, H> {
    pub fn new(host: &'a mut H) -> Self {
        Self {
            host,
            draw: DoubleDraw(0.0),
        }
    }

    /// Apply one effect; returns Horizon's teleported boolean.
    pub fn apply(&mut self, teleport: &TeleportConsume) -> bool {
        // A non-positive or non-finite diameter or a non-finite
        // user position can only come from corrupt data (the
        // vanilla codec admits only a positive finite diameter;
        // zero would teleport in place and a negative one
        // mirror every draw), and an invalid border rejects
        // every candidate; refuse before the kernel's first
        // attempt dismounts a passenger for a candidate that
        // the landing search would reject anyway. The same
        // holds for a non-positive logical height (every
        // vanilla dimension type has a positive one): the
        // kernel's height clamp interval
        // `[min_y, min_y + logical_height - 1]` inverts, so
        // every candidate lands at or below `min_y`, where the
        // ground search can never check a cell. An interval
        // overflowing `i32` would wrap that clamp bound to
        // the opposite end of the world instead.
        let pos = self.host.position();
        let logical_height = self.host.logical_height();
        if teleport.diameter <= 0.0
            || !teleport.diameter.is_finite()
            || !(pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite())
            || !border_valid(self.host.border_bounds())
            || logical_height <= 0
            || self
                .host
                .min_y()
                .checked_add(logical_height - 1)
                .is_none()
        {
            return false;
        }
        teleport
            .apply(self, ())
            .unwrap_or_else(|never| match never {})
    }
}

impl<H: ?Sized + BedrockTeleportHost> TeleportConsumeWorld for BedrockWorld<'_, H> {
    type Error = std::convert::Infallible;
    type Level = ();
    type Random = ();
    type Source = DoubleDraw;

    fn position_field(&self) -> Vec3 {
        self.host.position()
    }
    fn get_random(&mut self) -> Result<(), Self::Error> {
        self.draw = DoubleDraw(self.host.next_double());
        Ok(())
    }
    fn random_source(&mut self, (): ()) -> &mut DoubleDraw {
        &mut self.draw
    }
    fn min_y(&mut self, (): ()) -> Result<i32, Self::Error> {
        Ok(self.host.min_y())
    }
    fn logical_height(&mut self, (): ()) -> Result<i32, Self::Error> {
        Ok(self.host.logical_height())
    }
    fn is_passenger(&mut self) -> Result<bool, Self::Error> {
        Ok(self.host.is_passenger())
    }
    fn stop_riding(&mut self) -> Result<(), Self::Error> {
        self.host.stop_riding();
        Ok(())
    }
    fn position(&mut self) -> Result<Vec3, Self::Error> {
        Ok(self.host.position())
    }
    /// Horizon `LivingEntity.randomTeleport(x, y, z, true, avoid)`:
    /// clamp into the world border, require a loaded chunk, drop
    /// to the first `#entities_can_teleport_to` block below the
    /// drawn height (losing a block per step), then
    /// `checkPositionAndTeleport`.
    fn random_teleport(&mut self, target: Vec3) -> Result<bool, Self::Error> {
        // A non-finite candidate (corrupt diameter/position; the
        // vanilla codec only admits a positive finite diameter)
        // must fail the attempt. Rust's `f64::min` discards NaN,
        // so the border clamp below would otherwise turn a NaN
        // axis into the far border edge and teleport there, and
        // a NaN height would reach `teleport_to` itself.
        if !(target.x.is_finite() && target.y.is_finite() && target.z.is_finite()) {
            return Ok(false);
        }
        // Re-checked here in case the border changed after
        // `apply`'s pre-check: the clamp below would otherwise
        // land the user outside an invalid border.
        let bounds = self.host.border_bounds();
        if !border_valid(bounds) {
            return Ok(false);
        }
        let [min_x, min_z, max_x, max_z] = bounds;
        // WorldBorder.clampVec3ToBound: 1.0E-5F inside the far edge.
        let clamp = |v: f64, low: f64, high: f64| {
            if v < low {
                low
            } else {
                v.min(high)
            }
        };
        let x = clamp(target.x, min_x, max_x - f64::from(1.0e-5_f32));
        let z = clamp(target.z, min_z, max_z - f64::from(1.0e-5_f32));
        // A clamped axis outside the `i32` block range (an
        // absurd border, or the pre-attempt hook moving the
        // target there, as with the height shift below) would
        // saturate the floor cast: the loaded-chunk and ground
        // checks would query the edge column while
        // `teleport_to` still received the unclamped landing.
        // Reject the attempt instead.
        let block_x = x.floor();
        let block_z = z.floor();
        let block_range = f64::from(i32::MIN)..=f64::from(i32::MAX);
        if !block_range.contains(&block_x) || !block_range.contains(&block_z) {
            return Ok(false);
        }
        let mut y = target.y;
        let mut pos = BlockPos::new(block_x as i32, y.floor() as i32, block_z as i32);
        if !self.host.chunk_loaded(pos.x, pos.z) {
            return Ok(false);
        }
        // The kernel clamps the drawn candidate to the logical
        // height, so only the pre-attempt hook can raise the
        // target above it. Starting the downward search at an
        // absurd height (a hook moving the target to y=1e9)
        // would iterate once per block down to `min_y` and hang
        // the server; shift the search start down to the
        // logical top instead, preserving the fractional
        // offset so the landing below is unchanged.
        let top = self
            .host
            .min_y()
            .saturating_add(self.host.logical_height())
            .saturating_sub(1);
        if pos.y > top {
            // Shift from `y` itself, not `pos.y`: above
            // `i32::MAX` the floor cast saturates, so
            // subtracting `pos.y - top` would leave `y`
            // still astronomically high and the landing
            // would teleport there. `top` plus the
            // fractional offset is the same shift for
            // every in-range height.
            y = f64::from(top) + (y - y.floor());
            pos.y = top;
        }
        while pos.y > self.host.min_y() {
            pos.y -= 1;
            if self.host.can_teleport_to(pos) {
                let at = Vec3::new(x, y, z);
                if self.host.forbidden(pos)
                    || self.host.collides(at)
                    || self.host.contains_liquid(at)
                    || self.host.forbidden_in_bounds(at)
                {
                    return Ok(false);
                }
                return Ok(self.host.teleport_to(at));
            }
            y -= 1.0;
        }
        Ok(false)
    }
    fn teleport_event(&mut self, (): (), old: Vec3) -> Result<(), Self::Error> {
        self.host.teleport_event(old);
        Ok(())
    }
    fn teleport_allowed(&mut self, target: &mut Vec3) -> Result<bool, Self::Error> {
        Ok(self.host.teleport_allowed(target))
    }
    fn is_fox(&self) -> bool {
        self.host.is_fox()
    }
    fn teleport_sound(
        &mut self,
        (): (),
        position: Vec3,
        fox: bool,
    ) -> Result<(), Self::Error> {
        self.host.teleport_cues(position, fox);
        Ok(())
    }
    fn block_position(&mut self) -> Result<BlockPos, Self::Error> {
        let pos = self.host.position();
        Ok(BlockPos::new(
            pos.x.floor() as i32,
            pos.y.floor() as i32,
            pos.z.floor() as i32,
        ))
    }
    fn directional_particles(
        &mut self,
        (): (),
        origin: BlockPos,
        offset: i32,
    ) -> Result<(), Self::Error> {
        self.host.directional_particles(origin, offset);
        Ok(())
    }
    fn reset_fall_distance(&mut self) -> Result<(), Self::Error> {
        self.host.reset_fall_distance();
        Ok(())
    }
    fn reset_impulse(&mut self) -> Result<(), Self::Error> {
        self.host.reset_impulse();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;
    use std::convert::Infallible;

    /// A user at the origin whose every landing fails unless `lands`; it
    /// records the targets tried and how the mods answer.
    struct Stub {
        random: LegacyRandom,
        allow: fn(&mut Vec3) -> bool,
        lands: bool,
        asked: usize,
        tried: Vec<Vec3>,
    }
    impl TeleportConsumeWorld for Stub {
        type Error = Infallible;
        type Level = ();
        type Random = ();
        type Source = LegacyRandom;
        fn position_field(&self) -> Vec3 {
            Vec3::ZERO
        }
        fn get_random(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
        fn random_source(&mut self, (): ()) -> &mut LegacyRandom {
            &mut self.random
        }
        fn min_y(&mut self, (): ()) -> Result<i32, Infallible> {
            Ok(-64)
        }
        fn logical_height(&mut self, (): ()) -> Result<i32, Infallible> {
            Ok(384)
        }
        fn is_passenger(&mut self) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn stop_riding(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
        fn position(&mut self) -> Result<Vec3, Infallible> {
            Ok(Vec3::ZERO)
        }
        fn teleport_allowed(&mut self, target: &mut Vec3) -> Result<bool, Infallible> {
            self.asked += 1;
            Ok((self.allow)(target))
        }
        fn random_teleport(&mut self, position: Vec3) -> Result<bool, Infallible> {
            self.tried.push(position);
            Ok(self.lands)
        }
        fn teleport_event(&mut self, (): (), _: Vec3) -> Result<(), Infallible> {
            Ok(())
        }
        fn is_fox(&self) -> bool {
            false
        }
        fn teleport_sound(&mut self, (): (), _: Vec3, _: bool) -> Result<(), Infallible> {
            Ok(())
        }
        fn block_position(&mut self) -> Result<BlockPos, Infallible> {
            Ok(BlockPos::new(0, 0, 0))
        }
        fn directional_particles(&mut self, (): (), _: BlockPos, _: i32) -> Result<(), Infallible> {
            Ok(())
        }
        fn reset_fall_distance(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
        fn reset_impulse(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
    }
    fn stub(allow: fn(&mut Vec3) -> bool, lands: bool) -> Stub {
        Stub {
            random: LegacyRandom::new(7),
            allow,
            lands,
            asked: 0,
            tried: Vec::new(),
        }
    }
    const CHORUS: TeleportConsume = TeleportConsume {
        diameter: 16.0,
        directional_particles: false,
    };

    #[test]
    fn a_refused_attempt_ends_the_effect_without_teleporting() {
        let mut w = stub(|_| false, true);
        assert_eq!(CHORUS.apply(&mut w, ()), Ok(false));
        assert_eq!((w.asked, w.tried.len()), (1, 0), "asked once, never tried");
    }

    #[test]
    fn the_mods_target_is_where_the_user_tries_to_land() {
        let mut w = stub(
            |t| {
                *t = Vec3::new(100.5, 70.0, -3.5);
                true
            },
            true,
        );
        assert_eq!(CHORUS.apply(&mut w, ()), Ok(true));
        assert_eq!(w.tried, [Vec3::new(100.5, 70.0, -3.5)]);
    }

    #[test]
    fn without_mods_all_sixteen_attempts_stay_vanillas() {
        let mut w = stub(|_| true, false);
        assert_eq!(CHORUS.apply(&mut w, ()), Ok(false));
        assert_eq!((w.asked, w.tried.len()), (16, 16));
        // Each target is within half the diameter of the user.
        assert!(w.tried.iter().all(|t| t.x.abs() <= 8.0 && t.z.abs() <= 8.0));
    }

    /// Bedrock host over a flat stone floor at y=63; draws are a
    /// fixed cycle so candidate targets are exact.
    struct BedrockStub {
        pos: Vec3,
        min_y: i32,
        logical_height: i32,
        draws: std::collections::VecDeque<f64>,
        passenger: bool,
        liquid: bool,
        fox: bool,
        allow: bool,
        target_override: Option<Vec3>,
        asked: usize,
        border: [f64; 4],
        cues_fox: Option<bool>,
        events: Vec<&'static str>,
        landed: Vec<Vec3>,
    }
    impl BedrockTeleportHost for BedrockStub {
        fn position(&self) -> Vec3 {
            self.pos
        }
        fn next_double(&mut self) -> f64 {
            self.draws.pop_front().unwrap_or(0.5)
        }
        fn min_y(&self) -> i32 {
            self.min_y
        }
        fn logical_height(&self) -> i32 {
            self.logical_height
        }
        fn border_bounds(&self) -> [f64; 4] {
            self.border
        }
        fn chunk_loaded(&mut self, _x: i32, _z: i32) -> bool {
            true
        }
        fn can_teleport_to(&mut self, cell: BlockPos) -> bool {
            cell.y == 63
        }
        fn collides(&mut self, _at: Vec3) -> bool {
            false
        }
        fn contains_liquid(&mut self, _at: Vec3) -> bool {
            self.liquid
        }
        fn is_passenger(&mut self) -> bool {
            self.passenger
        }
        fn stop_riding(&mut self) {
            self.passenger = false;
            self.events.push("stop_riding");
        }
        fn is_fox(&self) -> bool {
            self.fox
        }
        fn teleport_allowed(&mut self, target: &mut Vec3) -> bool {
            self.asked += 1;
            if let Some(override_target) = self.target_override {
                *target = override_target;
            }
            self.allow
        }
        fn teleport_to(&mut self, at: Vec3) -> bool {
            self.pos = at;
            self.landed.push(at);
            self.events.push("teleport");
            true
        }
        fn teleport_event(&mut self, _old: Vec3) {
            self.events.push("event");
        }
        fn teleport_cues(&mut self, _at: Vec3, fox: bool) {
            self.cues_fox = Some(fox);
            self.events.push("cues");
        }
        fn reset_fall_distance(&mut self) {
            self.events.push("fall");
        }
        fn reset_impulse(&mut self) {
            self.events.push("impulse");
        }
    }
    fn bedrock_stub(draws: &[f64]) -> BedrockStub {
        BedrockStub {
            pos: Vec3::new(0.5, 64.0, 0.5),
            min_y: -64,
            logical_height: 384,
            draws: draws.iter().copied().collect(),
            passenger: false,
            liquid: false,
            fox: false,
            allow: true,
            target_override: None,
            asked: 0,
            border: [-5.0, -10.0, 5.0, 10.0],
            cues_fox: None,
            events: Vec::new(),
            landed: Vec::new(),
        }
    }

    #[test]
    fn bedrock_landing_drops_to_the_floor_and_keeps_horizon_order() {
        // Draws move the candidate to (8.5, 72, -7.5); the ground
        // search drops it onto the y=63 floor, landing at y=64,
        // and the border clamps x to just inside 5.
        let mut host = bedrock_stub(&[1.0, 1.0, 0.0]);
        host.passenger = true;
        assert!(BedrockWorld::new(&mut host).apply(&CHORUS));
        assert_eq!(host.landed.len(), 1);
        let at = host.landed[0];
        assert!(at.x < 5.0 && at.x > 4.9, "border clamp: {at:?}");
        assert_eq!((at.y, at.z), (64.0, -7.5));
        assert_eq!(
            host.events,
            ["stop_riding", "teleport", "event", "cues", "fall", "impulse"]
        );
    }

    #[test]
    fn bedrock_non_finite_candidate_never_teleports_to_the_border() {
        // Infinite/NaN diameter: every candidate axis is
        // non-finite, so no attempt may land (the border clamp
        // must not launder NaN into the far edge).
        for diameter in [f32::INFINITY, f32::NAN] {
            let mut host = bedrock_stub(&[1.0, 1.0, 0.0]);
            host.passenger = true;
            let effect = TeleportConsume {
                diameter,
                directional_particles: false,
            };
            assert!(!BedrockWorld::new(&mut host).apply(&effect));
            assert!(host.landed.is_empty());
            assert_eq!(host.pos, Vec3::new(0.5, 64.0, 0.5));
            assert!(host.events.is_empty(), "no dismount for corrupt data");
            assert!(host.passenger);
        }
    }

    #[test]
    fn bedrock_non_positive_diameter_refuses_without_side_effects() {
        // The vanilla codec admits only a positive diameter:
        // zero must not teleport in place (with success cues)
        // and a negative one must not mirror the draws.
        for diameter in [0.0, -16.0] {
            let mut host = bedrock_stub(&[0.1, 0.2, 0.3]);
            host.passenger = true;
            let effect = TeleportConsume {
                diameter,
                directional_particles: false,
            };
            assert!(!BedrockWorld::new(&mut host).apply(&effect));
            assert!(host.landed.is_empty());
            assert_eq!(host.pos, Vec3::new(0.5, 64.0, 0.5));
            assert!(host.events.is_empty(), "no dismount for corrupt data");
            assert!(host.passenger);
            assert_eq!(host.asked, 0);
            assert_eq!(host.draws.len(), 3, "no draws consumed");
        }
    }

    #[test]
    fn bedrock_fox_user_gets_the_fox_cue() {
        let mut host = bedrock_stub(&[]);
        host.fox = true;
        assert!(BedrockWorld::new(&mut host).apply(&CHORUS));
        assert_eq!(host.cues_fox, Some(true));
    }

    #[test]
    fn bedrock_refusal_ends_the_effect_after_dismount() {
        // Horizon order: stop riding, then the refusal hook;
        // a refusal means no landing attempt and no more draws.
        let mut host = bedrock_stub(&[]);
        host.passenger = true;
        host.allow = false;
        assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
        assert_eq!(host.asked, 1);
        assert!(host.landed.is_empty());
        assert_eq!(host.events, ["stop_riding"]);
    }

    #[test]
    fn bedrock_hook_target_above_logical_height_does_not_hang_the_search() {
        // The kernel clamps drawn candidates to the logical
        // top; only the pre-attempt hook can raise the target
        // above it. An absurd hook height must not make the
        // downward ground search iterate once per block from
        // y=1e9: it starts at the logical top instead and
        // still lands on the floor below.
        let mut host = bedrock_stub(&[]);
        host.target_override = Some(Vec3::new(0.5, 1.0e9, 0.5));
        assert!(BedrockWorld::new(&mut host).apply(&CHORUS));
        assert_eq!(host.landed, [Vec3::new(0.5, 64.0, 0.5)]);
    }

    #[test]
    fn bedrock_hook_target_above_i32_max_lands_on_the_floor() {
        // Above `i32::MAX` the floor cast saturates, so a
        // shift computed from the saturated block height
        // would leave the landing height astronomically
        // high (y=3e9+0.5 landed near y=8.5e8) instead of
        // on the floor, fraction preserved.
        let mut host = bedrock_stub(&[]);
        host.target_override = Some(Vec3::new(0.5, 3.0e9 + 0.5, 0.5));
        assert!(BedrockWorld::new(&mut host).apply(&CHORUS));
        assert_eq!(host.landed, [Vec3::new(0.5, 64.5, 0.5)]);
    }

    #[test]
    fn bedrock_hook_target_beyond_i32_block_range_never_lands() {
        // Beyond the `i32` block range the floor cast
        // saturates, so the chunk/ground checks would query
        // the edge column while the landing kept the absurd
        // axis (x=3e9 landed there). Every attempt must fail
        // instead, on either horizontal axis.
        for target in [
            Vec3::new(3.0e9, 64.0, 0.5),
            Vec3::new(-3.0e9, 64.0, 0.5),
            Vec3::new(0.5, 64.0, 3.0e9),
            Vec3::new(0.5, 64.0, -3.0e9),
        ] {
            let mut host = bedrock_stub(&[]);
            host.border = [-4.0e9, -4.0e9, 4.0e9, 4.0e9];
            host.target_override = Some(target);
            assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
            assert!(host.landed.is_empty(), "target {target:?}");
            assert_eq!(host.pos, Vec3::new(0.5, 64.0, 0.5));
        }
    }

    #[test]
    fn bedrock_degenerate_border_never_lands_outside_it() {
        for border in [[5.0, -10.0, -5.0, 10.0], [0.0, -10.0, 1.0e-6, 10.0]] {
            let mut host = bedrock_stub(&[]);
            host.border = border;
            assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
            assert!(host.landed.is_empty());
            assert_eq!(host.pos, Vec3::new(0.5, 64.0, 0.5));
        }
    }

    #[test]
    fn bedrock_invalid_border_refuses_without_dismount_or_draws() {
        // Every candidate would be rejected by the landing
        // search, so refuse up front like corrupt diameter /
        // position data: no dismount, no draws, no hook call.
        for border in [
            [5.0, -10.0, -5.0, 10.0],
            [f64::NAN, -10.0, 5.0, 10.0],
            [-5.0, -10.0, 5.0, f64::INFINITY],
        ] {
            let mut host = bedrock_stub(&[0.1, 0.2, 0.3]);
            host.border = border;
            host.passenger = true;
            assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
            assert!(host.landed.is_empty());
            assert!(host.events.is_empty(), "no dismount for invalid border");
            assert!(host.passenger);
            assert_eq!(host.asked, 0);
            assert_eq!(host.draws.len(), 3, "no draws consumed");
        }
    }

    #[test]
    fn bedrock_non_finite_position_refuses_without_side_effects() {
        let mut host = bedrock_stub(&[]);
        host.pos = Vec3::new(f64::NAN, 64.0, 0.5);
        host.passenger = true;
        assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
        assert!(host.events.is_empty());
        assert!(host.passenger);
    }

    #[test]
    fn bedrock_invalid_logical_height_refuses_without_side_effects() {
        // A non-positive logical height inverts the kernel's
        // height clamp interval, so every candidate would sit
        // at or below min_y where the ground search checks no
        // cell; an interval overflowing i32 would wrap the
        // clamp bound instead. Refuse up front like corrupt
        // diameter / border data: no dismount, no draws, no
        // hook call.
        for (min_y, logical_height) in [
            (-64, 0),
            (-64, -128),
            (i32::MAX, 384),
            (i32::MAX - 10, 384),
        ] {
            let mut host = bedrock_stub(&[0.1, 0.2, 0.3]);
            host.min_y = min_y;
            host.logical_height = logical_height;
            host.passenger = true;
            assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
            assert!(host.landed.is_empty());
            assert_eq!(host.pos, Vec3::new(0.5, 64.0, 0.5));
            assert!(host.events.is_empty(), "no dismount for corrupt height");
            assert!(host.passenger);
            assert_eq!(host.asked, 0);
            assert_eq!(host.draws.len(), 3, "no draws consumed");
        }
    }

    #[test]
    fn double_draw_seed_and_gaussian_are_not_constant() {
        let mut a = DoubleDraw(0.0);
        a.set_seed(1);
        let mut b = DoubleDraw(0.0);
        b.set_seed(2);
        assert!((0.0..1.0).contains(&a.next_double()));
        assert_ne!(a.next_double(), b.next_double());
        assert_ne!(
            DoubleDraw(0.25).next_gaussian(),
            DoubleDraw(0.75).next_gaussian()
        );
        assert!(DoubleDraw(0.25).next_gaussian().is_finite());
    }

    #[test]
    fn double_draw_advances_instead_of_repeating_one_value() {
        // The first draw back is the server draw exactly (the
        // kernel's candidate depends on it); after that the
        // source must move, or repeated draws repeat forever
        // and `triangle` always returns its mean.
        let mut source = DoubleDraw(0.25);
        assert_eq!(source.next_double(), 0.25);
        let second = source.next_double();
        assert_ne!(second, 0.25);
        assert!((0.0..1.0).contains(&second));
        assert_ne!(source.next_double(), second);
        assert_ne!(source.triangle(10.0, 4.0), 10.0);
        // Deterministic: the same starting draw replays the
        // same sequence.
        let mut replay = DoubleDraw(0.25);
        assert_eq!(replay.next_double(), 0.25);
        assert_eq!(replay.next_double(), second);
        // An invalid bound is rejected without consuming a draw.
        let mut bounded = DoubleDraw(0.25);
        assert_eq!(bounded.next_int_bound(0), Err(InvalidBound));
        assert_eq!(bounded.next_double(), 0.25);
        // Forks are seeded from the parent: they differ from
        // each other and the parent has advanced.
        let mut parent = DoubleDraw(0.25);
        let mut child_a = parent.fork();
        let mut child_b = parent.fork();
        assert_ne!(child_a.next_double(), child_b.next_double());
        assert_ne!(parent.next_double(), 0.25);
    }

    #[test]
    fn double_draw_positional_derivations_use_their_inputs() {
        // `PositionalRandom` derivations are seeded from the
        // position/seed/name alone (plus the factory): none of
        // them may ignore its input and collapse to the
        // factory draw.
        let mut source = DoubleDraw(0.25);
        let factory = source.fork_positional();
        assert_ne!(source.next_double(), 0.25, "fork advances the parent");
        let at_a = factory.at(BlockPos::new(1, 64, 1)).next_double();
        let at_b = factory.at(BlockPos::new(2, 64, 1)).next_double();
        assert_ne!(at_a, at_b);
        assert!((0.0..1.0).contains(&at_a));
        // The same position derives the same stream again.
        assert_eq!(factory.at(BlockPos::new(1, 64, 1)).next_double(), at_a);
        assert_ne!(
            factory.from_seed(1).next_double(),
            factory.from_seed(2).next_double()
        );
        assert_ne!(
            factory.from_hash_of("minecraft:ore").next_double(),
            factory.from_hash_of("minecraft:tree").next_double()
        );
        // The UTF-16 form derives the identical stream as the
        // `&str` form, surrogate pair included.
        let name = "héllo\u{1f600}";
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut from_str = factory.from_hash_of(name);
        let mut from_utf16 = factory.from_hash_of_utf16(&units);
        assert_eq!(from_str.next_double(), from_utf16.next_double());
        assert_eq!(from_str.next_double(), from_utf16.next_double());
    }

    #[test]
    fn bedrock_liquid_rejects_every_attempt_without_moving() {
        let mut host = bedrock_stub(&[]);
        host.liquid = true;
        assert!(!BedrockWorld::new(&mut host).apply(&CHORUS));
        assert!(host.landed.is_empty());
        assert_eq!(host.pos, Vec3::new(0.5, 64.0, 0.5));
        assert!(host.events.is_empty());
    }
}

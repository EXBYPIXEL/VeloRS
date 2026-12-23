//! Eating particles retain one item template while reading live actor state.
//!
//! Horizon copy first: the production logic below is the copied
//! `spawnItemParticles` geometry/order (one retained template, actor
//! random/pitch/yaw/eye re-read per particle; each particle consumes
//! exactly four actor-random floats in Horizon order: velocity X,
//! velocity Y, position Y, position X).
//! Bedrock harmonization: protocol 766 has no server-sent item-crumb
//! particle for eating — the Bedrock client derives crumbs itself
//! from ActorEvent 57 (`EATING_ITEM`) plus the USING_ITEM pose. The
//! placements therefore collapse to that one event per emission:
//! [`bedrock_crumb_event`] is the sole owner of the decision, called
//! by the server eat/drink tick on every `consumable::should_emit`
//! emission (count 5, Horizon's `onUseTick` count) beside the
//! `UseTick` sound cue; a consumable with
//! `has_consume_particles == false` (drinks) emits no crumb event.
//! Sending these placements as generic server particles would
//! double-play crumbs. There is no local duplicate of this geometry
//! or of the crumb decision in `src/`. Bedrock guard: a placement
//! whose position/velocity came out non-finite, or whose pitch/yaw
//! read was non-finite (corrupt actor state from the world
//! services), is dropped instead of handing NaN coordinates to
//! the client. The angles need their own check: the table trig
//! behind `rotate_x`/`rotate_y` indexes by a saturating cast, so
//! a NaN/infinite angle launders into a finite rotation and an
//! output-only guard would keep the placement. Every random draw
//! and actor read for that particle still happens first, so the
//! actor stream stays Horizon-aligned.
use crate::{
    item_stack_refs::StackRef,
    item_template::{ItemTemplate, TemplateError},
};
use horizon_core::{
    geometry::{Vec3, trig::DEG_TO_RAD},
    random::RandomSource,
};

pub trait ItemParticleWorld<I, K, V> {
    type Error;
    type Level;
    type Source: RandomSource;
    /// The actor's direct random field, not its virtual getRandom result.
    fn random(&mut self) -> &mut Self::Source;
    fn pitch(&mut self) -> Result<f32, Self::Error>;
    fn yaw(&mut self) -> Result<f32, Self::Error>;
    fn position(&self) -> Vec3;
    fn eye_y(&mut self) -> Result<f64, Self::Error>;
    fn level(&mut self) -> Result<Self::Level, Self::Error>;
    fn add_particle(
        &mut self,
        level: Self::Level,
        item: &ItemTemplate<I, K, V>,
        position: Vec3,
        velocity: Vec3,
    ) -> Result<(), Self::Error>;
}

#[derive(Debug)]
pub enum ParticleError<E> {
    Template(TemplateError),
    World(E),
}

impl<E: std::fmt::Display> std::fmt::Display for ParticleError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Template(error) => error.fmt(f),
            Self::World(error) => error.fmt(f),
        }
    }
}

impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for ParticleError<E> {}

pub fn spawn<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, W: ItemParticleWorld<I, K, V>>(
    world: &mut W,
    stack: &StackRef<I, K, V>,
    air: I,
    count: i32,
) -> Result<(), ParticleError<W::Error>> {
    // Horizon's loop body never runs for a non-positive count, so
    // it builds no template and can raise no template error. The
    // retained template below is hoisted out of that loop; without
    // this guard the hoist would both do wasted work and surface
    // `TemplateError` for a call that spawns nothing.
    if count <= 0 {
        return Ok(());
    }
    let template = {
        let stack = stack.read();
        if stack.is_empty() {
            return Ok(());
        }
        ItemTemplate::from_non_empty_stack(&stack, air).map_err(ParticleError::Template)?
    };
    for _ in 0..count {
        // Horizon draw order, copied verbatim: velocity X, velocity
        // Y (both from the actor's random field), then the position
        // Y offset is drawn into `y` before the position X draw in
        // the Vec3 constructor. The subtractions are f64: Horizon
        // widens each float draw before subtracting 0.5.
        let mut velocity = Vec3::new(
            (f64::from(world.random().next_float()) - 0.5) * 0.1,
            f64::from(world.random().next_float()) * 0.1 + 0.1,
            0.0,
        );
        // Each pitch/yaw read is checked finite where it happens:
        // the table trig would otherwise launder a NaN/infinite
        // angle into a finite rotation (see the module guard).
        let mut angles_finite = true;
        let pitch = world.pitch().map_err(ParticleError::World)?;
        angles_finite &= pitch.is_finite();
        velocity = velocity.rotate_x(-pitch * DEG_TO_RAD);
        let yaw = world.yaw().map_err(ParticleError::World)?;
        angles_finite &= yaw.is_finite();
        velocity = velocity.rotate_y(-yaw * DEG_TO_RAD);
        let y = f64::from(-world.random().next_float()) * 0.6 - 0.3;
        let mut position = Vec3::new((f64::from(world.random().next_float()) - 0.5) * 0.3, y, 0.6);
        let pitch = world.pitch().map_err(ParticleError::World)?;
        angles_finite &= pitch.is_finite();
        position = position.rotate_x(-pitch * DEG_TO_RAD);
        let yaw = world.yaw().map_err(ParticleError::World)?;
        angles_finite &= yaw.is_finite();
        position = position.rotate_y(-yaw * DEG_TO_RAD);
        let x = world.position().x;
        let eye_y = world.eye_y().map_err(ParticleError::World)?;
        let z = world.position().z;
        position = position.add_vector(Vec3::new(x, eye_y, z));
        velocity.y += 0.05;
        if !angles_finite || !position.is_finite() || !velocity.is_finite() {
            continue;
        }
        let level = world.level().map_err(ParticleError::World)?;
        world
            .add_particle(level, &template, position, velocity)
            .map_err(ParticleError::World)?;
    }
    Ok(())
}

/// Bedrock ActorEvent id the client turns into item crumbs
/// (`EATING_ITEM`); the USING_ITEM pose supplies the held stack.
pub const BEDROCK_EATING_ITEM_EVENT: u8 = 57;

/// Bedrock harmonization of one Horizon emission: `count` crumb
/// placements collapse to a single client-derived crumb event, and
/// only when the consumable's `has_consume_particles` is set —
/// Horizon's `emitParticlesAndSounds` skips `spawnItemParticles`
/// entirely otherwise (drinks), while its sound still plays. A
/// non-positive count spawns nothing in [`spawn`], so it emits no
/// event either.
pub fn bedrock_crumb_event(has_consume_particles: bool, count: i32) -> Option<u8> {
    (has_consume_particles && count > 0).then_some(BEDROCK_EATING_ITEM_EVENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{component_patch::Prototype, item_stack_refs::ItemStacks};
    use horizon_core::random::LegacyRandom;

    struct World {
        pitch: f32,
        yaw: f32,
        random: LegacyRandom,
        particles: Vec<(u8, i32, Vec3, Vec3)>,
        first: Option<ItemTemplate<u8, u8, i32>>,
        same_template: bool,
    }

    impl ItemParticleWorld<u8, u8, i32> for World {
        type Error = &'static str;
        type Level = ();
        type Source = LegacyRandom;

        fn random(&mut self) -> &mut LegacyRandom {
            &mut self.random
        }
        fn pitch(&mut self) -> Result<f32, &'static str> {
            Ok(self.pitch)
        }
        fn yaw(&mut self) -> Result<f32, &'static str> {
            Ok(self.yaw)
        }
        fn position(&self) -> Vec3 {
            Vec3::new(10.0, 64.0, -3.0)
        }
        fn eye_y(&mut self) -> Result<f64, &'static str> {
            Ok(65.62)
        }
        fn level(&mut self) -> Result<(), &'static str> {
            Ok(())
        }
        fn add_particle(
            &mut self,
            _level: (),
            item: &ItemTemplate<u8, u8, i32>,
            position: Vec3,
            velocity: Vec3,
        ) -> Result<(), &'static str> {
            match &self.first {
                None => self.first = Some(item.clone()),
                Some(first) => self.same_template &= first.same_reference(item),
            }
            self.particles
                .push((item.item(), item.count(), position, velocity));
            Ok(())
        }
    }

    fn world() -> World {
        World {
            pitch: 0.0,
            yaw: 0.0,
            random: LegacyRandom::new(42),
            particles: Vec::new(),
            first: None,
            same_template: true,
        }
    }

    #[test]
    fn crumbs_share_one_template_and_stay_in_horizon_bounds() {
        let stacks = ItemStacks::new(0);
        let stack = stacks.create(7, 3, Prototype::new([]));
        let mut world = world();
        spawn(&mut world, &stack, 0, 5).unwrap();
        assert_eq!(world.particles.len(), 5);
        assert!(world.same_template);
        for (item, count, position, velocity) in world.particles {
            assert_eq!((item, count), (7, 3));
            // Pitch/yaw 0: mouth offset is x ±0.15, eye_y-0.9..-0.3, z +0.6.
            assert!((9.84..=10.16).contains(&position.x));
            assert!((64.71..=65.33).contains(&position.y));
            assert!((position.z + 2.4).abs() < 1e-9);
            assert!((-0.051..=0.051).contains(&velocity.x));
            // Velocity Y is the actor draw: [0, 1) * 0.1 + 0.1,
            // plus the +0.05 lift.
            assert!((0.15..0.25).contains(&velocity.y));
            assert_eq!(velocity.z, 0.0);
        }
        // The actor stream advanced exactly four floats per
        // particle (velocity X, velocity Y, position Y, position X).
        let mut reference = LegacyRandom::new(42);
        for _ in 0..20 {
            reference.next_float();
        }
        assert_eq!(world.random.next_float(), reference.next_float());
    }

    #[test]
    fn x_draws_use_horizon_double_precision() {
        // Horizon widens each float draw to f64 before subtracting
        // 0.5; f32 subtraction would shift the placement by ~1e-9.
        // Draw order per particle: velocity X, velocity Y,
        // position Y, position X.
        let stacks = ItemStacks::new(0);
        let stack = stacks.create(7, 1, Prototype::new([]));
        let mut world = world();
        spawn(&mut world, &stack, 0, 1).unwrap();
        let mut reference = LegacyRandom::new(42);
        let velocity_x = (f64::from(reference.next_float()) - 0.5) * 0.1;
        let velocity_y = f64::from(reference.next_float()) * 0.1 + 0.1 + 0.05;
        reference.next_float(); // position Y draw
        let position_x = 10.0 + (f64::from(reference.next_float()) - 0.5) * 0.3;
        let (_, _, position, velocity) = world.particles[0];
        assert_eq!(velocity.x, velocity_x);
        assert_eq!(velocity.y, velocity_y);
        assert_eq!(position.x, position_x);
    }

    #[test]
    fn position_draws_follow_horizon_order() {
        // Horizon draws the Y offset into a local (`let y =
        // -nextFloat() * 0.6 - 0.3`) before constructing the Vec3
        // whose X argument draws next, so per particle the actor
        // draws are velocity X, velocity Y, position Y, position X.
        // Drawing X first would swap which stream values land in X
        // and Y. Pitch/yaw 0 keeps the offset unrotated, so both
        // coordinates are directly checkable against the stream.
        let stacks = ItemStacks::new(0);
        let stack = stacks.create(7, 1, Prototype::new([]));
        let mut world = world();
        spawn(&mut world, &stack, 0, 2).unwrap();
        let mut reference = LegacyRandom::new(42);
        for (_, _, position, _) in &world.particles {
            reference.next_float(); // velocity X draw
            reference.next_float(); // velocity Y draw
            let expected_y = 65.62 + (f64::from(-reference.next_float()) * 0.6 - 0.3);
            let expected_x = 10.0 + (f64::from(reference.next_float()) - 0.5) * 0.3;
            assert_eq!(position.x, expected_x);
            assert_eq!(position.y, expected_y);
        }
    }

    #[test]
    fn non_finite_geometry_drops_particle_but_consumes_draws() {
        let stacks = ItemStacks::new(0);
        let stack = stacks.create(7, 1, Prototype::new([]));
        let mut world = world();
        world.pitch = f32::NAN;
        spawn(&mut world, &stack, 0, 5).unwrap();
        assert!(world.particles.is_empty());
        let mut reference = LegacyRandom::new(42);
        for _ in 0..20 {
            reference.next_float();
        }
        assert_eq!(world.random.next_float(), reference.next_float());
    }

    #[test]
    fn infinite_pitch_or_yaw_drops_particle_but_consumes_draws() {
        // The table trig behind rotate_x/rotate_y indexes by a
        // saturating cast, so an infinite (or NaN) angle rotates
        // to finite coordinates: an output-only finite guard kept
        // these placements. Each angle read is now checked where
        // it happens, and the four draws per particle still run.
        let stacks = ItemStacks::new(0);
        let stack = stacks.create(7, 1, Prototype::new([]));
        for (pitch, yaw) in [
            (f32::INFINITY, 0.0),
            (f32::NEG_INFINITY, 0.0),
            (0.0, f32::INFINITY),
            (0.0, f32::NEG_INFINITY),
            (0.0, f32::NAN),
        ] {
            let mut world = world();
            world.pitch = pitch;
            world.yaw = yaw;
            spawn(&mut world, &stack, 0, 5).unwrap();
            assert!(world.particles.is_empty(), "pitch={pitch} yaw={yaw}");
            let mut reference = LegacyRandom::new(42);
            for _ in 0..20 {
                reference.next_float();
            }
            assert_eq!(world.random.next_float(), reference.next_float());
        }
    }

    #[test]
    fn bedrock_crumb_event_only_for_particle_consumables() {
        assert_eq!(bedrock_crumb_event(true, 5), Some(57));
        assert_eq!(bedrock_crumb_event(true, 16), Some(57));
        // Drinks: has_consume_particles == false, sound only.
        assert_eq!(bedrock_crumb_event(false, 5), None);
        assert_eq!(bedrock_crumb_event(true, 0), None);
        assert_eq!(bedrock_crumb_event(true, -2), None);
    }

    #[test]
    fn empty_stack_and_non_positive_count_spawn_nothing() {
        let stacks = ItemStacks::new(0);
        let mut world = world();
        spawn(&mut world, &stacks.empty(), 0, 5).unwrap();
        let stack = stacks.create(7, 1, Prototype::new([]));
        spawn(&mut world, &stack, 0, 0).unwrap();
        spawn(&mut world, &stack, 0, -2).unwrap();
        assert!(world.particles.is_empty());
    }

    #[test]
    fn non_positive_count_never_builds_the_template() {
        // Passing the stack's own item as `air` makes template
        // construction fail with `EmptyItem` for a positive count.
        // A non-positive count runs Horizon's loop zero times, so
        // it must stay a no-op: no error, no particle, and the
        // actor random stream untouched.
        let stacks = ItemStacks::new(0);
        let stack = stacks.create(7, 1, Prototype::new([]));
        let mut world = world();
        assert!(spawn(&mut world, &stack, 7, 1).is_err());
        spawn(&mut world, &stack, 7, 0).unwrap();
        spawn(&mut world, &stack, 7, -2).unwrap();
        assert!(world.particles.is_empty());
        assert_eq!(world.random.next_float(), LegacyRandom::new(42).next_float());
    }
}

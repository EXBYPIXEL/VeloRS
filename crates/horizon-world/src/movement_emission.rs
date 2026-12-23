//! Movement distances, footsteps, swimming and flapping event dispatch.
//!
//! Honest wiring state: the live production caller is
//! `src/server.rs` (accepted player movement), which feeds
//! [`BedrockMovementTracker`] (stored per player in
//! `src/player.rs`) and queues its Step/Swim/Flap `events`
//! as sculk vibrations -- that is this module's live output
//! effect, and the sole owner of step/swim distance
//! dispatch (no local cell-crossing duplicate remains).
//! The live caller passes `flapping: false` and does not
//! consume `step_sounds`/`swim_sound`/`flapped` (Bedrock
//! clients play their own step/swim sounds), so those
//! outputs are reported but not yet wired to any sink.
//! The generic Horizon-shaped layer
//! (`MovementEmissionWorld`, `apply_movement_emission`,
//! `block_movement_effects`, `process_flapping_movement`)
//! has no caller outside this file -- `entity_move`'s
//! same-named trait method is a separate provider seam --
//! so it is `pub(crate)`, not a claim of external use.
use horizon_core::{geometry::Vec3, position::BlockPos};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementEmission {
    None,
    Sounds,
    Events,
    All,
}
impl MovementEmission {
    pub fn sounds(self) -> bool {
        matches!(self, Self::Sounds | Self::All)
    }
    pub fn events(self) -> bool {
        matches!(self, Self::Events | Self::All)
    }
    pub fn anything(self) -> bool {
        self != Self::None
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct MovementDistances {
    pub movement: f32,
    pub flight: f32,
    pub next_step: f32,
}
impl MovementDistances {
    /// Java narrows to int, adds with wrapping overflow, then widens to float.
    pub fn next_step(&self) -> f32 {
        (self.movement as i32).wrapping_add(1) as f32
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementEvent {
    Step,
    Swim,
    Flap,
}
pub(crate) trait MovementEmissionWorld {
    type Error;
    type State: Copy;
    fn distances(&self) -> MovementDistances;
    fn set_movement_distance(&mut self, value: f32);
    fn set_flight_distance(&mut self, value: f32);
    fn set_next_step(&mut self, value: f32);
    fn on_position(&mut self) -> Result<BlockPos, Self::Error>;
    fn block_state(&mut self, p: BlockPos) -> Result<Self::State, Self::Error>;
    fn is_air(&mut self, s: Self::State) -> Result<bool, Self::Error>;
    fn climbable_tag(&mut self, s: Self::State) -> Result<bool, Self::Error>;
    fn is_powder_snow(&mut self, s: Self::State) -> Result<bool, Self::Error>;
    fn on_ground(&mut self) -> Result<bool, Self::Error>;
    fn crouching(&mut self) -> Result<bool, Self::Error>;
    fn on_rails(&mut self) -> Result<bool, Self::Error>;
    fn swimming(&mut self) -> Result<bool, Self::Error>;
    fn in_water(&mut self) -> Result<bool, Self::Error>;
    fn walking_step_sound(&mut self, p: BlockPos, s: Self::State) -> Result<(), Self::Error>;
    /// STEP uses current entity position and a context including this state.
    fn step_event(&mut self, s: Self::State) -> Result<(), Self::Error>;
    fn next_step(&mut self) -> Result<f32, Self::Error>;
    fn water_swim_sound(&mut self) -> Result<(), Self::Error>;
    fn entity_event(&mut self, event: MovementEvent) -> Result<(), Self::Error>;
    fn flapping(&mut self) -> Result<bool, Self::Error>;
    fn on_flap(&mut self) -> Result<(), Self::Error>;
    fn movement_emission(&mut self) -> Result<MovementEmission, Self::Error>;
}
fn climbable<W: MovementEmissionWorld>(world: &mut W, state: W::State) -> Result<bool, W::Error> {
    Ok(world.climbable_tag(state)? || world.is_powder_snow(state)?)
}
pub(crate) fn block_movement_effects<W: MovementEmissionWorld>(
    world: &mut W,
    p: BlockPos,
    state: W::State,
    sounds: bool,
    events: bool,
    movement: Vec3,
) -> Result<bool, W::Error> {
    if world.is_air(state)? {
        return Ok(false);
    }
    let climbable = climbable(world, state)?;
    if (world.on_ground()?
        || climbable
        || world.crouching()? && movement.y == 0.0
        || world.on_rails()?)
        && !world.swimming()?
    {
        if sounds {
            world.walking_step_sound(p, state)?;
        }
        if events {
            world.step_event(state)?;
        }
        Ok(true)
    } else {
        Ok(false)
    }
}
pub(crate) fn process_flapping_movement<W: MovementEmissionWorld>(world: &mut W) -> Result<(), W::Error> {
    if world.flapping()? {
        world.on_flap()?;
        if world.movement_emission()?.events() {
            world.entity_event(MovementEvent::Flap)?;
        }
    }
    Ok(())
}
// Horizon/Java scales by the double literal `0.6`, not
// `0.6F`: widening the float (0.6000000238418579) made
// every increment up to 1 f32 ulp too large, so the
// accumulators could cross `next_step` a move early.
fn scaled_full_distance(movement: Vec3) -> f32 {
    (movement.length() * 0.6) as f32
}
fn scaled_horizontal_distance(movement: Vec3) -> f32 {
    ((movement.x * movement.x + movement.z * movement.z).sqrt() * 0.6) as f32
}
/// The caller applies Entity.move's authority, emission and passenger guards.
/// Provider callbacks can change distance fields; subsequent reads see changes.
/// `full`/`horizontal` are the caller's scaled distances
/// ([`scaled_full_distance`]/[`scaled_horizontal_distance`]):
/// the Bedrock tracker needs `full` for its overflow guard
/// before dispatch, and handing both values in keeps that
/// guard from paying a second `Vec3::length()` (three
/// multiplies, two adds and a square root) for the same
/// movement on every accepted player move.
pub(crate) fn apply_movement_emission<W: MovementEmissionWorld>(
    world: &mut W,
    emission: MovementEmission,
    movement: Vec3,
    legacy_position: BlockPos,
    legacy_state: W::State,
    full: f32,
    horizontal: f32,
) -> Result<(), W::Error> {
    let p = world.on_position()?;
    let state = world.block_state(p)?;
    // Horizon accumulates both distances only inside the
    // non-air branch; the air branch is flapping alone.
    // Accumulating while falling/flying over air inflated
    // `movement`/`flight` and fired a spurious step (with
    // an advanced `next_step`) on landing.
    if world.is_air(state)? {
        process_flapping_movement(world)?;
        return Ok(());
    }
    let climbable = climbable(world, state)?;
    world.set_movement_distance(
        world.distances().movement + if climbable { full } else { horizontal },
    );
    world.set_flight_distance(world.distances().flight + full);
    if world.distances().movement > world.distances().next_step {
        let same = p == legacy_position;
        // The step event is attributed to the legacy cell
        // only while it is still the on-cell, and -- like
        // the swim/flap events -- only when this emission
        // emits events at all. Passing bare `same` leaked a
        // Step game event (sculk-visible in the Bedrock
        // output) for a sounds-only emission whenever the
        // cells coincided, while a differing cell already
        // gated on `emission.events()` below.
        let mut emitted = block_movement_effects(
            world,
            legacy_position,
            legacy_state,
            emission.sounds(),
            same && emission.events(),
            movement,
        )?;
        if !same {
            emitted |= block_movement_effects(world, p, state, false, emission.events(), movement)?;
        }
        if emitted {
            let next = world.next_step()?;
            world.set_next_step(next);
        } else if world.in_water()? {
            let next = world.next_step()?;
            world.set_next_step(next);
            if emission.sounds() {
                world.water_swim_sound()?;
            }
            if emission.events() {
                world.entity_event(MovementEvent::Swim)?;
            }
        }
    }
    Ok(())
}

/// Bedrock harmonization: the live Bedrock server has no
/// Horizon `Entity` object to implement
/// [`MovementEmissionWorld`] on -- player/mob state is plain
/// stored fields and blocks are read by canonical Bedrock
/// name. This tracker owns the copied Horizon distance
/// accumulators (`movementDistance` / `flightDistance` /
/// `nextStep`, vanilla-initialised to 0/0/1) and runs the
/// copied [`apply_movement_emission`] dispatch over facts
/// the caller read from its Bedrock world, returning the
/// step/swim/flap game events (the sculk-visible output)
/// and the step/swim sound requests. On Bedrock the
/// client plays its own footstep/swim sounds, so a server
/// caller queues only `events`; the sound requests are
/// still reported, in Horizon order, for callers that do
/// own sound output. Sneaking/flying suppression is the
/// caller's emission choice: `MovementEmission::None`
/// never enters the dispatch at all (Horizon `Entity.move`
/// guards on `emission.anything()` before accumulating),
/// so distances stay frozen and no step/swim/flap output
/// is produced while suppressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BedrockBlockFacts {
    pub air: bool,
    pub climbable_tag: bool,
    pub powder_snow: bool,
}

impl BedrockBlockFacts {
    /// Facts from a canonical Bedrock block name (with or
    /// without the `minecraft:` namespace). The climbable
    /// tag is the single owner in `climbing`.
    pub fn from_bedrock_name(name: &str) -> Self {
        // Same name tolerance as the `climbing` owner:
        // state properties (`[facing=...]`) and ASCII case
        // do not change which block this is.
        let base = name.split('[').next().unwrap_or(name);
        let short = base.rsplit(':').next().unwrap_or(base).trim();
        Self {
            air: ["air", "cave_air", "void_air"]
                .iter()
                .any(|member| short.eq_ignore_ascii_case(member)),
            climbable_tag: crate::climbing::bedrock_is_climbable_block(name),
            powder_snow: short.eq_ignore_ascii_case("powder_snow"),
        }
    }
}

/// One movement sample's worth of Bedrock facts, read by
/// the caller from its stored entity/block state.
#[derive(Clone, Copy, Debug)]
pub struct BedrockMovementSample {
    /// `getOnPos` cell and its block facts.
    pub on_position: BlockPos,
    pub on_block: BedrockBlockFacts,
    /// Legacy on-pos cell and its block facts (the cell
    /// step sounds/events are attributed to).
    pub legacy_position: BlockPos,
    pub legacy_block: BedrockBlockFacts,
    pub on_ground: bool,
    pub crouching: bool,
    pub on_rails: bool,
    pub swimming: bool,
    pub in_water: bool,
    pub flapping: bool,
}

/// Output of one [`BedrockMovementTracker::apply`], in
/// Horizon dispatch order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BedrockMovementOutput {
    pub events: Vec<MovementEvent>,
    /// Cells a walking step sound was requested for.
    pub step_sounds: Vec<BlockPos>,
    pub swim_sound: bool,
    pub flapped: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct BedrockMovementTracker {
    distances: MovementDistances,
}

impl Default for BedrockMovementTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl BedrockMovementTracker {
    pub fn new() -> Self {
        Self {
            distances: MovementDistances {
                movement: 0.0,
                flight: 0.0,
                next_step: 1.0,
            },
        }
    }

    pub fn distances(&self) -> MovementDistances {
        self.distances
    }

    /// Run the copied Horizon dispatch for one accepted
    /// movement delta. `emission == None`
    /// (sneaking/spectator) is Horizon `Entity.move`'s
    /// `anything()` guard: the dispatch is not entered,
    /// distances do not accumulate, and nothing is
    /// emitted. Without this guard the legacy-cell call
    /// inside the dispatch (whose event flag is the
    /// same-cell boolean, per the copied code) leaked a
    /// Step game event for a sneaking player.
    pub fn apply(
        &mut self,
        emission: MovementEmission,
        movement: Vec3,
        sample: BedrockMovementSample,
    ) -> BedrockMovementOutput {
        if !emission.anything() {
            return BedrockMovementOutput::default();
        }
        // Bedrock guard (no Horizon counterpart needed there,
        // where movement comes from the server's own physics):
        // the live delta is derived from client-reported
        // positions, and a non-finite component -- or finite
        // components whose length overflows to infinity --
        // would poison `movement`/`flight`/`next_step` with
        // NaN/inf forever, silently disabling every future
        // step/swim/flap event for this entity. Reject the
        // sample without accumulating, like the emission
        // guard above. A finite `f64` length is not enough:
        // the dispatch narrows the scaled length to `f32`,
        // so a huge finite delta (e.g. 1e100) -- or repeated
        // large deltas whose accumulated sum overflows --
        // would still land `inf` in the distance fields.
        // `full` bounds both increments the dispatch can add
        // (horizontal <= full), so checking it and both
        // accumulated sums covers every field it writes.
        // The same `full` is handed to the dispatch below,
        // so the length/square root is paid once per move.
        let full = scaled_full_distance(movement);
        let movement_bound = self.distances.movement + full;
        let flight_bound = self.distances.flight + full;
        if !movement.x.is_finite()
            || !movement.y.is_finite()
            || !movement.z.is_finite()
            || !full.is_finite()
            || !movement_bound.is_finite()
            || !flight_bound.is_finite()
        {
            return BedrockMovementOutput::default();
        }
        // A finite delta can still poison the tracker
        // through `next_step`: it is
        // `(movement as i32).wrapping_add(1) as f32`, so an
        // accumulated `movement` at or above 2^31 saturates
        // the cast and wraps `next_step` to -2^31, after
        // which every later move -- however small -- is
        // above `next_step` and emits a spurious
        // Step/Swim forever. Reject the sample before that
        // crossing, like the non-finite guard above, so
        // the tracker stays usable. `movement_bound` (the
        // full-distance upper bound) keeps this to one
        // comparison on ordinary moves; only a bound
        // crossing pays to work out the increment the
        // dispatch would actually add -- zero over air,
        // `full` on a climbable block, horizontal
        // otherwise -- so a huge vertical/air sample that
        // cannot move `movement` is not rejected.
        let mut horizontal = None;
        if movement_bound >= 2_147_483_648.0 {
            let increment = if sample.on_block.air {
                0.0
            } else if sample.on_block.climbable_tag || sample.on_block.powder_snow {
                full
            } else {
                let scaled = scaled_horizontal_distance(movement);
                horizontal = Some(scaled);
                scaled
            };
            if self.distances.movement + increment >= 2_147_483_648.0 {
                return BedrockMovementOutput::default();
            }
        }
        let mut world = BedrockEmissionWorld {
            distances: self.distances,
            sample,
            emission,
            output: BedrockMovementOutput::default(),
        };
        // The adapter world is infallible by construction.
        // Horizontal is scaled only after the guard passes,
        // so a rejected sample pays no second square root.
        let _ = apply_movement_emission(
            &mut world,
            emission,
            movement,
            sample.legacy_position,
            sample.legacy_block,
            full,
            horizontal.unwrap_or_else(|| scaled_horizontal_distance(movement)),
        );
        self.distances = world.distances;
        world.output
    }
}

struct BedrockEmissionWorld {
    distances: MovementDistances,
    sample: BedrockMovementSample,
    emission: MovementEmission,
    output: BedrockMovementOutput,
}

impl MovementEmissionWorld for BedrockEmissionWorld {
    type Error = ();
    type State = BedrockBlockFacts;

    fn distances(&self) -> MovementDistances {
        self.distances
    }
    fn set_movement_distance(&mut self, value: f32) {
        self.distances.movement = value;
    }
    fn set_flight_distance(&mut self, value: f32) {
        self.distances.flight = value;
    }
    fn set_next_step(&mut self, value: f32) {
        self.distances.next_step = value;
    }
    fn on_position(&mut self) -> Result<BlockPos, ()> {
        Ok(self.sample.on_position)
    }
    fn block_state(&mut self, p: BlockPos) -> Result<BedrockBlockFacts, ()> {
        // The dispatch only asks for the on-position cell;
        // when legacy and on cells coincide (the live
        // caller passes one cell for both) the on-block
        // facts are the answer, not the legacy facts.
        Ok(if p == self.sample.on_position {
            self.sample.on_block
        } else {
            self.sample.legacy_block
        })
    }
    fn is_air(&mut self, s: BedrockBlockFacts) -> Result<bool, ()> {
        Ok(s.air)
    }
    fn climbable_tag(&mut self, s: BedrockBlockFacts) -> Result<bool, ()> {
        Ok(s.climbable_tag)
    }
    fn is_powder_snow(&mut self, s: BedrockBlockFacts) -> Result<bool, ()> {
        Ok(s.powder_snow)
    }
    fn on_ground(&mut self) -> Result<bool, ()> {
        Ok(self.sample.on_ground)
    }
    fn crouching(&mut self) -> Result<bool, ()> {
        Ok(self.sample.crouching)
    }
    fn on_rails(&mut self) -> Result<bool, ()> {
        Ok(self.sample.on_rails)
    }
    fn swimming(&mut self) -> Result<bool, ()> {
        Ok(self.sample.swimming)
    }
    fn in_water(&mut self) -> Result<bool, ()> {
        Ok(self.sample.in_water)
    }
    fn walking_step_sound(
        &mut self,
        p: BlockPos,
        _s: BedrockBlockFacts,
    ) -> Result<(), ()> {
        self.output.step_sounds.push(p);
        Ok(())
    }
    fn step_event(&mut self, _s: BedrockBlockFacts) -> Result<(), ()> {
        self.output.events.push(MovementEvent::Step);
        Ok(())
    }
    fn next_step(&mut self) -> Result<f32, ()> {
        Ok(self.distances.next_step())
    }
    fn water_swim_sound(&mut self) -> Result<(), ()> {
        self.output.swim_sound = true;
        Ok(())
    }
    fn entity_event(&mut self, event: MovementEvent) -> Result<(), ()> {
        self.output.events.push(event);
        Ok(())
    }
    fn flapping(&mut self) -> Result<bool, ()> {
        Ok(self.sample.flapping)
    }
    fn on_flap(&mut self) -> Result<(), ()> {
        self.output.flapped = true;
        Ok(())
    }
    fn movement_emission(&mut self) -> Result<MovementEmission, ()> {
        Ok(self.emission)
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn sample(on_ground: bool, swimming: bool, in_water: bool) -> BedrockMovementSample {
        let pos = BlockPos { x: 0, y: 63, z: 0 };
        BedrockMovementSample {
            on_position: pos,
            on_block: BedrockBlockFacts::from_bedrock_name("minecraft:stone"),
            legacy_position: pos,
            legacy_block: BedrockBlockFacts::from_bedrock_name("minecraft:stone"),
            on_ground,
            crouching: false,
            on_rails: false,
            swimming,
            in_water,
            flapping: false,
        }
    }

    #[test]
    fn step_fires_on_distance_not_cell_crossing() {
        let mut t = BedrockMovementTracker::new();
        // 1 block at 0.6 factor: below next_step = 1, silent.
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        // Second block crosses 1.0: one Step + step sound,
        // next_step advances to 2 (int(movement)+1).
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);
        assert_eq!(out.step_sounds.len(), 1);
        assert_eq!(t.distances().next_step, 2.0);
    }

    #[test]
    fn distance_factor_is_the_double_literal_not_float() {
        // Java `(float)(distance * 0.6)`: for a 0.003-block
        // move the increment is f32 bits 0x3aebedfa; scaling
        // by widened `0.6f32` instead gave 0x3aebedfb (1 ulp
        // high) in both accumulators.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 0.003, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement.to_bits(), 0x3aeb_edfa);
        assert_eq!(t.distances().flight.to_bits(), 0x3aeb_edfa);
    }

    #[test]
    fn precomputed_scaled_distances_match_dispatch() {
        // Regression for the single-computation refactor:
        // the tracker guard computes `full` once and hands
        // it (plus the horizontal distance) to the dispatch
        // instead of the dispatch recomputing
        // `Vec3::length()`/square root for the same move.
        // A diagonal move where full != horizontal pins,
        // bit-exactly, which increment each accumulator
        // receives: stone takes horizontal for `movement`
        // and full for `flight`.
        let diag = Vec3 { x: 0.003, y: 0.004, z: 0.012 };
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(MovementEmission::All, diag, sample(true, false, false));
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement.to_bits(), 0x3bf3_30cf);
        assert_eq!(t.distances().flight.to_bits(), 0x3bff_9724);
        // Climbable on-block: `movement` takes the full
        // distance too, identical to `flight`.
        let mut ladder = sample(false, false, false);
        ladder.on_block = BedrockBlockFacts::from_bedrock_name("minecraft:ladder");
        ladder.legacy_block = ladder.on_block;
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(MovementEmission::All, diag, ladder);
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement.to_bits(), 0x3bff_9724);
        assert_eq!(t.distances().flight.to_bits(), 0x3bff_9724);
        // Vertical-only on stone: horizontal is exactly
        // zero, so `movement` stays put while `flight`
        // takes the full scaled distance -- the two
        // precomputed values are not swapped.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 0.0, y: 0.01, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight.to_bits(), 0x3bc4_9ba6);
    }

    #[test]
    fn swim_and_sneak_suppression() {
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            sample(false, true, true),
        );
        assert_eq!(out.events, vec![MovementEvent::Swim]);
        assert!(out.swim_sound);
        // Sneaking (emission None): Horizon `Entity.move`
        // never enters the dispatch, so nothing is
        // emitted (no leaked Step from the legacy-cell
        // call) and distances stay frozen -- a later
        // unsneaked step still needs its full distance.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::None,
            Vec3 { x: 4.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 0.0);
        assert_eq!(t.distances().next_step, 1.0);
        // Same-cell on/legacy with differing facts: the
        // on-block (air) answers, so no Step fires.
        let mut s = sample(true, false, false);
        s.on_block = BedrockBlockFacts::from_bedrock_name("minecraft:air");
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 4.0, y: 0.0, z: 0.0 },
            s,
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
    }

    #[test]
    fn sounds_only_emission_does_not_leak_step_event() {
        // Same legacy/on cell (the live caller's shape):
        // bare `same` used to be the legacy call's event
        // flag, so a sounds-only emission still queued a
        // Step game event, while a differing cell already
        // gated on `events()`. The step sound still fires
        // and `next_step` still advances.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::Sounds,
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty());
        assert_eq!(out.step_sounds.len(), 1);
        assert_eq!(t.distances().next_step, 2.0);
        // Events-only mirror: the event fires, no sound.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::Events,
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);
        assert!(out.step_sounds.is_empty());
        assert_eq!(t.distances().next_step, 2.0);
    }

    #[test]
    fn non_finite_movement_does_not_poison_tracker() {
        let mut t = BedrockMovementTracker::new();
        for bad in [
            Vec3 { x: f64::NAN, y: 0.0, z: 0.0 },
            Vec3 { x: f64::INFINITY, y: 0.0, z: 0.0 },
            // Finite components, overflowing length.
            Vec3 { x: 1e200, y: 1e200, z: 0.0 },
        ] {
            let out = t.apply(MovementEmission::All, bad, sample(true, false, false));
            assert!(out.events.is_empty() && out.step_sounds.is_empty());
            assert_eq!(t.distances().movement, 0.0);
            assert_eq!(t.distances().flight, 0.0);
            assert_eq!(t.distances().next_step, 1.0);
        }
        // The tracker still steps normally afterwards.
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);
    }

    #[test]
    fn huge_finite_movement_does_not_poison_tracker() {
        // Finite components and finite f64 length, but the
        // scaled length overflows f32 to inf in the
        // dispatch; without the guard `movement`/`flight`
        // would be inf forever.
        let mut t = BedrockMovementTracker::new();
        for bad in [
            Vec3 { x: 1e39, y: 0.0, z: 0.0 },
            Vec3 { x: 1e100, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: -1e100, z: 0.0 },
        ] {
            let out = t.apply(MovementEmission::All, bad, sample(true, false, false));
            assert!(out.events.is_empty() && out.step_sounds.is_empty());
            assert_eq!(t.distances().movement, 0.0);
            assert_eq!(t.distances().flight, 0.0);
            assert_eq!(t.distances().next_step, 1.0);
        }
        // The tracker still steps normally afterwards.
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);
    }

    #[test]
    fn huge_finite_step_does_not_wrap_next_step() {
        // Finite and f32-finite, but the scaled distance
        // (6e9) crosses 2^31: without the guard
        // `next_step` wrapped to -2^31 and every later
        // move emitted a spurious Step forever.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1e10, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 0.0);
        assert_eq!(t.distances().next_step, 1.0);
        // The tracker still steps normally afterwards, and
        // a small move does not fire against a wrapped
        // negative `next_step`.
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);

        // Cumulative crossing: the first 3e9-block move
        // lands at 1.8e9 (< 2^31) and steps; repeating it
        // would cross, so it is rejected whole and the
        // accumulated distances do not move.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 3e9, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);
        assert_eq!(t.distances().movement, 1_800_000_000.0);
        let before = t.distances();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 3e9, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, before.movement);
        assert_eq!(t.distances().flight, before.flight);
        assert_eq!(t.distances().next_step, before.next_step);
        assert!(t.distances().next_step > 0.0);

        // A huge vertical sample on stone adds only the
        // horizontal increment (zero) to `movement`, so it
        // cannot wrap `next_step` and is not rejected:
        // `flight` takes the full distance as before.
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 0.0, y: 1e10, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 6_000_000_000.0);
        assert_eq!(t.distances().next_step, 1.0);

        // On a climbable block the same vertical sample
        // would add the full distance to `movement`, so
        // it is rejected whole.
        let mut ladder = sample(false, false, false);
        ladder.on_block = BedrockBlockFacts::from_bedrock_name("minecraft:ladder");
        ladder.legacy_block = ladder.on_block;
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 0.0, y: 1e10, z: 0.0 },
            ladder,
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 0.0);
        assert_eq!(t.distances().next_step, 1.0);

        // Over air nothing accumulates, so a huge
        // flapping sample still flaps with frozen
        // distances.
        let mut air = sample(false, false, false);
        air.on_block = BedrockBlockFacts::from_bedrock_name("minecraft:air");
        air.legacy_block = air.on_block;
        air.flapping = true;
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1e10, y: 0.0, z: 0.0 },
            air,
        );
        assert_eq!(out.events, vec![MovementEvent::Flap]);
        assert!(out.flapped);
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 0.0);
        assert_eq!(t.distances().next_step, 1.0);
    }

    #[test]
    fn air_movement_flaps_without_accumulating_distances() {
        // Horizon accumulates movement/flight distance only
        // when the on-block is not air; over air only the
        // flapping branch runs. A long fall/flight must not
        // inflate the accumulators or fire a step on landing.
        let mut air = sample(false, false, false);
        air.on_block = BedrockBlockFacts::from_bedrock_name("minecraft:air");
        air.legacy_block = air.on_block;
        let mut t = BedrockMovementTracker::new();
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 4.0, y: -4.0, z: 0.0 },
            air,
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 0.0);
        assert_eq!(t.distances().next_step, 1.0);
        // Flapping still dispatches over air, distances frozen.
        air.flapping = true;
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 4.0, y: -1.0, z: 0.0 },
            air,
        );
        assert_eq!(out.events, vec![MovementEvent::Flap]);
        assert!(out.flapped);
        assert_eq!(t.distances().movement, 0.0);
        assert_eq!(t.distances().flight, 0.0);
        // Landing still needs the full step distance: the
        // first grounded block (0.6) is silent, the second steps.
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert!(out.events.is_empty() && out.step_sounds.is_empty());
        let out = t.apply(
            MovementEmission::All,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            sample(true, false, false),
        );
        assert_eq!(out.events, vec![MovementEvent::Step]);
    }

    #[test]
    fn bedrock_names_classify() {
        assert!(BedrockBlockFacts::from_bedrock_name("minecraft:air").air);
        assert!(BedrockBlockFacts::from_bedrock_name("ladder").climbable_tag);
        assert!(BedrockBlockFacts::from_bedrock_name("minecraft:powder_snow").powder_snow);
        assert!(!BedrockBlockFacts::from_bedrock_name("minecraft:stone").air);
        // State properties and case do not change the block.
        assert!(BedrockBlockFacts::from_bedrock_name(
            "minecraft:Powder_Snow[depth=1]"
        )
        .powder_snow);
        assert!(BedrockBlockFacts::from_bedrock_name("minecraft:AIR").air);
    }
}

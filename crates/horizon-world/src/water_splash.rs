//! Water-entry sound, particles and game event, with native random draw order.
use horizon_core::geometry::Vec3;
use std::fmt;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplashParticle {
    Bubble,
    Splash,
}
pub trait WaterSplashWorld {
    type Error;
    type Entity: Copy + PartialEq;
    type Sound: Copy;
    fn this_entity(&self) -> Self::Entity;
    fn controlling_passenger(&mut self) -> Result<Option<Self::Entity>, Self::Error>;
    fn velocity(&mut self, entity: Self::Entity) -> Result<Vec3, Self::Error>;
    fn splash_sound(&mut self, high_speed: bool) -> Result<Self::Sound, Self::Error>;
    fn random_float(&mut self) -> Result<f32, Self::Error>;
    fn random_double(&mut self) -> Result<f64, Self::Error>;
    fn play_sound(
        &mut self,
        sound: Self::Sound,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error>;
    fn position(&self) -> Vec3;
    fn width(&self) -> f32;
    fn particle(
        &mut self,
        kind: SplashParticle,
        position: Vec3,
        velocity: Vec3,
    ) -> Result<(), Self::Error>;
    fn splash_event(&mut self) -> Result<(), Self::Error>;
}
#[derive(Debug)]
pub enum SplashError<E> {
    World(E),
    BudgetExceeded,
}
impl<E: fmt::Display> fmt::Display for SplashError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::BudgetExceeded => f.write_str("water splash particle budget exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SplashError<E> {}
pub fn water_splash<W: WaterSplashWorld>(
    world: &mut W,
    mut budget: usize,
) -> Result<(), SplashError<W::Error>> {
    let source = world
        .controlling_passenger()
        .map_err(SplashError::World)?
        .unwrap_or(world.this_entity());
    let scale = if source == world.this_entity() {
        0.2f32
    } else {
        0.9f32
    };
    let velocity = world.velocity(source).map_err(SplashError::World)?;
    let energy = velocity.x * velocity.x * f64::from(0.2f32)
        + velocity.y * velocity.y
        + velocity.z * velocity.z * f64::from(0.2f32);
    let volume = energy.sqrt() as f32 * scale;
    let volume = if volume.is_nan() {
        volume
    } else {
        1.0f32.min(volume)
    };
    let sound = world
        .splash_sound(volume.is_nan() || volume >= 0.25)
        .map_err(SplashError::World)?;
    let pitch = 1.0
        + (world.random_float().map_err(SplashError::World)?
            - world.random_float().map_err(SplashError::World)?)
            * 0.4;
    world
        .play_sound(sound, volume, pitch)
        .map_err(SplashError::World)?;
    // `as f64`, not `as f32`: above 2^24 an `f32` cannot
    // represent every integer, so the surface row (and the
    // `+ 1` below) rounded to a neighbouring row — at
    // y = 2^24 + 1 particles landed 2 blocks low. Every
    // `i32` is exact in `f64`, and the `i32` cast keeps the
    // vanilla block-position saturation for out-of-range y.
    let surface = world.position().y.floor() as i32 as f64;
    let mut i = 0i32;
    while (i as f32) < 1.0 + world.width() * 20.0 {
        // The bubble+splash pair is one vanilla iteration, so
        // the budget must cover both before any draw or
        // particle: an odd remaining budget previously emitted
        // a lone bubble (consuming the pair's draws) and only
        // then reported `BudgetExceeded`, splitting the pair.
        if budget < 2 {
            return Err(SplashError::BudgetExceeded);
        }
        budget -= 2;
        // Vanilla draws one offset per iteration and places the
        // bubble and splash pair at that same offset, interleaved.
        let dx = (world.random_double().map_err(SplashError::World)? * 2.0 - 1.0)
            * f64::from(world.width());
        let dz = (world.random_double().map_err(SplashError::World)? * 2.0 - 1.0)
            * f64::from(world.width());
        let position = Vec3::new(
            world.position().x + dx,
            surface + 1.0,
            world.position().z + dz,
        );
        for kind in [SplashParticle::Bubble, SplashParticle::Splash] {
            let particle_velocity = match kind {
                SplashParticle::Bubble => Vec3::new(
                    velocity.x,
                    velocity.y
                        - world.random_double().map_err(SplashError::World)? * f64::from(0.2f32),
                    velocity.z,
                ),
                SplashParticle::Splash => velocity,
            };
            world
                .particle(kind, position, particle_velocity)
                .map_err(SplashError::World)?;
        }
        i = i.wrapping_add(1);
    }
    world.splash_event().map_err(SplashError::World)
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: the copied `water_splash` kernel above is the
// single owner of the vanilla `Entity.doWaterSplashEffect` decisions
// (controlling-passenger velocity source and 0.2/0.9 scale, energy ->
// volume capped at 1, high-speed sound selection at volume >= 0.25,
// pitch draw order, paired bubble/splash at one drawn offset per
// iteration, `1 + width*20` iterations, surface row
// `floor(y) + 1`, bubble velocity draw). The
// Bedrock server keeps no entity object implementing
// `WaterSplashWorld`, so this plain-data adapter runs the same kernel
// over stored state and returns every decision for the caller to put
// on the wire: `random.splash` PlaySound carries the exact volume and
// pitch (the LevelSoundEvent form cannot), and each particle
// placement becomes one SpawnParticleEffect (that packet has no
// velocity field, so particle velocity is recorded here for parity
// but the client particle definition owns motion on Bedrock). The
// game-event tail has no Bedrock wire form and is dropped by the
// adapter. Live caller: the air->water edge in `src/server.rs`,
// which replaced its fixed-volume splash cue with this output.
// ---------------------------------------------------------------------------

/// One particle placement decided by the copied kernel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockSplashParticle {
    pub kind: SplashParticle,
    pub position: Vec3,
    pub velocity: Vec3,
}

/// The full Bedrock-boundary result of one water entry.
#[derive(Clone, Debug, PartialEq)]
pub struct BedrockWaterSplash {
    /// Vanilla high-speed sound variant was selected
    /// (volume >= 0.25).
    pub high_speed: bool,
    pub volume: f32,
    pub pitch: f32,
    pub particles: Vec<BedrockSplashParticle>,
}

/// Generic over the draw closure so the unit-interval clamp in
/// `bedrock_water_splash` inlines into each draw instead of
/// costing a second `dyn FnMut` dispatch per draw on top of the
/// caller's own; the public API still takes `&mut dyn FnMut`.
struct BedrockSplashWorld<'a, R: FnMut() -> f64> {
    position: Vec3,
    width: f32,
    velocity: Vec3,
    passenger_velocity: Option<Vec3>,
    random: &'a mut R,
    sound: Option<(bool, f32, f32)>,
    /// False when the position is not wire-safe: placements are
    /// discarded either way, so storing them only to drop the
    /// Vec is wasted allocation and pushes. The kernel still
    /// runs in full, so sound and the random draw order/count
    /// are unchanged.
    collect_particles: bool,
    particles: Vec<BedrockSplashParticle>,
}

impl<R: FnMut() -> f64> WaterSplashWorld for BedrockSplashWorld<'_, R> {
    type Error = std::convert::Infallible;
    /// `false` is the splashing entity, `true` its controlling
    /// passenger (the kernel only compares identity).
    type Entity = bool;
    type Sound = bool;

    fn this_entity(&self) -> bool {
        false
    }
    fn controlling_passenger(&mut self) -> Result<Option<bool>, Self::Error> {
        Ok(self.passenger_velocity.map(|_| true))
    }
    fn velocity(&mut self, entity: bool) -> Result<Vec3, Self::Error> {
        Ok(if entity {
            self.passenger_velocity.unwrap_or(self.velocity)
        } else {
            self.velocity
        })
    }
    fn splash_sound(&mut self, high_speed: bool) -> Result<bool, Self::Error> {
        Ok(high_speed)
    }
    fn random_float(&mut self) -> Result<f32, Self::Error> {
        // Java `nextFloat` returns `k / 2^24` for an integer
        // `k` in `[0, 2^24)`: the top 24 bits of the draw,
        // truncated, never rounded. Casting the caller's
        // 53-bit unit `f64` straight to `f32` rounded to
        // nearest instead, producing values off that grid
        // (e.g. `0.1f32`, which vanilla can never draw) and
        // rounding a draw just below 1 up to exactly `1.0f32`.
        // The draw is already clamped to `[0, 1)`, so the
        // scaled floor is in `[0, 2^24)` and both the division
        // and the `f32` cast are exact.
        Ok((((self.random)() * 16_777_216.0).floor() / 16_777_216.0) as f32)
    }
    fn random_double(&mut self) -> Result<f64, Self::Error> {
        Ok((self.random)())
    }
    fn play_sound(
        &mut self,
        sound: bool,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error> {
        self.sound = Some((sound, volume, pitch));
        Ok(())
    }
    fn position(&self) -> Vec3 {
        self.position
    }
    fn width(&self) -> f32 {
        self.width
    }
    fn particle(
        &mut self,
        kind: SplashParticle,
        position: Vec3,
        velocity: Vec3,
    ) -> Result<(), Self::Error> {
        if self.collect_particles {
            self.particles.push(BedrockSplashParticle {
                kind,
                position,
                velocity,
            });
        }
        Ok(())
    }
    fn splash_event(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Widest vanilla entity bounding box (ender dragon); also the
/// player collision query's invalid-dimension cap. A wider stored
/// width is corrupt (e.g. an infinite scale attribute): uncapped it
/// made the kernel spend the whole particle budget on bubbles at
/// infinite offsets and starve the splash kind entirely.
const MAX_BEDROCK_SPLASH_WIDTH: f32 = 16.0;

fn finite_or_zero(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn sanitized_velocity(velocity: Vec3) -> Vec3 {
    Vec3::new(
        finite_or_zero(velocity.x),
        finite_or_zero(velocity.y),
        finite_or_zero(velocity.z),
    )
}

/// The caller casts particle coordinates to `f32` for the wire, so
/// a component must be finite and inside `f32` range (with room
/// for the width offset) for placements to be wire-safe. The
/// kernel also casts `floor(y)` to `i32` for the surface row, so
/// `y` must lie in the range whose floor that cast represents
/// exactly: beyond it the cast saturates and particles would be
/// placed at `i32::MIN`/`i32::MAX` instead of the entity's row.
fn wire_safe_position(position: Vec3) -> bool {
    let limit = f64::from(f32::MAX) - 64.0;
    position.y >= f64::from(i32::MIN)
        && position.y < f64::from(i32::MIN).abs()
        && [position.x, position.y, position.z]
            .iter()
            .all(|c| c.is_finite() && c.abs() <= limit)
}

/// Run the copied kernel for one Bedrock water entry. `random`
/// supplies unit draws in the kernel's exact order (two pitch
/// floats, then per iteration dx, dz and the bubble velocity
/// drop; the splash shares the bubble's offset, no extra draw). Corrupt boundary inputs are sanitized before the kernel
/// sees them, so its output is always wire-safe: non-finite
/// velocity components read as 0 (a NaN component previously put a
/// NaN volume on the PlaySound packet), a non-finite,
/// beyond-`f32`, or beyond-`i32`-surface-row position suppresses
/// particle placements instead of putting NaN/inf coordinates (or
/// a saturated surface row) on the wire (sound still plays),
/// width is clamped to
/// `0..=16` (non-finite reads as 0), and draws are clamped to the
/// half-open unit interval `[0, 1)` Java's
/// `nextFloat`/`nextDouble` return (non-finite reads as the
/// neutral 0.5), so offsets stay strictly inside the width and
/// the bubble drop strictly below `0.2`; the two pitch draws are
/// additionally truncated onto `nextFloat`'s `2^-24` grid. With
/// the width cap both particle kinds always complete inside the
/// budget.
pub fn bedrock_water_splash(
    position: Vec3,
    width: f32,
    velocity: Vec3,
    passenger_velocity: Option<Vec3>,
    random: &mut dyn FnMut() -> f64,
) -> BedrockWaterSplash {
    let width = if width.is_finite() {
        width.clamp(0.0, MAX_BEDROCK_SPLASH_WIDTH)
    } else {
        0.0
    };
    let mut unit_random = || {
        let draw = random();
        if draw.is_finite() {
            // `[0, 1)`, not `[0, 1]`: the old inclusive clamp let
            // a draw of exactly 1 (or a corrupt draw above it)
            // place particles exactly on the `+width` edge
            // vanilla never reaches. The ceiling sits a few ulps
            // below 1 rather than at the largest `f64` below 1
            // (`1 - 2^-53`, `nextDouble`'s maximum): at that
            // ceiling the kernel's bubble velocity
            // `vy - draw * 0.2f` rounded back to exactly
            // `vy - 0.2f` for `vy = -1` and `-2`, the full drop
            // the half-open clamp exists to exclude, so the
            // strict-below-`0.2` guarantee was not representable.
            // Only draws within `2^-49` of 1 are affected.
            draw.clamp(0.0, 1.0 - 8.0 * f64::EPSILON)
        } else {
            0.5
        }
    };
    let position_wire_safe = wire_safe_position(position);
    let mut world = BedrockSplashWorld {
        position: sanitized_velocity(position),
        width,
        velocity: sanitized_velocity(velocity),
        passenger_velocity: passenger_velocity.map(sanitized_velocity),
        random: &mut unit_random,
        sound: None,
        collect_particles: position_wire_safe,
        // Exact final size: one bubble+splash pair per kernel
        // iteration (`i < 1 + width * 20`), so the Vec never
        // reallocates or overshoots while particles are pushed.
        // No allocation at all when placements will be discarded.
        particles: if position_wire_safe {
            Vec::with_capacity(2 * ((1.0 + width * 20.0).ceil() as usize))
        } else {
            Vec::new()
        },
    };
    let _ = water_splash(&mut world, 4096);
    let (high_speed, volume, pitch) = world.sound.unwrap_or((false, 0.0, 1.0));
    BedrockWaterSplash {
        high_speed,
        volume,
        pitch,
        // Empty when the position was not wire-safe: placements
        // were never collected (see `collect_particles`).
        particles: world.particles,
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn draws(values: &[f64]) -> impl FnMut() -> f64 {
        let mut iter = values.iter().copied().cycle();
        move || iter.next().unwrap()
    }

    #[test]
    fn slow_entry_is_quiet_and_places_paired_bubbles_and_splash() {
        // vy = -1: energy 1, volume sqrt(1) * 0.2 = 0.2 < 0.25.
        let mut random = draws(&[0.5]);
        let out = bedrock_water_splash(
            Vec3::new(10.5, 63.2, -4.5),
            0.6,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        assert!(!out.high_speed);
        assert_eq!(out.volume, 0.2);
        assert_eq!(out.pitch, 1.0);
        // 1 + 0.6*20 = 13 iterations, each a bubble+splash pair
        // at one drawn offset, surface 63 + 1.
        assert_eq!(out.particles.len(), 26);
        for pair in out.particles.chunks_exact(2) {
            assert_eq!(pair[0].kind, SplashParticle::Bubble);
            assert_eq!(pair[1].kind, SplashParticle::Splash);
            assert_eq!(pair[0].position, pair[1].position);
            assert_eq!(pair[0].position.y, 64.0);
        }
        // Centred draws: dx = dz = 0; bubble vy drops by 0.5 * 0.2.
        assert_eq!(out.particles[0].position.x, 10.5);
        assert_eq!(out.particles[0].velocity.y, -1.0 - 0.5 * f64::from(0.2f32));
        assert_eq!(out.particles[1].velocity.y, -1.0);
    }

    #[test]
    fn fast_passenger_entry_caps_volume_and_selects_high_speed() {
        // Controlling passenger at vy = -2: scale 0.9, raw volume
        // 1.8 capped to 1. Pitch draws 1 then 0: 1 + 0.4.
        let mut seq = [1.0f64, 0.0].into_iter().chain(std::iter::repeat(0.5));
        let mut random = move || seq.next().unwrap();
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            0.6,
            Vec3::new(0.0, 0.0, 0.0),
            Some(Vec3::new(0.0, -2.0, 0.0)),
            &mut random,
        );
        assert!(out.high_speed);
        assert_eq!(out.volume, 1.0);
        assert_eq!(out.pitch, 1.4);
    }

    #[test]
    fn horizontal_energy_is_discounted_and_nan_velocity_is_sanitized() {
        // vx = 1 alone: energy 0.2, volume sqrt(0.2) * 0.2 < 0.25.
        let mut random = draws(&[0.5]);
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            0.6,
            Vec3::new(1.0, 0.0, 0.0),
            None,
            &mut random,
        );
        assert!(!out.high_speed);
        assert!((out.volume - 0.2f64.sqrt() as f32 * 0.2).abs() < 1e-7);

        // A corrupt NaN component reads as 0 at the Bedrock
        // boundary instead of putting a NaN volume on the wire;
        // the finite vy still drives the splash.
        let mut random = draws(&[0.5]);
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            0.6,
            Vec3::new(f64::NAN, -1.0, f64::INFINITY),
            None,
            &mut random,
        );
        assert!(!out.high_speed);
        assert_eq!(out.volume, 0.2);
        assert!(out
            .particles
            .iter()
            .all(|p| p.velocity.x == 0.0 && p.velocity.z == 0.0));
    }

    #[test]
    fn corrupt_width_and_draws_stay_wire_safe_and_balanced() {
        // Infinite width previously spent the whole 4096 budget
        // on bubbles at infinite offsets, with no splash kind.
        let mut random = draws(&[f64::NAN, f64::INFINITY, -3.0, 7.0]);
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            f32::INFINITY,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        assert!(out.volume.is_finite() && out.pitch.is_finite());
        // Width reads as 0: one centred particle per kind.
        assert_eq!(out.particles.len(), 2);
        assert_eq!(out.particles[0].kind, SplashParticle::Bubble);
        assert_eq!(out.particles[1].kind, SplashParticle::Splash);
        assert_eq!(out.particles[0].position, out.particles[1].position);
        assert!(out
            .particles
            .iter()
            .all(|p| p.position.x == 0.0 && p.position.z == 0.0));

        // A huge finite width clamps to the 16-block cap, so
        // both kinds complete (321 each) at bounded offsets.
        let mut random = draws(&[1.0]);
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            1.0e30,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        assert_eq!(out.particles.len(), 642);
        assert!(out
            .particles
            .iter()
            .all(|p| p.position.x.abs() <= 16.0 && p.position.z.abs() <= 16.0));
        assert!(out.particles.chunks_exact(2).all(|pair| {
            pair[0].kind == SplashParticle::Bubble
                && pair[1].kind == SplashParticle::Splash
                && pair[0].position == pair[1].position
        }));
    }

    #[test]
    fn corrupt_position_suppresses_particles_but_keeps_sound() {
        // Non-finite or beyond-f32 position previously produced
        // NaN/inf particle coordinates for the wire cast.
        for position in [
            Vec3::new(f64::NAN, 64.0, 0.0),
            Vec3::new(0.0, f64::INFINITY, 0.0),
            Vec3::new(1.0e300, 64.0, 0.0),
        ] {
            let mut random = draws(&[0.5]);
            let out = bedrock_water_splash(
                position,
                0.6,
                Vec3::new(0.0, -1.0, 0.0),
                None,
                &mut random,
            );
            assert!(out.particles.is_empty(), "{position:?}");
            assert_eq!(out.volume, 0.2);
            assert!(out.pitch.is_finite());
        }
    }

    #[test]
    fn y_beyond_i32_surface_row_suppresses_particles_but_keeps_sound() {
        // Finite and inside f32 range, but floor(y) does not fit
        // the kernel's i32 surface-row cast: it saturated, placing
        // particles at y = 2147483648.0 / -2147483647.0 instead of
        // the entity's row (3000000001.0 / -2999999999.0).
        for y in [3.0e9, -3.0e9] {
            let mut random = draws(&[0.5]);
            let out = bedrock_water_splash(
                Vec3::new(0.0, y, 0.0),
                0.6,
                Vec3::new(0.0, -1.0, 0.0),
                None,
                &mut random,
            );
            assert!(out.particles.is_empty(), "y={y}");
            assert_eq!(out.volume, 0.2);
            assert!(out.pitch.is_finite());
        }
    }

    #[test]
    fn surface_row_stays_exact_above_f32_integer_precision() {
        // Regression: the kernel cast `floor(y)` through `f32`,
        // which cannot represent every integer above 2^24. At
        // y = 2^24 + 1 the surface row rounded down and the
        // `+ 1` rounded away too, placing particles at
        // 16777216.0 instead of 16777218.0 — two blocks low,
        // even though this y is wire-safe and inside the `i32`
        // surface-row range.
        let mut random = draws(&[0.5]);
        let out = bedrock_water_splash(
            Vec3::new(0.0, 16_777_217.0, 0.0),
            0.6,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        assert!(!out.particles.is_empty());
        assert!(out
            .particles
            .iter()
            .all(|p| p.position.y == 16_777_218.0));
    }

    #[test]
    fn unit_draws_stay_below_one_like_java_next_double() {
        // Java `nextDouble`/`nextFloat` return `[0, 1)`, so the
        // offset `(draw * 2 - 1) * width` lies in
        // `[-width, width)` and the bubble drop `draw * 0.2f`
        // stays below `0.2f`. The old inclusive `[0, 1]` clamp
        // let a draw of exactly 1 (or a corrupt draw above it)
        // land exactly on the `+width` edge with a full `0.2f`
        // drop, values vanilla can never produce.
        for edge in [1.0, 7.0] {
            // Pitch draws first (edge, then 0), then every
            // particle draw at the edge.
            let mut seq = [edge, 0.0].into_iter().chain(std::iter::repeat(edge));
            let mut random = move || seq.next().unwrap();
            let out = bedrock_water_splash(
                Vec3::new(0.0, 64.0, 0.0),
                0.6,
                Vec3::new(0.0, -1.0, 0.0),
                None,
                &mut random,
            );
            let width = f64::from(0.6f32);
            assert!(!out.particles.is_empty(), "edge={edge}");
            for particle in &out.particles {
                assert!(particle.position.x < width, "edge={edge}");
                assert!(particle.position.x > 0.0, "edge={edge}");
                assert!(particle.position.z < width, "edge={edge}");
                assert!(particle.position.z > 0.0, "edge={edge}");
            }
            let bubble = out.particles[0];
            assert_eq!(bubble.kind, SplashParticle::Bubble);
            assert!(
                bubble.velocity.y > -1.0 - f64::from(0.2f32),
                "edge={edge}"
            );
            assert!(bubble.velocity.y < -1.0, "edge={edge}");
            assert!(out.pitch.is_finite() && out.pitch <= 1.4, "edge={edge}");
        }
    }

    #[test]
    fn corrupt_edge_draw_drop_stays_representably_below_full() {
        // Regression: clamping corrupt draws to the largest
        // `f64` below 1 (`1 - 2^-53`) still let the bubble
        // velocity round to exactly `vy - 0.2f` at `vy = -1`
        // (the `unit_draws_stay_below_one` test above was red)
        // and at `vy = -2`, the full drop the half-open clamp
        // exists to exclude.
        for vy in [-1.0, -2.0] {
            let mut seq = [1.0f64, 0.0].into_iter().chain(std::iter::repeat(7.0));
            let mut random = move || seq.next().unwrap();
            let out = bedrock_water_splash(
                Vec3::new(0.0, 64.0, 0.0),
                0.6,
                Vec3::new(0.0, vy, 0.0),
                None,
                &mut random,
            );
            let bubble = out.particles[0];
            assert_eq!(bubble.kind, SplashParticle::Bubble);
            assert!(
                bubble.velocity.y > vy - f64::from(0.2f32),
                "vy={vy}"
            );
            assert!(bubble.velocity.y < vy, "vy={vy}");
            assert!(
                bubble.position.x.abs() < f64::from(0.6f32),
                "vy={vy}"
            );
        }
    }

    #[test]
    fn particle_vec_is_allocated_at_exact_final_size() {
        // Speed regression: the particle Vec used to grow by
        // doubling, reallocating and overshooting its final
        // size mid-splash; it is now allocated at the exact
        // pair count up front.
        let mut random = draws(&[0.5]);
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            16.0,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        assert_eq!(out.particles.len(), 642);
        assert_eq!(out.particles.capacity(), out.particles.len());
    }

    #[test]
    fn discarded_particles_still_consume_every_kernel_draw() {
        // Speed regression guard: when the position is not
        // wire-safe the placements are no longer stored, but the
        // kernel must still run in full — skipping it would
        // shift the caller's random sequence and drop the sound.
        let count = std::cell::Cell::new(0usize);
        let mut random = || {
            count.set(count.get() + 1);
            0.5
        };
        let out = bedrock_water_splash(
            Vec3::new(f64::NAN, 64.0, 0.0),
            0.6,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        assert!(out.particles.is_empty());
        assert_eq!(out.volume, 0.2);
        assert_eq!(out.pitch, 1.0);
        // Two pitch draws, then per iteration (13 at width 0.6)
        // dx, dz and the bubble velocity drop.
        assert_eq!(count.get(), 2 + 13 * 3);
    }

    #[test]
    fn pitch_draws_are_truncated_onto_java_next_float_grid() {
        // Regression: the pitch draws cast the caller's 53-bit
        // unit `f64` straight to `f32`, rounding to nearest.
        // Java `nextFloat` truncates to the top 24 bits, so
        // every pitch draw is `k / 2^24`; the rounded cast
        // produced off-grid values vanilla can never draw and,
        // for this pair, a pitch one `f32` ulp too high
        // (1.0779003 instead of 1.0779002).
        let mut seq = [0.8812341399904053f64, 0.6864835649510556]
            .into_iter()
            .chain(std::iter::repeat(0.5));
        let mut random = move || seq.next().unwrap();
        let out = bedrock_water_splash(
            Vec3::new(0.0, 64.0, 0.0),
            0.6,
            Vec3::new(0.0, -1.0, 0.0),
            None,
            &mut random,
        );
        // floor(draw * 2^24) for the two draws above.
        let expected = 1.0
            + (14_784_655.0f32 / 16_777_216.0
                - 11_517_283.0f32 / 16_777_216.0)
                * 0.4;
        assert_eq!(out.pitch, expected);
    }

    struct BudgetWorld {
        particles: Vec<SplashParticle>,
        draws: usize,
    }

    impl WaterSplashWorld for BudgetWorld {
        type Error = std::convert::Infallible;
        type Entity = ();
        type Sound = ();

        fn this_entity(&self) {}
        fn controlling_passenger(
            &mut self,
        ) -> Result<Option<()>, Self::Error> {
            Ok(None)
        }
        fn velocity(&mut self, _: ()) -> Result<Vec3, Self::Error> {
            Ok(Vec3::new(0.0, -1.0, 0.0))
        }
        fn splash_sound(&mut self, _: bool) -> Result<(), Self::Error> {
            Ok(())
        }
        fn random_float(&mut self) -> Result<f32, Self::Error> {
            self.draws += 1;
            Ok(0.5)
        }
        fn random_double(&mut self) -> Result<f64, Self::Error> {
            self.draws += 1;
            Ok(0.5)
        }
        fn play_sound(
            &mut self,
            _: (),
            _: f32,
            _: f32,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn position(&self) -> Vec3 {
            Vec3::new(0.0, 64.0, 0.0)
        }
        fn width(&self) -> f32 {
            0.6
        }
        fn particle(
            &mut self,
            kind: SplashParticle,
            _: Vec3,
            _: Vec3,
        ) -> Result<(), Self::Error> {
            self.particles.push(kind);
            Ok(())
        }
        fn splash_event(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn budget_never_splits_a_bubble_splash_pair() {
        // Regression: an odd remaining budget emitted a lone
        // bubble (consuming the pair's dx, dz and bubble draws)
        // and only then reported `BudgetExceeded` — budget 1
        // gave 1 bubble / 0 splash in 5 draws, budget 25 gave
        // 13 / 12 in 41 draws, at width 0.6 (13 pairs).
        for (budget, pairs, draws) in [(1, 0, 2), (25, 12, 38)] {
            let mut world = BudgetWorld {
                particles: Vec::new(),
                draws: 0,
            };
            assert!(
                matches!(
                    water_splash(&mut world, budget),
                    Err(SplashError::BudgetExceeded)
                ),
                "budget={budget}"
            );
            assert_eq!(world.particles.len(), 2 * pairs, "budget={budget}");
            assert_eq!(
                world
                    .particles
                    .iter()
                    .filter(|kind| **kind == SplashParticle::Bubble)
                    .count(),
                pairs,
                "budget={budget}"
            );
            // Two pitch draws, then three per completed pair;
            // the rejected pair consumes no draw.
            assert_eq!(world.draws, draws, "budget={budget}");
        }

        // The exact sufficient budget still completes in full.
        let mut world = BudgetWorld {
            particles: Vec::new(),
            draws: 0,
        };
        assert!(water_splash(&mut world, 26).is_ok());
        assert_eq!(world.particles.len(), 26);
        assert_eq!(world.draws, 41);
    }
}

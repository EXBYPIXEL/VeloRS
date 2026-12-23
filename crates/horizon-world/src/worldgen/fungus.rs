//! `minecraft:huge_fungus` (crimson and warped fungi, natural and planted).
//!
//! Bedrock boundary: the configured states arrive already bound to the
//! one registry (crimson/warped nylium base, stem, wart-block hat,
//! shroomlight decor), so no Bedrock name table lives here. The
//! weeping-vine tip is written with Horizon's `age` property; the
//! registry/output layer owns its Bedrock `weeping_vines_age`
//! spelling. Live path: `feature_graph` decodes this feature and
//! dispatches `place` during worldgen and planted (bonemeal) growth.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    feature_graph::FeatureExecutionError,
    optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
    tree::{TreeResult, kind, read, write},
    tree_blocks::{self as tb, TreeBlocks},
};
use crate::registry::BlockStateId;
use horizon_core::random::RandomSource;
use std::sync::Arc;

fn query<E>(error: PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}
/// Mth.nextInt(random, min, max): the single inclusive-range owner
/// is `RandomSource::next_int_between_inclusive` in horizon-core
/// (same no-draw rule for single-value/inverted ranges); this only
/// adapts its error into the feature error type.
fn next_int<E>(random: &mut impl RandomSource, min: i32, max: i32) -> TreeResult<i32, E> {
    Ok(random.next_int_between_inclusive(min, max)?)
}

/// One weeping-vine cell, already known to be air: the tip goes
/// here at the goal depth or directly above a non-air cell;
/// otherwise a plant segment is written and the vine continues
/// into the air cell below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VineStep {
    Plant,
    Tip,
}
fn vine_step(height: i32, goal: i32, below_is_air: bool) -> VineStep {
    if height == goal || !below_is_air {
        VineStep::Tip
    } else {
        VineStep::Plant
    }
}

#[derive(Clone, Debug)]
pub struct HugeFungusFeature {
    valid_base: BlockStateId,
    stem: BlockStateId,
    hat: BlockStateId,
    decor: BlockStateId,
    replaceable: BlockPredicate,
    planted: bool,
    air: BlockStateId,
    weeping_vines: BlockStateId,
    weeping_vines_plant: BlockStateId,
    nether_wart_block: BlockStateId,
    blocks: Arc<TreeBlocks>,
}
impl HugeFungusFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:huge_fungus" {
            return Err(DecodeError::Field("huge fungus type"));
        }
        let state = |name: &'static str| {
            bindings
                .codec
                .decode(required(&object, name)?.get(), false)
                .map_err(|e| DecodeError::Registry(e.to_string()))
        };
        let registry = bindings.registry();
        let default = |name: &str| {
            registry
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("missing fungus block {name}")))
        };
        Ok(Self {
            valid_base: state("valid_base_block")?,
            stem: state("stem_state")?,
            hat: state("hat_state")?,
            decor: state("decor_state")?,
            replaceable: BlockPredicate::decode_with_blocks(
                required(&object, "replaceable_blocks")?.get(),
                depth + 1,
                remaining,
                Some(bindings),
            )?,
            planted: optional(&object, "planted")
                .map(|raw| serde_json::from_str::<bool>(raw.get()))
                .transpose()?
                .unwrap_or(false),
            air: default("minecraft:air")?,
            weeping_vines: default("minecraft:weeping_vines")?,
            weeping_vines_plant: default("minecraft:weeping_vines_plant")?,
            nether_wart_block: default("minecraft:nether_wart_block")?,
            blocks: bindings.tree_blocks()?,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let below = read(world, tb::offset(origin, 0, -1, 0))?;
        if !self.blocks.same_block(below, self.valid_base) {
            return Ok(false);
        }
        let mut height = next_int(random, 4, 13)?;
        if random.next_int_bound(12)? == 0 {
            height *= 2;
        }
        if !self.planted {
            // ChunkGenerator.getGenDepth, compared against the absolute Y.
            let depth = world.generation().height;
            if origin[1].wrapping_add(height).wrapping_add(1) >= depth {
                return Ok(false);
            }
        }
        let huge = !self.planted && random.next_float() < 0.06;
        write(world, origin, self.air, 260)?;
        self.stem(world, random, origin, height, huge)?;
        self.hat(world, random, origin, height, huge)?;
        Ok(true)
    }
    fn replaceable<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
        plants: bool,
    ) -> TreeResult<bool, W::Error> {
        if self.blocks.has(read(world, p)?, tb::REPLACEABLE) {
            return Ok(true);
        }
        if plants {
            return self.replaceable.test(world, p).map_err(query);
        }
        Ok(false)
    }
    /// Planted growth drops the block it overwrites when the cell
    /// below is not air (Horizon's planted stem/hat behaviour);
    /// natural generation never destroys. Single owner for both
    /// the stem and hat passes.
    fn destroy_if_planted<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> TreeResult<(), W::Error> {
        if self.planted && !self.blocks.is_air(read(world, tb::offset(p, 0, -1, 0))?) {
            world.destroy_block_without_entity(p, true).map_err(query)?;
        }
        Ok(())
    }
    fn stem<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        height: i32,
        huge: bool,
    ) -> TreeResult<(), W::Error> {
        let r = i32::from(huge);
        for dx in -r..=r {
            for dz in -r..=r {
                let corner = huge && dx.abs() == r && dz.abs() == r;
                for dy in 0..height {
                    let p = tb::offset(origin, dx, dy, dz);
                    if !self.replaceable(world, p, true)? {
                        continue;
                    }
                    if self.planted {
                        self.destroy_if_planted(world, p)?;
                        write(world, p, self.stem, 3)?;
                    } else if corner {
                        if random.next_float() < 0.1 {
                            write(world, p, self.stem, 3)?;
                        }
                    } else {
                        write(world, p, self.stem, 3)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn hat<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        height: i32,
        huge: bool,
    ) -> TreeResult<(), W::Error> {
        let vines = self.blocks.same_block(self.hat, self.nether_wart_block);
        let hat_height = (random.next_int_bound(1 + height / 3)? + 5).min(height);
        let start = height - hat_height;
        for dy in start..=height {
            let mut radius = if dy < height - random.next_int_bound(3)? {
                2
            } else {
                1
            };
            if hat_height > 8 && dy < start + 4 {
                radius = 3;
            }
            if huge {
                radius += 1;
            }
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let edge_x = dx == -radius || dx == radius;
                    let edge_z = dz == -radius || dz == radius;
                    let inside = !edge_x && !edge_z && dy != height;
                    let corner = edge_x && edge_z;
                    let bottom = dy < start + 3;
                    let p = tb::offset(origin, dx, dy, dz);
                    if !self.replaceable(world, p, false)? {
                        continue;
                    }
                    self.destroy_if_planted(world, p)?;
                    if bottom {
                        if !inside {
                            self.hat_drop(world, random, p, vines)?;
                        }
                    } else if inside {
                        self.hat_block(world, random, p, 0.1, 0.2, if vines { 0.1 } else { 0.0 })?;
                    } else if corner {
                        self.hat_block(
                            world,
                            random,
                            p,
                            0.01,
                            0.7,
                            if vines { 0.083 } else { 0.0 },
                        )?;
                    } else {
                        self.hat_block(
                            world,
                            random,
                            p,
                            5.0e-4,
                            0.98,
                            if vines { 0.07 } else { 0.0 },
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn hat_block<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        p: [i32; 3],
        decor: f32,
        hat: f32,
        vines: f32,
    ) -> TreeResult<(), W::Error> {
        if random.next_float() < decor {
            write(world, p, self.decor, 3)?;
        } else if random.next_float() < hat {
            write(world, p, self.hat, 3)?;
            if random.next_float() < vines {
                self.weeping_vines(world, random, p)?;
            }
        }
        Ok(())
    }
    fn hat_drop<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        p: [i32; 3],
        vines: bool,
    ) -> TreeResult<(), W::Error> {
        let below = read(world, tb::offset(p, 0, -1, 0))?;
        if self.blocks.same_block(below, self.hat) {
            write(world, p, self.hat, 3)?;
        } else if f64::from(random.next_float()) < 0.15 {
            write(world, p, self.hat, 3)?;
            if vines && random.next_int_bound(11)? == 0 {
                self.weeping_vines(world, random, p)?;
            }
        }
        Ok(())
    }
    fn weeping_vines<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        hat: [i32; 3],
    ) -> TreeResult<(), W::Error> {
        let mut p = tb::offset(hat, 0, -1, 0);
        if !self.blocks.is_air(read(world, p)?) {
            return Ok(());
        }
        let mut goal = next_int(random, 1, 5)?;
        if random.next_int_bound(7)? == 0 {
            goal *= 2;
        }
        // `p` is known air at every step: checked above for the
        // first cell, and every later cell was just read as the
        // air cell below the previous one (the plant write above
        // it, flags 2, does not touch it). Re-reading `p` each
        // step, as a literal transcription does, doubles the
        // world reads per vine for no change in outcome; the RNG
        // draws and writes below keep their exact order.
        for height in 0..=goal {
            let below = tb::offset(p, 0, -1, 0);
            // At the goal depth the cell below cannot change the
            // outcome, so it is not read at all.
            let step = if height == goal {
                VineStep::Tip
            } else {
                vine_step(height, goal, self.blocks.is_air(read(world, below)?))
            };
            match step {
                VineStep::Tip => {
                    let age = next_int(random, 23, 25)?;
                    let state = self
                        .blocks
                        .with(self.weeping_vines, "age", &age.to_string())
                        .ok_or(FeatureExecutionError::InvalidState)?;
                    write(world, p, state, 2)?;
                    break;
                }
                VineStep::Plant => {
                    write(world, p, self.weeping_vines_plant, 2)?;
                    p = below;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{VineStep, next_int, vine_step};
    use horizon_core::random::{LegacyRandom, RandomSource};

    #[test]
    fn next_int_delegates_inclusive_range_and_no_draw_rule() {
        // Single-value and inverted ranges return min, consuming
        // no draw, exactly like the horizon-core owner.
        let mut rng = LegacyRandom::new(42);
        let mut reference = LegacyRandom::new(42);
        assert_eq!(next_int::<()>(&mut rng, 5, 5).unwrap(), 5);
        assert_eq!(next_int::<()>(&mut rng, 9, 4).unwrap(), 9);
        assert_eq!(rng.next_int(), reference.next_int());
        // Inclusive bounds: both endpoints reachable, never outside.
        let mut seen = [false; 3];
        for _ in 0..200 {
            let v = next_int::<()>(&mut rng, 23, 25).unwrap();
            assert!((23..=25).contains(&v));
            seen[(v - 23) as usize] = true;
        }
        assert!(seen.iter().all(|&hit| hit));
    }

    #[test]
    fn vine_step_tips_at_goal_or_above_non_air_else_plants() {
        // Regression guard for the known-air vine walk: it must
        // keep the literal loop's decisions while reading each
        // cell once. Plant only before the goal above air.
        assert_eq!(vine_step(0, 5, true), VineStep::Plant);
        assert_eq!(vine_step(4, 5, true), VineStep::Plant);
        // A non-air cell below ends the vine with the tip here,
        // however far from the goal it still is.
        assert_eq!(vine_step(0, 5, false), VineStep::Tip);
        assert_eq!(vine_step(4, 5, false), VineStep::Tip);
        // At the goal depth the tip lands here regardless of
        // what is below (that cell is not even read).
        assert_eq!(vine_step(5, 5, true), VineStep::Tip);
        assert_eq!(vine_step(5, 5, false), VineStep::Tip);
        // Doubled goal (the maximum, 10) plants until its
        // last cell, then tips.
        assert_eq!(vine_step(9, 10, true), VineStep::Plant);
        assert_eq!(vine_step(10, 10, true), VineStep::Tip);
    }
}

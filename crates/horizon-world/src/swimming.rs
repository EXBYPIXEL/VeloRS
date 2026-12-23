//! Entity swimming state transitions and the player's flying-ability guard.
//!
//! Live production surface is only the Bedrock boundary at the
//! bottom: `BedrockSwimmingState` + `bedrock_update_player`,
//! called from player physics in `src/player.rs`, whose result
//! is stored as the player's swimming pose and broadcast via
//! `sync_state` / the SWIMMING metadata flag.  The Horizon trait
//! core above it is `pub(crate)`: it is exercised in production
//! only through that boundary, and `under_water` /
//! `shallow_water` / `fluid_jump_threshold` have no production
//! caller anywhere in the tree (only this file's tests), so
//! they are not wired/live and must not be cited as such.
use horizon_core::position::BlockPos;
pub(crate) trait SwimmingWorld {
    type Error;
    fn is_swimming(&mut self) -> Result<bool, Self::Error>;
    fn is_sprinting(&mut self) -> Result<bool, Self::Error>;
    fn is_in_water(&mut self) -> Result<bool, Self::Error>;
    fn is_under_water(&mut self) -> Result<bool, Self::Error>;
    fn is_passenger(&mut self) -> Result<bool, Self::Error>;
    fn was_eye_in_water(&self) -> bool;
    /// Direct blockPosition field, captured after preceding virtual queries.
    fn block_position(&self) -> BlockPos;
    fn water_at(&mut self, position: BlockPos) -> Result<bool, Self::Error>;
    fn set_swimming(&mut self, value: bool) -> Result<(), Self::Error>;
}
pub(crate) trait PlayerSwimmingWorld: SwimmingWorld {
    /// Direct abilities.flying field; do not dispatch getAbilities here.
    fn flying_ability(&self) -> bool;
}
// No production caller (see module doc); Horizon copy kept
// crate-private until an integrator wires a real caller.
/// Horizon `Entity.isUnderWater`: the eye-in-water fact alone.
/// It does not also require `isInWater` (body touching water):
/// the two facts are sampled separately in Horizon, so an
/// eye-wet/body-dry sample is still under water, and the
/// body query must not be consulted (or fail) here.
#[allow(dead_code)]
pub(crate) fn under_water<W: SwimmingWorld>(world: &mut W) -> Result<bool, W::Error> {
    Ok(world.was_eye_in_water())
}
/// Horizon `LivingEntity.isInShallowWater`: in water whose
/// fluid height does not exceed the fluid jump threshold --
/// not merely "in water but not under water" (a deep pool
/// with the eye momentarily out is not shallow, and a
/// swimming eye submerged in threshold-height water is).
/// The caller supplies the measured fluid height and eye
/// height; the Bedrock feet/head snapshot carries no
/// fluid-height fact, so none is guessed from it here.
#[allow(dead_code)]
pub(crate) fn shallow_water<W: SwimmingWorld>(
    world: &mut W,
    fluid_height: f64,
    eye_height: f32,
) -> Result<bool, W::Error> {
    Ok(world.is_in_water()? && fluid_height <= fluid_jump_threshold(eye_height))
}
pub(crate) fn update<W: SwimmingWorld>(world: &mut W) -> Result<(), W::Error> {
    let next = if world.is_swimming()? {
        world.is_sprinting()? && world.is_in_water()? && !world.is_passenger()?
    } else {
        world.is_sprinting()?
            && world.is_under_water()?
            && !world.is_passenger()?
            && world.water_at(world.block_position())?
    };
    world.set_swimming(next)
}
pub(crate) fn update_player<W: PlayerSwimmingWorld>(
    world: &mut W,
) -> Result<(), W::Error> {
    if world.flying_ability() {
        world.set_swimming(false)
    } else {
        update(world)
    }
}
// No production caller: only `shallow_water` above calls
// it, and `living_fluid` carries its own threshold query
// that nothing feeds from here yet.
#[allow(dead_code)]
pub(crate) fn fluid_jump_threshold(eye_height: f32) -> f64 {
    // Compare in f32, without widening to f64 first: no f32
    // lies strictly between the predecessor of `0.4f32`
    // (below `0.4f64`) and `0.4f32` itself (above `0.4f64`),
    // so `eye_height < 0.4f32` and `f64::from(eye_height) <
    // 0.4f64` agree on every f32 input, NaN included (both
    // comparisons false, taking the 0.4 arm as Horizon does).
    if eye_height < 0.4 {
        0.0
    } else {
        0.4
    }
}

/// Bedrock harmonization boundary.
///
/// The trait core above is the verbatim Horizon copy
/// (`Entity.updateSwimming` / `Player.updateSwimming`): entry
/// needs sprint + under-water + water at the block position,
/// continuation needs only sprint + in-water, a passenger never
/// swims, and the player's flying ability clears the pose.
///
/// The Bedrock server predicts the pose from auth input and a
/// feet/head cell sample, not from Java's eye-fluid state:
/// sprint-swimming on Bedrock starts in sampled water (surface
/// sprint-swim keeps the head cell in air), so sampled water
/// answers the under-water entry query.  The feet/head samples
/// stay separate facts, though: Horizon's water-at-block-
/// position query is about the feet cell specifically, so a
/// head-only sample (feet cell dry, e.g. dropping past a water
/// block) must not start the pose.  Continuation needs the
/// body in water, and the body is pose-shaped like the eye
/// below: standing height (1.8) spans the feet and head cells,
/// but the swimming pose (0.6) sits inside the feet cell, so
/// water only in the head cell is overhead, not body contact,
/// and must not keep an established swim alive.  Everything
/// else -- the entry/continuation split, the passenger gate
/// and the flying guard -- is decided by the copied core, not
/// re-derived here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BedrockSwimmingState {
    pub swimming: bool,
    pub sprinting: bool,
    pub feet_in_water: bool,
    pub head_in_water: bool,
    pub passenger: bool,
    pub flying: bool,
    pub block_position: BlockPos,
}

// `#[inline]` on these concrete trait methods, not just on
// `bedrock_update_player`: that boundary is inlined into the
// caller, but without inline hints here each query stays a
// separate call across codegen units (no LTO assumed), so
// the inlined boundary cannot collapse to the plain
// sprint/passenger/flying/feet-cell truth table it decides.
impl SwimmingWorld for BedrockSwimmingState {
    type Error = ();

    #[inline]
    fn is_swimming(&mut self) -> Result<bool, Self::Error> {
        Ok(self.swimming)
    }

    #[inline]
    fn is_sprinting(&mut self) -> Result<bool, Self::Error> {
        Ok(self.sprinting)
    }

    #[inline]
    fn is_in_water(&mut self) -> Result<bool, Self::Error> {
        // Body contact follows the pose, as the eye fact below
        // does: the standing body (1.8) occupies the feet and
        // head cells, but the swimming body (0.6) occupies
        // only the feet cell.  Counting the head cell for a
        // swimmer kept the pose (and its broadcast SWIMMING
        // flag) alive under overhead water with a dry body.
        // Bitwise, not `||`/`&&`: these are pure snapshot
        // fields with no query to short-circuit, so the
        // short-circuit form only bought branches (standalone
        // harness: 10 instructions / 2 conditional jumps for
        // `||`/`&&` vs 5 / 0 bitwise, same truth table --
        // pinned exhaustively by
        // `bedrock_sample_facts_exhaustive_pose_table`).
        Ok(self.feet_in_water | (!self.swimming & self.head_in_water))
    }

    #[inline]
    fn is_under_water(&mut self) -> Result<bool, Self::Error> {
        // Bedrock boundary, see the struct doc: sampled water is
        // the entry gate (surface sprint-swim, head cell in air);
        // the feet-cell requirement is enforced separately by
        // `water_at(block_position())` in the copied core.
        // Bitwise for the same pure-snapshot reason as
        // `is_in_water` above (4 -> 3 instructions standalone:
        // no `and $1` re-normalization of the `||` result).
        Ok(self.feet_in_water | self.head_in_water)
    }

    #[inline]
    fn is_passenger(&mut self) -> Result<bool, Self::Error> {
        Ok(self.passenger)
    }

    #[inline]
    fn was_eye_in_water(&self) -> bool {
        // Eye cell follows the pose: standing eye height (1.62)
        // sits in the head cell, but the swimming pose drops it
        // to 0.4, inside the feet cell -- a surface swimmer
        // (feet wet, head cell air) has a wet eye, and reporting
        // the head cell alone contradicted `is_under_water` on
        // the same snapshot.  Standing in shallow water (feet
        // wet, head dry) still reports a dry eye, and the
        // converse holds too: a swimmer whose feet cell is dry
        // under a wet head cell (water above the dropped eye)
        // has a dry eye, not a wet one.
        if self.swimming {
            self.feet_in_water
        } else {
            self.head_in_water
        }
    }

    #[inline]
    fn block_position(&self) -> BlockPos {
        self.block_position
    }

    #[inline]
    fn water_at(&mut self, position: BlockPos) -> Result<bool, Self::Error> {
        // The snapshot sampled two cells: the captured block
        // position (the feet cell) and the cell directly above
        // it (the head cell, `head_in_water`).  Answer each
        // from its own sample -- a head-only sample does not
        // make the feet cell wet, and the wet head cell must
        // not report dry just because it is not the captured
        // position.  Any other cell was not sampled and is not
        // guessed wet.  The head cell is matched with a checked
        // `y + 1`, so at `y == i32::MAX` (no cell above) a query
        // at the wrapped `i32::MIN` cannot alias the head sample.
        // Single field-wise pass (no `BlockPos` construction
        // or closure): x/z reject unsampled columns first,
        // then y selects feet vs the checked `y + 1` head
        // cell.  The previous shape compared the whole
        // position for equality and then re-compared x/z for
        // the head arm, so every non-feet query paid for x
        // (and usually z) twice; the feet hit -- the only
        // production query -- still costs the same x/z/y.
        if position.x != self.block_position.x
            || position.z != self.block_position.z
        {
            Ok(false)
        } else if position.y == self.block_position.y {
            Ok(self.feet_in_water)
        } else if self.block_position.y.checked_add(1) == Some(position.y) {
            Ok(self.head_in_water)
        } else {
            Ok(false)
        }
    }

    #[inline]
    fn set_swimming(&mut self, value: bool) -> Result<(), Self::Error> {
        self.swimming = value;
        Ok(())
    }
}

impl PlayerSwimmingWorld for BedrockSwimmingState {
    #[inline]
    fn flying_ability(&self) -> bool {
        self.flying
    }
}

/// One Bedrock player swimming update through the copied Horizon
/// core; returns the pose the caller stores/broadcasts.
#[inline]
pub fn bedrock_update_player(mut state: BedrockSwimmingState) -> bool {
    // The snapshot world is infallible (`Error = ()` and no
    // query fails); assert that instead of swallowing a result
    // and returning a stale pose as if it had been updated.
    match update_player(&mut state) {
        Ok(()) => state.swimming,
        Err(()) => unreachable!("BedrockSwimmingState queries never fail"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bedrock() -> BedrockSwimmingState {
        BedrockSwimmingState {
            swimming: false,
            sprinting: true,
            feet_in_water: true,
            head_in_water: false,
            passenger: false,
            flying: false,
            block_position: BlockPos::new(3, 62, -7),
        }
    }

    #[test]
    fn bedrock_surface_sprint_enters_and_wading_does_not() {
        // Surface sprint-swim: sampled water, head cell may be
        // air; Bedrock entry still takes the pose.
        assert!(bedrock_update_player(bedrock()));
        // Plain wading (no sprint) keeps the standing pose, and
        // sprinting on dry land never starts swimming.
        assert!(!bedrock_update_player(BedrockSwimmingState {
            sprinting: false,
            ..bedrock()
        }));
        assert!(!bedrock_update_player(BedrockSwimmingState {
            feet_in_water: false,
            ..bedrock()
        }));
        // Head-only sample (feet cell dry): Horizon's
        // water-at-block-position entry gate refuses the pose
        // even though the body sample is wet...
        assert!(!bedrock_update_player(BedrockSwimmingState {
            feet_in_water: false,
            head_in_water: true,
            ..bedrock()
        }));
        // ...and continuation needs the body in water, which
        // for the swimming pose (0.6, feet cell only) a
        // head-only sample is not: that water is overhead, so
        // an established swim ends instead of broadcasting
        // the pose for a dry body.  The same sample standing
        // (1.8, feet + head cells) is body contact.
        assert!(!bedrock_update_player(BedrockSwimmingState {
            swimming: true,
            feet_in_water: false,
            head_in_water: true,
            ..bedrock()
        }));
        let mut standing_head_wet = BedrockSwimmingState {
            feet_in_water: false,
            head_in_water: true,
            ..bedrock()
        };
        assert!(standing_head_wet.is_in_water().unwrap());
        let mut swimming_head_wet = BedrockSwimmingState {
            swimming: true,
            ..standing_head_wet
        };
        assert!(!swimming_head_wet.is_in_water().unwrap());
        let mut swimming_feet_wet = BedrockSwimmingState {
            swimming: true,
            ..bedrock()
        };
        assert!(swimming_feet_wet.is_in_water().unwrap());
        // Continuation is the same sampled-water gate.
        assert!(bedrock_update_player(BedrockSwimmingState {
            swimming: true,
            ..bedrock()
        }));
        assert!(!bedrock_update_player(BedrockSwimmingState {
            swimming: true,
            sprinting: false,
            ..bedrock()
        }));
    }

    #[test]
    fn bedrock_water_at_answers_both_sampled_cells() {
        // Regression: the snapshot sampled the head cell
        // (`head_in_water`, directly above the captured feet
        // position), but `water_at` answered only the feet
        // position and reported a known-wet head cell dry.
        let feet = BlockPos::new(3, 62, -7);
        let head = BlockPos::new(3, 63, -7);
        let mut head_only = BedrockSwimmingState {
            feet_in_water: false,
            head_in_water: true,
            ..bedrock()
        };
        assert!(!head_only.water_at(feet).unwrap());
        assert!(head_only.water_at(head).unwrap());
        // Unsampled cells stay unanswered-as-dry, never guessed
        // wet from either sample: below, beside, and two above.
        for unsampled in [
            BlockPos::new(3, 61, -7),
            BlockPos::new(4, 63, -7),
            BlockPos::new(3, 64, -7),
        ] {
            assert!(!head_only.water_at(unsampled).unwrap(), "{unsampled:?}");
        }
        // The converse sample keeps each cell's own fact too.
        let mut feet_only = bedrock();
        assert!(feet_only.water_at(feet).unwrap());
        assert!(!feet_only.water_at(head).unwrap());
        // At the top of the world there is no head cell above:
        // the wrapped `i32::MIN` cell must not alias the head
        // sample and report its water.
        let mut top = BedrockSwimmingState {
            feet_in_water: false,
            head_in_water: true,
            block_position: BlockPos::new(3, i32::MAX, -7),
            ..bedrock()
        };
        assert!(!top.water_at(BlockPos::new(3, i32::MIN, -7)).unwrap());
        assert!(!top.water_at(BlockPos::new(3, i32::MAX, -7)).unwrap());
    }

    #[test]
    fn bedrock_water_at_fieldwise_match_sweep() {
        // Regression for the field-wise head-cell match: sweep
        // every nearby cell under all four sample combinations
        // and pin that exactly the feet cell answers
        // `feet_in_water`, exactly the cell above answers
        // `head_in_water`, and nothing else is guessed wet --
        // including at coordinate extremes, where an unchecked
        // `y + 1` would wrap and alias the head sample.
        for feet_wet in [false, true] {
            for head_wet in [false, true] {
                for base in [
                    BlockPos::new(3, 62, -7),
                    BlockPos::new(i32::MAX, i32::MAX - 1, i32::MIN),
                    BlockPos::new(i32::MIN, i32::MIN, i32::MAX),
                ] {
                    let mut state = BedrockSwimmingState {
                        feet_in_water: feet_wet,
                        head_in_water: head_wet,
                        block_position: base,
                        ..bedrock()
                    };
                    for dx in -2..=2i64 {
                        for dy in -2..=2i64 {
                            for dz in -2..=2i64 {
                                let (Ok(x), Ok(y), Ok(z)) = (
                                    i32::try_from(i64::from(base.x) + dx),
                                    i32::try_from(i64::from(base.y) + dy),
                                    i32::try_from(i64::from(base.z) + dz),
                                ) else {
                                    continue;
                                };
                                let expected = if (dx, dy, dz) == (0, 0, 0) {
                                    feet_wet
                                } else if (dx, dy, dz) == (0, 1, 0) {
                                    head_wet
                                } else {
                                    false
                                };
                                assert_eq!(
                                    state.water_at(BlockPos::new(x, y, z)).unwrap(),
                                    expected,
                                    "base={base:?} d=({dx},{dy},{dz}) \
                                     feet_wet={feet_wet} head_wet={head_wet}"
                                );
                            }
                        }
                    }
                }
            }
        }
        // Top of the world: no head cell exists, so the wrapped
        // bottom cell stays dry even with a wet head sample.
        let mut top = BedrockSwimmingState {
            feet_in_water: false,
            head_in_water: true,
            block_position: BlockPos::new(3, i32::MAX, -7),
            ..bedrock()
        };
        assert!(!top.water_at(BlockPos::new(3, i32::MIN, -7)).unwrap());
    }

    #[test]
    fn bedrock_passenger_and_flying_clear_the_pose() {
        // Horizon gates the old local duplicate missed: a rider
        // sprinting through water and a flying player both drop
        // the swimming pose instead of keeping a stale one.
        assert!(!bedrock_update_player(BedrockSwimmingState {
            swimming: true,
            passenger: true,
            ..bedrock()
        }));
        assert!(!bedrock_update_player(BedrockSwimmingState {
            passenger: true,
            ..bedrock()
        }));
        assert!(!bedrock_update_player(BedrockSwimmingState {
            swimming: true,
            flying: true,
            ..bedrock()
        }));
    }

    #[test]
    fn bedrock_eye_cell_follows_the_swimming_pose() {
        // Surface swimmer: feet cell wet, head cell air.  The
        // swimming eye (0.4) is in the feet cell, so the eye
        // fact -- and Horizon's `isUnderWater`, which is that
        // fact alone -- is true, agreeing with `is_under_water`
        // on the same snapshot instead of contradicting it.
        let mut surface_swim = BedrockSwimmingState {
            swimming: true,
            ..bedrock()
        };
        assert!(surface_swim.was_eye_in_water());
        assert!(under_water(&mut surface_swim).unwrap());
        assert!(surface_swim.is_under_water().unwrap());
        // Standing in the same shallow sample the eye (1.62) is
        // in the dry head cell: dry eye, not under water, even
        // though the feet are wet.
        let mut wading = bedrock();
        assert!(!wading.was_eye_in_water());
        assert!(!under_water(&mut wading).unwrap());
        // Head-only sample: the standing eye (1.62, head cell)
        // is wet, but the swimming eye (0.4, feet cell) sits
        // below that water in the dry feet cell, so it -- and
        // Horizon's `isUnderWater`, the eye fact alone -- is
        // dry.  Reporting the head cell in both poses claimed
        // a submerged eye for a swimmer under overhead water.
        let mut standing_head_wet = BedrockSwimmingState {
            feet_in_water: false,
            head_in_water: true,
            ..bedrock()
        };
        assert!(standing_head_wet.was_eye_in_water());
        assert!(under_water(&mut standing_head_wet).unwrap());
        let mut swimming_head_wet = BedrockSwimmingState {
            swimming: true,
            feet_in_water: false,
            head_in_water: true,
            ..bedrock()
        };
        assert!(!swimming_head_wet.was_eye_in_water());
        assert!(!under_water(&mut swimming_head_wet).unwrap());
    }

    #[test]
    fn bedrock_sample_facts_exhaustive_pose_table() {
        // Regression for the branchless `is_in_water` and the
        // single-pass `water_at`: pin every pose/sample
        // combination (swimming x feet x head) across all
        // four sample facts at once, so the rewrites cannot
        // drift from the pose rules the spot checks above
        // sample only in part.  Body contact is feet, plus
        // head only while standing; the eye cell is feet
        // swimming / head standing; the entry under-water
        // gate is either sample; `water_at` answers each
        // sampled cell from its own fact and nothing else.
        let feet = BlockPos::new(3, 62, -7);
        let head = BlockPos::new(3, 63, -7);
        for bits in 0..8u8 {
            let swimming = bits & 1 != 0;
            let feet_wet = bits & 2 != 0;
            let head_wet = bits & 4 != 0;
            let mut state = BedrockSwimmingState {
                swimming,
                feet_in_water: feet_wet,
                head_in_water: head_wet,
                ..bedrock()
            };
            assert_eq!(
                state.is_in_water().unwrap(),
                feet_wet || (!swimming && head_wet),
                "bits={bits:03b}"
            );
            assert_eq!(
                state.was_eye_in_water(),
                if swimming { feet_wet } else { head_wet },
                "bits={bits:03b}"
            );
            assert_eq!(
                state.is_under_water().unwrap(),
                feet_wet || head_wet,
                "bits={bits:03b}"
            );
            assert_eq!(state.water_at(feet).unwrap(), feet_wet, "bits={bits:03b}");
            assert_eq!(state.water_at(head).unwrap(), head_wet, "bits={bits:03b}");
            // Same column, neither sampled row; and the head
            // row in a neighbouring column: never guessed wet.
            assert!(!state.water_at(BlockPos::new(3, 61, -7)).unwrap());
            assert!(!state.water_at(BlockPos::new(3, 64, -7)).unwrap());
            assert!(!state.water_at(BlockPos::new(4, 62, -7)).unwrap());
            assert!(!state.water_at(BlockPos::new(4, 63, -7)).unwrap());
        }
    }

    /// Raw Horizon-shaped world, to pin the copied core's own
    /// entry/continuation split independently of the Bedrock
    /// boundary mapping above.
    #[derive(Clone, Copy, Default)]
    struct Raw {
        swimming: bool,
        sprinting: bool,
        in_water: bool,
        under_water: bool,
        passenger: bool,
        was_eye: bool,
        water_at_block: bool,
        flying: bool,
    }

    impl SwimmingWorld for Raw {
        type Error = ();
        fn is_swimming(&mut self) -> Result<bool, ()> {
            Ok(self.swimming)
        }
        fn is_sprinting(&mut self) -> Result<bool, ()> {
            Ok(self.sprinting)
        }
        fn is_in_water(&mut self) -> Result<bool, ()> {
            Ok(self.in_water)
        }
        fn is_under_water(&mut self) -> Result<bool, ()> {
            Ok(self.under_water)
        }
        fn is_passenger(&mut self) -> Result<bool, ()> {
            Ok(self.passenger)
        }
        fn was_eye_in_water(&self) -> bool {
            self.was_eye
        }
        fn block_position(&self) -> BlockPos {
            BlockPos::ZERO
        }
        fn water_at(&mut self, position: BlockPos) -> Result<bool, ()> {
            Ok(position == BlockPos::ZERO && self.water_at_block)
        }
        fn set_swimming(&mut self, value: bool) -> Result<(), ()> {
            self.swimming = value;
            Ok(())
        }
    }

    impl PlayerSwimmingWorld for Raw {
        fn flying_ability(&self) -> bool {
            self.flying
        }
    }

    #[test]
    fn horizon_entry_needs_under_water_and_block_water() {
        let entry = Raw {
            sprinting: true,
            in_water: true,
            under_water: true,
            water_at_block: true,
            ..Raw::default()
        };
        let mut world = Raw { ..entry };
        update_player(&mut world).unwrap();
        assert!(world.swimming);
        // Not under water yet: no entry, however wet the feet.
        let mut world = Raw {
            under_water: false,
            ..entry
        };
        update_player(&mut world).unwrap();
        assert!(!world.swimming);
        // Under water but the block position itself is dry.
        let mut world = Raw {
            water_at_block: false,
            ..entry
        };
        update_player(&mut world).unwrap();
        assert!(!world.swimming);
        // Continuation drops both entry-only gates.
        let mut world = Raw {
            swimming: true,
            under_water: false,
            water_at_block: false,
            ..entry
        };
        update_player(&mut world).unwrap();
        assert!(world.swimming);
        // Flying ability clears even a live swim.
        let mut world = Raw {
            swimming: true,
            flying: true,
            ..entry
        };
        update_player(&mut world).unwrap();
        assert!(!world.swimming);
    }

    #[test]
    fn under_shallow_and_fluid_jump_threshold() {
        let mut world = Raw {
            in_water: true,
            under_water: false,
            was_eye: true,
            ..Raw::default()
        };
        assert!(under_water(&mut world).unwrap());
        // Horizon `isUnderWater` is the eye fact alone: eye wet
        // with the body sample dry is still under water (the
        // extra `isInWater` conjunct this used to carry said
        // otherwise, contradicting the verbatim-copy claim).
        world.in_water = false;
        assert!(under_water(&mut world).unwrap());
        world.in_water = true;
        // Shallow is fluid height vs the jump threshold, not
        // `!under_water`: at the threshold it is shallow, just
        // above it is not even with the eye out of the water.
        assert!(shallow_water(&mut world, 0.4, 1.62).unwrap());
        assert!(!shallow_water(&mut world, 0.41, 1.62).unwrap());
        world.was_eye = false;
        assert!(!under_water(&mut world).unwrap());
        // A swimming eye (0.4) submerged in threshold-height
        // water is under water and shallow at once.
        world.under_water = true;
        assert!(shallow_water(&mut world, 0.4, 0.4).unwrap());
        // Dry is never shallow, whatever the height claims.
        world.in_water = false;
        assert!(!shallow_water(&mut world, 0.0, 1.62).unwrap());
        assert_eq!(fluid_jump_threshold(0.4), 0.4);
        assert_eq!(fluid_jump_threshold(0.39), 0.0);
        assert_eq!(fluid_jump_threshold(1.62), 0.4);
        // Horizon/Java comparison semantics at the edges: zero
        // and negative eye heights take the 0.0 arm, and NaN
        // (comparison false) takes the 0.4 arm, exactly as the
        // copied `< 0.4` test does -- not a sanitized guess.
        assert_eq!(fluid_jump_threshold(0.0), 0.0);
        assert_eq!(fluid_jump_threshold(-1.0), 0.0);
        assert_eq!(fluid_jump_threshold(f32::NAN), 0.4);
        assert_eq!(fluid_jump_threshold(f32::INFINITY), 0.4);
    }

    #[test]
    fn fluid_jump_threshold_f32_compare_matches_f64_oracle() {
        // Regression for dropping the f64 widening: the f32
        // comparison must agree with the original
        // `f64::from(eye_height) < 0.4` oracle on the boundary
        // neighbours of 0.4f32 and across sampled exponent /
        // mantissa / sign combinations, NaN and infinities
        // included (exponent 255).
        let oracle = |eye_height: f32| {
            if f64::from(eye_height) < 0.4 {
                0.0
            } else {
                0.4
            }
        };
        let boundary = 0.4f32.to_bits();
        for bits in boundary - 2..=boundary + 2 {
            let eye_height = f32::from_bits(bits);
            assert_eq!(
                fluid_jump_threshold(eye_height),
                oracle(eye_height),
                "bits={bits:#010x} eye_height={eye_height:?}"
            );
        }
        // The predecessor of 0.4f32 is the largest eye height
        // still taking the 0.0 arm; 0.4f32 itself takes 0.4.
        assert_eq!(fluid_jump_threshold(f32::from_bits(boundary - 1)), 0.0);
        assert_eq!(fluid_jump_threshold(f32::from_bits(boundary)), 0.4);
        for sign in [0u32, 1] {
            for exponent in 0..=255u32 {
                for mantissa in [0u32, 1, 0x40_0000, 0x7f_ffff] {
                    let bits = (sign << 31) | (exponent << 23) | mantissa;
                    let eye_height = f32::from_bits(bits);
                    assert_eq!(
                        fluid_jump_threshold(eye_height),
                        oracle(eye_height),
                        "bits={bits:#010x} eye_height={eye_height:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn bedrock_wired_truth_table_all_64_combinations() {
        // The exact behavior the production caller in
        // `src/player.rs` stores/broadcasts, for every input
        // combination: flying or passenger or not sprinting
        // always clears; entry needs the feet cell wet, and
        // continuation needs the swimming body (feet cell
        // only) wet -- head-cell water alone is overhead.
        for bits in 0..64u8 {
            let state = BedrockSwimmingState {
                swimming: bits & 1 != 0,
                sprinting: bits & 2 != 0,
                feet_in_water: bits & 4 != 0,
                head_in_water: bits & 8 != 0,
                passenger: bits & 16 != 0,
                flying: bits & 32 != 0,
                block_position: BlockPos::new(3, 62, -7),
            };
            let expected = !state.flying
                && state.sprinting
                && !state.passenger
                && state.feet_in_water;
            assert_eq!(
                bedrock_update_player(state),
                expected,
                "bits={bits:06b} state={state:?}"
            );
            // Idempotent: feeding the result back with the same
            // facts must not flap the pose on the next tick.
            let again = BedrockSwimmingState {
                swimming: expected,
                ..state
            };
            assert_eq!(bedrock_update_player(again), expected, "bits={bits:06b}");
        }
    }

    #[test]
    fn bedrock_update_is_position_independent_at_extremes() {
        // Regression for the `#[inline]` boundary collapse: the
        // pose decision must stay the plain truth table at any
        // block position, including coordinate extremes where
        // the head-cell `y + 1` has no cell above -- the entry
        // gate queries the feet cell itself, so its coordinates
        // (even `y == i32::MAX`) must never change the result.
        for block_position in [
            BlockPos::new(3, 62, -7),
            BlockPos::ZERO,
            BlockPos::new(i32::MAX, i32::MAX, i32::MIN),
            BlockPos::new(i32::MIN, i32::MIN, i32::MAX),
        ] {
            for bits in 0..64u8 {
                let state = BedrockSwimmingState {
                    swimming: bits & 1 != 0,
                    sprinting: bits & 2 != 0,
                    feet_in_water: bits & 4 != 0,
                    head_in_water: bits & 8 != 0,
                    passenger: bits & 16 != 0,
                    flying: bits & 32 != 0,
                    block_position,
                };
                let expected = !state.flying
                    && state.sprinting
                    && !state.passenger
                    && state.feet_in_water;
                assert_eq!(
                    bedrock_update_player(state),
                    expected,
                    "bits={bits:06b} state={state:?}"
                );
            }
        }
    }

    /// Query-counting world that can fail one named query, to
    /// pin the copied core's `&&` short-circuit order and that
    /// a failed query never reaches `set_swimming` (a partial
    /// update would broadcast a pose decided on missing facts).
    #[derive(Default)]
    struct Probe {
        swimming: bool,
        sprinting: bool,
        in_water: bool,
        under_water: bool,
        passenger: bool,
        water_at_block: bool,
        flying: bool,
        was_eye: bool,
        fail_at: &'static str,
        calls: Vec<&'static str>,
    }

    impl Probe {
        fn query(
            &mut self,
            name: &'static str,
            value: bool,
        ) -> Result<bool, &'static str> {
            self.calls.push(name);
            if self.fail_at == name {
                Err(name)
            } else {
                Ok(value)
            }
        }
    }

    impl SwimmingWorld for Probe {
        type Error = &'static str;
        fn is_swimming(&mut self) -> Result<bool, &'static str> {
            self.query("is_swimming", self.swimming)
        }
        fn is_sprinting(&mut self) -> Result<bool, &'static str> {
            self.query("is_sprinting", self.sprinting)
        }
        fn is_in_water(&mut self) -> Result<bool, &'static str> {
            self.query("is_in_water", self.in_water)
        }
        fn is_under_water(&mut self) -> Result<bool, &'static str> {
            self.query("is_under_water", self.under_water)
        }
        fn is_passenger(&mut self) -> Result<bool, &'static str> {
            self.query("is_passenger", self.passenger)
        }
        fn was_eye_in_water(&self) -> bool {
            self.was_eye
        }
        fn block_position(&self) -> BlockPos {
            BlockPos::ZERO
        }
        fn water_at(&mut self, _position: BlockPos) -> Result<bool, &'static str> {
            self.query("water_at", self.water_at_block)
        }
        fn set_swimming(&mut self, value: bool) -> Result<(), &'static str> {
            self.calls.push("set_swimming");
            if self.fail_at == "set_swimming" {
                return Err("set_swimming");
            }
            self.swimming = value;
            Ok(())
        }
    }

    impl PlayerSwimmingWorld for Probe {
        fn flying_ability(&self) -> bool {
            self.flying
        }
    }

    fn entry_probe() -> Probe {
        Probe {
            sprinting: true,
            in_water: true,
            under_water: true,
            water_at_block: true,
            ..Probe::default()
        }
    }

    #[test]
    fn core_short_circuits_and_never_sets_on_query_error() {
        // Entry happy path queries in Horizon order, set last.
        let mut world = entry_probe();
        update_player(&mut world).unwrap();
        assert!(world.swimming);
        assert_eq!(
            world.calls,
            [
                "is_swimming",
                "is_sprinting",
                "is_under_water",
                "is_passenger",
                "water_at",
                "set_swimming",
            ]
        );
        // Not sprinting: no later query is touched, pose cleared.
        let mut world = Probe { sprinting: false, ..entry_probe() };
        update_player(&mut world).unwrap();
        assert!(!world.swimming);
        assert_eq!(world.calls, ["is_swimming", "is_sprinting", "set_swimming"]);
        // Passenger: the block-water query is never reached.
        let mut world = Probe { passenger: true, ..entry_probe() };
        update_player(&mut world).unwrap();
        assert!(!world.swimming);
        assert!(!world.calls.contains(&"water_at"));
        // Flying: no swimming query at all, straight to clear.
        let mut world = Probe { swimming: true, flying: true, ..entry_probe() };
        update_player(&mut world).unwrap();
        assert!(!world.swimming);
        assert_eq!(world.calls, ["set_swimming"]);
        // A failing query propagates and set_swimming is not
        // called, so the stored pose is left untouched.
        for fail_at in [
            "is_swimming",
            "is_sprinting",
            "is_in_water",
            "is_under_water",
            "is_passenger",
            "water_at",
        ] {
            let mut world = Probe { swimming: true, fail_at, ..entry_probe() };
            // Continuation arm for is_swimming / is_in_water
            // failures (the latter is only queried there);
            // entry arm otherwise.
            if fail_at != "is_swimming" && fail_at != "is_in_water" {
                world.swimming = false;
            }
            let pose_before = world.swimming;
            assert_eq!(update_player(&mut world), Err(fail_at));
            assert!(!world.calls.contains(&"set_swimming"), "fail_at={fail_at}");
            assert_eq!(world.swimming, pose_before, "fail_at={fail_at}");
        }
        // A failing `set_swimming` itself propagates in both
        // the flying-clear arm and the normal arm, and the
        // stored pose is left as it was (the probe only
        // assigns on success, mirroring a failed store).
        for flying in [false, true] {
            let mut world = Probe {
                swimming: true,
                flying,
                fail_at: "set_swimming",
                ..entry_probe()
            };
            assert_eq!(update_player(&mut world), Err("set_swimming"));
            assert!(world.swimming, "flying={flying}");
            assert_eq!(world.calls.last(), Some(&"set_swimming"));
        }
        // `shallow_water` propagates a failing in-water query
        // instead of answering from the height alone.
        let mut world = Probe {
            in_water: true,
            fail_at: "is_in_water",
            ..entry_probe()
        };
        assert_eq!(shallow_water(&mut world, 0.0, 1.62), Err("is_in_water"));
        assert_eq!(world.calls, ["is_in_water"]);
        // `under_water` consults only the eye fact: a failing
        // body-in-water query neither errors it nor is called.
        let mut world = Probe {
            was_eye: true,
            fail_at: "is_in_water",
            ..entry_probe()
        };
        assert!(under_water(&mut world).unwrap());
        assert!(world.calls.is_empty());
        // Continuation arm queries in-water, never under-water
        // or block water.
        let mut world = Probe {
            swimming: true,
            under_water: false,
            water_at_block: false,
            ..entry_probe()
        };
        update_player(&mut world).unwrap();
        assert!(world.swimming);
        assert_eq!(
            world.calls,
            [
                "is_swimming",
                "is_sprinting",
                "is_in_water",
                "is_passenger",
                "set_swimming",
            ]
        );
    }
}

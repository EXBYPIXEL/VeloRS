//! Contextual water/lava collision selection. Fluid simulation and entity-specific
//! standing shapes are supplied by the caller; no-context caches are not used.
//!
//! Horizon copy (`LiquidBlock.getCollisionShape`): an always-fluid
//! context gets the full block first, before any entity query; otherwise
//! only a source holds a living, non-descending entity that can stand on
//! it (strider on lava), and the above-block fluid query precedes that
//! callback.
//! Bedrock harmonization is in [`LiquidCollision::from_state`]: Bedrock splits
//! each liquid across source/flowing block names with `liquid_depth`, so both
//! names (namespaced or bare) select this rule and `FluidState::from_block`
//! decides source-ness from the depth. Waterlogged/kelp states keep their own
//! block shapes and are not liquid blocks.
//!
//! Live wiring (grep-verified 2026-12-17): [`LiquidCollision`] is selected
//! only by `block_collision::BlockCollisionRegistry::new` and answered
//! through its `collision_shape_with_context`, reached in production via
//! `registry_collision_scan::RegistryCollisionWorld::context_shape` from
//! horizon-client-lib's `SceneCollisions` (the one
//! [`LiquidCollisionWorld`] impl outside tests; it supplies the strider
//! shape/stand answers and the above-block fluid). No other module
//! re-implements this rule, so the contextual rule is the single output
//! owner for liquid collision. [`LiquidCollision`] therefore stays
//! `pub(crate)`; only the trait is public, for that cross-crate impl.
//! Not phone-proven.
use crate::{
    block_collision::bare_name,
    chunk::BlockState,
    collision_context::CollisionContext,
    entity_obstruction::EntityIdentity,
    fluid::{mod_fluid_of_block, FluidState},
};
use horizon_core::{geometry::VoxelShape, position::BlockPos};
use std::io;

pub trait LiquidCollisionWorld {
    type Error;
    fn entity_liquid_shape(&mut self, entity: EntityIdentity) -> Result<VoxelShape, Self::Error>;
    fn fluid(&mut self, position: BlockPos) -> Result<FluidState, Self::Error>;
    fn entity_can_stand(
        &mut self,
        entity: EntityIdentity,
        fluid: FluidState,
    ) -> Result<bool, Self::Error>;
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LiquidCollision {
    fluid: FluidState,
}
impl LiquidCollision {
    pub(crate) fn from_state(state: &BlockState) -> io::Result<Option<Self>> {
        // Vanilla liquid blocks under either naming scheme, plus a mod
        // fluid's blocks (its rows copy a vanilla liquid's). A foreign
        // namespace is never guessed to be vanilla. A mod fluid has two
        // block names like Bedrock's split, so selection goes through
        // `mod_fluid_of_block`, which knows both; matching only the
        // source name left the flowing block to the cached shape, where
        // an always-fluid context (and a depth-0 source under the
        // flowing name) never reached this rule.
        if matches!(
            bare_name(&state.name),
            Some("water" | "flowing_water" | "lava" | "flowing_lava")
        ) {
            // `FluidState::from_block` resolves the same spellings
            // `bare_name` does -- bare, `minecraft:`-prefixed, and the
            // empty-namespace shorthand (`:lava` is `minecraft:lava`)
            // -- so the state is read as-is: canonicalizing `:lava`
            // into a cloned state first only allocated a name string
            // and a properties copy per such state at registry
            // construction, for the identical fluid and depth error.
            return Ok(Some(Self {
                fluid: FluidState::from_block(state)?,
            }));
        }
        Ok(mod_fluid_of_block(state)?.map(|fluid| Self { fluid }))
    }

    pub(crate) fn shape<W: LiquidCollisionWorld>(
        &self,
        world: &mut W,
        position: BlockPos,
        context: &CollisionContext<'_>,
    ) -> Result<VoxelShape, W::Error> {
        // Horizon order: `alwaysCollideWithFluid` answers the full
        // block up front, before the standing-shape branch, so an
        // always-fluid context collides with the whole cube and runs
        // no shape/above/can-stand query at all. Deciding the standing
        // shape first gave such a context the entity's half-height
        // (or even empty) liquid shape instead of the cube it asked
        // to always collide with.
        if context.always_collide_with_fluid() {
            return Ok(VoxelShape::block());
        }
        if self.fluid.is_source() {
            if let Some(entity) = context.living_entity() {
                let shape = world.entity_liquid_shape(entity)?;
                if context.is_above(&shape, position, true) {
                    // The above-block query precedes the entity callback, even if the
                    // candidate shape is empty or the two fluid types are equivalent.
                    // At the top of the coordinate range there is no cell
                    // above: `offset(0, 1, 0)` wraps `y` to `i32::MIN`,
                    // so querying it would read that unrelated cell and
                    // could veto standing (or surface its failure) for
                    // fluid that is not above this one. The absent cell
                    // is empty fluid; the can-stand callback still runs.
                    let above = match position.y.checked_add(1) {
                        Some(above_y) => world.fluid(position.at_y(above_y))?,
                        None => FluidState::EMPTY,
                    };
                    // Horizon's `canStandOnFluid` chain also requires
                    // `!descending`: a sneaking entity sinks through
                    // the source it could otherwise stand on. The gate
                    // sits after the callback (and the above query
                    // before it), so query order and failure
                    // propagation are unchanged; only the verdict
                    // flips. `CollisionContext::can_stand_on_fluid`
                    // does not carry this conjunct, so it is applied
                    // here, at the rule's single output owner.
                    if context.can_stand_on_fluid(above, self.fluid, |entity, fluid| {
                        world.entity_can_stand(entity, fluid)
                    })? && !context.is_descending()
                    {
                        return Ok(shape);
                    }
                }
            }
        }
        Ok(VoxelShape::empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision_context::{CollisionEntity, CollisionItem, EntityContextKind};
    use crate::fluid::FluidKind;

    fn state(name: &str, properties: &[(&str, &str)]) -> BlockState {
        BlockState {
            name: name.to_owned(),
            properties: properties
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[derive(Default)]
    struct World {
        above: Option<FluidState>,
        can_stand: bool,
        empty_shape: bool,
        fail_at: Option<&'static str>,
        calls: Vec<&'static str>,
    }
    impl LiquidCollisionWorld for World {
        type Error = &'static str;
        fn entity_liquid_shape(&mut self, _: EntityIdentity) -> Result<VoxelShape, &'static str> {
            self.calls.push("shape");
            if self.fail_at == Some("shape") {
                return Err("shape");
            }
            Ok(if self.empty_shape {
                VoxelShape::empty()
            } else {
                VoxelShape::block()
            })
        }
        fn fluid(&mut self, _: BlockPos) -> Result<FluidState, &'static str> {
            self.calls.push("above");
            if self.fail_at == Some("above") {
                return Err("above");
            }
            Ok(self.above.unwrap_or(FluidState::EMPTY))
        }
        fn entity_can_stand(
            &mut self,
            _: EntityIdentity,
            _: FluidState,
        ) -> Result<bool, &'static str> {
            self.calls.push("stand");
            if self.fail_at == Some("stand") {
                return Err("stand");
            }
            Ok(self.can_stand)
        }
    }

    fn living(y: f64) -> CollisionContext<'static> {
        CollisionContext::for_entity(
            CollisionEntity {
                identity: EntityIdentity(7),
                kind: EntityContextKind::Living,
                y,
                descending: false,
                main_hand: Some(CollisionItem::EMPTY),
            },
            false,
        )
    }

    #[test]
    fn bedrock_flowing_names_select_the_rule_and_depth_decides_source() {
        for name in [
            "minecraft:water",
            "minecraft:flowing_water",
            "lava",
            "flowing_lava",
        ] {
            assert!(
                LiquidCollision::from_state(&state(name, &[("liquid_depth", "0")]))
                    .unwrap()
                    .is_some(),
                "{name}"
            );
        }
        // Not liquid blocks: waterlogged/kelp keep their own shapes, and a
        // foreign namespace is not guessed vanilla.
        for name in ["minecraft:kelp", "minecraft:stone", "mod:water"] {
            assert!(LiquidCollision::from_state(&state(name, &[("waterlogged", "true")]))
                .unwrap()
                .is_none());
        }
        // Flowing depth is not a source: empty, and no world query at all.
        let flowing = LiquidCollision::from_state(&state(
            "minecraft:flowing_lava",
            &[("liquid_depth", "1")],
        ))
        .unwrap()
        .unwrap();
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        let shape = flowing
            .shape(&mut world, BlockPos::new(0, 64, 0), &living(65.0))
            .unwrap();
        assert!(shape.is_empty());
        assert!(world.calls.is_empty());
    }

    #[test]
    fn empty_namespace_liquid_reads_its_fluid_like_minecraft() {
        // `:lava` is the vanilla shorthand `bare_name` selects on; its
        // depth must decide source-ness exactly as `minecraft:lava`'s
        // does, not read as the empty fluid.
        let pos = BlockPos::new(0, 64, 0);
        let source = LiquidCollision::from_state(&state(":lava", &[("liquid_depth", "0")]))
            .unwrap()
            .unwrap();
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(!source.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);
        let flowing =
            LiquidCollision::from_state(&state(":flowing_lava", &[("liquid_depth", "1")]))
                .unwrap()
                .unwrap();
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(flowing.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert!(world.calls.is_empty());
        // A malformed depth is a data error under this spelling too.
        assert!(LiquidCollision::from_state(&state(":lava", &[("liquid_depth", "16")])).is_err());
        // Every liquid name under the shorthand behaves exactly as its
        // `minecraft:` spelling -- same selection, same source-ness
        // (shape and world queries), same depth error -- for absent,
        // source, flowing, falling, and malformed depths alike. This
        // is what lets `from_state` read the state as-is instead of
        // canonicalizing it into a clone.
        for name in ["water", "flowing_water", "lava", "flowing_lava"] {
            for depth in [None, Some("0"), Some("1"), Some("8"), Some("16")] {
                let properties: &[(&str, &str)] = match depth {
                    Some(depth) => &[("liquid_depth", depth)],
                    None => &[],
                };
                let outcome = |spelling: String| {
                    let rule = LiquidCollision::from_state(&state(&spelling, properties))?;
                    let mut world = World {
                        can_stand: true,
                        ..World::default()
                    };
                    Ok::<_, std::io::Error>(rule.map(|rule| {
                        let empty = rule
                            .shape(&mut world, pos, &living(65.0))
                            .unwrap()
                            .is_empty();
                        (empty, world.calls)
                    }))
                };
                let shorthand = outcome(format!(":{name}"));
                let prefixed = outcome(format!("minecraft:{name}"));
                assert_eq!(
                    shorthand.is_err(),
                    prefixed.is_err(),
                    ":{name} depth {depth:?} errors like minecraft:{name}"
                );
                assert_eq!(
                    shorthand.ok(),
                    prefixed.ok(),
                    ":{name} depth {depth:?} behaves like minecraft:{name}"
                );
            }
        }
    }

    #[test]
    fn a_mod_fluids_flowing_block_selects_the_rule_like_its_source() {
        use crate::fluid::{register_mod_fluid, ModFluidRules, ModFluidType};
        register_mod_fluid(ModFluidType {
            id: "liquid_collision:oil".into(),
            flowing_id: "liquid_collision:flowing_oil".into(),
            bucket: None,
            rules: ModFluidRules {
                tick_delay: 20,
                drop_off: 2,
                slope_find_distance: 2,
                converts_to_source: false,
            },
        })
        .unwrap();
        let pos = BlockPos::new(0, 64, 0);
        // Both block names select the rule; depth alone decides source.
        for name in ["liquid_collision:oil", "liquid_collision:flowing_oil"] {
            let source =
                LiquidCollision::from_state(&state(name, &[("liquid_depth", "0")]))
                    .unwrap()
                    .unwrap_or_else(|| panic!("{name} selects the liquid rule"));
            let mut world = World::default();
            assert!(
                !source
                    .shape(&mut world, pos, &CollisionContext::empty(true))
                    .unwrap()
                    .is_empty(),
                "{name}: always-fluid context gets the full block"
            );
            let flowing =
                LiquidCollision::from_state(&state(name, &[("liquid_depth", "1")]))
                    .unwrap()
                    .unwrap();
            let mut world = World {
                can_stand: true,
                ..World::default()
            };
            assert!(flowing.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
            assert!(world.calls.is_empty(), "{name}: flowing holds nobody");
        }
    }

    #[test]
    fn source_holds_only_a_standing_living_entity_above_it() {
        let lava = LiquidCollision::from_state(&state(
            "minecraft:flowing_lava",
            &[("liquid_depth", "0")],
        ))
        .unwrap()
        .unwrap();
        let pos = BlockPos::new(0, 64, 0);

        // Always-fluid context: full block even with no entity.
        let mut world = World::default();
        assert!(!lava
            .shape(&mut world, pos, &CollisionContext::empty(true))
            .unwrap()
            .is_empty());
        assert!(world.calls.is_empty());

        // Standing entity above the source, dry above: shape returned, and
        // the above query precedes the can-stand callback.
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(!lava.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);

        // Same-family fluid above defeats standing, callback still runs.
        let mut world = World {
            above: Some(FluidState::new(FluidKind::Lava, 8, false)),
            can_stand: true,
            ..World::default()
        };
        assert!(lava.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);

        // Not above the shape: no fluid/callback queries.
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(lava.shape(&mut world, pos, &living(64.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape"]);
    }

    #[test]
    fn absent_depth_defaults_and_falling_depth_follow_the_name() {
        let pos = BlockPos::new(0, 64, 0);
        // No depth property: source name is a source (standing shape
        // reachable), flowing name is not.
        let source = LiquidCollision::from_state(&state("minecraft:lava", &[]))
            .unwrap()
            .unwrap();
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(!source.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        let flowing = LiquidCollision::from_state(&state("flowing_lava", &[]))
            .unwrap()
            .unwrap();
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(flowing.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert!(world.calls.is_empty());
        // Falling depth (8..=15) is full-amount but never a source.
        let falling = LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "8")],
        ))
        .unwrap()
        .unwrap();
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(falling.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert!(world.calls.is_empty());
        // A malformed depth is a data error, never a guessed source.
        assert!(LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "16")],
        ))
        .is_err());
    }

    #[test]
    fn nonliving_and_entityless_contexts_query_nothing() {
        let lava = LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "0")],
        ))
        .unwrap()
        .unwrap();
        let pos = BlockPos::new(0, 64, 0);
        for kind in [EntityContextKind::Other, EntityContextKind::Item] {
            let context = CollisionContext::for_entity(
                CollisionEntity {
                    identity: EntityIdentity(7),
                    kind,
                    y: 65.0,
                    descending: false,
                    main_hand: Some(CollisionItem::EMPTY),
                },
                false,
            );
            let mut world = World {
                can_stand: true,
                ..World::default()
            };
            assert!(lava.shape(&mut world, pos, &context).unwrap().is_empty());
            assert!(world.calls.is_empty(), "{kind:?} holds nobody");
        }
        // Entity-less and position contexts: empty, no queries; only the
        // always-fluid flag (covered above) overrides that.
        for context in [
            CollisionContext::empty(false),
            CollisionContext::position(65.0),
            CollisionContext::placement(None),
        ] {
            let mut world = World {
                can_stand: true,
                ..World::default()
            };
            assert!(lava.shape(&mut world, pos, &context).unwrap().is_empty());
            assert!(world.calls.is_empty());
        }
    }

    #[test]
    fn query_failures_propagate_in_horizon_order() {
        let lava = LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "0")],
        ))
        .unwrap()
        .unwrap();
        let pos = BlockPos::new(0, 64, 0);
        // Each stage's failure surfaces as-is and stops later queries:
        // entity shape, then above-block fluid, then can-stand callback.
        for (fail_at, calls) in [
            ("shape", &["shape"][..]),
            ("above", &["shape", "above"][..]),
            ("stand", &["shape", "above", "stand"][..]),
        ] {
            let mut world = World {
                can_stand: true,
                fail_at: Some(fail_at),
                ..World::default()
            };
            assert_eq!(
                lava.shape(&mut world, pos, &living(65.0)).err(),
                Some(fail_at),
                "{fail_at}"
            );
            assert_eq!(world.calls, calls, "{fail_at}");
        }
        // An empty candidate shape still runs the above/stand queries
        // (their side effects are Horizon's), then answers empty.
        let mut world = World {
            can_stand: true,
            empty_shape: true,
            ..World::default()
        };
        assert!(lava.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);
        // Can-stand answering false: empty, all queries still ran.
        let mut world = World::default();
        assert!(lava.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);
    }

    #[test]
    fn always_fluid_wins_before_the_standing_shape() {
        let lava = LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "0")],
        ))
        .unwrap()
        .unwrap();
        let pos = BlockPos::new(0, 64, 0);
        // A living entity in an always-fluid context: Horizon answers
        // the full block up front, so the entity's own (here empty)
        // liquid shape never replaces the cube, and no shape/above/
        // can-stand query runs -- a query failure cannot surface either.
        let context = CollisionContext::for_entity(
            CollisionEntity {
                identity: EntityIdentity(7),
                kind: EntityContextKind::Living,
                y: 65.0,
                descending: false,
                main_hand: Some(CollisionItem::EMPTY),
            },
            true,
        );
        for world in [
            World {
                can_stand: true,
                empty_shape: true,
                ..World::default()
            },
            World {
                can_stand: true,
                fail_at: Some("above"),
                ..World::default()
            },
        ] {
            let mut world = world;
            let shape = lava.shape(&mut world, pos, &context).unwrap();
            assert!(!shape.is_empty());
            assert!(world.calls.is_empty(), "{:?}", world.calls);
        }
        // The same context without the always-fluid flag still reaches
        // the standing branch and its queries.
        let mut world = World {
            can_stand: true,
            empty_shape: true,
            ..World::default()
        };
        assert!(lava.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);
    }

    #[test]
    fn top_of_the_coordinate_range_has_no_above_cell_to_query() {
        let lava = LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "0")],
        ))
        .unwrap()
        .unwrap();
        // No cell exists above `i32::MAX`; the wrapped `i32::MIN` cell
        // must not be queried, so neither its same-kind fluid nor its
        // failure can veto standing. The can-stand callback still runs
        // (and still decides) with the absent cell read as empty.
        let pos = BlockPos::new(0, i32::MAX, 0);
        let context = living(f64::from(i32::MAX) + 1.0);
        for world in [
            World {
                above: Some(FluidState::new(FluidKind::Lava, 8, false)),
                can_stand: true,
                ..World::default()
            },
            World {
                can_stand: true,
                fail_at: Some("above"),
                ..World::default()
            },
        ] {
            let mut world = world;
            assert!(!lava.shape(&mut world, pos, &context).unwrap().is_empty());
            assert_eq!(world.calls, ["shape", "stand"]);
        }
        let mut world = World::default();
        assert!(lava.shape(&mut world, pos, &context).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "stand"]);
    }

    #[test]
    fn a_descending_entity_sinks_through_the_source_it_could_stand_on() {
        let lava = LiquidCollision::from_state(&state(
            "minecraft:lava",
            &[("liquid_depth", "0")],
        ))
        .unwrap()
        .unwrap();
        let pos = BlockPos::new(0, 64, 0);
        // Same standing setup that holds a non-descending entity:
        // descending flips only the verdict, so the shape, above, and
        // can-stand queries still run in Horizon order.
        let descending = living(65.0).with_descending(true);
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(lava.shape(&mut world, pos, &descending).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);
        // A can-stand failure still propagates for a descending entity:
        // the gate is after the callback, not a short-circuit before it.
        let mut world = World {
            can_stand: true,
            fail_at: Some("stand"),
            ..World::default()
        };
        assert_eq!(lava.shape(&mut world, pos, &descending).err(), Some("stand"));
        assert_eq!(world.calls, ["shape", "above", "stand"]);
        // Without descending the identical setup still stands.
        let mut world = World {
            can_stand: true,
            ..World::default()
        };
        assert!(!lava.shape(&mut world, pos, &living(65.0)).unwrap().is_empty());
        assert_eq!(world.calls, ["shape", "above", "stand"]);
    }
}

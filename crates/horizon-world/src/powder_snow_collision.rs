//! Powder snow collision over entity metadata and lazily queried walkability.
//!
//! Horizon copy: `PowderSnowBlock.getCollisionShape` /
//! `canWalkOnPowderSnow`, in that order — placement and entity-less
//! contexts are empty, a fall over 2.5 gets the 0.9-high shape, a
//! falling block always collides, and a walkable-tag mob or a living
//! entity in leather boots collides only above the block and not
//! while descending (sneaking). Bedrock harmonization is the plain
//! subject adapter at the bottom: the live server keeps fall
//! distance, worn boots and the sneak key as plain fields, not as a
//! Java entity, so [`bedrock_powder_snow_boxes`] feeds those facts
//! through this same copied decision (the shared outcome helper
//! below) and returns cell-local boxes for the server's shape
//! collection, without building a collision context or cloning a
//! shared shape only to read its boxes back out. The
//! name-only/empty-context answer stays empty, exactly as Horizon
//! answers it.
use crate::{collision_context::CollisionContext, entity_obstruction::EntityIdentity};
use horizon_core::{
    geometry::{Aabb, Vec3, VoxelShape},
    position::BlockPos,
};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct PowderSnowEntity {
    pub fall_distance: f64,
    pub falling_block: bool,
}

pub trait PowderSnowWorld {
    type Error;
    /// Snapshot of the entity's fallDistance field and FallingBlockEntity type.
    fn powder_snow_entity(
        &mut self,
        entity: EntityIdentity,
    ) -> Result<PowderSnowEntity, Self::Error>;
    fn powder_snow_walkable_tag(&mut self, entity: EntityIdentity) -> Result<bool, Self::Error>;
    /// Invoke only for a living entity; item identity follows ItemStack.is,
    /// including its empty-stack normalization.
    fn feet_are_leather_boots(&mut self, entity: EntityIdentity) -> Result<bool, Self::Error>;
}

/// Horizon's `canWalkOnPowderSnow`. No caller outside this module
/// (the live entries are [`powder_snow_collision_shape`] via
/// `block_collision` and [`bedrock_powder_snow_boxes`] via the
/// server player physics), so crate-private until one wires it.
pub(crate) fn can_walk_on_powder_snow<W: PowderSnowWorld>(
    world: &mut W,
    entity: EntityIdentity,
    living: bool,
) -> Result<bool, W::Error> {
    if world.powder_snow_walkable_tag(entity)? {
        return Ok(true);
    }
    if living {
        return world.feet_are_leather_boots(entity);
    }
    Ok(false)
}

/// Shared `Shapes.block()` probe for the `isAbove` check; see the
/// call site for why it is borrowed instead of cloned per query.
fn block_probe() -> &'static VoxelShape {
    static BLOCK: OnceLock<VoxelShape> = OnceLock::new();
    BLOCK.get_or_init(VoxelShape::block)
}

/// The three answers Horizon's `getCollisionShape` can give, before
/// either entry point materializes them (a shared shape for the
/// contextual path, literal boxes for the Bedrock path).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowderSnowOutcome {
    Empty,
    /// The 0.9-high shape for a fall over 2.5.
    Falling,
    Block,
}

/// The copied decision, shared by both entry points so they cannot
/// drift. Operand order is Horizon's and load-bearing for the
/// contextual path: a long fall and a falling block decide before
/// `walkable` runs at all, and `walkable` runs (and may fail)
/// before the above/descending check is consulted.
fn powder_snow_outcome<E>(
    snapshot: PowderSnowEntity,
    walkable: impl FnOnce() -> Result<bool, E>,
    above_and_not_descending: impl FnOnce() -> bool,
) -> Result<PowderSnowOutcome, E> {
    if snapshot.fall_distance > 2.5 {
        return Ok(PowderSnowOutcome::Falling);
    }
    if snapshot.falling_block || (walkable()? && above_and_not_descending()) {
        return Ok(PowderSnowOutcome::Block);
    }
    Ok(PowderSnowOutcome::Empty)
}

pub fn powder_snow_collision_shape<W: PowderSnowWorld>(
    world: &mut W,
    position: BlockPos,
    context: &CollisionContext<'_>,
) -> Result<VoxelShape, W::Error> {
    if context.is_placement() {
        return Ok(VoxelShape::empty());
    }
    let Some(entity) = context.entity() else {
        return Ok(VoxelShape::empty());
    };
    let snapshot = world.powder_snow_entity(entity)?;
    let outcome = powder_snow_outcome(
        snapshot,
        || can_walk_on_powder_snow(world, entity, context.living_entity().is_some()),
        // Horizon's `isAbove(Shapes.block(), pos, true)`: a
        // height-less context defaults to above, as in the
        // scaffolding and liquid copies; `false` here made this
        // the one contextual shape that sank such a context.
        // The probe shape is cached and borrowed: constructing
        // `VoxelShape::block()` here cloned its shared Arc
        // (atomic incref/decref) on every walkable check, only
        // for `is_above` to read its top.
        || context.is_above(block_probe(), position, true) && !context.is_descending(),
    )?;
    Ok(match outcome {
        PowderSnowOutcome::Empty => VoxelShape::empty(),
        PowderSnowOutcome::Block => VoxelShape::block(),
        PowderSnowOutcome::Falling => {
            static FALLING: OnceLock<VoxelShape> = OnceLock::new();
            FALLING
                .get_or_init(|| {
                    // Horizon's falling shape is Shapes.box(0, 0, 0, 1,
                    // 0.9, 1) with a double literal; widening 0.9f32
                    // would lower the top by ~2.4e-8.
                    VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.9, 1.0)))
                        .expect("bounded falling powder snow shape")
                })
                .clone()
        }
    })
}

/// Plain Bedrock subject facts for [`bedrock_powder_snow_boxes`]:
/// the fields `PowderSnowBlock.getCollisionShape` reads off the
/// Java entity, as the live Bedrock server stores them.
#[derive(Clone, Copy, Debug, Default)]
pub struct BedrockPowderSnowSubject {
    /// `Entity.fallDistance`.
    pub fall_distance: f64,
    /// The colliding entity is a `FallingBlockEntity`.
    pub falling_block: bool,
    /// `EntityTypeTags.POWDER_SNOW_WALKABLE_MOBS` membership.
    pub walkable_type: bool,
    /// A living entity with leather boots actually worn on its feet.
    pub leather_boots: bool,
    /// Living entity (players included); gates the boots branch.
    pub living: bool,
    /// `CollisionContext.isDescending` — the Bedrock sneak key.
    pub descending: bool,
}

/// Bedrock entry point: the copied Horizon shape for `subject`
/// whose feet are at `entity_y`, against the powder-snow cell at
/// `block_y`, as cell-local `[min, max]` boxes (empty, the full
/// cube, or the 0.9-high falling shape). This module is the single
/// owner of that decision; callers only supply the subject facts.
/// The plain facts go through the same [`powder_snow_outcome`]
/// decision as the contextual path, but the answer is materialized
/// as literal boxes directly: routing it through a fabricated
/// collision context and a cloned shared shape (atomic Arc
/// incref/decref) only to read that shape's boxes back out was
/// pure overhead on the server's per-move collision path.
pub fn bedrock_powder_snow_boxes(
    subject: BedrockPowderSnowSubject,
    entity_y: f64,
    block_y: i32,
) -> Vec<[f64; 6]> {
    let outcome = powder_snow_outcome(
        PowderSnowEntity {
            fall_distance: subject.fall_distance,
            falling_block: subject.falling_block,
        },
        // `canWalkOnPowderSnow` over the plain facts: the walkable
        // tag, or leather boots on a living entity.
        || {
            Ok::<_, std::convert::Infallible>(
                subject.walkable_type || (subject.living && subject.leather_boots),
            )
        },
        // `isAbove(Shapes.block(), pos, true)` for a context that
        // always carries the entity's height: feet strictly over
        // the cell top minus vanilla's double-literal 1.0e-5
        // epsilon (the block shape's top is exactly 1.0), and not
        // descending. Same operand association as `is_above`, so
        // the threshold rounds identically at every cell height;
        // NaN feet answer false, as they did through the context.
        || entity_y > f64::from(block_y) + 1.0 - 1.0e-5 && !subject.descending,
    )
    .unwrap_or_else(|never| match never {});
    match outcome {
        PowderSnowOutcome::Empty => Vec::new(),
        PowderSnowOutcome::Falling => vec![[0.0, 0.0, 0.0, 1.0, 0.9, 1.0]],
        PowderSnowOutcome::Block => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision_context::{CollisionEntity, CollisionItem, EntityContextKind};

    fn subject() -> BedrockPowderSnowSubject {
        BedrockPowderSnowSubject {
            living: true,
            ..Default::default()
        }
    }

    #[test]
    fn bedrock_boxes_follow_the_horizon_decision() {
        // No boots, no tag, short fall: sinks (empty), even above.
        assert!(bedrock_powder_snow_boxes(subject(), 65.0, 64).is_empty());
        // Leather boots above the block: full cube; sneaking or
        // feet inside the cell: sinks again.
        let boots = BedrockPowderSnowSubject {
            leather_boots: true,
            ..subject()
        };
        assert_eq!(
            bedrock_powder_snow_boxes(boots, 65.0, 64),
            vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        );
        assert!(bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                descending: true,
                ..boots
            },
            65.0,
            64
        )
        .is_empty());
        assert!(bedrock_powder_snow_boxes(boots, 64.5, 64).is_empty());
        // Walkable-tag mob needs no boots and no living class.
        let walkable = BedrockPowderSnowSubject {
            walkable_type: true,
            living: false,
            ..subject()
        };
        assert_eq!(bedrock_powder_snow_boxes(walkable, 65.0, 64).len(), 1);
        // Boots on a non-living entity do not count.
        assert!(bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                leather_boots: true,
                living: false,
                ..subject()
            },
            65.0,
            64
        )
        .is_empty());
        // Falling block always collides; a long fall gets 0.9,
        // and exactly 2.5 is not over the threshold.
        assert_eq!(
            bedrock_powder_snow_boxes(
                BedrockPowderSnowSubject {
                    falling_block: true,
                    living: false,
                    ..subject()
                },
                64.0,
                64
            ),
            vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        );
        let falling = bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                fall_distance: 2.6,
                ..subject()
            },
            64.0,
            64,
        );
        assert_eq!(falling.len(), 1);
        assert!((falling[0][4] - 0.9).abs() < 1e-6);
        assert!(bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                fall_distance: 2.5,
                ..subject()
            },
            64.0,
            64
        )
        .is_empty());
        // A falling block collides even while descending and not
        // above the cell; a walkable mob descending from above
        // sinks, exactly like a sneaking player in boots.
        assert_eq!(
            bedrock_powder_snow_boxes(
                BedrockPowderSnowSubject {
                    falling_block: true,
                    living: false,
                    descending: true,
                    ..subject()
                },
                64.0,
                64
            ),
            vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        );
        assert!(bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                walkable_type: true,
                descending: true,
                ..subject()
            },
            65.0,
            64
        )
        .is_empty());
    }

    #[test]
    fn placement_and_entity_less_contexts_never_query_the_world() {
        // Horizon's order: placement first, then the missing
        // entity; neither may read fall distance, the walkable
        // tag, or the boots slot.
        struct PanicWorld;
        impl PowderSnowWorld for PanicWorld {
            type Error = ();
            fn powder_snow_entity(
                &mut self,
                _: EntityIdentity,
            ) -> Result<PowderSnowEntity, Self::Error> {
                panic!("placement/entity-less context queried the entity")
            }
            fn powder_snow_walkable_tag(
                &mut self,
                _: EntityIdentity,
            ) -> Result<bool, Self::Error> {
                panic!("placement/entity-less context queried the tag")
            }
            fn feet_are_leather_boots(
                &mut self,
                _: EntityIdentity,
            ) -> Result<bool, Self::Error> {
                panic!("placement/entity-less context queried the boots")
            }
        }
        let pos = BlockPos::new(0, 64, 0);
        let player = CollisionEntity {
            identity: EntityIdentity(7),
            kind: EntityContextKind::Player,
            y: 65.0,
            descending: false,
            main_hand: Some(CollisionItem::EMPTY),
        };
        for context in [
            CollisionContext::placement(Some(player)),
            CollisionContext::placement(None),
            CollisionContext::empty(false),
            CollisionContext::position(65.0),
        ] {
            let shape = powder_snow_collision_shape(&mut PanicWorld, pos, &context)
                .expect("empty answer without world queries");
            assert!(shape.is_empty());
        }
    }
    #[test]
    fn long_fall_shape_wins_over_boots_descending_and_falling_block() {
        // Horizon checks fallDistance first: over 2.5 the answer is
        // the 0.9 shape even for a descending boot-wearer above the
        // cell and even for a falling block (which alone is full).
        for subject in [
            BedrockPowderSnowSubject {
                fall_distance: 2.6,
                leather_boots: true,
                descending: true,
                ..subject()
            },
            BedrockPowderSnowSubject {
                fall_distance: 2.6,
                falling_block: true,
                living: false,
                ..subject()
            },
        ] {
            let boxes = bedrock_powder_snow_boxes(subject, 65.0, 64);
            assert_eq!(boxes.len(), 1);
            assert!((boxes[0][4] - 0.9).abs() < 1e-6, "{boxes:?}");
        }
        // Non-finite facts never invent collision: a NaN fall is not
        // over 2.5, and NaN feet are not above the cell.
        assert!(bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                fall_distance: f64::NAN,
                ..subject()
            },
            65.0,
            64
        )
        .is_empty());
        assert!(bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                leather_boots: true,
                ..subject()
            },
            f64::NAN,
            64
        )
        .is_empty());
    }

    #[test]
    fn boots_collide_only_strictly_above_the_cell_top() {
        // isAbove uses the shape top minus vanilla's double-literal
        // 1.0e-5 epsilon: feet exactly on the top collide, feet
        // at/below the epsilon threshold sink. (This test once used
        // the widened f32 epsilon, whose threshold sits ~2.5e-13
        // higher; feet there are above the vanilla threshold and
        // collide, so the old empty assertion at that height was
        // wrong, not a stricter pin.)
        let boots = BedrockPowderSnowSubject {
            leather_boots: true,
            ..subject()
        };
        assert_eq!(bedrock_powder_snow_boxes(boots, 65.0, 64).len(), 1);
        let threshold = 65.0 - 1.0e-5;
        assert!(bedrock_powder_snow_boxes(boots, threshold, 64).is_empty());
        assert_eq!(
            bedrock_powder_snow_boxes(boots, threshold + 1.0e-9, 64).len(),
            1
        );
        // Regression sliver: between the vanilla threshold and the
        // higher f32-widened one, boots still collide.
        assert_eq!(
            bedrock_powder_snow_boxes(boots, 65.0 - f64::from(1.0e-5f32), 64).len(),
            1
        );
        // Negative cells behave the same (no unsigned/wrap surprise).
        assert_eq!(bedrock_powder_snow_boxes(boots, -63.0, -64).len(), 1);
        assert!(bedrock_powder_snow_boxes(boots, -63.5, -64).is_empty());
    }

    #[test]
    fn walkability_queries_are_lazy_and_errors_propagate() {
        // The production shape path (block_collision) must query the
        // walkable tag first, the boots slot only for a living
        // entity without the tag, and neither for a falling block;
        // a world error surfaces instead of a guessed shape.
        #[derive(Default)]
        struct Counting {
            fall_distance: f64,
            falling_block: bool,
            tag: Option<bool>,
            boots: Option<bool>,
            tag_queries: usize,
            boots_queries: usize,
        }
        impl PowderSnowWorld for Counting {
            type Error = &'static str;
            fn powder_snow_entity(
                &mut self,
                _: EntityIdentity,
            ) -> Result<PowderSnowEntity, Self::Error> {
                Ok(PowderSnowEntity {
                    fall_distance: self.fall_distance,
                    falling_block: self.falling_block,
                })
            }
            fn powder_snow_walkable_tag(
                &mut self,
                _: EntityIdentity,
            ) -> Result<bool, Self::Error> {
                self.tag_queries += 1;
                self.tag.ok_or("tag")
            }
            fn feet_are_leather_boots(
                &mut self,
                _: EntityIdentity,
            ) -> Result<bool, Self::Error> {
                self.boots_queries += 1;
                self.boots.ok_or("boots")
            }
        }
        let pos = BlockPos::new(0, 64, 0);
        let ctx = |kind| {
            CollisionContext::for_entity(
                CollisionEntity {
                    identity: EntityIdentity(3),
                    kind,
                    y: 65.0,
                    descending: false,
                    main_hand: None,
                },
                false,
            )
        };
        // Tag hit: boots never queried, even for a living entity.
        let mut w = Counting {
            tag: Some(true),
            boots: None,
            ..Default::default()
        };
        let shape = powder_snow_collision_shape(&mut w, pos, &ctx(EntityContextKind::Living))
            .expect("tag hit");
        assert!(!shape.is_empty());
        assert_eq!((w.tag_queries, w.boots_queries), (1, 0));
        // Non-living without the tag: boots never queried, sinks.
        let mut w = Counting {
            tag: Some(false),
            boots: None,
            ..Default::default()
        };
        let shape = powder_snow_collision_shape(&mut w, pos, &ctx(EntityContextKind::Other))
            .expect("non-living");
        assert!(shape.is_empty());
        assert_eq!((w.tag_queries, w.boots_queries), (1, 0));
        // Living without the tag: boots decide; their error propagates.
        let mut w = Counting {
            tag: Some(false),
            boots: None,
            ..Default::default()
        };
        assert_eq!(
            powder_snow_collision_shape(&mut w, pos, &ctx(EntityContextKind::Living))
                .map(|_| ()),
            Err("boots")
        );
        assert_eq!((w.tag_queries, w.boots_queries), (1, 1));
        // Tag error propagates before any boots query.
        let mut w = Counting {
            tag: None,
            boots: Some(true),
            ..Default::default()
        };
        assert_eq!(
            powder_snow_collision_shape(&mut w, pos, &ctx(EntityContextKind::Living))
                .map(|_| ()),
            Err("tag")
        );
        assert_eq!((w.tag_queries, w.boots_queries), (1, 0));
        // Falling block: the `||` short-circuits before
        // canWalkOnPowderSnow, so neither walkability query runs
        // (both would error here) and the answer is the full cube.
        let mut w = Counting {
            falling_block: true,
            tag: None,
            boots: None,
            ..Default::default()
        };
        let shape = powder_snow_collision_shape(&mut w, pos, &ctx(EntityContextKind::Other))
            .expect("falling block");
        assert_eq!(shape.boxes().len(), 1);
        assert_eq!(shape.boxes()[0].max_position().y, 1.0);
        assert_eq!((w.tag_queries, w.boots_queries), (0, 0));
        // Long fall: decided before walkability too; the 0.9 shape
        // with no tag/boots query, even though both would error.
        let mut w = Counting {
            fall_distance: 2.6,
            tag: None,
            boots: None,
            ..Default::default()
        };
        let shape = powder_snow_collision_shape(&mut w, pos, &ctx(EntityContextKind::Living))
            .expect("long fall");
        assert_eq!(shape.boxes().len(), 1);
        assert_eq!(shape.boxes()[0].max_position().y, 0.9);
        assert_eq!((w.tag_queries, w.boots_queries), (0, 0));
        // Operand order: canWalkOnPowderSnow is evaluated before
        // isAbove/isDescending, so a descending entity still runs
        // (and can fail) the walkability queries even though it
        // would sink either way.
        let descending = CollisionContext::for_entity(
            CollisionEntity {
                identity: EntityIdentity(3),
                kind: EntityContextKind::Living,
                y: 65.0,
                descending: true,
                main_hand: None,
            },
            false,
        );
        let mut w = Counting {
            tag: None,
            boots: Some(true),
            ..Default::default()
        };
        assert_eq!(
            powder_snow_collision_shape(&mut w, pos, &descending).map(|_| ()),
            Err("tag")
        );
        assert_eq!((w.tag_queries, w.boots_queries), (1, 0));
    }

    #[test]
    fn falling_shape_top_is_the_double_literal_not_widened_float() {
        // Shapes.box takes doubles: the top is exactly 0.9f64, not
        // f64::from(0.9f32) = 0.8999999761581421, which the older
        // 1e-6-tolerance assertions could not distinguish.
        let boxes = bedrock_powder_snow_boxes(
            BedrockPowderSnowSubject {
                fall_distance: 2.6,
                ..subject()
            },
            64.0,
            64,
        );
        assert_eq!(boxes, vec![[0.0, 0.0, 0.0, 1.0, 0.9, 1.0]]);
        assert_ne!(boxes[0][4], f64::from(0.9f32));
    }

    #[test]
    fn bedrock_boxes_match_the_decision_over_the_full_fact_grid() {
        // The Bedrock path materializes the shared outcome as
        // literal boxes instead of routing through a fabricated
        // context and a cloned shape; pin it against the decision
        // stated independently here, over every combination of the
        // boolean facts, fall distances around the 2.5 threshold,
        // and feet around the cell top (including the exact
        // epsilon threshold and NaN).
        let empty: Vec<[f64; 6]> = Vec::new();
        let falling = vec![[0.0, 0.0, 0.0, 1.0, 0.9, 1.0]];
        let block = vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        for bits in 0..32u32 {
            let subject = BedrockPowderSnowSubject {
                fall_distance: 0.0,
                falling_block: bits & 1 != 0,
                walkable_type: bits & 2 != 0,
                leather_boots: bits & 4 != 0,
                living: bits & 8 != 0,
                descending: bits & 16 != 0,
            };
            for fall_distance in [f64::NAN, -1.0, 0.0, 2.5, 2.6, f64::INFINITY] {
                for entity_y in [63.0, 65.0 - 1.0e-5, 65.0, f64::NAN, f64::INFINITY] {
                    let subject = BedrockPowderSnowSubject {
                        fall_distance,
                        ..subject
                    };
                    let expected = if fall_distance > 2.5 {
                        &falling
                    } else if subject.falling_block
                        || ((subject.walkable_type
                            || (subject.living && subject.leather_boots))
                            && entity_y > 65.0 - 1.0e-5
                            && !subject.descending)
                    {
                        &block
                    } else {
                        &empty
                    };
                    assert_eq!(
                        &bedrock_powder_snow_boxes(subject, entity_y, 64),
                        expected,
                        "{subject:?} at y={entity_y}"
                    );
                }
            }
        }
        // Extreme cell heights: the threshold is computed in f64
        // from the i32 cell, so the topmost and bottommost cells
        // behave like any other (no wrap, no saturation).
        let boots = BedrockPowderSnowSubject {
            leather_boots: true,
            ..subject()
        };
        assert_eq!(
            bedrock_powder_snow_boxes(boots, f64::from(i32::MAX) + 1.0, i32::MAX),
            block
        );
        assert!(bedrock_powder_snow_boxes(boots, f64::from(i32::MAX), i32::MAX).is_empty());
        assert_eq!(
            bedrock_powder_snow_boxes(boots, f64::from(i32::MIN) + 1.0, i32::MIN),
            block
        );
        assert!(bedrock_powder_snow_boxes(boots, f64::from(i32::MIN), i32::MIN).is_empty());
    }
}

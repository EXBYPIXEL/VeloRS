//! `Block.pushEntitiesUp`: when a block replacement's collision
//! geometry adds occupied space, lift every nonspectator entity
//! intersecting the added shape's bounds onto the new geometry.
//!
//! Copied ordering (Horizon/vanilla): the added shape is
//! `joinUnoptimized(oldCollision, newCollision, ONLY_SECOND)`
//! moved to the block position; each selected entity's current
//! box is raised by one block, collided downward (`Axis.Y`,
//! amount `-1.0`) against the added shape, and teleported
//! relative by `1.0 + dy`. The new state is returned unchanged
//! so callers write `setBlock(pushEntitiesUp(old, new, ..))`
//! exactly as vanilla does.
//!
//! Bedrock harmonization: the production caller
//! (`src/server.rs` `push_entities_up_at`, reached from
//! `BlockEffect::PushEntitiesUp`) supplies old/new collision
//! shapes from its `bedrock_collision_shape` wrapper over the
//! Bedrock collision table
//! (`player::block_collision_boxes_with_props`) through
//! [`push_entities_up_shapes`], and its entity query/teleport
//! runs over live nonspectator Bedrock entities of every kind
//! (players, mobs, dropped items, projectiles, XP orbs), as
//! vanilla's `NO_SPECTATORS` query does, except riding
//! players, whose vehicle is pushed instead. The
//! registry-state form [`push_entities_up`] is called only by
//! `block_landing`'s registry `fall_on`, which has no
//! production caller yet; the live push path is the shapes
//! form above.
use crate::{entity_obstruction::EntityIdentity, registry::BlockStateId};
use horizon_core::{
    geometry::{Aabb, Axis, ShapeError, ShapeOp, Vec3, VoxelShape},
    position::BlockPos,
};

/// Entity side of `pushEntitiesUp`: selection, current bounds,
/// and the relative teleport, in vanilla order.
pub trait PushEntityWorld {
    type Error;
    /// Return the native-selected nonspectator entities in query
    /// order. Selection excludes no entity and uses the added
    /// shape's bounds, not exact overlap.
    fn entities(&mut self, bounds: Aabb) -> Result<Vec<EntityIdentity>, Self::Error>;
    /// Read each current box just before its teleport: an earlier
    /// teleport can change later entities. Handles must remain
    /// valid throughout this call.
    fn entity_bounds(&self, entity: EntityIdentity) -> Aabb;
    fn teleport_relative(
        &mut self,
        entity: EntityIdentity,
        movement: Vec3,
    ) -> Result<(), Self::Error>;
}

pub trait BlockPushWorld: PushEntityWorld {
    /// Native no-context block collision query, first old state,
    /// then new state.
    fn collision_shape(
        &mut self,
        state: BlockStateId,
        position: BlockPos,
    ) -> Result<VoxelShape, Self::Error>;
}

#[derive(Debug)]
pub enum BlockPushError<E> {
    World(E),
    Shape(ShapeError),
}
impl<E: std::fmt::Display> std::fmt::Display for BlockPushError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Shape(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BlockPushError<E> {}

/// Fast hasher for the crowd dedup set in
/// [`push_entities_up_shapes`]. Entity identities are
/// server-assigned `u64`s, not attacker-chosen keys, and the
/// set is transient with unobserved iteration order, so the
/// default SipHash only taxes exactly the crowded case the
/// set exists for. This FxHash-style rotate-xor-multiply is
/// a bijection on a single `u64` write (xor with a constant,
/// then multiply by an odd constant), so distinct
/// identities never share a full hash.
#[derive(Default)]
struct IdentityHasher(u64);
impl std::hash::Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }
    fn write_u64(&mut self, value: u64) {
        const SEED: u64 = 0x517c_c1b7_2722_0a95;
        self.0 =
            (self.0.rotate_left(5) ^ value).wrapping_mul(SEED);
    }
}
impl std::hash::BuildHasher for IdentityHasher {
    type Hasher = Self;
    fn build_hasher(&self) -> Self {
        Self::default()
    }
}

/// `Block.pushEntitiesUp` over already-resolved collision
/// shapes (block-local, as `getCollisionShape` returns them).
/// An empty added shape selects and teleports nobody.
pub fn push_entities_up_shapes<W: PushEntityWorld>(
    world: &mut W,
    old_shape: VoxelShape,
    new_shape: VoxelShape,
    position: BlockPos,
) -> Result<(), BlockPushError<W::Error>> {
    // Corrupt collision geometry at the Bedrock boundary
    // never selects anybody: a shape with a non-finite bound
    // (an infinite table box passes `VoxelShape::from_box`,
    // which only rejects NaN) would make the added bounds
    // span the whole dimension, so the entity query and the
    // XZ collide would lift entities arbitrarily far from
    // the block. Fail closed with no query, as for corrupt
    // entity bounds below; the caller's block write still
    // proceeds, as vanilla's `setBlock` does. Checked before
    // the join so infinite coordinates never reach it.
    let finite_bounds = |bounds: Option<Aabb>| {
        bounds.is_none_or(|bounds| {
            Axis::ALL.into_iter().all(|axis| {
                bounds.min(axis).is_finite()
                    && bounds.max(axis).is_finite()
            })
        })
    };
    let old_bounds = old_shape.bounds();
    let new_bounds = new_shape.bounds();
    if !finite_bounds(old_bounds) || !finite_bounds(new_bounds) {
        return Ok(());
    }
    // The added shape is a subset of the new shape
    // (`ONLY_SECOND`), so a new shape with no bounds adds
    // no occupied space and selects nobody. Return before
    // the join instead of paying its voxel discretization
    // (and the move) to rediscover an empty result on
    // every replacement by a non-colliding block.
    if new_bounds.is_none() {
        return Ok(());
    }
    let added = old_shape
        .join_unoptimized(&new_shape, ShapeOp::ONLY_SECOND)
        .map_err(BlockPushError::Shape)?
        .moved(Vec3::new(
            f64::from(position.x),
            f64::from(position.y),
            f64::from(position.z),
        ));
    // Finite shapes can still overflow to a non-finite
    // bound when moved to an extreme block position; the
    // same fail-closed rule applies to the added bounds.
    if let Some(added_bounds) = added.bounds().filter(|bounds| {
        Axis::ALL.into_iter().all(|axis| {
            bounds.min(axis).is_finite()
                && bounds.max(axis).is_finite()
        })
    }) {
        let entities = world
            .entities(added_bounds)
            .map_err(BlockPushError::World)?;
        // Vanilla's entity query is a set: one entity appears
        // once. A Bedrock snapshot that lists a handle twice
        // must not lift it twice (a caller that defers applying
        // teleports still reports the pre-lift bounds on the
        // second pass, so the same lift would queue again), so
        // duplicate identities are dropped in query order.
        // Corrupt entity bounds at the Bedrock boundary never
        // reach the teleport either: a NaN/infinite box
        // collides to a finite-looking zero lift, so the
        // bounds themselves are checked, not only the result,
        // whose non-finite case is likewise dropped rather
        // than poisoning the entity position. An inverted box
        // (`min > max` on some axis) is corrupt the same way
        // yet slips past both checks below when both corners
        // lie inside the added bounds: it is finite, strict
        // `intersects` only compares each corner against the
        // opposite added bound, and the collide then lifts
        // it like a standing entity. Only inversion is
        // rejected, not `min == max`, so a zero-size vanilla
        // box is not turned away by this guard.
        // A zero lift is dropped too: selection is by the
        // added shape's bounds, so an entity in a gap of
        // the added geometry (between fence arms, beside a
        // stair tread) is selected yet collides to no lift,
        // and the Bedrock
        // teleport is not vanilla's `move(0)` — the live
        // caller treats `dy == 0.0` as a no-op, so emitting
        // it only risks spurious sync side effects in other
        // `PushEntityWorld` impls.
        // Selection is also re-checked here against the added
        // shape's bounds with vanilla's strict `AABB.intersects`:
        // a Bedrock broadphase query may hand back extras that
        // never intersected those bounds (an item embedded below
        // the added slab, or one whose top merely touches the
        // slab's underside), and the collide below would still
        // lift such an entity onto the new top even though
        // vanilla's `getEntities` never selected it.
        // Hash set, not a scanned Vec: a mob farm / item pile
        // can put thousands of entities in one block's added
        // bounds, and a linear `contains` per entity makes
        // the dedup quadratic in exactly that crowded case.
        // The common push must not allocate for that, though:
        // snow growth and sculk spread fire this per block
        // change, usually with one standing player or none,
        // so at most SMALL_DEDUP identities are scanned in a
        // stack array and only a crowd pays for the set.
        // Promotion is by distinct count, not query length:
        // a duplicate-heavy snapshot (the same few handles
        // listed hundreds of times) never allocates, where
        // keying the set off `entities.len()` paid a
        // full-length-capacity hash set for it. The set is
        // built only when the (SMALL_DEDUP + 1)-th distinct
        // identity arrives. Its pre-sized capacity is the
        // distinct count already seen plus the entries still
        // to come, an upper bound on the final distinct
        // count, capped at CROWD_PRESIZE: the entries still
        // to come may be almost all duplicates of the few
        // identities already seen, and pre-sizing for them
        // zeroes a hash table proportional to the duplicate
        // count for a set that stays tiny. A genuine crowd
        // past the cap grows the set amortized instead.
        const SMALL_DEDUP: usize = 16;
        const CROWD_PRESIZE: usize = 8192;
        let entities_len = entities.len();
        let mut seen_small = [0u64; SMALL_DEDUP];
        let mut seen_small_len = 0usize;
        let mut seen_crowd: Option<
            std::collections::HashSet<u64, IdentityHasher>,
        > = None;
        for (index, entity) in entities.into_iter().enumerate() {
            let mut promote = false;
            let duplicate = if let Some(seen) = &mut seen_crowd {
                !seen.insert(entity.0)
            } else if seen_small[..seen_small_len]
                .contains(&entity.0)
            {
                true
            } else if seen_small_len < SMALL_DEDUP {
                seen_small[seen_small_len] = entity.0;
                seen_small_len += 1;
                false
            } else {
                promote = true;
                false
            };
            if promote {
                let mut seen =
                    std::collections::HashSet::with_capacity_and_hasher(
                        (seen_small_len + (entities_len - index))
                            .min(CROWD_PRESIZE),
                        IdentityHasher::default(),
                    );
                seen.extend(&seen_small[..seen_small_len]);
                seen.insert(entity.0);
                seen_crowd = Some(seen);
            }
            if duplicate {
                continue;
            }
            let entity_box = world.entity_bounds(entity);
            if !Axis::ALL.into_iter().all(|axis| {
                entity_box.min(axis).is_finite()
                    && entity_box.max(axis).is_finite()
                    && entity_box.min(axis)
                        <= entity_box.max(axis)
            }) {
                continue;
            }
            if !entity_box.intersects(added_bounds) {
                continue;
            }
            let raised =
                entity_box.move_by(Vec3::new(0.0, 1.0, 0.0));
            let dy = added.collide(Axis::Y, raised, -1.0);
            let movement_y = 1.0 + dy;
            if !movement_y.is_finite() || movement_y == 0.0 {
                continue;
            }
            world
                .teleport_relative(entity, Vec3::new(0.0, movement_y, 0.0))
                .map_err(BlockPushError::World)?;
        }
    }
    Ok(())
}

/// `Block.pushEntitiesUp(oldState, newState, level, pos)`:
/// resolve both collision shapes (old first), push, and return
/// `new` for the caller's block write.
pub fn push_entities_up<W: BlockPushWorld>(
    world: &mut W,
    old: BlockStateId,
    new: BlockStateId,
    position: BlockPos,
) -> Result<BlockStateId, BlockPushError<W::Error>> {
    let old_shape = world
        .collision_shape(old, position)
        .map_err(BlockPushError::World)?;
    let new_shape = world
        .collision_shape(new, position)
        .map_err(BlockPushError::World)?;
    push_entities_up_shapes(world, old_shape, new_shape, position)?;
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    struct Mock {
        // (identity, bounds, spectator)
        entities: Vec<(u64, Aabb, bool)>,
        teleports: Vec<(u64, Vec3)>,
        queries: Vec<Aabb>,
    }
    impl PushEntityWorld for Mock {
        type Error = Infallible;
        fn entities(
            &mut self,
            bounds: Aabb,
        ) -> Result<Vec<EntityIdentity>, Infallible> {
            self.queries.push(bounds);
            Ok(self
                .entities
                .iter()
                .filter(|(_, b, spectator)| {
                    !spectator && b.intersects(bounds)
                })
                .map(|(id, _, _)| EntityIdentity(*id))
                .collect())
        }
        fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
            self.entities
                .iter()
                .find(|(id, _, _)| *id == entity.0)
                .unwrap()
                .1
        }
        fn teleport_relative(
            &mut self,
            entity: EntityIdentity,
            movement: Vec3,
        ) -> Result<(), Infallible> {
            self.teleports.push((entity.0, movement));
            for (id, bounds, _) in &mut self.entities {
                if *id == entity.0 {
                    *bounds = bounds.move_by(movement);
                }
            }
            Ok(())
        }
    }

    fn box_shape(min_y: f64, max_y: f64) -> VoxelShape {
        VoxelShape::from_box(Aabb::new(
            Vec3::new(0.0, min_y, 0.0),
            Vec3::new(1.0, max_y, 1.0),
        ))
        .unwrap()
    }
    fn standing(id: u64, feet_y: f64, spectator: bool) -> (u64, Aabb, bool) {
        (
            id,
            Aabb::new(
                Vec3::new(10.2, feet_y, 20.2),
                Vec3::new(10.8, feet_y + 1.8, 20.8),
            ),
            spectator,
        )
    }

    #[test]
    fn farmland_to_dirt_lifts_standing_entity_one_sixteenth() {
        // Farmland collision tops at 15/16; dirt is a full cube.
        // The added slab is [15/16, 1], so a standing entity is
        // lifted exactly 1/16. Spectators are not selected.
        let pos = BlockPos::new(10, 64, 20);
        let mut world = Mock {
            entities: vec![
                standing(1, 64.9375, false),
                standing(2, 64.9375, true),
            ],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            pos,
        )
        .unwrap();
        assert_eq!(world.queries.len(), 1);
        assert_eq!(world.teleports.len(), 1);
        assert_eq!(world.teleports[0].0, 1);
        assert!((world.teleports[0].1.y - 0.0625).abs() < 1e-9);
        assert_eq!(world.teleports[0].1.x, 0.0);
        assert_eq!(world.teleports[0].1.z, 0.0);
    }

    #[test]
    fn snow_layer_growth_lifts_by_one_eighth() {
        // Two snow layers collide to 1/8, three to 2/8 (vanilla
        // snow collision is (layers - 1) / 8).
        let pos = BlockPos::new(10, 64, 20);
        let mut world = Mock {
            entities: vec![standing(1, 64.125, false)],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.125),
            box_shape(0.0, 0.25),
            pos,
        )
        .unwrap();
        assert_eq!(world.teleports.len(), 1);
        assert!((world.teleports[0].1.y - 0.125).abs() < 1e-9);
    }

    #[test]
    fn no_added_space_selects_nobody() {
        // Mud -> clay (dripstone): both shapes are equal in the
        // added direction, so vanilla never queries entities.
        let pos = BlockPos::new(10, 64, 20);
        let mut world = Mock {
            entities: vec![standing(1, 64.875, false)],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.875),
            box_shape(0.0, 0.875),
            pos,
        )
        .unwrap();
        assert!(world.queries.is_empty());
        assert!(world.teleports.is_empty());
    }

    #[test]
    fn empty_new_shape_selects_nobody() {
        // Replacement by a non-colliding block: the added
        // shape (`ONLY_SECOND`) is empty whatever the old
        // shape was, so nobody is queried or teleported,
        // even an entity standing in the old full block's
        // space. The same entity still lifts when the new
        // shape does add space (farmland -> dirt), so the
        // early return is keyed on the new shape alone.
        let pos = BlockPos::new(10, 64, 20);
        for old in [VoxelShape::block(), VoxelShape::empty()] {
            let mut world = Mock {
                entities: vec![standing(1, 64.0, false)],
                teleports: Vec::new(),
                queries: Vec::new(),
            };
            push_entities_up_shapes(
                &mut world,
                old,
                VoxelShape::empty(),
                pos,
            )
            .unwrap();
            assert!(world.queries.is_empty());
            assert!(world.teleports.is_empty());
        }
        let mut world = Mock {
            entities: vec![standing(1, 64.9375, false)],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            pos,
        )
        .unwrap();
        assert_eq!(world.teleports.len(), 1);
        assert!((world.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn registry_form_queries_old_then_new_and_returns_new() {
        // `setBlock(pushEntitiesUp(old, new, ..))`: both
        // collision shapes resolve old-first and the returned
        // state is `new` unchanged (farmland trample path in
        // `block_landing` writes exactly this value).
        struct StateMock {
            inner: Mock,
            queried: Vec<u32>,
        }
        impl PushEntityWorld for StateMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                self.inner.entities(bounds)
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                self.inner.entity_bounds(entity)
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleport_relative(entity, movement)
            }
        }
        impl BlockPushWorld for StateMock {
            fn collision_shape(
                &mut self,
                state: BlockStateId,
                _position: BlockPos,
            ) -> Result<VoxelShape, Infallible> {
                self.queried.push(state.0);
                Ok(if state.0 == 7 {
                    box_shape(0.0, 0.9375)
                } else {
                    VoxelShape::block()
                })
            }
        }
        let mut world = StateMock {
            inner: Mock {
                entities: vec![standing(1, 64.9375, false)],
                teleports: Vec::new(),
                queries: Vec::new(),
            },
            queried: Vec::new(),
        };
        let next = push_entities_up(
            &mut world,
            BlockStateId(7),
            BlockStateId(9),
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        assert_eq!(next, BlockStateId(9));
        assert_eq!(world.queried, vec![7, 9]);
        assert_eq!(world.inner.teleports.len(), 1);
        assert!((world.inner.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn duplicate_identity_is_lifted_once() {
        // Vanilla's query returns each entity once; a snapshot
        // listing the same handle twice (with teleports applied
        // deferred, so bounds never move) queues one lift.
        struct DupMock {
            inner: Mock,
        }
        impl PushEntityWorld for DupMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                let mut found = self.inner.entities(bounds)?;
                found.extend(found.clone());
                Ok(found)
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                self.inner.entity_bounds(entity)
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                // Deferred: record only, bounds stay put.
                self.inner.teleports.push((entity.0, movement));
                Ok(())
            }
        }
        let mut world = DupMock {
            inner: Mock {
                entities: vec![standing(1, 64.9375, false)],
                teleports: Vec::new(),
                queries: Vec::new(),
            },
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        assert_eq!(world.inner.teleports.len(), 1);
        assert!((world.inner.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn crowded_duplicated_query_lifts_each_once_in_order() {
        // Thousands of entities in one block's added bounds
        // (mob farm / item pile), each listed twice with
        // deferred teleports: every identity lifts exactly
        // once, in first-seen query order. Guards the
        // hash-set dedup against dropping or reordering
        // identities at crowd scale.
        struct DupMock {
            inner: Mock,
        }
        impl PushEntityWorld for DupMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                let mut found = self.inner.entities(bounds)?;
                found.extend(found.clone());
                Ok(found)
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                self.inner.entity_bounds(entity)
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleports.push((entity.0, movement));
                Ok(())
            }
        }
        let mut world = DupMock {
            inner: Mock {
                entities: (0..2000)
                    .map(|id| standing(id, 64.9375, false))
                    .collect(),
                teleports: Vec::new(),
                queries: Vec::new(),
            },
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        let lifted: Vec<u64> =
            world.inner.teleports.iter().map(|(id, _)| *id).collect();
        assert_eq!(lifted, (0..2000).collect::<Vec<u64>>());
        assert!(world
            .inner
            .teleports
            .iter()
            .all(|(_, m)| (m.y - 0.0625).abs() < 1e-9));
    }

    #[test]
    fn dedup_boundary_lifts_each_once() {
        // Both dedup paths at their boundary (the switch is
        // on the distinct count, duplicates excluded): 16
        // distinct and 8 duplicated stay on the stack path,
        // 17 distinct promote to the hash set mid-query and
        // 9 duplicated stay on the stack path despite a
        // query longer than the stack capacity; each
        // identity lifts once, in query order.
        struct DupMock {
            inner: Mock,
            duplicate: bool,
        }
        impl PushEntityWorld for DupMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                let mut found = self.inner.entities(bounds)?;
                if self.duplicate {
                    found.extend(found.clone());
                }
                Ok(found)
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                self.inner.entity_bounds(entity)
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleports.push((entity.0, movement));
                Ok(())
            }
        }
        for (count, duplicate) in
            [(16u64, false), (8, true), (17, false), (9, true)]
        {
            let mut world = DupMock {
                duplicate,
                inner: Mock {
                    entities: (0..count)
                        .map(|id| standing(id, 64.9375, false))
                        .collect(),
                    teleports: Vec::new(),
                    queries: Vec::new(),
                },
            };
            push_entities_up_shapes(
                &mut world,
                box_shape(0.0, 0.9375),
                VoxelShape::block(),
                BlockPos::new(10, 64, 20),
            )
            .unwrap();
            let lifted: Vec<u64> = world
                .inner
                .teleports
                .iter()
                .map(|(id, _)| *id)
                .collect();
            assert_eq!(lifted, (0..count).collect::<Vec<u64>>());
        }
    }

    #[test]
    fn duplicate_heavy_query_lifts_each_once_across_promotion() {
        // Promotion to the hash set is by distinct count:
        // a query listing a few handles hundreds of times
        // stays on the stack path, and the set is built
        // only when the 17th distinct identity arrives,
        // mid-query. Identities seen before promotion must
        // still dedup after it, and each lifts exactly
        // once, in first-seen order, with deferred
        // teleports (bounds never move).
        struct RepeatMock {
            inner: Mock,
            repeats: usize,
        }
        impl PushEntityWorld for RepeatMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                let found = self.inner.entities(bounds)?;
                let mut repeated = Vec::new();
                for _ in 0..self.repeats {
                    repeated.extend(found.iter().copied());
                }
                Ok(repeated)
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                self.inner.entity_bounds(entity)
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleports.push((entity.0, movement));
                Ok(())
            }
        }
        // 3 distinct x 200 repeats: never promotes.
        // 20 distinct x 50 repeats: promotes on the 17th
        // distinct identity, then keeps deduping the
        // pre-promotion identities in later repeats.
        for (count, repeats) in [(3u64, 200usize), (20, 50)] {
            let mut world = RepeatMock {
                repeats,
                inner: Mock {
                    entities: (0..count)
                        .map(|id| standing(id, 64.9375, false))
                        .collect(),
                    teleports: Vec::new(),
                    queries: Vec::new(),
                },
            };
            push_entities_up_shapes(
                &mut world,
                box_shape(0.0, 0.9375),
                VoxelShape::block(),
                BlockPos::new(10, 64, 20),
            )
            .unwrap();
            let lifted: Vec<u64> = world
                .inner
                .teleports
                .iter()
                .map(|(id, _)| *id)
                .collect();
            assert_eq!(lifted, (0..count).collect::<Vec<u64>>());
            assert!(world
                .inner
                .teleports
                .iter()
                .all(|(_, m)| (m.y - 0.0625).abs() < 1e-9));
        }
    }

    #[test]
    fn crowd_past_presize_cap_and_duplicate_flood_lift_each_once() {
        // The crowd set is pre-sized only up to a cap, so a
        // genuine crowd larger than the cap must keep
        // deduping while the set grows, and a duplicate
        // flood after promotion (few distinct identities,
        // entries still to come almost all duplicates) must
        // still lift each identity exactly once. Bounds are
        // a constant standing box and teleports are deferred,
        // so neither scenario pays a per-entity search.
        struct QueryMock {
            query: Vec<u64>,
            teleports: Vec<(u64, Vec3)>,
        }
        impl PushEntityWorld for QueryMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                _bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                Ok(self
                    .query
                    .iter()
                    .map(|id| EntityIdentity(*id))
                    .collect())
            }
            fn entity_bounds(&self, _entity: EntityIdentity) -> Aabb {
                standing(0, 64.9375, false).1
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.teleports.push((entity.0, movement));
                Ok(())
            }
        }
        // 20_000 distinct, each listed twice: past any
        // reasonable pre-size cap, so the set grows.
        let mut query: Vec<u64> = (0..20_000).collect();
        query.extend(0..20_000);
        // 17 distinct (just past promotion), then a flood
        // of duplicates of identities seen before and after
        // promotion.
        let mut flood: Vec<u64> = (0..17).collect();
        flood.extend(std::iter::repeat_n(0, 50_000));
        flood.extend(std::iter::repeat_n(16, 50_000));
        for (query, count) in [(query, 20_000u64), (flood, 17)] {
            let mut world = QueryMock {
                query,
                teleports: Vec::new(),
            };
            push_entities_up_shapes(
                &mut world,
                box_shape(0.0, 0.9375),
                VoxelShape::block(),
                BlockPos::new(10, 64, 20),
            )
            .unwrap();
            let lifted: Vec<u64> =
                world.teleports.iter().map(|(id, _)| *id).collect();
            assert_eq!(lifted, (0..count).collect::<Vec<u64>>());
            assert!(world
                .teleports
                .iter()
                .all(|(_, m)| (m.y - 0.0625).abs() < 1e-9));
        }
    }

    #[test]
    fn corrupt_entity_bounds_never_reach_teleport() {
        // A NaN/infinite box (corrupt snapshot at the Bedrock
        // boundary) collides to a finite zero lift; it must be
        // skipped outright, not teleported by zero, while a
        // healthy entity in the same query still lifts.
        struct CorruptMock {
            inner: Mock,
        }
        impl PushEntityWorld for CorruptMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                _bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                Ok(vec![
                    EntityIdentity(1),
                    EntityIdentity(2),
                    EntityIdentity(3),
                ])
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                match entity.0 {
                    1 => Aabb::new(
                        Vec3::new(f64::NAN, 64.9375, 20.2),
                        Vec3::new(10.8, 66.7375, 20.8),
                    ),
                    2 => Aabb::new(
                        Vec3::new(10.2, f64::NEG_INFINITY, 20.2),
                        Vec3::new(10.8, 66.7375, 20.8),
                    ),
                    _ => self.inner.entity_bounds(entity),
                }
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleport_relative(entity, movement)
            }
        }
        let mut world = CorruptMock {
            inner: Mock {
                entities: vec![standing(3, 64.9375, false)],
                teleports: Vec::new(),
                queries: Vec::new(),
            },
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        assert_eq!(world.inner.teleports.len(), 1);
        assert_eq!(world.inner.teleports[0].0, 3);
        assert!((world.inner.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn inverted_entity_bounds_never_reach_teleport() {
        // An inverted box (`min > max`) with both corners
        // inside the farmland->dirt slab's bounds is finite
        // and passes strict `intersects` (each corner is
        // only compared against the opposite added bound),
        // so without the inversion guard the collide lifts
        // it like a standing entity on any inverted axis.
        // All three must be skipped while a healthy entity
        // in the same query still lifts 1/16.
        struct InvertedMock {
            inner: Mock,
        }
        impl PushEntityWorld for InvertedMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                _bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                Ok(vec![
                    EntityIdentity(1),
                    EntityIdentity(2),
                    EntityIdentity(3),
                    EntityIdentity(4),
                ])
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                match entity.0 {
                    // Inverted X, otherwise standing.
                    1 => Aabb::new(
                        Vec3::new(10.8, 64.9375, 20.2),
                        Vec3::new(10.2, 66.7375, 20.8),
                    ),
                    // Inverted Z, otherwise standing.
                    2 => Aabb::new(
                        Vec3::new(10.2, 64.9375, 20.8),
                        Vec3::new(10.8, 66.7375, 20.2),
                    ),
                    // Inverted Y, both corners in the slab.
                    3 => Aabb::new(
                        Vec3::new(10.2, 64.99, 20.2),
                        Vec3::new(10.8, 64.95, 20.8),
                    ),
                    _ => self.inner.entity_bounds(entity),
                }
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleport_relative(entity, movement)
            }
        }
        let mut world = InvertedMock {
            inner: Mock {
                entities: vec![standing(4, 64.9375, false)],
                teleports: Vec::new(),
                queries: Vec::new(),
            },
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        assert_eq!(world.inner.teleports.len(), 1);
        assert_eq!(world.inner.teleports[0].0, 4);
        assert!((world.inner.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn entity_in_added_shape_gap_gets_no_zero_teleport() {
        // Selection is by the added shape's bounds: an entity
        // between two added pillars intersects the bounds yet
        // collides to a zero lift. It must not be teleported
        // by zero, while an entity overlapping a pillar still
        // lifts onto its top.
        let pillar = |min_x: f64, max_x: f64| {
            VoxelShape::from_box(Aabb::new(
                Vec3::new(min_x, 0.0, 0.0),
                Vec3::new(max_x, 1.0, 1.0),
            ))
            .unwrap()
        };
        let new_shape = pillar(0.0, 0.25)
            .join(&pillar(0.75, 1.0), ShapeOp::OR)
            .unwrap();
        let at = |id: u64, min_x: f64, max_x: f64| {
            (
                id,
                Aabb::new(
                    Vec3::new(min_x, 64.5, 20.2),
                    Vec3::new(max_x, 66.3, 20.8),
                ),
                false,
            )
        };
        let mut world = Mock {
            entities: vec![at(1, 10.4, 10.6), at(2, 10.05, 10.2)],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            VoxelShape::empty(),
            new_shape,
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        assert_eq!(world.queries.len(), 1);
        assert_eq!(world.teleports.len(), 1);
        assert_eq!(world.teleports[0].0, 2);
        assert!((world.teleports[0].1.y - 0.5).abs() < 1e-9);
    }

    #[test]
    fn entity_outside_added_bounds_is_not_teleported() {
        let pos = BlockPos::new(10, 64, 20);
        let mut far = standing(1, 64.9375, false);
        far.1 = far.1.move_by(Vec3::new(5.0, 0.0, 0.0));
        let mut world = Mock {
            entities: vec![far],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            pos,
        )
        .unwrap();
        assert_eq!(world.queries.len(), 1);
        assert!(world.teleports.is_empty());
    }

    #[test]
    fn unselected_entities_below_added_slab_are_not_lifted() {
        // Vanilla selects by strict intersection with the added
        // shape's bounds. A broadphase query that also returns
        // an item embedded below the farmland->dirt slab
        // [15/16, 1] and an item whose top merely touches the
        // slab's underside must not lift either onto the dirt
        // (the raw collide would lift both), while a standing
        // entity intersecting the slab still lifts 1/16.
        struct BroadMock {
            inner: Mock,
        }
        impl PushEntityWorld for BroadMock {
            type Error = Infallible;
            fn entities(
                &mut self,
                _bounds: Aabb,
            ) -> Result<Vec<EntityIdentity>, Infallible> {
                Ok(vec![
                    EntityIdentity(1),
                    EntityIdentity(2),
                    EntityIdentity(3),
                ])
            }
            fn entity_bounds(&self, entity: EntityIdentity) -> Aabb {
                self.inner.entity_bounds(entity)
            }
            fn teleport_relative(
                &mut self,
                entity: EntityIdentity,
                movement: Vec3,
            ) -> Result<(), Infallible> {
                self.inner.teleport_relative(entity, movement)
            }
        }
        let item = |id: u64, feet_y: f64| {
            (
                id,
                Aabb::new(
                    Vec3::new(10.375, feet_y, 20.375),
                    Vec3::new(10.625, feet_y + 0.25, 20.625),
                ),
                false,
            )
        };
        let mut world = BroadMock {
            inner: Mock {
                entities: vec![
                    item(1, 64.5),
                    item(2, 64.6875),
                    standing(3, 64.9375, false),
                ],
                teleports: Vec::new(),
                queries: Vec::new(),
            },
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            BlockPos::new(10, 64, 20),
        )
        .unwrap();
        assert_eq!(world.inner.teleports.len(), 1);
        assert_eq!(world.inner.teleports[0].0, 3);
        assert!((world.inner.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn non_finite_collision_shape_selects_nobody() {
        // An infinite table box passes `from_box` (only NaN
        // is rejected): without the guard, its added bounds
        // would span the dimension and the XZ collide would
        // lift even an entity far from the block. Either
        // side corrupt fails closed with no query at all,
        // while the same finite slab still lifts 1/16.
        let pos = BlockPos::new(10, 64, 20);
        let infinite = || {
            VoxelShape::from_box(Aabb::new(
                Vec3::new(0.0, 0.9375, 0.0),
                Vec3::new(f64::INFINITY, 1.0, 1.0),
            ))
            .unwrap()
        };
        for (old, new) in [
            (box_shape(0.0, 0.9375), infinite()),
            (infinite(), VoxelShape::block()),
        ] {
            let mut world = Mock {
                entities: vec![standing(1, 64.9375, false)],
                teleports: Vec::new(),
                queries: Vec::new(),
            };
            push_entities_up_shapes(&mut world, old, new, pos)
                .unwrap();
            assert!(world.queries.is_empty());
            assert!(world.teleports.is_empty());
        }
        let mut world = Mock {
            entities: vec![standing(1, 64.9375, false)],
            teleports: Vec::new(),
            queries: Vec::new(),
        };
        push_entities_up_shapes(
            &mut world,
            box_shape(0.0, 0.9375),
            VoxelShape::block(),
            pos,
        )
        .unwrap();
        assert_eq!(world.teleports.len(), 1);
        assert!((world.teleports[0].1.y - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn identity_hasher_is_deterministic_and_injective() {
        // The crowd dedup set relies on this hasher only for
        // speed: equal identities must hash equal (or a
        // duplicate would lift twice) and, as a bijection on
        // one `u64` write, distinct identities in a crowd
        // must not share a full hash.
        use std::hash::{BuildHasher, Hasher};
        let hash = |id: u64| {
            let mut hasher =
                IdentityHasher::default().build_hasher();
            hasher.write_u64(id);
            hasher.finish()
        };
        assert_eq!(hash(42), hash(42));
        let hashes: std::collections::HashSet<u64> =
            (0..2000).map(hash).collect();
        assert_eq!(hashes.len(), 2000);
    }
}

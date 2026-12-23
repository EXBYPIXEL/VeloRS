//! Bounded recursive chorus generation with native connection-state refreshes.
//!
//! Provenance: copied from Horizon (`ChorusPlantFeature`) first; the
//! recursive growth, branch reach, random-draw order and connection
//! refresh below are that copy. Bedrock harmonization is only at the
//! boundaries named here, because Horizon is Java-shaped and Bedrock
//! 1.21.50 stores one `chorus_plant` / `chorus_flower` block whose
//! connections and flower age the client derives on placement.
//!
//! Live production path: `feature_graph` decodes
//! `minecraft:chorus_plant` into this feature and executes `place`;
//! the Bedrock End caller is `dimensions::end_decorate` ->
//! `chorus_tree` -> `features::horizon_chorus_cells_in`, which binds
//! `minecraft:supports_chorus_plant` (end stone) in its palette and
//! collapses the 64 connection states / flower age to the single
//! Bedrock blocks when stamping. Attempt count, highlands gate and
//! stamp re-checks stay that caller's; nothing here invents them.
use super::{DecodeError, block_feature::FeatureBlockBindings, feature::FeatureWorld};
use crate::registry::BlockStateId;
use horizon_core::random::{InvalidBound, RandomSource};
use std::{collections::BTreeSet, sync::Arc};
const HORIZONTAL: [[i32; 3]; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
const NEIGHBORS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [1, 0, 0],
    [0, 0, 1],
    [-1, 0, 0],
];
/// Single owner of the connection order: bit `i` of a plant-state
/// mask, `NEIGHBORS[i]`, and the state property `CONNECTIONS[i]`
/// are the same direction. State construction and `connect` both
/// go through this table so the three can never drift apart.
const CONNECTIONS: [&str; 6] = ["down", "up", "north", "east", "south", "west"];
/// Horizon's `ChorusPlantBlock.getStateWithConnections` as a mask:
/// a neighbour joins when it is chorus plant/flower, and the block
/// below additionally joins when it is in
/// `minecraft:supports_chorus_plant`. Support on any other side
/// never connects.
fn connection_mask(connectors: [bool; 6], below_support: bool) -> usize {
    let mut mask = 0;
    for (i, joins) in connectors.into_iter().enumerate() {
        if joins || (i == 0 && below_support) {
            mask |= 1 << i;
        }
    }
    mask
}
/// Mask of a stem cell after the cell above it becomes chorus:
/// only the `up` bit (index 1 in `CONNECTIONS`/`NEIGHBORS`) can
/// have changed since that cell was last connected, because the
/// placement above it is the sole intervening write. Every other
/// neighbour, and the down-support, is exactly as already masked.
fn mask_with_up(mask: usize) -> usize {
    mask | (1 << 1)
}
/// Checked neighbour step. The Horizon copy's wrapping offset
/// aliased a cell past an i32 edge onto the opposite side of
/// the world: a root at `y = i32::MIN` read its support from
/// `y = i32::MAX`, and a stem/branch step past an edge queried
/// and stamped the wrapped cell. Bedrock harmonization fails
/// closed instead -- an out-of-range neighbour is absent
/// (never empty, never a connector/support, never stamped),
/// matching the caller-side origin guard in `features.rs`.
fn offset(p: [i32; 3], d: [i32; 3]) -> Option<[i32; 3]> {
    Some([
        p[0].checked_add(d[0])?,
        p[1].checked_add(d[1])?,
        p[2].checked_add(d[2])?,
    ])
}
#[derive(Clone, Debug)]
pub struct ChorusPlantFeature {
    air: [BlockStateId; 3],
    support: Arc<BTreeSet<BlockStateId>>,
    connectors: BTreeSet<BlockStateId>,
    plant: [BlockStateId; 64],
    flower: BlockStateId,
}
#[derive(Debug)]
pub enum ChorusPlantError<E> {
    World(E),
    Random(InvalidBound),
}
impl<E: std::fmt::Display> std::fmt::Display for ChorusPlantError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ChorusPlantError<E> {}
impl ChorusPlantFeature {
    pub fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let registry = bindings.registry();
        let get = |name| {
            registry
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown chorus block {name}")))
        };
        let default = get("minecraft:chorus_plant")?;
        let mut plant = [default; 64];
        for (mask, id) in plant.iter_mut().enumerate() {
            let mut state = registry.state(default).unwrap().clone();
            for (i, name) in CONNECTIONS.into_iter().enumerate() {
                state
                    .properties
                    .insert(name.into(), (mask & (1 << i) != 0).to_string());
            }
            *id = registry
                .id(&state)
                .ok_or(DecodeError::Field("chorus connections"))?;
        }
        let mut flower = registry
            .state(get("minecraft:chorus_flower")?)
            .unwrap()
            .clone();
        flower.properties.insert("age".into(), "5".into());
        let flower = registry
            .id(&flower)
            .ok_or(DecodeError::Field("chorus flower age"))?;
        let mut connectors = BTreeSet::new();
        for name in ["minecraft:chorus_plant", "minecraft:chorus_flower"] {
            connectors.extend(
                bindings
                    .blocks
                    .get(name)
                    .ok_or(DecodeError::Field("chorus identity"))?
                    .iter()
                    .copied(),
            );
        }
        // Fail closed: an unbound or empty support tag used to
        // decode fine and then place nothing forever, silently
        // erasing chorus from the End. Vanilla's tag is non-empty
        // (end stone); a missing/empty binding is a broken bundle
        // or palette, so surface it at decode like the unknown
        // block / missing identity errors above.
        let support = bindings
            .tags
            .get("minecraft:supports_chorus_plant")
            .filter(|states| !states.is_empty())
            .cloned()
            .ok_or(DecodeError::Field("chorus support tag"))?;
        Ok(Self {
            air: bindings.air,
            support,
            connectors,
            plant,
            flower,
        })
    }
    pub fn place<W: FeatureWorld>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, ChorusPlantError<W::Error>> {
        let Some(below) = offset(origin, [0, -1, 0]) else {
            return Ok(false);
        };
        if !self.empty(world, origin)?
            || !self.support.contains(
                &world.block(below).map_err(ChorusPlantError::World)?,
            )
        {
            return Ok(false);
        }
        let root_mask = self.connect(world, origin)?;
        self.grow(world, random, origin, origin, 0, root_mask)?;
        Ok(true)
    }
    fn empty<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<bool, ChorusPlantError<W::Error>> {
        Ok(self
            .air
            .contains(&world.block(p).map_err(ChorusPlantError::World)?))
    }
    fn neighbors_empty<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        except: Option<usize>,
    ) -> Result<bool, ChorusPlantError<W::Error>> {
        for (i, d) in HORIZONTAL.into_iter().enumerate() {
            if except == Some(i) {
                continue;
            }
            // Out of range counts as occupied: growth must not
            // treat the wrapped opposite edge as empty space.
            let Some(neighbour) = offset(p, d) else {
                return Ok(false);
            };
            if !self.empty(world, neighbour)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn connect<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<usize, ChorusPlantError<W::Error>> {
        let mut connectors = [false; 6];
        let mut below_support = false;
        for (i, d) in NEIGHBORS.into_iter().enumerate() {
            // An out-of-range neighbour neither joins nor
            // supports; never query its wrapped alias.
            let Some(neighbour) = offset(p, d) else {
                continue;
            };
            let state = world.block(neighbour).map_err(ChorusPlantError::World)?;
            connectors[i] = self.connectors.contains(&state);
            if i == 0 {
                below_support = self.support.contains(&state);
            }
        }
        let mask = connection_mask(connectors, below_support);
        world
            .set_block(p, self.plant[mask], 2)
            .map_err(ChorusPlantError::World)?;
        Ok(mask)
    }
    fn grow<W: FeatureWorld>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        p: [i32; 3],
        root: [i32; 3],
        depth: u8,
        base_mask: usize,
    ) -> Result<(), ChorusPlantError<W::Error>> {
        let height = random.next_int_bound(4).map_err(ChorusPlantError::Random)?
            + 1
            + if depth == 0 { 1 } else { 0 };
        // Mask of the cell below the next stem step, as last
        // connected (the base by the caller, then each step).
        let mut below_mask = base_mask;
        for step in 1..=height {
            let Some(above) = offset(p, [0, step, 0]) else {
                return Ok(());
            };
            if !self.neighbors_empty(world, above, None)? {
                return Ok(());
            }
            let above_mask = self.connect(world, above)?;
            // Refresh the cell below: placing `above` is the
            // only write since it was connected, so its mask
            // gains at most the `up` bit. Re-running `connect`
            // there re-queried all six neighbours (already read
            // when it was connected) on every stem step; the
            // write itself is kept, in the same order, so the
            // stamped sequence is unchanged. `above` is one
            // step over a valid cell, so below is in range.
            world
                .set_block(
                    offset(above, [0, -1, 0]).unwrap(),
                    self.plant[mask_with_up(below_mask)],
                    2,
                )
                .map_err(ChorusPlantError::World)?;
            below_mask = above_mask;
        }
        let mut branched = false;
        if depth < 4 {
            let attempts = random.next_int_bound(4).map_err(ChorusPlantError::Random)?
                + if depth == 0 { 1 } else { 0 };
            for _ in 0..attempts {
                let direction =
                    random.next_int_bound(4).map_err(ChorusPlantError::Random)? as usize;
                // The stem top is a placed, in-range cell;
                // only the sideways branch step can leave the
                // world, and then the attempt is skipped (the
                // direction draw is already spent, as in
                // Horizon) instead of wrapping to the far edge.
                let top = offset(p, [0, height, 0]).unwrap();
                let Some(branch) = offset(top, HORIZONTAL[direction]) else {
                    continue;
                };
                if branch[0].wrapping_sub(root[0]).wrapping_abs() >= 8
                    || branch[2].wrapping_sub(root[2]).wrapping_abs() >= 8
                {
                    continue;
                }
                let opposite = (direction + 2) % 4;
                let Some(branch_below) = offset(branch, [0, -1, 0]) else {
                    continue;
                };
                if self.empty(world, branch)?
                    && self.empty(world, branch_below)?
                    && self.neighbors_empty(world, branch, Some(opposite))?
                {
                    branched = true;
                    let branch_mask = self.connect(world, branch)?;
                    // Back toward the stem top: always in range.
                    let _ = self.connect(world, top)?;
                    self.grow(world, random, branch, root, depth + 1, branch_mask)?;
                }
            }
        }
        if !branched {
            // The flower replaces the stem top, which the loop
            // above already placed in range.
            let top = offset(p, [0, height, 0]).unwrap();
            world
                .set_block(top, self.flower, 2)
                .map_err(ChorusPlantError::World)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CONNECTIONS, ChorusPlantFeature, NEIGHBORS, connection_mask, mask_with_up, offset,
    };
    use super::super::feature::FeatureWorld;
    use crate::registry::BlockStateId;
    use horizon_core::random::LegacyRandom;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    #[test]
    fn connection_order_is_down_up_north_east_south_west() {
        assert_eq!(
            CONNECTIONS,
            ["down", "up", "north", "east", "south", "west"]
        );
        // Bit i must point the way its property name says, or a
        // stamped plant would connect toward the wrong neighbour.
        assert_eq!(NEIGHBORS[0], [0, -1, 0]);
        assert_eq!(NEIGHBORS[1], [0, 1, 0]);
        assert_eq!(NEIGHBORS[2], [0, 0, -1]);
        assert_eq!(NEIGHBORS[3], [1, 0, 0]);
        assert_eq!(NEIGHBORS[4], [0, 0, 1]);
        assert_eq!(NEIGHBORS[5], [-1, 0, 0]);
    }

    #[test]
    fn offset_never_wraps_past_an_i32_edge() {
        assert_eq!(offset([0, 64, 0], [0, -1, 0]), Some([0, 63, 0]));
        assert_eq!(offset([0, i32::MIN, 0], [0, -1, 0]), None);
        assert_eq!(offset([i32::MAX, 64, 0], [1, 0, 0]), None);
        assert_eq!(offset([0, 64, i32::MIN], [0, 0, -1]), None);
        assert_eq!(
            offset([i32::MAX, i32::MAX, i32::MAX], [-1, -1, -1]),
            Some([i32::MAX - 1, i32::MAX - 1, i32::MAX - 1])
        );
    }

    #[test]
    fn mask_with_up_sets_only_the_up_bit() {
        // Bit 1 is `up` in the single connection order; the stem
        // refresh relies on no other bit moving.
        assert_eq!(CONNECTIONS[1], "up");
        assert_eq!(NEIGHBORS[1], [0, 1, 0]);
        for mask in 0..64usize {
            assert_eq!(mask_with_up(mask), mask | 0b00_0010);
            assert_eq!(mask_with_up(mask) & !0b00_0010, mask & !0b00_0010);
            assert_eq!(mask_with_up(mask_with_up(mask)), mask_with_up(mask));
        }
    }

    #[test]
    fn stem_refresh_keeps_root_down_connection() {
        // Plant states are ids 10..74 (id - 10 = connection
        // mask), flower 99, support 3, air 0. The incremental
        // stem refresh must preserve the root mask handed over
        // from `place` (down toward support) while adding `up`;
        // a dropped/wrong base mask would erase the down bit.
        let plant: [BlockStateId; 64] =
            std::array::from_fn(|i| BlockStateId(10 + i as u32));
        let feature = ChorusPlantFeature {
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
            support: Arc::new(BTreeSet::from([BlockStateId(3)])),
            connectors: plant
                .iter()
                .copied()
                .chain([BlockStateId(99)])
                .collect(),
            plant,
            flower: BlockStateId(99),
        };
        #[derive(Default)]
        struct World {
            cells: BTreeMap<[i32; 3], BlockStateId>,
        }
        impl FeatureWorld for World {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                Ok(self
                    .cells
                    .get(&position)
                    .copied()
                    .unwrap_or(BlockStateId(0)))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.cells.insert(position, state);
                Ok(true)
            }
        }
        let mut world = World::default();
        world.cells.insert([0, 63, 0], BlockStateId(3));
        let mut random = LegacyRandom::new(42);
        assert!(feature.place(&mut world, &mut random, [0, 64, 0]).unwrap());
        let root = world.cells[&[0, 64, 0]];
        let root_mask = (root.0 - 10) as usize;
        assert_eq!(root_mask & 0b00_0011, 0b00_0011, "root mask {root_mask:#b}");
        // The first stem cell above the root connects back down.
        let stem = world.cells[&[0, 65, 0]];
        assert_eq!((stem.0 - 10) as usize & 0b00_0001, 0b00_0001);
    }

    #[test]
    fn mask_joins_connectors_and_only_down_support() {
        assert_eq!(connection_mask([false; 6], false), 0);
        assert_eq!(connection_mask([true; 6], false), 0b11_1111);
        // End stone below connects downward even though it is not
        // itself chorus; that is the root plant's only connection.
        assert_eq!(connection_mask([false; 6], true), 0b00_0001);
        // A vertical stem: plant below and above.
        assert_eq!(
            connection_mask([true, true, false, false, false, false], false),
            0b00_0011
        );
        // Support beside/above never adds a bit: below_support is
        // only ever the down neighbour, by construction in
        // `connect`, and the mask ignores it for other sides.
        assert_eq!(
            connection_mask([false, false, true, false, false, false], true),
            0b00_0101
        );
    }
}

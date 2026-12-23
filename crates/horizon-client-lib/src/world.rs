//! Shim for the Bedrock server: see PROVENANCE.md. //! Minimal level: resident chunks, the level random, air state and the
//! game/day clocks, with the upstream `horizon-client-render/src/world.rs`
//! surface gameplay reads (`new`, `block`, `set`, `loaded`). The full
//! upstream `World` (lighting, block entities, attachments, recorder) is
//! the Java client's level; the Bedrock server owns the real world in
//! `src/`, so this only backs vendored gameplay logic and its tests.
use crate::chunk::ColumnLayout;
use crate::chunk_map::ChunkMap;
use crate::save::LevelShape;
use horizon_core::random::{LegacyRandom, LevelRandom};
use horizon_world::registry::BlockStateId;
use std::sync::Arc;

pub struct World {
    pub chunks: ChunkMap,
    pub random: LevelRandom,
    pub air: BlockStateId,
    pub game_time: i64,
    pub day_time: i64,
    pub revision: u64,
    pub shape: LevelShape,
    pub fast_lava: bool,
}
impl World {
    pub fn new(air: BlockStateId, seed: i64) -> Self {
        Self {
            chunks: ChunkMap::default(),
            random: LevelRandom::for_level(LegacyRandom::new(seed)),
            air,
            game_time: 0,
            day_time: 1000,
            revision: 0,
            shape: LevelShape::OVERWORLD,
            fast_lava: false,
        }
    }
    pub fn layout(&self) -> ColumnLayout {
        ColumnLayout::of_level(self.shape.min_y, self.shape.height)
    }
    /// Whether `y` lies in the level's build range
    /// (`shape.min_y..shape.min_y + shape.height`); compared in `i64`
    /// so an extreme shape cannot overflow the top of the range.
    fn in_build_range(&self, y: i32) -> bool {
        let y = i64::from(y);
        let min_y = i64::from(self.shape.min_y);
        y >= min_y && y < min_y + i64::from(self.shape.height)
    }
    pub fn block(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        // Outside the build range there is no block, whatever a
        // resident chunk happens to store there (vanilla reads air).
        if !self.in_build_range(y) {
            return self.air;
        }
        match self.chunks.get(&(x >> 4, z >> 4)) {
            // The sparse chunk stores an absent cell as state 0, but
            // this world's air id need not be 0: a resident empty cell
            // must read as the same air an unloaded/outside cell does,
            // not as whatever block state 0 happens to be.
            Some(chunk) => {
                let state = chunk.block(x & 15, y, z & 15);
                if state.0 == 0 { self.air } else { state }
            }
            None => self.air,
        }
    }
    pub fn is_air(&self, state: BlockStateId) -> bool {
        state == self.air
    }
    pub fn loaded(&self, x: i32, z: i32) -> bool {
        self.chunks.contains_key(&(x >> 4, z >> 4))
    }
    /// Resident storage write. Upstream also marks sections for remeshing
    /// and relighting; here it only stores (and refuses an unloaded chunk,
    /// as upstream's write into a missing column does).
    pub fn set(&mut self, x: i32, y: i32, z: i32, state: BlockStateId) -> crate::Result<()> {
        if !self.in_build_range(y) {
            return Err("set outside the build range".into());
        }
        let key = (x >> 4, z >> 4);
        let Some(chunk) = self.chunks.get(&key).cloned() else {
            return Err("set into an unloaded chunk".into());
        };
        let mut chunk = (*chunk).clone();
        // Writing air clears the sparse cell (stored 0); storing a
        // non-zero air id would leave it behind as a phantom non-air
        // block for `blocks_where`-style scans of the chunk.
        let stored = if state == self.air { 0 } else { state.0 };
        chunk.set(x & 15, y, z & 15, stored);
        self.chunks.insert(key, Arc::new(chunk));
        self.revision += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Chunk;

    #[test]
    fn outside_the_build_range_reads_air_and_refuses_writes() {
        // Overworld build range is -64..320. A resident chunk storing
        // cells past both ends (inserted directly, bypassing `set`)
        // must not leak them: outside the range reads as air.
        let mut world = World::new(BlockStateId(0), 0);
        let mut chunk = Chunk::empty(0, 0);
        for y in [-65, -64, 319, 320] {
            chunk.set(1, y, 2, 7);
        }
        world.chunks.insert((0, 0), Arc::new(chunk));
        assert_eq!(world.block(1, -65, 2), world.air);
        assert_eq!(world.block(1, -64, 2), BlockStateId(7));
        assert_eq!(world.block(1, 319, 2), BlockStateId(7));
        assert_eq!(world.block(1, 320, 2), world.air);

        // Writes follow the same range, and a refused write is not a
        // revision.
        assert!(world.set(1, -65, 2, BlockStateId(7)).is_err());
        assert!(world.set(1, 320, 2, BlockStateId(7)).is_err());
        assert_eq!(world.revision, 0);
        world.set(1, -64, 2, BlockStateId(9)).unwrap();
        world.set(1, 319, 2, BlockStateId(9)).unwrap();
        assert_eq!(world.revision, 2);
        assert_eq!(world.block(1, 319, 2), BlockStateId(9));

        // The range follows the shape: in the Nether (0..256) the
        // stored y=-64 cell is below the world and y=256 is above it.
        world.shape = LevelShape::NETHER;
        assert_eq!(world.block(1, -64, 2), world.air);
        assert!(world.set(1, 256, 2, BlockStateId(7)).is_err());
        assert_eq!(world.revision, 2);
    }

    #[test]
    fn non_zero_air_id_reads_and_writes_as_air() {
        // Air need not be state 0 in the registry. With air = 5, a
        // resident empty cell, an unloaded cell, and a cell just set
        // back to air must all read as 5 -- previously the resident
        // empty cell read as state 0 (some other block), and writing
        // air stored 5 as a phantom non-air cell in the chunk.
        let mut world = World::new(BlockStateId(5), 0);
        world.chunks.insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        assert_eq!(world.block(1, 64, 2), BlockStateId(5));
        assert!(world.is_air(world.block(1, 64, 2)));
        assert_eq!(world.block(100, 64, 100), BlockStateId(5));

        world.set(1, 64, 2, BlockStateId(7)).unwrap();
        assert_eq!(world.block(1, 64, 2), BlockStateId(7));
        world.set(1, 64, 2, BlockStateId(5)).unwrap();
        assert_eq!(world.block(1, 64, 2), BlockStateId(5));
        let chunk = world.chunks.get(&(0, 0)).unwrap();
        assert_eq!(chunk.get(1, 64, 2), 0, "air clears the sparse cell");
        assert!(chunk.blocks_where(|_| true).is_empty());
        assert_eq!(world.revision, 2);
    }
}

//! A level's capability generations: a number per block position that a provider advances
//! (`level_invalidate_capabilities`) when its answer there changes with no block change, which a
//! kept capability (`BlockCapabilityCache`) compares to know it must look again (arismoko/horizon#3446).
//!
//! Only positions a provider invalidated have an entry; every other position reads the level's
//! floor. Entries go with their chunk. Every number, an entry's or the floor's, is drawn once
//! from the level's own counter, so a position never reads a number it read before while the
//! level is open: when a chunk that held entries unloads, the floor moves on, and a position of
//! that chunk read again after it reloads differs from anything read before. That costs the
//! level's other uninvalidated positions one changed read, so their caches look again once.
use horizon_core::fast_hash::FxHashMap;
use horizon_core::position::{BlockPos, ChunkPos};

/// The capability generations of one level, dropped with it.
#[derive(Debug, Default)]
pub struct CapabilityGenerations {
    /// The last number drawn.
    drawn: u64,
    /// What a position without an entry reads.
    floor: u64,
    /// How many positions have an entry, kept up to date on insert/unload so
    /// `len`/`is_empty` stay O(1) instead of summing every chunk map.
    entries: usize,
    /// The positions invalidated since their chunk loaded, by chunk. Fx-hashed, not the
    /// std SipHash default: `get` is the hot path (every kept-capability check) and both
    /// keys are small integer positions, which `FxHasher` is built for.
    chunks: FxHashMap<ChunkPos, FxHashMap<BlockPos, u64>>,
}

impl CapabilityGenerations {
    /// The generation at `pos`: two map lookups, no allocation; no lookup at
    /// all while nothing is invalidated, the common case on this hot path.
    pub fn get(&self, pos: BlockPos) -> u64 {
        if self.chunks.is_empty() {
            return self.floor;
        }
        self.chunks
            .get(&pos.chunk())
            .and_then(|chunk| chunk.get(&pos))
            .copied()
            .unwrap_or(self.floor)
    }
    /// Advances the generation at `pos` to a number not read before.
    pub fn invalidate(&mut self, pos: BlockPos) {
        let next = self.draw();
        let chunk = self.chunks.entry(pos.chunk()).or_default();
        if chunk.insert(pos, next).is_none() {
            self.entries += 1;
        }
    }
    /// Drops the entries of `chunk`, which leaves the level; when it had any, the floor
    /// moves on, so none of its positions reads an earlier number again.
    pub fn unload_chunk(&mut self, chunk: ChunkPos) {
        if let Some(chunk) = self.chunks.remove(&chunk) {
            self.entries -= chunk.len();
            self.floor = self.draw();
        }
    }
    /// How many positions have an entry.
    pub fn len(&self) -> usize {
        self.entries
    }
    /// Whether no position has an entry.
    pub fn is_empty(&self) -> bool {
        self.entries == 0
    }
    fn draw(&mut self) -> u64 {
        self.drawn = self
            .drawn
            .checked_add(1)
            .expect("capability generation space exhausted");
        self.drawn
    }
}

#[cfg(test)]
mod tests {
    use super::{BlockPos, CapabilityGenerations, ChunkPos};

    #[test]
    fn an_invalidation_changes_only_its_own_position() {
        let mut generations = CapabilityGenerations::default();
        let (pipe, machine) = (BlockPos::new(3, 64, 3), BlockPos::new(4, 64, 3));
        let (pipe_was, machine_was) = (generations.get(pipe), generations.get(machine));
        generations.invalidate(machine);
        assert_eq!(generations.get(pipe), pipe_was);
        assert_ne!(generations.get(machine), machine_was);
        let once = generations.get(machine);
        generations.invalidate(machine);
        assert_ne!(generations.get(machine), once);
        assert_ne!(generations.get(machine), machine_was);
        assert_eq!(generations.len(), 1);
    }

    #[test]
    fn a_position_never_reads_an_earlier_number_across_its_chunk_unloading() {
        let mut generations = CapabilityGenerations::default();
        let (invalidated, untouched) = (BlockPos::new(17, 70, -5), BlockPos::new(20, 70, -1));
        let mut read = vec![generations.get(invalidated), generations.get(untouched)];
        generations.invalidate(invalidated);
        read.push(generations.get(invalidated));
        generations.unload_chunk(ChunkPos::new(1, -1));
        assert!(generations.is_empty());
        for pos in [invalidated, untouched] {
            assert!(!read.contains(&generations.get(pos)), "{pos:?} read again");
        }
    }

    #[test]
    fn a_chunk_without_entries_unloads_without_changing_any_read() {
        let mut generations = CapabilityGenerations::default();
        let (kept, elsewhere) = (BlockPos::new(0, 64, 0), BlockPos::new(100, 64, 100));
        generations.invalidate(kept);
        let (kept_was, elsewhere_was) = (generations.get(kept), generations.get(elsewhere));
        generations.unload_chunk(ChunkPos::new(6, 6));
        assert_eq!(generations.get(kept), kept_was);
        assert_eq!(generations.get(elsewhere), elsewhere_was);
    }

    #[test]
    fn many_positions_across_chunks_each_keep_their_own_generation() {
        use std::collections::HashSet;

        let mut generations = CapabilityGenerations::default();
        let mut recorded = Vec::new();
        for cx in -4..4 {
            for cz in -4..4 {
                for pos in [
                    BlockPos::new(cx * 16, 64, cz * 16),
                    BlockPos::new(cx * 16 + 15, 0, cz * 16 + 15),
                ] {
                    generations.invalidate(pos);
                    recorded.push((pos, generations.get(pos)));
                }
            }
        }
        assert_eq!(generations.len(), recorded.len());
        let distinct: HashSet<u64> = recorded.iter().map(|&(_, generation)| generation).collect();
        assert_eq!(distinct.len(), recorded.len());
        for &(pos, generation) in &recorded {
            assert_eq!(generations.get(pos), generation, "{pos:?}");
        }

        generations.unload_chunk(ChunkPos::new(0, 0));
        assert_eq!(generations.len(), recorded.len() - 2);
        for &(pos, generation) in &recorded {
            if pos.chunk() == ChunkPos::new(0, 0) {
                assert_ne!(generations.get(pos), generation, "{pos:?}");
            } else {
                assert_eq!(generations.get(pos), generation, "{pos:?}");
            }
        }
    }
    #[test]
    fn len_counts_each_position_once_across_reinvalidation_and_unload() {
        let mut generations = CapabilityGenerations::default();
        assert_eq!(generations.len(), 0);
        assert!(generations.is_empty());
        let (a, b, far) = (
            BlockPos::new(1, 64, 1),
            BlockPos::new(2, 64, 1),
            BlockPos::new(100, 64, 100),
        );
        generations.invalidate(a);
        generations.invalidate(a); // same position again: still one entry
        generations.invalidate(b);
        generations.invalidate(far);
        assert_eq!(generations.len(), 3);
        assert!(!generations.is_empty());
        generations.unload_chunk(ChunkPos::new(9, 9)); // no entries: unchanged
        assert_eq!(generations.len(), 3);
        generations.unload_chunk(ChunkPos::new(0, 0)); // drops a and b
        assert_eq!(generations.len(), 1);
        generations.invalidate(a); // after reload: counts again
        assert_eq!(generations.len(), 2);
        generations.unload_chunk(ChunkPos::new(0, 0));
        generations.unload_chunk(far.chunk());
        assert_eq!(generations.len(), 0);
        assert!(generations.is_empty());
    }
}

//! The generator's cache of chunks' biomes ([`super::generator`]).
//!
//! Horizon copy, harmonized to Bedrock at the instance boundary: keys are
//! Bedrock chunk coordinates `(x, z)`, with no dimension or seed in the key
//! because each cache belongs to one seed-bound generator for one dimension.
//! A reseeded generator is built with a fresh cache, and releasing caches
//! replaces these shards, so entries cannot leak across seeds or dimensions.

use super::{biome::BiomeId, biome_chunk::BiomeChunk};
use horizon_core::fast_hash::FxHashMap;
use std::sync::Arc;

/// Chunks the biome cache keeps ([`BiomeChunks`]).
pub(crate) const CACHE_LIMIT: usize = 4096;

/// The biomes of recently generated chunks, which their neighbours' noise, surface and structures read
/// again: two generations, the one filling and the one before. A chunk read from the old one moves to the
/// new; when the new one holds half of its limit, the old one goes. One map of 16,384 chunks cleared
/// all at once held about four times as much. A miss only builds the same biomes again.
pub(crate) struct BiomeChunks {
    now: FxHashMap<(i32, i32), Arc<BiomeChunk<BiomeId>>>,
    old: FxHashMap<(i32, i32), Arc<BiomeChunk<BiomeId>>>,
    limit: usize,
}
impl Default for BiomeChunks {
    fn default() -> Self {
        Self::with_limit(CACHE_LIMIT)
    }
}
impl BiomeChunks {
    pub(crate) fn with_limit(limit: usize) -> Self {
        Self {
            now: FxHashMap::default(),
            old: FxHashMap::default(),
            limit: limit.max(1),
        }
    }
    pub(crate) fn get_now(&self, key: &(i32, i32)) -> Option<&Arc<BiomeChunk<BiomeId>>> {
        self.now.get(key)
    }
    pub(crate) fn has_old(&self, key: &(i32, i32)) -> bool {
        self.old.contains_key(key)
    }
    pub(crate) fn get(&mut self, key: &(i32, i32)) -> Option<&Arc<BiomeChunk<BiomeId>>> {
        if !self.now.contains_key(key) {
            let moved = self.old.remove(key)?;
            self.insert(*key, moved);
        }
        self.now.get(key)
    }
    pub(crate) fn insert(&mut self, key: (i32, i32), chunk: Arc<BiomeChunk<BiomeId>>) {
        // One owner per chunk: a replacement must not leave the superseded
        // entry in the old generation, where census would count it again and
        // a later rotation could make the stale biomes reachable once more.
        self.old.remove(&key);
        // The filling generation gets the odd slot, if any; the old one gets
        // the rest. Rotating at `limit / 2` left a limit of 1 holding two
        // chunks and every odd limit permanently short of its last slot.
        if self.now.len() >= self.limit.div_ceil(2) && !self.now.contains_key(&key) {
            // Swap rather than take: the cleared old map's allocation becomes
            // the new filling map, instead of freeing it and regrowing a
            // fresh map from zero capacity every generation.
            std::mem::swap(&mut self.old, &mut self.now);
            self.now.clear();
            let old_limit = self.limit / 2;
            if self.old.len() > old_limit {
                let mut kept = 0;
                self.old.retain(|_, _| {
                    kept += 1;
                    kept <= old_limit
                });
            }
        }
        self.now.insert(key, chunk);
    }
    pub(crate) fn len(&self) -> usize {
        self.now.len() + self.old.len()
    }
    pub(crate) fn values(&self) -> impl Iterator<Item = &Arc<BiomeChunk<BiomeId>>> {
        self.now.values().chain(self.old.values())
    }
    pub(crate) fn capacity(&self) -> usize {
        self.now.capacity() + self.old.capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::position::ChunkPos;

    /// The biome cache keeps a chunk that is read again across generations, and never holds more than
    /// its limit.
    #[test]
    fn biome_chunks_keep_what_is_read_again() {
        let chunk =
            |x| Arc::new(BiomeChunk::new(ChunkPos::new(x, 0), 0, 16, BiomeId(x as u32)).unwrap());
        let mut cache = BiomeChunks::default();
        let kept = chunk(-1);
        cache.insert((-1, 0), kept.clone());
        for x in 0..(CACHE_LIMIT * 3) as i32 {
            cache.insert((x, 0), chunk(x));
            // Read every so often, it moves up to the generation filling.
            if x % 512 == 0 {
                assert!(Arc::ptr_eq(cache.get(&(-1, 0)).unwrap(), &kept));
            }
            assert!(cache.len() <= CACHE_LIMIT);
        }
        assert!(Arc::ptr_eq(cache.get(&(-1, 0)).unwrap(), &kept));
        // The last chunks inserted are there; the first ones, never read again, are gone.
        let last = (CACHE_LIMIT * 3) as i32 - 1;
        assert_eq!(
            cache.get(&(last, 0)).unwrap().section(0),
            chunk(last).section(0)
        );
        assert!(cache.get(&(0, 0)).is_none());
    }

    #[test]
    fn small_and_odd_limits_are_honoured_exactly() {
        let chunk = |x| {
            Arc::new(BiomeChunk::new(ChunkPos::new(x, 0), 0, 16, BiomeId(x as u32)).unwrap())
        };
        for limit in [1, 3, 5] {
            let mut cache = BiomeChunks::with_limit(limit);
            let mut fullest = 0;
            for x in 0..20 {
                cache.insert((x, 0), chunk(x));
                assert!(cache.len() <= limit, "limit {limit} held {}", cache.len());
                fullest = fullest.max(cache.len());
            }
            // The odd slot is usable, not just respected as a ceiling.
            assert_eq!(fullest, limit);
            assert!(cache.get(&(19, 0)).is_some());
        }
    }

    #[test]
    fn replacing_an_old_chunk_deletes_its_stale_generation() {
        let chunk = |x, biome| {
            Arc::new(BiomeChunk::new(ChunkPos::new(x, 0), 0, 16, BiomeId(biome)).unwrap())
        };
        let mut cache = BiomeChunks::with_limit(4);
        let stale = chunk(1, 10);
        let replacement = chunk(1, 20);

        cache.insert((1, 0), stale);
        cache.insert((2, 0), chunk(2, 2));
        // Rotates (1, 0) and (2, 0) into the old generation.
        cache.insert((3, 0), chunk(3, 3));
        cache.insert((1, 0), replacement.clone());

        assert_eq!(cache.len(), 3);
        assert_eq!(cache.values().count(), 3);
        assert!(Arc::ptr_eq(cache.get(&(1, 0)).unwrap(), &replacement));

        // Rotating again must not resurrect the superseded entry.
        cache.insert((4, 0), chunk(4, 4));
        assert!(Arc::ptr_eq(cache.get(&(1, 0)).unwrap(), &replacement));
    }
}

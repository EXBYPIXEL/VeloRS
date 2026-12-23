//! Shim for the Bedrock server: see PROVENANCE.md. //! Resident chunk columns by (chunk x, chunk z): the map surface of
//! upstream `horizon-client-render/src/chunk_map.rs` that gameplay reads
//! (`get`, `insert`, `contains_key`). Revisions, aliases and light
//! bookkeeping are omitted; the Bedrock server owns real chunk residency.
use crate::chunk::Chunk;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct ChunkMap {
    chunks: HashMap<(i32, i32), Arc<Chunk>>,
}
impl ChunkMap {
    pub fn get(&self, key: &(i32, i32)) -> Option<&Arc<Chunk>> {
        self.chunks.get(key)
    }
    pub fn insert(&mut self, key: (i32, i32), chunk: Arc<Chunk>) -> Option<Arc<Chunk>> {
        // The key is the residency position every lookup uses, but a
        // chunk also carries its own `x`/`z`, which `blocks_where`
        // trusts for world positions. Storing a chunk whose coords
        // disagree with its key would alias it to one column for
        // lookups and another for reported block positions, so
        // re-home a mismatched chunk (blocks preserved) under the
        // key. A matching chunk is stored as-is, identity intact.
        let chunk = if (chunk.x, chunk.z) == key {
            chunk
        } else {
            let mut rehomed = (*chunk).clone();
            rehomed.x = key.0;
            rehomed.z = key.1;
            Arc::new(rehomed)
        };
        self.chunks.insert(key, chunk)
    }
    pub fn contains_key(&self, key: &(i32, i32)) -> bool {
        self.chunks.contains_key(key)
    }
    pub fn remove(&mut self, key: &(i32, i32)) -> Option<Arc<Chunk>> {
        self.chunks.remove(key)
    }
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }
    pub fn len(&self) -> usize {
        self.chunks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_rehomes_chunk_whose_coords_disagree_with_key() {
        let mut map = ChunkMap::default();
        // A chunk built for column (0, 0) with one non-air block,
        // inserted as resident at (5, -3): lookups find it at
        // (5, -3), so its own coords (and the world positions
        // `blocks_where` reports) must agree, not point at (0, 0).
        let mut chunk = Chunk::empty(0, 0);
        chunk.set(1, 64, 2, 7);
        assert!(map.insert((5, -3), Arc::new(chunk)).is_none());
        let stored = map.get(&(5, -3)).expect("resident at its key");
        assert_eq!((stored.x, stored.z), (5, -3));
        assert_eq!(stored.get(1, 64, 2), 7, "blocks survive re-homing");
        let positions: Vec<(i32, i32, i32)> = stored
            .blocks_where(|state| state.0 == 7)
            .iter()
            .map(|p| (p.x, p.y, p.z))
            .collect();
        assert_eq!(positions, vec![(5 * 16 + 1, 64, -3 * 16 + 2)]);
        assert!(!map.contains_key(&(0, 0)));

        // A chunk already at its key is stored untouched: same Arc.
        let matching = Arc::new(Chunk::empty(5, -3));
        let previous = map
            .insert((5, -3), Arc::clone(&matching))
            .expect("replaces the re-homed chunk");
        assert_eq!((previous.x, previous.z), (5, -3));
        assert!(Arc::ptr_eq(map.get(&(5, -3)).unwrap(), &matching));
        assert_eq!(map.len(), 1);
    }
}

//! Pending proto-chunk block-entity NBT (`ProtoChunk.pendingBlockEntities`).
//! Pending records only: this module holds no live/active block entities and
//! does not create entities or execute their behavior.
//!
//! Live owners: a mod generator's pending writes
//! (`worldgen::mod_generators::write_pending`, drained into
//! `ProtoChunk.block_entities` by `worldgen::generator::mod_terrain`) and the
//! FEATURES decoration region (`worldgen::generator_decoration::World`),
//! which collects the nine chunks' pending records, replaces/removes them as
//! features write blocks, and redistributes them into the chunks. Both used
//! to open-code this storage as `Vec<([i32; 3], Compound)>` retain/push; the
//! ordered `Vec` now exists only as the `ProtoChunk` output format, produced
//! by [`ProtoBlockEntities::into_pending_compounds`]. Positions are resolved
//! by the caller ([`position_from_compound`] or the output tuple's position)
//! and kept as given; the store itself retains no chunk, so one store can
//! hold the decoration region's nine chunks.
use horizon_core::{
    fast_hash::FxHashMap,
    nbt::{Compound, CompoundExt, JavaString, Tag},
    position::{BlockPos, ChunkPos},
};

/// Resolve native block-entity coordinates from a compound, relocating
/// mismatched X/Z into the owning chunk while retaining local offsets and
/// the full Y coordinate. The supplied compound is not rewritten, as in
/// vanilla's `BlockEntity.getPosFromTag`, whose relocation also warns.
/// NumericTag float/double reads truncate toward zero, as the Java
/// `(int)` cast in `FloatTag`/`DoubleTag.getAsInt` (`CompoundTag.getInt`)
/// does; they are not `Mth.floor`, so -1.5 reads as -1, not -2.
pub fn position_from_compound(chunk: ChunkPos, compound: &Compound) -> BlockPos {
    // One scan from the ordered map's end, not three `get_str` searches:
    // a block-entity compound's other keys (`id`, `Items`, `front_text`,
    // ...) sort before `x`, so `x`/`y`/`z` are its last entries and the
    // reverse scan reaches them in a few steps, where each `get_str`
    // paid a thread-local key encode plus a tree search. The scan stops
    // at the first key below `x` (ordering rules every axis key out
    // past it, so a missing coordinate stays 0) and skips near-miss
    // keys above `x` (`xa`, `ya`, `zz`, `{`), matching axes by their
    // single UTF-16 unit only.
    // One bit per axis in `found`, with the axis's coordinate carried
    // out of the key match itself as a `&mut`: the `[i32; 3]` form this
    // replaced indexed the array by the matched axis (a bounds check
    // the compiler cannot drop, since the index comes from the key) and
    // counted finds, on every pending write read. This mirrors the
    // normalization pass in [`ProtoBlockEntities::set_pending_at`].
    let (mut x, mut y, mut z) = (0, 0, 0);
    let mut found = 0u8;
    for (key, value) in compound.iter().rev() {
        let (bit, coord) = match key.0.as_slice() {
            [120] => (0b001, &mut x), // "x"
            [121] => (0b010, &mut y), // "y"
            [122] => (0b100, &mut z), // "z"
            [] => break,
            [first, ..] if *first < 120 => break,
            _ => continue,
        };
        *coord = match value {
            Tag::Byte(v) => i32::from(*v),
            Tag::Short(v) => i32::from(*v),
            Tag::Int(v) => *v,
            Tag::Long(v) => *v as i32,
            // Rust float-to-int casts match Java's: truncation toward
            // zero, saturation out of range, and NaN as 0.
            Tag::Float(bits) => f32::from_bits(*bits) as i32,
            Tag::Double(bits) => f64::from_bits(*bits) as i32,
            _ => 0,
        };
        found |= bit;
        if found == 0b111 {
            break;
        }
    }
    let pos = BlockPos::new(x, y, z);
    if x >> 4 != chunk.x || z >> 4 != chunk.z {
        let moved = relocate_to_chunk(chunk, pos);
        // Build the warning's `id` only when the warning will actually
        // be emitted: the `get_str` search and the `to_string_lossy`
        // allocation used to run on every relocation even with Warn
        // disabled (no logger, or a level above Warn), where the
        // `warn!` macro itself never evaluated its arguments. The
        // relocated position is unaffected either way.
        if log::log_enabled!(log::Level::Warn) {
            let id = match compound.get_str("id") {
                Some(Tag::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            };
            log::warn!("{}", relocation_warning(&id, pos, chunk, moved));
        }
        return moved;
    }
    pos
}

/// Vanilla's `getPosFromTag` relocation warning, with each position in
/// its own `toString` form: `BlockPos{x=…, y=…, z=…}` (`Vec3i.toString`)
/// for the block positions and `[x, z]` (`ChunkPos.toString`) for the
/// chunk — not one bracketed tuple shape for all three, which made the
/// moved-from and moved-to block positions read as chunk coordinates.
fn relocation_warning(id: &str, from: BlockPos, chunk: ChunkPos, moved: BlockPos) -> String {
    format!(
        "Block entity {id} at BlockPos{{x={}, y={}, z={}}} is out of bounds for chunk [{}, {}], \
         moving to BlockPos{{x={}, y={}, z={}}}",
        from.x, from.y, from.z, chunk.x, chunk.z, moved.x, moved.y, moved.z
    )
}

/// The relocation half of `BlockEntity.getPosFromTag`: a position naming
/// another chunk keeps only its local X/Z offsets and its full Y, moved into
/// `chunk`; a position already in `chunk` is kept as it is.
pub(crate) fn relocate_to_chunk(chunk: ChunkPos, pos: BlockPos) -> BlockPos {
    if pos.x >> 4 == chunk.x && pos.z >> 4 == chunk.z {
        return pos;
    }
    BlockPos::new(
        chunk.x.wrapping_shl(4).wrapping_add(pos.x & 15),
        pos.y,
        chunk.z.wrapping_shl(4).wrapping_add(pos.z & 15),
    )
}

/// The pending-only storage worldgen uses; an alias so call sites name the
/// pending role rather than the proto-chunk type.
pub type PendingBlockEntities = ProtoBlockEntities;

pub struct ProtoBlockEntities {
    /// Position -> slot in `pending_order`, the index half of Horizon's
    /// `Map<BlockPos, CompoundTag>`. The compounds themselves live in the
    /// order slots (compounds only, by type, so no stored record can lack
    /// the drained output form), not in this map: when the map held them,
    /// draining hashed every position a second time to pull its compound
    /// back out, and the output `Vec` grew by reallocation because its
    /// length was never handed to it. Now insert and remove hash the
    /// position once, on the decoration region's hot path (which removes
    /// at every changed block), and the drain is a plain linear scan.
    // FxHash, not std SipHash: that hot path hashes small integer keys no
    // attacker controls, as with the other hot `BlockPos` maps
    // (`level::ticks`). Output order never comes from this map, so the
    // hasher cannot change drained order.
    pending: FxHashMap<BlockPos, usize>,
    /// Pending records in write order (a rewrite moves its position to the
    /// end, matching the retain-then-push list this storage replaced), so the
    /// drained output order is the placement order, not hash order. A
    /// rewritten or removed position leaves a `None` tombstone in its old
    /// slot, which the index above names, so insert and remove stay
    /// the amortized O(1) hash operations Horizon's pending map has: a scan
    /// of the order list at every changed block would make each block write
    /// cost O(pending). Tombstones are compacted once they dominate the
    /// list, so repeated rewrites cannot grow it without bound.
    pending_order: Vec<Option<(BlockPos, Compound)>>,
}
impl ProtoBlockEntities {
    /// An empty store. `chunk` is the caller's chunk, accepted for call-site
    /// clarity and not retained: positions are caller-resolved and kept as
    /// given (see [`Self::set_pending_at`]), and the decoration region's
    /// store spans nine chunks, so retaining one chunk would only invite
    /// wrongly relocating its neighbours' records into it.
    pub fn new(_chunk: ChunkPos) -> Self {
        Self {
            pending: FxHashMap::default(),
            pending_order: Vec::new(),
        }
    }
    /// Drop `position`'s pending record and tombstone its order slot,
    /// returning whether a record was present.
    fn take_pending(&mut self, position: BlockPos) -> bool {
        // The decoration region removes at every changed block, and a
        // region whose nine chunks hold no pending records at all is
        // common: hashing the position and probing the map there pays
        // per changed block to learn what the length already says.
        if self.pending.is_empty() {
            return false;
        }
        let Some(slot) = self.pending.remove(&position) else {
            // The decoration region removes at every changed block, most
            // of them absent: nothing tombstoned, so the order list still
            // satisfies the compaction bound every mutation leaves behind
            // and there is nothing to check.
            return false;
        };
        self.pending_order[slot] = None;
        self.compact_pending_order();
        true
    }
    /// Rebuild the order list without tombstones once they dominate it.
    /// Each compaction at least halves the list, so the scan is amortized
    /// against the rewrites/removals that created the tombstones. The
    /// rebuild is in place: allocating a fresh list sized exactly to the
    /// live count freed the old allocation only for the next write's push
    /// to reallocate and copy every slot again, while the retained
    /// capacity already holds the writes that follow a compaction. The
    /// store is drained and dropped with its chunk or decoration region,
    /// so retaining that peak capacity costs no lasting memory.
    ///
    /// The guard is split from the rebuild and inlined: it runs on every
    /// pending write and successful removal, while the rebuild is rare
    /// (amortized above), so keeping the `retain_mut` body in this
    /// function let it inline into both hot callers and bloat them for a
    /// check that almost always returns. The trigger is unchanged —
    /// slots past both the 64-slot floor and twice the live count —
    /// stated as tombstones dominating the live records: with
    /// `slots >= live` (every live record occupies its own slot, the
    /// rest are tombstones), `slots > 64 && slots - live > live` is
    /// exactly `slots > max(2 * live, 64)`, without the saturating
    /// multiply and `max` the guard paid on every call, and a store at
    /// or under the floor does not even read the live count.
    #[inline]
    fn compact_pending_order(&mut self) {
        let slots = self.pending_order.len();
        if slots > 64 {
            let live = self.pending.len();
            debug_assert!(slots >= live);
            if slots - live > live {
                self.compact_pending_order_slow();
            }
        }
    }
    #[cold]
    #[inline(never)]
    fn compact_pending_order_slow(&mut self) {
        // `retain_mut` rebuilds in place (capacity retained, write
        // order kept) without the per-slot bounds-checked indexing and
        // `Option::take`/reassign moves of a hand-rolled read/write
        // loop; `read`/`write` only track where each kept slot lands.
        let Self {
            pending,
            pending_order,
        } = self;
        let (mut read, mut write) = (0, 0);
        pending_order.retain_mut(|slot| {
            let current = read;
            read += 1;
            let Some((position, _)) = slot else {
                return false;
            };
            // The live prefix before the first tombstone does not move:
            // its index already names `current` (see
            // [`Self::set_pending_at`], the only place slots are
            // assigned, and this rebuild), so re-hashing its position to
            // rewrite the same slot would be pure overhead — the common
            // shape when removals tombstoned the tail. Once a tombstone
            // is seen `write` stays behind `current`, so only that
            // prefix skips the lookup. A moved live slot always names
            // an indexed record; its slot must move with the rebuild,
            // or a later rewrite/remove would tombstone the wrong slot.
            // That lookup is the one re-hash left, amortized against
            // the tombstones that triggered the compaction.
            if write != current {
                if let Some(indexed) = pending.get_mut(position) {
                    *indexed = write;
                }
            }
            write += 1;
            true
        });
    }
    /// Store a pending record at a caller-resolved position, replacing any
    /// record already there; no relocation is applied. The decoration
    /// region holds records for all nine chunks in one store, and a
    /// validated pending write has already resolved its position; both must
    /// keep that position as given.
    ///
    /// The compound's `x`/`y`/`z` always end up naming `position`,
    /// as vanilla's `ProtoChunk.setBlockEntityNbt` writes them to the
    /// resolved position after `getPosFromTag`: a relocated write (or one
    /// whose coordinates were floats) must not drain with the tuple naming
    /// one block and the compound naming another, and a compound with no
    /// coordinate tags (the feature writes) must not drain naming no block
    /// at all, or a downstream reader of the compound defaults it to
    /// (0, 0, 0) and misplaces the record.
    pub fn set_pending_at(&mut self, position: BlockPos, tag: Tag) {
        // Horizon's pending map holds `CompoundTag` only; a non-compound
        // has no block-entity form, so it must not enter storage and then
        // silently vanish when the output list is drained. It also must
        // not leave a stale record from an earlier write at this position
        // to drain as if it were the current one, so the invalid write
        // clears the position.
        let Tag::Compound(mut compound) = tag else {
            self.take_pending(position);
            return;
        };
        // Normalize the coordinates in one pass over the compound's top
        // level, replacing a present coordinate's value in place. The
        // per-coordinate form this replaced searched the `BTreeMap`
        // (through a thread-local key buffer) three times and, for a
        // coordinate present but not already exactly the stored
        // position's `Int` — a relocated write, a float/long coordinate
        // — heap-allocated a UTF-16 key `Vec` that `BTreeMap::insert`
        // then dropped unused, since an existing key is kept, not
        // replaced. A numerically equal coordinate of another type
        // (`Long(5)`, `Float(5.0)`) is still rewritten, so the drained
        // compound always names the position with `Int` tags as
        // vanilla's `putInt` leaves it; only a coordinate absent
        // entirely (the feature writes) allocates its new key. Keys are
        // matched by their single UTF-16 unit (`x`/`y`/`z`), so a
        // near-miss key (`xx`, `X`) is never mistaken for a coordinate.
        // The pass runs from the ordered map's end: a block-entity
        // compound's other keys (`id`, `Items`, `front_text`, ...) sort
        // before `x`, so the axes are its last entries and a forward
        // pass walked every one of those keys first. It stops once all
        // three are found, and also at the first key below `x`: the
        // map is ordered, so no axis key can precede it, and a compound
        // missing a coordinate (the feature writes) must not be scanned
        // to its start looking for one ordering already ruled out.
        // Near-miss keys above `x` (`xa`, `ya`, `zz`, `{`) are skipped,
        // never mistaken for an axis and never stopping the pass early.
        // One bit per axis in `found`, with the axis's coordinate carried
        // out of the key match itself: the `[bool; 3]`/`[i32; 3]` form
        // this replaced indexed both arrays by the matched axis (a
        // bounds check the compiler cannot drop, since the index comes
        // from the key) and compared the whole `found` array after
        // every axis found, on every pending write.
        let mut found = 0u8;
        for (key, value) in compound.iter_mut().rev() {
            let (bit, coord) = match key.0.as_slice() {
                [120] => (0b001, position.x), // "x"
                [121] => (0b010, position.y), // "y"
                [122] => (0b100, position.z), // "z"
                // Below `x` in the ordered map: every axis key sorts
                // at or above `x`, so none can still appear.
                [] => break,
                [first, ..] if *first < 120 => break,
                _ => continue,
            };
            found |= bit;
            if *value != Tag::Int(coord) {
                *value = Tag::Int(coord);
            }
            if found == 0b111 {
                break;
            }
        }
        if found & 0b001 == 0 {
            compound.insert(JavaString::from("x"), Tag::Int(position.x));
        }
        if found & 0b010 == 0 {
            compound.insert(JavaString::from("y"), Tag::Int(position.y));
        }
        if found & 0b100 == 0 {
            compound.insert(JavaString::from("z"), Tag::Int(position.z));
        }
        let slot = self.pending_order.len();
        self.pending_order.push(Some((position, compound)));
        if let Some(old_slot) = self.pending.insert(position, slot) {
            self.pending_order[old_slot] = None;
        }
        self.compact_pending_order();
    }
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
    /// Drop the pending record at `position`, returning whether one was
    /// present. The decoration region calls this at every changed block and
    /// ignores the result, so it is a plain `bool`, not a `must_use` type.
    pub fn remove(&mut self, position: BlockPos) -> bool {
        self.take_pending(position)
    }
    /// Drain the pending records in write order as the `ProtoChunk`
    /// block-entity output list: a linear scan of the order slots, which
    /// hold the compounds, sized once from the index instead of hashing
    /// every position back out of a compound map.
    pub fn into_pending_compounds(self) -> Vec<([i32; 3], Compound)> {
        let mut out = Vec::with_capacity(self.pending.len());
        out.extend(
            self.pending_order
                .into_iter()
                .flatten()
                .map(|(position, compound)| ([position.x, position.y, position.z], compound)),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(entries: &[(&str, Tag)]) -> Compound {
        entries
            .iter()
            .map(|(k, v)| (JavaString::from(*k), v.clone()))
            .collect()
    }
    fn at_compound(x: i32, y: i32, z: i32) -> Compound {
        compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("x", Tag::Int(x)),
            ("y", Tag::Int(y)),
            ("z", Tag::Int(z)),
        ])
    }
    fn at(x: i32, y: i32, z: i32) -> Tag {
        Tag::Compound(at_compound(x, y, z))
    }

    #[test]
    fn wrong_chunk_position_relocates_keeping_local_offset_and_y() {
        // 37 & 15 = 5, -3 & 15 = 13, moved into chunk (-2, 5).
        let pos = position_from_compound(ChunkPos::new(-2, 5), &at_compound(37, 70, -3));
        assert_eq!(pos, BlockPos::new(-27, 70, 93));
        // In-chunk float/double coordinates truncate toward zero (the
        // Java `(int)` cast in `getInt`), not `Mth.floor`; missing = 0.
        let tag = compound(&[
            ("x", Tag::Double(5.9f64.to_bits())),
            ("z", Tag::Float((-1.5f32).to_bits())),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, -1), &tag),
            BlockPos::new(5, 0, -1)
        );
        // A negative fraction truncating to 0 stays in chunk (0, 0);
        // flooring it to -1 would wrongly relocate it to (15, 0, 15).
        let tag = compound(&[
            ("x", Tag::Double((-0.5f64).to_bits())),
            ("z", Tag::Float((-0.5f32).to_bits())),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &tag),
            BlockPos::new(0, 0, 0)
        );
    }

    #[test]
    fn single_axis_out_of_chunk_still_relocates() {
        // Only X names another chunk: relocation still runs, keeps the
        // in-chunk Z as it is, and moves X by its local offset. (An
        // `&&` in place of the `||` branch condition would pass the
        // both-axes-out test above and fail only here.)
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &at_compound(37, 70, 5)),
            BlockPos::new(5, 70, 5)
        );
        // Only Z names another chunk, likewise.
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &at_compound(5, 70, -3)),
            BlockPos::new(5, 70, 13)
        );
        // Negative chunk, X already inside it, Z outside: X is kept
        // exactly (-32 + 5), Z moves into the chunk (80 + 10).
        assert_eq!(
            position_from_compound(ChunkPos::new(-2, 5), &at_compound(-27, 70, 10)),
            BlockPos::new(-27, 70, 90)
        );
        // Extreme chunk coordinates wrap as Java's `int` shift in
        // `ChunkPos.getMinBlockX/Z` does, never panic or saturate:
        // i32::MAX << 4 wraps to -16, i32::MIN << 4 wraps to 0.
        assert_eq!(
            relocate_to_chunk(
                ChunkPos::new(i32::MAX, i32::MIN),
                BlockPos::new(5, 70, 13)
            ),
            BlockPos::new(-11, 70, 13)
        );
    }

    #[test]
    fn pending_rewrite_replaces_and_moves_to_end_of_output() {
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        store.set_pending_at(BlockPos::new(2, 64, 2), at(2, 64, 2));
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(positions, vec![[2, 64, 2], [1, 64, 1]]);
    }

    #[test]
    fn drained_record_is_the_rewriting_compound() {
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        let pos = BlockPos::new(1, 64, 1);
        store.set_pending_at(pos, at(1, 64, 1));
        let mut rewritten = at_compound(1, 64, 1);
        rewritten.insert(
            JavaString::from("id"),
            Tag::String(JavaString::from("minecraft:trapped_chest")),
        );
        store.set_pending_at(pos, Tag::Compound(rewritten.clone()));
        assert_eq!(store.into_pending_compounds(), vec![([1, 64, 1], rewritten)]);
    }

    #[test]
    fn removed_and_rewritten_positions_keep_write_order() {
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 1..=4 {
            store.set_pending_at(BlockPos::new(x, 64, x), at(x, 64, x));
        }
        // Removing an absent position (the decoration region does this at
        // every changed block) and a present one leaves the rest in order.
        assert!(!store.remove(BlockPos::new(9, 64, 9)));
        assert!(store.remove(BlockPos::new(2, 64, 2)));
        assert!(!store.remove(BlockPos::new(2, 64, 2)), "already removed");
        // A rewrite and a reinsert after removal both move to the end.
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        store.set_pending_at(BlockPos::new(2, 64, 2), at(2, 64, 2));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            positions,
            vec![[3, 64, 3], [4, 64, 4], [1, 64, 1], [2, 64, 2]]
        );
    }

    #[test]
    fn repeated_rewrites_compact_tombstones_and_keep_write_order() {
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for _ in 0..256 {
            store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        }
        assert!(
            store.pending_order.len() <= 64,
            "order list grew to {} slots for one live record",
            store.pending_order.len()
        );
        store.set_pending_at(BlockPos::new(2, 64, 2), at(2, 64, 2));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(positions, vec![[1, 64, 1], [2, 64, 2]]);
    }

    #[test]
    fn rewrite_and_remove_after_compaction_keep_write_order() {
        // Compaction rebuilds the order list, so each record's stored slot
        // must move with it: a stale slot would make the next rewrite or
        // remove tombstone another position's slot, corrupting the drained
        // order or dropping a live record.
        fn marked(x: i32, marker: i32) -> Tag {
            let mut tag = at_compound(x, 64, x);
            tag.insert(JavaString::from("marker"), Tag::Int(marker));
            Tag::Compound(tag)
        }
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 1..=3 {
            store.set_pending_at(BlockPos::new(x, 64, x), marked(x, x));
        }
        // Rewriting one position past the compaction threshold rebuilds
        // the order list with live order [2, 3, 1].
        for _ in 0..256 {
            store.set_pending_at(BlockPos::new(1, 64, 1), marked(1, 10));
        }
        assert!(store.pending_order.len() <= 64);
        // Rewrite, remove, reinsert, and rewrite again across the rebuilt
        // slots: [2, 3, 1] -> [3, 1, 2] -> [1, 2] -> [1, 2, 3] -> [2, 3, 1].
        store.set_pending_at(BlockPos::new(2, 64, 2), marked(2, 20));
        assert!(store.remove(BlockPos::new(3, 64, 3)));
        store.set_pending_at(BlockPos::new(3, 64, 3), marked(3, 30));
        store.set_pending_at(BlockPos::new(1, 64, 1), marked(1, 11));
        let out = store.into_pending_compounds();
        let drained: Vec<([i32; 3], Option<&Tag>)> = out
            .iter()
            .map(|(pos, tag)| (*pos, tag.get(&JavaString::from("marker"))))
            .collect();
        assert_eq!(
            drained,
            vec![
                ([2, 64, 2], Some(&Tag::Int(20))),
                ([3, 64, 3], Some(&Tag::Int(30))),
                ([1, 64, 1], Some(&Tag::Int(11))),
            ]
        );
    }

    #[test]
    fn many_positions_remove_and_rewrite_keep_exact_write_order() {
        // The decoration region's shape at scale: hundreds of pending
        // records across negative and positive chunks, a remove at
        // changed blocks (present and absent), and rewrites; the drained
        // order is exactly the surviving write order, never hash order.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        let positions: Vec<BlockPos> = (-16..16)
            .flat_map(|x| (-8..8).map(move |z| BlockPos::new(x, 64 + z, z)))
            .collect();
        for pos in &positions {
            store.set_pending_at(*pos, at(pos.x, pos.y, pos.z));
        }
        let mut expected: Vec<[i32; 3]> = Vec::new();
        for (i, pos) in positions.iter().enumerate() {
            if i % 3 == 0 {
                assert!(store.remove(*pos));
                assert!(!store.remove(*pos), "already removed");
            } else if i % 3 == 1 {
                store.set_pending_at(*pos, at(pos.x, pos.y, pos.z));
            }
        }
        // Survivors in original order, then the rewritten third in
        // rewrite order (each rewrite moved its position to the end).
        for (i, pos) in positions.iter().enumerate() {
            if i % 3 == 2 {
                expected.push([pos.x, pos.y, pos.z]);
            }
        }
        for (i, pos) in positions.iter().enumerate() {
            if i % 3 == 1 {
                expected.push([pos.x, pos.y, pos.z]);
            }
        }
        let out = store.into_pending_compounds();
        let drained: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(drained, expected);
    }

    #[test]
    fn non_compound_pending_write_never_enters_storage() {
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        let pos = BlockPos::new(1, 64, 1);
        store.set_pending_at(pos, Tag::Int(1));
        assert!(store.is_empty());
        assert!(store.into_pending_compounds().is_empty());
    }

    #[test]
    fn non_compound_overwrite_clears_stale_pending_record() {
        // An invalid overwrite must not leave the earlier record to drain
        // into the chunk output as if it were the current write; other
        // positions keep their records and write order.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        store.set_pending_at(BlockPos::new(2, 64, 2), at(2, 64, 2));
        store.set_pending_at(BlockPos::new(1, 64, 1), Tag::Int(1));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(positions, vec![[2, 64, 2]]);
    }

    #[test]
    fn stored_compound_coordinates_match_the_stored_position() {
        // A relocated pending write resolves to (-27, 70, 93) while its
        // compound still names (37, 70, -3); the drained record must not
        // carry both, or a reader of the compound misplaces it.
        let mut store = PendingBlockEntities::new(ChunkPos::new(-2, 5));
        let resolved = position_from_compound(ChunkPos::new(-2, 5), &at_compound(37, 70, -3));
        store.set_pending_at(resolved, at(37, 70, -3));
        // Float coordinates normalize to the resolved ints too.
        let floaty = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("x", Tag::Double(5.9f64.to_bits())),
            ("y", Tag::Int(64)),
            ("z", Tag::Float((-1.5f32).to_bits())),
        ]);
        store.set_pending_at(BlockPos::new(5, 64, -1), Tag::Compound(floaty));
        // A feature compound with no coordinate tags gains the stored
        // position's, so a reader of the compound alone (which would
        // otherwise default it to (0, 0, 0)) finds the same block.
        let bare = compound(&[("id", Tag::String(JavaString::from("minecraft:beehive")))]);
        store.set_pending_at(BlockPos::new(3, 64, 3), Tag::Compound(bare));
        let located = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:beehive"))),
            ("x", Tag::Int(3)),
            ("y", Tag::Int(64)),
            ("z", Tag::Int(3)),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &located),
            BlockPos::new(3, 64, 3)
        );
        assert_eq!(
            store.into_pending_compounds(),
            vec![
                ([-27, 70, 93], at_compound(-27, 70, 93)),
                ([5, 64, -1], at_compound(5, 64, -1)),
                ([3, 64, 3], located),
            ]
        );
    }

    #[test]
    fn coordinate_reads_and_writes_keep_java_get_int_semantics() {
        // Every numeric tag type reads as Java's `CompoundTag.getInt`
        // (`NumericTag.intValue`): byte/short widen, long truncates to
        // its low 32 bits, and a non-numeric tag reads as 0.
        let tag = compound(&[
            ("x", Tag::Byte(5)),
            ("y", Tag::Short(64)),
            ("z", Tag::Long(0x1_0000_0003)),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &tag),
            BlockPos::new(5, 64, 3)
        );
        let tag = compound(&[
            ("x", Tag::Float(f32::NAN.to_bits())),
            ("y", Tag::Double(f64::INFINITY.to_bits())),
            ("z", Tag::String(JavaString::from("7"))),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &tag),
            BlockPos::new(0, i32::MAX, 0),
            "NaN reads as 0 and +infinity saturates, as the Java cast does"
        );
        // -infinity saturates to i32::MIN, whose local offset is 0, so
        // relocation into chunk (0, 0) lands on its corner.
        let tag = compound(&[
            ("x", Tag::Double(f64::NEG_INFINITY.to_bits())),
            ("y", Tag::Int(64)),
            ("z", Tag::Float(f32::NEG_INFINITY.to_bits())),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &tag),
            BlockPos::new(0, 64, 0)
        );
        // The stored-coordinate rewrite skips only a coordinate already
        // exactly `Int`: numerically equal coordinates of other types
        // (and a non-numeric one) still normalize to `Int`, while an
        // already-normalized compound drains byte-for-byte as written.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        let mistyped = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("x", Tag::Long(5)),
            ("y", Tag::Float(64.0f32.to_bits())),
            ("z", Tag::String(JavaString::from("3"))),
        ]);
        store.set_pending_at(BlockPos::new(5, 64, 3), Tag::Compound(mistyped));
        let mut normalized = at_compound(6, 64, 6);
        normalized.insert(JavaString::from("marker"), Tag::Int(9));
        store.set_pending_at(BlockPos::new(6, 64, 6), Tag::Compound(normalized.clone()));
        assert_eq!(
            store.into_pending_compounds(),
            vec![([5, 64, 3], at_compound(5, 64, 3)), ([6, 64, 6], normalized)]
        );
    }

    #[test]
    fn coordinate_normalization_matches_only_the_exact_axis_keys() {
        // Normalization scans the top level matching keys by their
        // single UTF-16 unit: near-miss keys (`xx`, `X`) and unrelated
        // entries before and after the axes must survive untouched,
        // a present-but-mistyped coordinate is rewritten in place, a
        // missing one is inserted, and an already-exact one is kept.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        let tag = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("xx", Tag::Int(99)),
            ("X", Tag::Int(98)),
            ("x", Tag::Long(5)),
            // No "y": inserted from the stored position.
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(97)),
        ]);
        store.set_pending_at(BlockPos::new(5, 64, 3), Tag::Compound(tag));
        let expected = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("xx", Tag::Int(99)),
            ("X", Tag::Int(98)),
            ("x", Tag::Int(5)),
            ("y", Tag::Int(64)),
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(97)),
        ]);
        assert_eq!(store.into_pending_compounds(), vec![([5, 64, 3], expected)]);
    }

    #[test]
    fn coordinate_normalization_stops_below_x_and_keeps_post_z_keys() {
        // The reverse scan must not stop at a post-`z` key (`zz`, `{`)
        // or a near-miss between axes (`ya`): those sort above the
        // axes it is looking for, survive untouched, and the missing
        // axis is still inserted once the scan stops below `x`.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        let tag = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("x", Tag::Long(5)),
            // No "y": inserted from the stored position.
            ("ya", Tag::Int(95)),
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(97)),
            ("{", Tag::Int(96)),
        ]);
        store.set_pending_at(BlockPos::new(5, 64, 3), Tag::Compound(tag));
        // No axis keys at all, only post-`z` entries: all three axes
        // are inserted and the post-`z` entries survive untouched.
        let bare = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:beehive"))),
            ("zz", Tag::Int(97)),
            ("{", Tag::Int(96)),
        ]);
        store.set_pending_at(BlockPos::new(6, 64, 6), Tag::Compound(bare));
        let expected = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("x", Tag::Int(5)),
            ("y", Tag::Int(64)),
            ("ya", Tag::Int(95)),
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(97)),
            ("{", Tag::Int(96)),
        ]);
        let expected_bare = compound(&[
            ("id", Tag::String(JavaString::from("minecraft:beehive"))),
            ("x", Tag::Int(6)),
            ("y", Tag::Int(64)),
            ("z", Tag::Int(6)),
            ("zz", Tag::Int(97)),
            ("{", Tag::Int(96)),
        ]);
        assert_eq!(
            store.into_pending_compounds(),
            vec![([5, 64, 3], expected), ([6, 64, 6], expected_bare)]
        );
    }

    #[test]
    fn slot_index_names_the_live_order_entry_after_compaction() {
        // The compounds live in the order slots and the map only indexes
        // them, so after compaction every indexed slot must name the live
        // entry for its own position, the index and the live slots must
        // agree in count, and the drain must yield exactly those records
        // in write order.
        fn marked(x: i32, marker: i32) -> Tag {
            let mut tag = at_compound(x, 64, x);
            tag.insert(JavaString::from("marker"), Tag::Int(marker));
            Tag::Compound(tag)
        }
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 1..=8 {
            store.set_pending_at(BlockPos::new(x, 64, x), marked(x, x));
        }
        // Rewriting one position past the compaction threshold rebuilds
        // the order list; then remove and rewrite across the rebuilt slots.
        for _ in 0..256 {
            store.set_pending_at(BlockPos::new(1, 64, 1), marked(1, 10));
        }
        assert!(store.remove(BlockPos::new(3, 64, 3)));
        store.set_pending_at(BlockPos::new(2, 64, 2), marked(2, 20));
        assert_eq!(
            store.pending.len(),
            store.pending_order.iter().flatten().count()
        );
        for (position, slot) in &store.pending {
            assert_eq!(
                store.pending_order[*slot].as_ref().map(|(pos, _)| *pos),
                Some(*position),
                "slot {slot} does not name its indexed position"
            );
        }
        let out = store.into_pending_compounds();
        let drained: Vec<([i32; 3], Option<&Tag>)> = out
            .iter()
            .map(|(pos, tag)| (*pos, tag.get(&JavaString::from("marker"))))
            .collect();
        assert_eq!(
            drained,
            vec![
                ([4, 64, 4], Some(&Tag::Int(4))),
                ([5, 64, 5], Some(&Tag::Int(5))),
                ([6, 64, 6], Some(&Tag::Int(6))),
                ([7, 64, 7], Some(&Tag::Int(7))),
                ([8, 64, 8], Some(&Tag::Int(8))),
                ([1, 64, 1], Some(&Tag::Int(10))),
                ([2, 64, 2], Some(&Tag::Int(20))),
            ]
        );
    }

    #[test]
    fn mass_removal_compacts_in_place_and_absent_removes_change_nothing() {
        // Compaction triggered by removals (not rewrites) rebuilds the
        // order list in place, retaining its capacity for the writes that
        // follow instead of allocating an exactly-sized list the next
        // push immediately reallocates. Absent removes — the decoration
        // region's per-changed-block call — tombstone nothing and must
        // leave the list untouched.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 0..128 {
            store.set_pending_at(BlockPos::new(x, 64, x), at(x, 64, x));
        }
        let capacity = store.pending_order.capacity();
        assert!(capacity >= 128);
        for x in 0..120 {
            assert!(store.remove(BlockPos::new(x, 64, x)));
            // Interleaved absent removes: already-removed and never-held.
            assert!(!store.remove(BlockPos::new(x, 64, x)));
            assert!(!store.remove(BlockPos::new(1_000 + x, 64, x)));
        }
        assert!(
            store.pending_order.len() <= 64,
            "order list kept {} slots for 8 live records",
            store.pending_order.len()
        );
        assert_eq!(
            store.pending_order.capacity(),
            capacity,
            "compaction reallocated instead of rebuilding in place"
        );
        assert_eq!(store.pending.len(), 8);
        for (position, slot) in &store.pending {
            assert_eq!(
                store.pending_order[*slot].as_ref().map(|(pos, _)| *pos),
                Some(*position),
                "slot {slot} does not name its indexed position"
            );
        }
        // Writes after the compaction reuse the retained capacity and
        // still drain in exact write order.
        store.set_pending_at(BlockPos::new(200, 64, 200), at(200, 64, 200));
        assert_eq!(store.pending_order.capacity(), capacity);
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        let mut expected: Vec<[i32; 3]> = (120..128).map(|x| [x, 64, x]).collect();
        expected.push([200, 64, 200]);
        assert_eq!(positions, expected);
    }

    #[test]
    fn reverse_coordinate_scan_skips_near_misses_and_stops_below_x() {
        // Axes are the compound's last keys, so both coordinate passes
        // scan from the end: near-misses above `x` (`xa` between `x`
        // and `y`, `ya`, `zz`) must be skipped without stopping the
        // scan, keys below `x` (`w`, `id`, the empty key) end it, and
        // a missing axis reads as 0 / is inserted, never picked up
        // from a near-miss.
        let tag = compound(&[
            ("", Tag::Int(90)),
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("w", Tag::Int(91)),
            ("x", Tag::Long(5)),
            ("xa", Tag::Int(92)),
            // No "y": reads as 0, inserted from the stored position.
            ("ya", Tag::Int(93)),
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(94)),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &tag),
            BlockPos::new(5, 0, 3)
        );
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        store.set_pending_at(BlockPos::new(5, 64, 3), Tag::Compound(tag));
        let expected = compound(&[
            ("", Tag::Int(90)),
            ("id", Tag::String(JavaString::from("minecraft:chest"))),
            ("w", Tag::Int(91)),
            ("x", Tag::Int(5)),
            ("xa", Tag::Int(92)),
            ("y", Tag::Int(64)),
            ("ya", Tag::Int(93)),
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(94)),
        ]);
        assert_eq!(store.into_pending_compounds(), vec![([5, 64, 3], expected)]);
    }

    #[test]
    fn relocation_warning_uses_vanilla_position_forms() {
        // The warning `position_from_compound` logs when a pending write
        // names another chunk (the mod-generator caller path): block
        // positions in `BlockPos{x=…, y=…, z=…}` form, the chunk as
        // `[x, z]`, so the three coordinates are not mistaken for one
        // another in the log.
        let chunk = ChunkPos::new(-2, 5);
        let from = BlockPos::new(37, 70, -3);
        let moved = position_from_compound(chunk, &at_compound(37, 70, -3));
        assert_eq!(
            relocation_warning("minecraft:chest", from, chunk, moved),
            "Block entity minecraft:chest at BlockPos{x=37, y=70, z=-3} is out of bounds \
             for chunk [-2, 5], moving to BlockPos{x=-27, y=70, z=93}"
        );
    }

    #[test]
    fn caller_resolved_position_is_kept_as_given() {
        // The decoration region's store is built for the centre chunk but
        // holds all nine chunks' records: a neighbour's position must not
        // be relocated into the centre chunk.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        store.set_pending_at(BlockPos::new(37, 70, -3), at(37, 70, -3));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(positions, vec![[37, 70, -3]]);
    }

    #[test]
    fn remove_from_empty_store_is_absent_and_store_stays_usable() {
        // The empty-store fast path in `take_pending` (the decoration
        // region removes at every changed block, often with nothing
        // pending): removes report absent, a non-compound overwrite
        // likewise clears nothing, and the store still accepts, removes,
        // and re-accepts records across the empty transitions.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for pos in [
            BlockPos::new(0, 64, 0),
            BlockPos::new(-37, -64, 37),
            BlockPos::new(i32::MAX, i32::MIN, i32::MAX),
        ] {
            assert!(!store.remove(pos));
        }
        store.set_pending_at(BlockPos::new(1, 64, 1), Tag::Int(1));
        assert!(store.is_empty());
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        assert!(store.remove(BlockPos::new(1, 64, 1)));
        assert!(store.is_empty());
        assert!(!store.remove(BlockPos::new(1, 64, 1)), "empty again");
        store.set_pending_at(BlockPos::new(2, 64, 2), at(2, 64, 2));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        assert_eq!(positions, vec![[2, 64, 2]]);
    }

    #[test]
    fn each_single_present_axis_sets_only_its_own_found_bit() {
        // The normalization pass tracks found axes as one bit each: a
        // compound carrying only one axis (mistyped, so it is rewritten
        // in place) must insert exactly the other two axes from the
        // stored position. A bit assigned to the wrong axis would skip
        // inserting a missing axis (draining a compound that names no
        // coordinate for it) or reinsert the present one, for each of
        // the three single-axis shapes.
        for (present, position) in [
            ("x", BlockPos::new(5, 64, 3)),
            ("y", BlockPos::new(6, 65, 4)),
            ("z", BlockPos::new(7, 66, 5)),
        ] {
            let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
            let tag = compound(&[
                ("id", Tag::String(JavaString::from("minecraft:chest"))),
                (present, Tag::Long(-1)),
            ]);
            store.set_pending_at(position, Tag::Compound(tag));
            assert_eq!(
                store.into_pending_compounds(),
                vec![(
                    [position.x, position.y, position.z],
                    at_compound(position.x, position.y, position.z)
                )],
                "only {present} present"
            );
        }
    }

    #[test]
    fn each_single_present_axis_reads_only_its_own_coordinate() {
        // The coordinate read tracks found axes as one bit each and
        // writes through the matched axis's own slot: a compound
        // carrying only one axis must read the other two as 0. A bit
        // or slot assigned to the wrong axis would move the present
        // coordinate onto another axis (or stop the scan early and
        // miss a later axis), for each single-axis shape.
        for (present, value, expected) in [
            ("x", 5, BlockPos::new(5, 0, 0)),
            ("y", 64, BlockPos::new(0, 64, 0)),
            ("z", 3, BlockPos::new(0, 0, 3)),
        ] {
            let tag = compound(&[
                ("id", Tag::String(JavaString::from("minecraft:chest"))),
                (present, Tag::Int(value)),
            ]);
            assert_eq!(
                position_from_compound(ChunkPos::new(0, 0), &tag),
                expected,
                "only {present} present"
            );
        }
        // Two axes present with a near-miss above them: the scan must
        // not stop at the near-miss, and the missing axis stays 0.
        let tag = compound(&[
            ("x", Tag::Int(5)),
            ("z", Tag::Int(3)),
            ("zz", Tag::Int(94)),
        ]);
        assert_eq!(
            position_from_compound(ChunkPos::new(0, 0), &tag),
            BlockPos::new(5, 0, 3)
        );
    }

    #[test]
    fn tail_tombstone_compaction_keeps_unmoved_prefix_indexed() {
        // Compaction leaves the live prefix before the first tombstone
        // in place without re-hashing it: its stored slots must still
        // name their own entries afterwards, or the next remove/rewrite
        // of a prefix position would tombstone the wrong slot.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 0..128 {
            store.set_pending_at(BlockPos::new(x, 64, x), at(x, 64, x));
        }
        // Removing the tail (and one more) crosses the compaction bound
        // (128 slots > 2 * 63 live) with every survivor in the unmoved
        // prefix 0..63 and all tombstones after it.
        for x in 63..128 {
            assert!(store.remove(BlockPos::new(x, 64, x)));
        }
        assert_eq!(store.pending_order.len(), 63);
        assert_eq!(store.pending.len(), 63);
        for (position, slot) in &store.pending {
            assert_eq!(
                store.pending_order[*slot].as_ref().map(|(pos, _)| *pos),
                Some(*position),
                "slot {slot} does not name its indexed position"
            );
        }
        // Remove and rewrite inside the unmoved prefix, then drain:
        // survivors keep write order, the rewrite moves to the end.
        assert!(store.remove(BlockPos::new(0, 64, 0)));
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        let mut expected: Vec<[i32; 3]> = (2..63).map(|x| [x, 64, x]).collect();
        expected.push([1, 64, 1]);
        assert_eq!(positions, expected);
    }

    #[test]
    fn interleaved_tombstone_compaction_reindexes_every_moved_slot() {
        // Tombstones interleaved with survivors (not just a dead tail):
        // compaction moves almost every live slot, so each moved record's
        // index must be rewritten to its new slot and capacity retained.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 0..160 {
            store.set_pending_at(BlockPos::new(x, 64, x), at(x, 64, x));
        }
        let capacity = store.pending_order.capacity();
        for x in (0..128).filter(|x| x % 4 != 3) {
            assert!(store.remove(BlockPos::new(x, 64, x)));
        }
        assert_eq!(store.pending.len(), 64);
        assert_eq!(store.pending_order.capacity(), capacity);
        for (position, slot) in &store.pending {
            assert_eq!(
                store.pending_order[*slot].as_ref().map(|(pos, _)| *pos),
                Some(*position),
                "slot {slot} does not name its indexed position"
            );
        }
        // Remove/rewrite moved survivors across the rebuilt slots, then
        // drain: survivors keep write order, the rewrite moves to the end.
        assert!(store.remove(BlockPos::new(3, 64, 3)));
        store.set_pending_at(BlockPos::new(7, 64, 7), at(7, 64, 7));
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        let mut expected: Vec<[i32; 3]> = (11..128)
            .filter(|x| x % 4 == 3)
            .chain(128..160)
            .map(|x| [x, 64, x])
            .collect();
        expected.push([7, 64, 7]);
        assert_eq!(positions, expected);
    }

    #[test]
    fn compaction_triggers_exactly_past_the_floor_and_twice_live() {
        // The guard triggers only past both bounds — 64 slots and
        // tombstones outnumbering live records — so sitting exactly on
        // either bound must not compact, and one step past both must.
        // Floor bound, one live record rewritten: 64 slots stay, the
        // 65th write compacts back to the single live slot.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for _ in 0..64 {
            store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        }
        assert_eq!(store.pending_order.len(), 64);
        assert_eq!(store.pending.len(), 1);
        store.set_pending_at(BlockPos::new(1, 64, 1), at(1, 64, 1));
        assert_eq!(store.pending_order.len(), 1);
        // Twice-live bound above the floor: 80 slots with 40 live is
        // exactly twice live, so no compaction; one more removal makes
        // tombstones (41) outnumber live (39) and compacts to 39.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 0..80 {
            store.set_pending_at(BlockPos::new(x, 64, x), at(x, 64, x));
        }
        for x in 0..40 {
            assert!(store.remove(BlockPos::new(x, 64, x)));
        }
        assert_eq!(store.pending_order.len(), 80);
        assert_eq!(store.pending.len(), 40);
        assert!(store.remove(BlockPos::new(40, 64, 40)));
        assert_eq!(store.pending_order.len(), 39);
        assert_eq!(store.pending.len(), 39);
        // Tombstones outnumbering live at or under the floor still do
        // not compact: 64 slots with 31 live stay until a rewrite
        // pushes past the floor, then compact to the 31 live slots.
        let mut store = PendingBlockEntities::new(ChunkPos::new(0, 0));
        for x in 0..64 {
            store.set_pending_at(BlockPos::new(x, 64, x), at(x, 64, x));
        }
        for x in 0..33 {
            assert!(store.remove(BlockPos::new(x, 64, x)));
        }
        assert_eq!(store.pending_order.len(), 64);
        assert_eq!(store.pending.len(), 31);
        store.set_pending_at(BlockPos::new(63, 64, 63), at(63, 64, 63));
        assert_eq!(store.pending_order.len(), 31);
        for (position, slot) in &store.pending {
            assert_eq!(
                store.pending_order[*slot].as_ref().map(|(pos, _)| *pos),
                Some(*position),
                "slot {slot} does not name its indexed position"
            );
        }
        let out = store.into_pending_compounds();
        let positions: Vec<[i32; 3]> = out.iter().map(|(p, _)| *p).collect();
        let mut expected: Vec<[i32; 3]> = (33..63).map(|x| [x, 64, x]).collect();
        expected.push([63, 64, 63]);
        assert_eq!(positions, expected);
    }
}

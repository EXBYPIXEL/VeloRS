//! Iteration order of fastutil's `LongOpenHashSet`, which vanilla uses for
//! structure references. Placing a structure's pieces consumes one shared
//! random stream, so starts must be visited in the set's order.

const PHI: i64 = 0x9E37_79B9_7F4A_7C15_u64 as i64;

fn mix(key: i64) -> usize {
    let mut h = key.wrapping_mul(PHI);
    h ^= ((h as u64) >> 32) as i64;
    (h ^ (((h as u64) >> 16) as i64)) as i32 as u32 as usize
}

// Load factor 0.75, in integers: ceil(expected / 0.75) and ceil(n * 0.75)
// for the power-of-two table sizes used here.
fn array_size(expected: usize) -> usize {
    expected
        .saturating_mul(4)
        .div_ceil(3)
        .next_power_of_two()
        .max(2)
}

fn max_fill(n: usize) -> usize {
    (n - n / 4).min(n - 1)
}

/// Indices of `keys` (distinct, in insertion order) in the order a default
/// `LongOpenHashSet` holding them iterates: the zero key first, then the table
/// from its last slot down to its first.
pub fn iteration_order(keys: &[i64]) -> Vec<usize> {
    // Zero to four references need no table at all: a lone key is
    // trivially first, a zero key still precedes the other keys, and
    // nonzero keys are ordered by their probed slots in the default
    // 32-slot table (each probing past earlier keys on a collision,
    // wrapping from slot 31 to slot 0). This skips zeroing the stack
    // slot array and draining the occupancy mask for the smallest
    // reference sets. Two zero keys cannot occur for distinct input;
    // they fall through to the general path unchanged.
    match keys {
        [] => return Vec::new(),
        [_] => return vec![0],
        [first, second] if (*first == 0) != (*second == 0) => {
            return if *first == 0 { vec![0, 1] } else { vec![1, 0] };
        }
        [first, second] if *first != 0 && *second != 0 => {
            debug_assert_eq!(array_size(16), 32);
            let first_pos = mix(*first) & 31;
            let mut second_pos = mix(*second) & 31;
            if second_pos == first_pos {
                second_pos = (second_pos + 1) & 31;
            }
            return if first_pos > second_pos {
                vec![0, 1]
            } else {
                vec![1, 0]
            };
        }
        _ => {}
    }
    // Three or four references: probe each nonzero key past the at
    // most three slots already taken, then order the placed keys by
    // descending slot with a compare-swap network. Slot and index pack
    // into one byte (slot in the high five bits, index in the low
    // two), so the network swaps single bytes and descending packed
    // order is descending slot order. Occupancy is a bitmask, as in
    // the path below, so each probe step tests one bit instead of
    // rescanning every placed byte. The result Vec is built in one
    // allocation with no capacity-checked pushes. A second zero key
    // bails out to the path below unchanged.
    if keys.len() <= 4 {
        debug_assert_eq!(array_size(16), 32);
        let mut placed = [0u8; 4];
        let mut occupied: u32 = 0;
        let mut count = 0;
        let mut zero_index = None;
        let mut single_zero = true;
        for (index, &key) in keys.iter().enumerate() {
            if key == 0 {
                if zero_index.is_some() {
                    single_zero = false;
                    break;
                }
                zero_index = Some(index);
            } else {
                let mut pos = mix(key) & 31;
                while occupied & (1u32 << pos) != 0 {
                    pos = (pos + 1) & 31;
                }
                occupied |= 1u32 << pos;
                placed[count] = ((pos << 2) | index) as u8;
                count += 1;
            }
        }
        if single_zero {
            // Only counts 2..=4 reach here: shorter inputs returned
            // above, and a second zero key set `single_zero` false.
            if placed[0] < placed[1] {
                placed.swap(0, 1);
            }
            if count == 4 {
                if placed[2] < placed[3] {
                    placed.swap(2, 3);
                }
                if placed[0] < placed[2] {
                    placed.swap(0, 2);
                }
                if placed[1] < placed[3] {
                    placed.swap(1, 3);
                }
                if placed[1] < placed[2] {
                    placed.swap(1, 2);
                }
            } else if count == 3 {
                if placed[0] < placed[2] {
                    placed.swap(0, 2);
                }
                if placed[1] < placed[2] {
                    placed.swap(1, 2);
                }
            }
            let index = |slot: usize| usize::from(placed[slot] & 3);
            return match zero_index {
                Some(zero) if count == 3 => vec![zero, index(0), index(1), index(2)],
                Some(zero) => vec![zero, index(0), index(1)],
                None if count == 4 => vec![index(0), index(1), index(2), index(3)],
                None => vec![index(0), index(1), index(2)],
            };
        }
    }
    // Up to maxFill of the default table (24 keys) the set never rehashes,
    // which covers the usual handful of same-structure references: record
    // each key's probed slot on the stack instead of allocating and then
    // scanning a 32-slot table. Slots are distinct, so descending slot
    // order is exactly the table's reverse iteration, and the zero key
    // (which fastutil stores outside the table) still comes first.
    let default_n = array_size(16);
    if keys.len() <= max_fill(default_n) {
        debug_assert_eq!(max_fill(default_n), 24);
        debug_assert_eq!(default_n, 32);
        let mask = default_n - 1;
        // Occupancy as a bitmask: probing checks one bit instead of
        // rescanning every earlier slot on each step. Draining the mask
        // from its highest set bit then visits occupied slots in exactly
        // descending order in O(keys) bit operations, with no sort and no
        // scan of the empty slots between them.
        let mut occupied: u32 = 0;
        let mut slot_index = [0u8; 32];
        let mut zero_index = None;
        for (index, &key) in keys.iter().enumerate() {
            if key == 0 {
                zero_index = Some(index);
            } else {
                let mut pos = mix(key) & mask;
                while occupied & (1u32 << pos) != 0 {
                    pos = (pos + 1) & mask;
                }
                occupied |= 1u32 << pos;
                slot_index[pos] = index as u8;
            }
        }
        // Drain into a stack array and copy it into the result in one
        // allocation, instead of a capacity-checked push per key.
        // `len` ends at `keys.len()`, or one less when a duplicate
        // zero key overwrote `zero_index` above.
        let mut order = [0usize; 24];
        let mut len = 0;
        if let Some(zero) = zero_index {
            order[0] = zero;
            len = 1;
        }
        while occupied != 0 {
            let pos = 31 - occupied.leading_zeros() as usize;
            order[len] = slot_index[pos] as usize;
            len += 1;
            occupied ^= 1u32 << pos;
        }
        return order[..len].to_vec();
    }
    // Each slot packs the key's 32-bit hash above its index, so a
    // rehash probes from the stored hash instead of recomputing
    // `mix` (and reloading the key) for every entry at every growth.
    // `u64::MAX` marks an empty slot: the index half of a real entry
    // is at most `keys.len() - 1`, so it is never all ones under the
    // bound below and a packed entry cannot alias the sentinel.
    assert!(keys.len() <= u32::MAX as usize);
    const EMPTY: u64 = u64::MAX;
    let mut n = default_n;
    // Growth stops at the smallest table whose maxFill reaches
    // `keys.len()`, which is `array_size(keys.len())`, so both
    // buffers take their final capacity up front: the spare (the
    // previous table's allocation, kept across rehashes) then never
    // reallocates while being refilled at each growth, instead of
    // growing by one doubling per rehash as the old spare did.
    let final_n = array_size(keys.len());
    let mut table: Vec<u64> = Vec::with_capacity(final_n);
    table.resize(n, EMPTY);
    let mut spare: Vec<u64> = Vec::with_capacity(final_n);
    let mut contains_zero = None;
    let mut size = 0;
    let mut limit = max_fill(n);
    for (index, &key) in keys.iter().enumerate() {
        if key == 0 {
            contains_zero = Some(index);
        } else {
            let mask = n - 1;
            let hash = mix(key);
            let mut pos = hash & mask;
            while table[pos] != EMPTY {
                pos = (pos + 1) & mask;
            }
            table[pos] = ((hash as u64) << 32) | index as u64;
        }
        size += 1;
        // fastutil's `if (size++ >= maxFill)` compares the size from before
        // this insertion, so the table grows only once size passes maxFill:
        // 24 keys still sit in the default 32 slots, the 25th rehashes.
        if size > limit {
            let new_n = array_size(size + 1);
            let mask = new_n - 1;
            spare.clear();
            spare.resize(new_n, EMPTY);
            for &slot in table.iter().rev() {
                if slot == EMPTY {
                    continue;
                }
                let mut pos = (slot >> 32) as usize & mask;
                while spare[pos] != EMPTY {
                    pos = (pos + 1) & mask;
                }
                spare[pos] = slot;
            }
            std::mem::swap(&mut table, &mut spare);
            n = new_n;
            limit = max_fill(n);
        }
    }
    let mut order = Vec::with_capacity(keys.len());
    order.extend(contains_zero);
    order.extend(
        table
            .iter()
            .rev()
            .copied()
            .filter(|&slot| slot != EMPTY)
            .map(|slot| slot as u32 as usize),
    );
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_zero_keys() {
        assert_eq!(iteration_order(&[]), Vec::<usize>::new());
        assert_eq!(iteration_order(&[5]), vec![0]);
        assert_eq!(iteration_order(&[7, 0]), vec![1, 0]);
    }

    #[test]
    fn one_and_two_keys_without_table() {
        // Regression for the no-table shortcut. Home slots in the
        // default 32-slot table: 4 -> 5, 26 -> 6, 27 -> 5, 62 -> 31,
        // 63 -> 31.
        assert_eq!(iteration_order(&[0]), vec![0]);
        assert_eq!(iteration_order(&[-1]), vec![0]);
        // The zero key precedes the other key from either position.
        assert_eq!(iteration_order(&[0, 4]), vec![0, 1]);
        assert_eq!(iteration_order(&[4, 0]), vec![1, 0]);
        // Descending slot order, whichever key was inserted first.
        assert_eq!(iteration_order(&[4, 26]), vec![1, 0]);
        assert_eq!(iteration_order(&[26, 4]), vec![0, 1]);
        // A home-slot collision probes the second key one slot past
        // the first, so it is visited first...
        assert_eq!(iteration_order(&[4, 27]), vec![1, 0]);
        // ...unless that probe wraps from slot 31 to slot 0, in which
        // case the wrapped key is visited last.
        assert_eq!(iteration_order(&[62, 63]), vec![0, 1]);
        // Two zero keys are outside the distinct-input contract; the
        // shortcut must leave the general path's result unchanged.
        assert_eq!(iteration_order(&[0, 0]), vec![1]);
        for keys in [[0, 4], [4, 0], [4, 26], [26, 4], [4, 27], [62, 63], [0, 0]] {
            assert_eq!(iteration_order(&keys), reference_order(&keys), "{keys:?}");
        }
    }

    #[test]
    fn three_keys_without_table() {
        // Regression for the three-key no-table shortcut. Home slots in
        // the default 32-slot table: 1 -> 17, 4 -> 5, 26 -> 6, 27 -> 5,
        // 68 -> 5, 62 -> 31, 63 -> 31, 114 -> 31.
        // Descending slot order in every insertion permutation shape,
        // including the largest slot in the middle.
        assert_eq!(iteration_order(&[4, 26, 1]), vec![2, 1, 0]);
        assert_eq!(iteration_order(&[1, 26, 4]), vec![0, 1, 2]);
        assert_eq!(iteration_order(&[26, 1, 4]), vec![1, 0, 2]);
        // A triple home-slot collision probes to slots 5, 6, 7.
        assert_eq!(iteration_order(&[4, 27, 68]), vec![2, 1, 0]);
        // The third key probes past both taken slots (5 then 6) to 7.
        assert_eq!(iteration_order(&[4, 26, 27]), vec![2, 1, 0]);
        assert_eq!(iteration_order(&[26, 4, 27]), vec![2, 0, 1]);
        // Probing wraps from slot 31 to 0 and 1, so the wrapped keys
        // are visited after the key still sitting in slot 31.
        assert_eq!(iteration_order(&[62, 63, 114]), vec![0, 2, 1]);
        // The zero key precedes the other two from every position.
        assert_eq!(iteration_order(&[0, 4, 26]), vec![0, 2, 1]);
        assert_eq!(iteration_order(&[4, 0, 26]), vec![1, 2, 0]);
        assert_eq!(iteration_order(&[4, 26, 0]), vec![2, 1, 0]);
        assert_eq!(iteration_order(&[0, 62, 63]), vec![0, 1, 2]);
        assert_eq!(iteration_order(&[62, 0, 63]), vec![1, 0, 2]);
        // Two zero keys are outside the distinct-input contract; the
        // shortcut must leave the general path's result unchanged.
        assert_eq!(iteration_order(&[0, 0, 4]), vec![1, 2]);
        assert_eq!(iteration_order(&[4, 0, 0]), vec![2, 0]);
        // Every ordered triple of distinct keys from a pool covering
        // the zero key, collisions, wrap slots, and a negative key
        // must match the table reference exactly.
        let pool = [0i64, 1, 4, 26, 27, 51, 62, 63, 114, -1];
        for &a in &pool {
            for &b in &pool {
                for &c in &pool {
                    if a != b && b != c && a != c {
                        let keys = [a, b, c];
                        assert_eq!(iteration_order(&keys), reference_order(&keys), "{keys:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn four_keys_without_table() {
        // Regression for the four-key no-table shortcut. Home slots in
        // the default 32-slot table: 1 -> 17, 4 -> 5, 5 -> 23, 26 -> 6,
        // 27 -> 5, 68 -> 5, 91 -> 5, 62 -> 31, 63 -> 31, 114 -> 31,
        // 124 -> 31.
        // Descending slot order, including the largest slot in the
        // middle and in first position.
        assert_eq!(iteration_order(&[4, 26, 5, 1]), vec![2, 3, 1, 0]);
        assert_eq!(iteration_order(&[1, 5, 26, 4]), vec![1, 0, 2, 3]);
        // A quadruple home-slot collision probes to slots 5, 6, 7, 8.
        assert_eq!(iteration_order(&[4, 27, 68, 91]), vec![3, 2, 1, 0]);
        // Later keys probe past every taken slot, not just their home.
        assert_eq!(iteration_order(&[4, 26, 27, 68]), vec![3, 2, 1, 0]);
        assert_eq!(iteration_order(&[26, 4, 27, 5]), vec![3, 2, 0, 1]);
        // Probing wraps from slot 31 to 0, 1, and 2, so the wrapped
        // keys are visited after the key still sitting in slot 31, in
        // reverse wrap order.
        assert_eq!(iteration_order(&[62, 63, 114, 124]), vec![0, 3, 2, 1]);
        // The zero key precedes the other three from every position.
        assert_eq!(iteration_order(&[0, 4, 26, 1]), vec![0, 3, 2, 1]);
        assert_eq!(iteration_order(&[4, 26, 1, 0]), vec![3, 2, 1, 0]);
        assert_eq!(iteration_order(&[4, 0, 62, 63]), vec![1, 2, 0, 3]);
        // Two zero keys are outside the distinct-input contract; the
        // shortcut must leave the general path's result unchanged.
        assert_eq!(iteration_order(&[0, 0, 4, 26]), vec![1, 3, 2]);
        assert_eq!(iteration_order(&[4, 26, 0, 0]), vec![3, 1, 0]);
        // Every ordered quadruple of distinct keys from a pool
        // covering the zero key, collisions, wrap slots, and a
        // negative key must match the table reference exactly.
        let pool = [0i64, 1, 4, 26, 27, 51, 62, 63, 114, -1];
        for &a in &pool {
            for &b in &pool {
                for &c in &pool {
                    for &d in &pool {
                        if a != b && a != c && a != d && b != c && b != d && c != d {
                            let keys = [a, b, c, d];
                            assert_eq!(
                                iteration_order(&keys),
                                reference_order(&keys),
                                "{keys:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn bitmask_probe_past_wrapped_and_home_slots() {
        // Regression for probing with an occupancy bitmask in the
        // three/four-key path (and draining into a stack array in
        // the five-to-24 path): a probe must skip slots taken by
        // wrapping past slot 31 and slots that are another key's
        // home, not just home-slot collisions. Home slots: 62 -> 31,
        // 63 -> 31, 51 -> 0, 37 -> 1.
        // Slots: 62 -> 31, 63 wraps to 0, 51 probes 0 -> 1, 37
        // probes 1 -> 2; descending order is 31, 2, 1, 0.
        assert_eq!(iteration_order(&[62, 63, 51, 37]), vec![0, 3, 2, 1]);
        // Slots: 51 -> 0, 37 -> 1, 62 -> 31, 63 probes 31 -> 0 -> 1
        // -> 2; descending order is 31, 2, 1, 0.
        assert_eq!(iteration_order(&[51, 37, 62, 63]), vec![2, 3, 1, 0]);
        // The zero key still precedes the wrapped chain.
        assert_eq!(iteration_order(&[0, 62, 63, 51]), vec![0, 1, 3, 2]);
        assert_eq!(iteration_order(&[62, 63, 51]), vec![0, 2, 1]);
        // The same chain in the five-to-24 path, with a duplicate
        // zero key dropping one entry from the drained array.
        let keys = [62, 63, 51, 37, 4, 26];
        assert_eq!(iteration_order(&keys), reference_order(&keys));
        let keys = [0, 62, 63, 51, 37, 0];
        assert_eq!(iteration_order(&keys), vec![5, 1, 4, 3, 2]);
        assert_eq!(iteration_order(&keys), reference_order(&keys));
        for keys in [
            [62, 63, 51, 37],
            [51, 37, 62, 63],
            [0, 62, 63, 51],
            [37, 51, 63, 62],
        ] {
            assert_eq!(iteration_order(&keys), reference_order(&keys), "{keys:?}");
        }
    }

    #[test]
    fn packed_chunk_keys_without_rehash() {
        // Chunk positions packed as `x | z << 32`, as the caller builds
        // them: the zero key, negative coordinates, and a home-slot
        // collision (indices 2 and 10) that probing must resolve. Twelve
        // keys stay in the default table, so this pins the no-rehash
        // order the stack path must reproduce exactly.
        let keys: Vec<i64> = [
            (0, 0),
            (-1, 0),
            (0, -1),
            (-8, 3),
            (5, -7),
            (12, 12),
            (-13, -2),
            (3, 3),
            (3, -4),
            (-3, 4),
            (100, -100),
            (-100, 100),
        ]
        .iter()
        .map(|&(x, z)| i64::from(x as u32) | (i64::from(z as u32) << 32))
        .collect();
        assert_eq!(
            iteration_order(&keys),
            vec![0, 10, 2, 5, 4, 1, 3, 9, 11, 7, 8, 6]
        );
    }

    #[test]
    fn rehashes_only_after_size_passes_max_fill() {
        // fastutil compares the pre-insertion size (`size++ >= maxFill`),
        // so 24 keys (= maxFill of the default 32-slot table) have not
        // rehashed yet; the 25th insertion grows the table to 64 slots.
        // Rehashing one insertion early visits the 24 keys in another order.
        let keys: Vec<i64> = (1..=24).collect();
        assert_eq!(
            iteration_order(&keys),
            vec![
                20, 19, 21, 15, 14, 13, 4, 8, 5, 23, 18, 0, 17, 10, 9, 16, 6, 7, 2, 11, 3, 22,
                12, 1
            ]
        );
        let keys: Vec<i64> = (1..=25).collect();
        assert_eq!(
            iteration_order(&keys),
            vec![
                24, 14, 9, 11, 2, 17, 16, 12, 1, 20, 19, 21, 4, 13, 15, 8, 5, 23, 18, 0, 10, 6,
                7, 3, 22
            ]
        );
    }

    /// Straightforward table simulation with no fast path: the reference
    /// the stack/bitmask path and the sentinel table must both match.
    fn reference_order(keys: &[i64]) -> Vec<usize> {
        let mut n = array_size(16);
        let mut table: Vec<Option<usize>> = vec![None; n];
        let mut contains_zero = None;
        let mut size = 0;
        let mut limit = max_fill(n);
        for (index, &key) in keys.iter().enumerate() {
            if key == 0 {
                contains_zero = Some(index);
            } else {
                let mask = n - 1;
                let mut pos = mix(key) & mask;
                while table[pos].is_some() {
                    pos = (pos + 1) & mask;
                }
                table[pos] = Some(index);
            }
            size += 1;
            if size > limit {
                let new_n = array_size(size + 1);
                let mut grown: Vec<Option<usize>> = vec![None; new_n];
                for slot in table.iter().rev().flatten() {
                    let mask = new_n - 1;
                    let mut pos = mix(keys[*slot]) & mask;
                    while grown[pos].is_some() {
                        pos = (pos + 1) & mask;
                    }
                    grown[pos] = Some(*slot);
                }
                table = grown;
                n = new_n;
                limit = max_fill(n);
            }
        }
        let mut order = Vec::with_capacity(keys.len());
        order.extend(contains_zero);
        order.extend(table.iter().rev().flatten().copied());
        order
    }

    #[test]
    fn matches_reference_across_rehash_boundaries() {
        // Sizes straddling every growth point (24/25, 48/49, 96/97), with
        // the zero key first, last, and absent. Multiplication by an odd
        // constant is a bijection, so the generated keys stay distinct;
        // none of them is zero for these counts.
        for count in [0usize, 1, 2, 23, 24, 25, 26, 47, 48, 49, 50, 96, 97, 200] {
            let base: Vec<i64> = (0..count)
                .map(|i| (i as i64).wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64) + 3)
                .collect();
            assert_eq!(iteration_order(&base), reference_order(&base), "count {count}");
            if count > 0 {
                let mut zero_first = base.clone();
                zero_first[0] = 0;
                assert_eq!(
                    iteration_order(&zero_first),
                    reference_order(&zero_first),
                    "zero first, count {count}"
                );
                let mut zero_last = base;
                *zero_last.last_mut().unwrap() = 0;
                assert_eq!(
                    iteration_order(&zero_last),
                    reference_order(&zero_last),
                    "zero last, count {count}"
                );
                // The zero key always iterates first, even after growth.
                assert_eq!(iteration_order(&zero_last)[0], count - 1);
            }
        }
    }

    #[test]
    fn probing_wraps_past_last_slot() {
        // Keys sharing the last home slot probe forward and wrap to slot
        // 0; reverse iteration then visits the wrapped keys last, in
        // reverse wrap order. The bitmask probe must reproduce this.
        let mut keys: Vec<i64> = Vec::new();
        let mut candidate = 1i64;
        while keys.len() < 10 {
            if mix(candidate) & 31 == 31 {
                keys.push(candidate);
            }
            candidate += 1;
        }
        keys.push(0);
        assert_eq!(iteration_order(&keys), reference_order(&keys));
        // Slots: key0->31, key1->0, key2->1, ..., key9->8, zero first;
        // descending slot order is zero, 31, 8, 7, ..., 0.
        let mut expected = vec![10, 0];
        expected.extend((1..10).rev());
        assert_eq!(iteration_order(&keys), expected);
    }

    #[test]
    fn sparse_slots_drain_in_descending_order() {
        // Regression for the bitmask drain: keys landing in sparse,
        // non-adjacent home slots (with wide empty gaps and the zero key
        // in the middle) must come out in strict descending slot order,
        // exactly as the previous packed-sort path ordered them.
        let wanted = [31usize, 0, 17, 5, 23];
        let mut keys: Vec<i64> = Vec::new();
        for &slot in &wanted {
            let mut candidate = 1i64;
            while mix(candidate) & 31 != slot || keys.contains(&candidate) {
                candidate += 1;
            }
            keys.push(candidate);
        }
        keys.insert(2, 0);
        // Slots by index: 0->31, 1->0, 2=zero, 3->17, 4->5, 5->23.
        assert_eq!(iteration_order(&keys), vec![2, 0, 5, 3, 4, 1]);
        assert_eq!(iteration_order(&keys), reference_order(&keys));
    }

    #[test]
    fn many_rehashes_reuse_spare_without_stale_slots() {
        // Regression for spare-buffer reuse across growth: 1000 keys
        // rehash repeatedly (32 -> ... -> 2048 slots), so a stale slot
        // left in the recycled table would duplicate or drop a key and
        // diverge from the allocating reference. Zero sits mid-stream,
        // after several rehashes have already happened.
        let mut keys: Vec<i64> = (0..1000)
            .map(|i| (i as i64).wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64) + 3)
            .collect();
        keys[500] = 0;
        let order = iteration_order(&keys);
        assert_eq!(order, reference_order(&keys));
        assert_eq!(order[0], 500);
        let mut sorted = order;
        sorted.sort_unstable();
        assert_eq!(sorted, (0..1000).collect::<Vec<_>>());
    }

    #[test]
    fn packed_slots_and_final_capacity_match_reference() {
        // Regression for packing hash+index into each slot and
        // preallocating both buffers at the final table size:
        // rehashing from the stored hash must place every key
        // exactly where recomputing `mix` from the key would, at
        // sizes on both sides of each final-capacity step (a final
        // table of 64 slots holds 48 keys, 128 holds 96, 256 holds
        // 192), with the zero key first, in the middle, and last.
        for count in [25usize, 48, 49, 96, 97, 192, 193, 500] {
            let base: Vec<i64> = (0..count)
                .map(|i| (i as i64).wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64) + 3)
                .collect();
            for zero_at in [None, Some(0), Some(count / 2), Some(count - 1)] {
                let mut keys = base.clone();
                if let Some(at) = zero_at {
                    keys[at] = 0;
                }
                let order = iteration_order(&keys);
                assert_eq!(
                    order,
                    reference_order(&keys),
                    "count {count}, zero {zero_at:?}"
                );
                let mut sorted = order;
                sorted.sort_unstable();
                assert_eq!(sorted, (0..count).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn every_key_is_visited_once_after_growth() {
        let keys: Vec<i64> = (0..100).map(|i| i * 4_294_967_297 + 3).collect();
        let mut order = iteration_order(&keys);
        order.sort_unstable();
        assert_eq!(order, (0..100).collect::<Vec<_>>());
    }
}

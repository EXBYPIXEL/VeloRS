//! Array heap with the pinned JDK PriorityQueue's equal-key and bulk-removal
//! behavior. Equal comparator keys are observable in saved and loaded ticks.
use std::cmp::Ordering;

#[derive(Clone, Debug)]
pub(super) struct Heap<T> {
    pub(super) values: Vec<T>,
}
impl<T> Default for Heap<T> {
    fn default() -> Self {
        Self { values: Vec::new() }
    }
}
impl<T: Copy + PartialEq> Heap<T> {
    pub(super) fn peek(&self) -> Option<T> {
        self.values.first().copied()
    }
    pub(super) fn push(&mut self, value: T, compare: impl Fn(T, T) -> Ordering) {
        self.values.push(value);
        self.up(self.values.len() - 1, value, &compare);
    }
    fn up(&mut self, mut index: usize, value: T, compare: &impl Fn(T, T) -> Ordering) -> usize {
        while index > 0 {
            let parent = (index - 1) / 2;
            if compare(value, self.values[parent]) != Ordering::Less {
                break;
            }
            self.values[index] = self.values[parent];
            index = parent;
        }
        self.values[index] = value;
        index
    }
    fn down(&mut self, mut index: usize, value: T, compare: &impl Fn(T, T) -> Ordering) -> usize {
        let half = self.values.len() / 2;
        while index < half {
            let mut child = index * 2 + 1;
            let right = child + 1;
            if right < self.values.len()
                && compare(self.values[child], self.values[right]) == Ordering::Greater
            {
                child = right;
            }
            if compare(value, self.values[child]) != Ordering::Greater {
                break;
            }
            self.values[index] = self.values[child];
            index = child;
        }
        self.values[index] = value;
        index
    }
    pub(super) fn pop(&mut self, compare: impl Fn(T, T) -> Ordering) -> Option<T> {
        let first = self.peek()?;
        let last = self.values.pop().unwrap();
        if !self.values.is_empty() {
            self.down(0, last, &compare);
        }
        Some(first)
    }
    /// JDK `PriorityQueue.removeIf`, which delegates to `bulkRemove`, not to
    /// iterator removal: the predicate is tested exactly once per element in
    /// array order, survivors are compacted in their existing order, and the
    /// array is then heapified. Iterator-style removal (one `removeAt` per
    /// match, re-testing elements that sift into the cursor) leaves a
    /// different array layout for equal keys, which is observable in saved
    /// tick order, and calls a side-effecting predicate extra times.
    pub(super) fn remove_if(
        &mut self,
        mut predicate: impl FnMut(T) -> bool,
        compare: impl Fn(T, T) -> Ordering,
    ) {
        // Optimize for the initial run of survivors, as bulkRemove does; if
        // nothing matches, the layout is left untouched (no heapify).
        let mut first = 0;
        while first < self.values.len() && !predicate(self.values[first]) {
            first += 1;
        }
        if first == self.values.len() {
            return;
        }
        // Record every match before mutating, so a panicking predicate
        // leaves the heap unchanged, again as bulkRemove does.
        let mut dead = vec![false; self.values.len() - first];
        dead[0] = true;
        for index in first + 1..self.values.len() {
            if predicate(self.values[index]) {
                dead[index - first] = true;
            }
        }
        let mut write = first;
        for index in first..self.values.len() {
            if !dead[index - first] {
                self.values[write] = self.values[index];
                write += 1;
            }
        }
        self.values.truncate(write);
        // heapify(): siftDown from the last parent back to the root.
        for index in (0..self.values.len() / 2).rev() {
            let value = self.values[index];
            self.down(index, value, &compare);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (key, insertion id): the comparator sees only the key, so equal
    // keys expose the exact JDK PriorityQueue array layout, which is
    // observable in saved/loaded tick order (see module doc).
    type Item = (i32, i32);

    fn by_key(a: Item, b: Item) -> Ordering {
        a.0.cmp(&b.0)
    }

    fn heap_of(items: &[Item]) -> Heap<Item> {
        let mut heap = Heap::default();
        for &item in items {
            heap.push(item, by_key);
        }
        heap
    }

    fn assert_heap_invariant(heap: &Heap<Item>) {
        for (index, &item) in heap.values.iter().enumerate() {
            if index > 0 {
                assert!(
                    heap.values[(index - 1) / 2].0 <= item.0,
                    "parent key above child at {index}: {:?}",
                    heap.values
                );
            }
        }
        assert_eq!(heap.peek(), heap.values.first().copied());
    }

    #[test]
    fn empty_and_singleton() {
        let mut heap: Heap<Item> = Heap::default();
        assert_eq!(heap.peek(), None);
        assert_eq!(heap.pop(by_key), None);
        heap.remove_if(|_| true, by_key);
        assert!(heap.values.is_empty());

        heap.push((7, 0), by_key);
        assert_eq!(heap.peek(), Some((7, 0)));
        heap.remove_if(|item| item.1 == 0, by_key);
        assert!(heap.values.is_empty());
        assert_eq!(heap.pop(by_key), None);
    }

    #[test]
    fn equal_keys_keep_insertion_layout_and_poll_in_jdk_order() {
        // JDK siftUp stops at an equal parent (>= 0 breaks), so seven
        // equal keys stay in insertion order in the array...
        let items: Vec<Item> = (0..7).map(|id| (4, id)).collect();
        let mut heap = heap_of(&items);
        assert_eq!(heap.values, items);
        // ...but poll is not stable: each poll moves the last element
        // to the root and siftDown stops at equal children (<= 0
        // breaks), giving this exact id order.
        let drained: Vec<i32> = std::iter::from_fn(|| heap.pop(by_key))
            .map(|item| item.1)
            .collect();
        assert_eq!(drained, [0, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn mixed_keys_layout_and_drain_match_jdk_sifts() {
        let mut heap = heap_of(&[
            (5, 0),
            (3, 1),
            (5, 2),
            (3, 3),
            (1, 4),
            (5, 5),
            (3, 6),
            (1, 7),
        ]);
        // Exact array after the eight offers (equal keys never sift
        // past each other, on either the way up or down).
        assert_eq!(
            heap.values,
            [(1, 4), (1, 7), (3, 6), (3, 1), (3, 3), (5, 5), (5, 2), (5, 0)]
        );
        assert_heap_invariant(&heap);
        let drained: Vec<Item> = std::iter::from_fn(|| heap.pop(by_key)).collect();
        assert_eq!(
            drained,
            [(1, 4), (1, 7), (3, 1), (3, 3), (3, 6), (5, 0), (5, 2), (5, 5)]
        );
    }

    #[test]
    fn remove_if_removes_every_match_and_keeps_jdk_layout() {
        let mut heap = heap_of(&[
            (5, 0),
            (3, 1),
            (5, 2),
            (3, 3),
            (1, 4),
            (5, 5),
            (3, 6),
            (1, 7),
        ]);
        // bulkRemove compacts the survivors in array order
        // [(1, 4), (1, 7), (5, 5), (5, 2), (5, 0)] and heapifies;
        // no sift moves them further. Iterator removal would instead
        // leave [(1, 4), (1, 7), (5, 0), (5, 2), (5, 5)].
        heap.remove_if(|item| item.0 == 3, by_key);
        assert_eq!(heap.values, [(1, 4), (1, 7), (5, 5), (5, 2), (5, 0)]);
        assert_heap_invariant(&heap);

        // No match: layout untouched (bulkRemove returns before
        // heapifying). Every match: empty.
        heap.remove_if(|item| item.0 == 99, by_key);
        assert_eq!(heap.values, [(1, 4), (1, 7), (5, 5), (5, 2), (5, 0)]);
        heap.remove_if(|_| true, by_key);
        assert!(heap.values.is_empty());
    }

    #[test]
    fn remove_if_compacts_then_heapifies_like_jdk_bulk_remove() {
        // Survivors keep their relative array order through compaction,
        // then heapify sifts (3, 0) down past the smaller (2, 1) that
        // compaction placed under it. Removing matches one at a time
        // through an iterator would leave (3, 0) before (3, 4) here.
        let items = [(3, 0), (2, 1), (1, 2), (4, 3), (3, 4), (4, 5), (1, 6)];
        let mut heap = heap_of(&items);
        assert_eq!(
            heap.values,
            [(1, 2), (3, 0), (1, 6), (4, 3), (3, 4), (4, 5), (2, 1)]
        );
        heap.remove_if(|item| item.0 == 4, by_key);
        assert_eq!(heap.values, [(1, 2), (2, 1), (1, 6), (3, 4), (3, 0)]);
        assert_heap_invariant(&heap);

        let mut heap = heap_of(&items);
        heap.remove_if(|item| item.0 == 4 || item.1 == 1, by_key);
        assert_eq!(heap.values, [(1, 2), (3, 0), (1, 6), (3, 4)]);
        assert_heap_invariant(&heap);
    }

    #[test]
    fn remove_if_tests_each_element_exactly_once_in_array_order() {
        // bulkRemove tests the predicate once per element, in array
        // order, before expunging anything. Iterator removal re-tests
        // elements that sift into the cursor slot and tests elements
        // that sift up behind it only at the very end, so a
        // side-effecting predicate (the tick caller removes positions
        // from its membership set) would fire extra, out-of-order times.
        let items = [
            (5, 0),
            (3, 1),
            (5, 2),
            (3, 3),
            (1, 4),
            (5, 5),
            (3, 6),
            (1, 7),
        ];
        let mut heap = heap_of(&items);
        let array_order: Vec<i32> = heap.values.iter().map(|item| item.1).collect();
        let mut tested = Vec::new();
        heap.remove_if(
            |item| {
                tested.push(item.1);
                item.0 == 3
            },
            by_key,
        );
        assert_eq!(tested, array_order);
        assert_eq!(heap.values, [(1, 4), (1, 7), (5, 5), (5, 2), (5, 0)]);
        assert_heap_invariant(&heap);
    }

    #[test]
    fn interleaved_ops_preserve_multiset_and_minimum() {
        // Deterministic LCG drive: no external RNG, same sequence on
        // every run. The model is a plain Vec; the heap must hold
        // exactly the same multiset after every operation, pop a
        // minimum key, and keep the heap invariant throughout.
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as u32
        };
        let mut heap: Heap<Item> = Heap::default();
        let mut model: Vec<Item> = Vec::new();
        let mut next_id = 0;
        for step in 0..600 {
            match next() % 5 {
                0 | 1 => {
                    let item = ((next() % 9) as i32, next_id);
                    next_id += 1;
                    heap.push(item, by_key);
                    model.push(item);
                }
                2 => {
                    let popped = heap.pop(by_key);
                    match popped {
                        Some(item) => {
                            let min_key = model.iter().map(|item| item.0).min().unwrap();
                            assert_eq!(item.0, min_key, "step {step}");
                            let at = model.iter().position(|&m| m == item).unwrap();
                            model.remove(at);
                        }
                        None => assert!(model.is_empty(), "step {step}"),
                    }
                }
                3 => {
                    let residue = (next() % 3) as i32;
                    heap.remove_if(|item| item.0 % 3 == residue, by_key);
                    model.retain(|item| item.0 % 3 != residue);
                }
                _ => {
                    let min_key = model.iter().map(|item| item.0).min();
                    assert_eq!(heap.peek().map(|item| item.0), min_key, "step {step}");
                }
            }
            assert_heap_invariant(&heap);
            let mut held = heap.values.clone();
            let mut expected = model.clone();
            held.sort();
            expected.sort();
            assert_eq!(held, expected, "multiset drift at step {step}");
        }
    }
}

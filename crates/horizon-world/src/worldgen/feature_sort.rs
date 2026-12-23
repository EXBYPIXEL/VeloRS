//! Deterministic feature ordering across biome generation steps.
//!
//! Horizon copy (`FeatureSorter.buildFeaturesPerStep`): the graph
//! walk below is retained verbatim. Bedrock harmonization is only
//! the boundary around it: this module is the single owner of the
//! input caps and their accounting (`MAX_BIOMES`,
//! `MAX_STEPS_PER_BIOME`, `WORK_LIMIT`, `check_input_limits`), so
//! Bedrock adapters that must reject an oversized table before
//! interning feature names delegate here instead of mirroring the
//! literals. Production path: `worldgen::decoration`'s plan and
//! the Bedrock decoration table both order through
//! `build_features_per_step`; the per-step index it assigns is
//! the `set_feature_seed` index, so this order is generated-world
//! data, not a cosmetic list.
use horizon_core::fast_hash::{FxHashMap, FxHashSet};

/// A placed-feature object identity, assigned by the owning registry snapshot.
/// Structurally equal but separately allocated features need distinct IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FeatureIdentity(pub u32);

#[derive(Clone, Debug)]
pub struct StepFeatureData {
    features: Vec<FeatureIdentity>,
    indices: FxHashMap<FeatureIdentity, usize>,
}
impl StepFeatureData {
    pub fn features(&self) -> &[FeatureIdentity] {
        &self.features
    }
    pub fn index(&self, feature: FeatureIdentity) -> Option<usize> {
        self.indices.get(&feature).copied()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatureSortError {
    Cycle,
    WorkLimit,
    DuplicateBiome,
}
impl std::fmt::Display for FeatureSortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cycle => "feature order cycle found",
            Self::WorkLimit => "feature ordering input limit exceeded",
            Self::DuplicateBiome => "duplicate biome identity in decoration plan",
        })
    }
}
impl std::error::Error for FeatureSortError {}

/// How many steps and features, summed over every biome, one ordering takes. `FeatureSorter` has no
/// limit: this one only keeps a broken pack from sorting for minutes. A world pack with some 900
/// biomes has over 80 000, past the 65 536 this was before.
pub const WORK_LIMIT: usize = 1 << 20;
/// Most biomes one ordering accepts; past it the input is a broken
/// pack, not a world (vanilla ships under a hundred).
pub const MAX_BIOMES: usize = 8192;
/// Most decoration steps one biome may declare (vanilla has 11).
pub const MAX_STEPS_PER_BIOME: usize = 8192;

/// The cap accounting `build_features_per_step` applies, exposed
/// for adapters that hold names rather than identities and must
/// reject an oversized table before interning/cloning anything:
/// `biome_count` biomes, each yielding its steps' feature counts.
/// Charges one unit per step plus one per listed feature
/// occurrence, duplicates included, exactly as the sort does, so
/// anything accepted here is accepted there. The biomes the
/// iterator actually yields are counted against `MAX_BIOMES` as
/// well as the declared `biome_count`: empty biomes cost no work
/// units, so trusting the declared count alone let an undercount
/// (or an unbounded iterator of empty biomes) past the cap the
/// sort itself enforces.
pub fn check_input_limits<I, S>(biome_count: usize, biomes: I) -> Result<(), FeatureSortError>
where
    I: IntoIterator<Item = S>,
    S: IntoIterator<Item = usize>,
{
    if biome_count > MAX_BIOMES {
        return Err(FeatureSortError::WorkLimit);
    }
    let mut remaining = WORK_LIMIT;
    let mut actual_biomes = 0usize;
    for steps in biomes {
        actual_biomes += 1;
        if actual_biomes > MAX_BIOMES {
            return Err(FeatureSortError::WorkLimit);
        }
        let mut step_count = 0usize;
        for features in steps {
            step_count += 1;
            if step_count > MAX_STEPS_PER_BIOME {
                return Err(FeatureSortError::WorkLimit);
            }
            let cost = features.checked_add(1).ok_or(FeatureSortError::WorkLimit)?;
            remaining = remaining
                .checked_sub(cost)
                .ok_or(FeatureSortError::WorkLimit)?;
        }
    }
    Ok(())
}

/// Inputs preserve biome order, step order and each holder set's encounter order.
pub fn build_features_per_step(
    biomes: &[Vec<Vec<FeatureIdentity>>],
) -> Result<Vec<StepFeatureData>, FeatureSortError> {
    // The caps and their accounting have one owner, shared with
    // the name-holding adapters; do not restate them here.
    check_input_limits(
        biomes.len(),
        biomes.iter().map(|biome| biome.iter().map(Vec::len)),
    )?;
    type Node = (usize, usize); // Native comparator: step, then first identity index.
    let mut identities = FxHashMap::default();
    let mut encountered = Vec::new();
    // Per-identity stamp of the last (biome, step) that scheduled
    // it, parallel to `encountered`. A repeat inside one
    // biome+step is one scheduled feature (vanilla holder-set
    // semantics): fed to the graph raw it reads as a self/return
    // edge (`A A`, `A B A`) and reports a spurious `Cycle`, so
    // repeats are skipped here, keeping the first occurrence's
    // position exactly as a deduped input would. Repeats across
    // steps or biomes carry a different stamp and are kept. The
    // stamp makes the check O(1) per occurrence instead of a
    // per-biome set lookup.
    let mut scheduled_stamp: Vec<(usize, usize)> = Vec::new();
    // Per-identity cache of the last `(step, node)` resolved,
    // parallel to `encountered` (`u32::MAX` step = none yet;
    // steps are capped far below that). A node is fully
    // determined by `(step, identity)`, and a feature normally
    // lives in one decoration step across every biome, so a
    // repeat in that step reuses the cached node instead of
    // paying a second hash-map entry (hash + probe) per
    // occurrence on top of the `identities` lookup. A feature
    // appearing in a different step misses, resolves through
    // `node_ids` as before, and replaces the cache entry, so
    // alternating steps stay correct, just uncached.
    let mut cached_node: Vec<(u32, u32)> = Vec::new();
    // The graph is hashed, not treed: shared features repeat the
    // same node and edge in biome after biome. Each distinct
    // node gets a provisional dense `u32` id on first sight, so
    // a repeat pays only the node-id lookup and an inline
    // first-successor compare (a packed-`u64` edge-dedup insert
    // only for a second-or-later successor), and the previous node's
    // adjacency is a `Vec` index, not another hash lookup of a
    // tuple key. Hashing changes no order: provisional ids are
    // ranked into the old `(step, first identity index)`
    // sequence before the DFS, which then visits roots and
    // children in exactly that sequence, assigning the same
    // indices. Edge dedup is a hash set, not a child-list scan,
    // so a node with many distinct successors stays linear,
    // not quadratic. Node and edge counts are bounded by
    // `WORK_LIMIT`, so the `u32` ids and packed keys cannot
    // overflow.
    // A node's first successor is stored inline (`u32::MAX` =
    // none yet); only a second distinct successor allocates the
    // `rest` list. Most nodes sit in a biome chain with at most
    // one successor, so a plain `Vec` per node heap-allocated
    // once per such node for a single `u32`. The child set is
    // `{first} ∪ rest` either way, and the CSR build below
    // sorts it, so the DFS order is unchanged.
    struct Adjacency {
        first: u32,
        rest: Vec<u32>,
    }
    let mut node_ids = FxHashMap::<Node, u32>::default();
    let mut nodes: Vec<Node> = Vec::new(); // provisional-id order
    let mut adjacency: Vec<Adjacency> = Vec::new(); // provisional ids
    // Only `rest` edges (second-or-later successors) enter this
    // set: a repeat of the inline first successor -- the common
    // shared-chain edge repeated biome after biome -- is one
    // `u32` compare, with no hash insert and no set entry, so a
    // pure chain graph keeps this set empty. `edge_count` is
    // counted directly because the set no longer holds every
    // deduped edge.
    let mut seen_edges = FxHashSet::<u64>::default();
    let mut edge_count = 0usize;
    let mut steps = 0;
    for (biome_index, biome) in biomes.iter().enumerate() {
        steps = steps.max(biome.len());
        let mut previous: Option<u32> = None;
        for (step, features) in biome.iter().enumerate() {
            for feature in features {
                let index = *identities.entry(*feature).or_insert_with(|| {
                    encountered.push(*feature);
                    scheduled_stamp.push((usize::MAX, usize::MAX));
                    cached_node.push((u32::MAX, 0));
                    encountered.len() - 1
                });
                if scheduled_stamp[index] == (biome_index, step) {
                    continue;
                }
                scheduled_stamp[index] = (biome_index, step);
                let node = if cached_node[index].0 == step as u32 {
                    cached_node[index].1
                } else {
                    let key = (step, index);
                    let node = *node_ids.entry(key).or_insert_with(|| {
                        nodes.push(key);
                        adjacency.push(Adjacency {
                            first: u32::MAX,
                            rest: Vec::new(),
                        });
                        (nodes.len() - 1) as u32
                    });
                    cached_node[index] = (step as u32, node);
                    node
                };
                if let Some(previous) = previous {
                    let successors = &mut adjacency[previous as usize];
                    if successors.first == u32::MAX {
                        successors.first = node;
                        edge_count += 1;
                    } else if successors.first != node {
                        // A `rest` edge: the set holds exactly
                        // these, so this insert is the dedup.
                        let edge = ((previous as u64) << 32) | node as u64;
                        if seen_edges.insert(edge) {
                            successors.rest.push(node);
                            edge_count += 1;
                        }
                    }
                    // `first == node`: duplicate of the inline
                    // first successor, already scheduled.
                }
                previous = Some(node);
            }
        }
    }
    drop(identities);
    drop(node_ids);
    // `edge_count` counted every deduped edge (inline firsts
    // included, which `seen_edges` never held), so it is the
    // CSR child count exactly; reserving it avoids the growth
    // reallocations of a from-empty `children`.
    drop(seen_edges);
    // Rank provisional ids into `(step, first identity index)`
    // order; `rank` is then an O(1) array lookup per edge,
    // where mapping each child back through a binary search
    // over the sorted nodes paid a `log N` walk per edge.
    let mut dense_order: Vec<u32> = (0..nodes.len() as u32).collect();
    dense_order.sort_unstable_by_key(|&provisional| nodes[provisional as usize]);
    let mut rank = vec![0u32; nodes.len()];
    for (dense, &provisional) in dense_order.iter().enumerate() {
        rank[provisional as usize] = dense as u32;
    }
    let nodes: Vec<Node> = dense_order
        .iter()
        .map(|&provisional| nodes[provisional as usize])
        .collect(); // dense-id order from here on
    // CSR adjacency in dense-id order: each adjacency list is
    // rewritten to dense ids in place and sorted there (the
    // lists are dropped right after), so each child slice is
    // in the old sorted-node sequence without cloning a hub
    // feature's successor list only to sort the copy. A node
    // with only its inline first successor needs no sort.
    let mut child_offsets = Vec::with_capacity(nodes.len() + 1);
    let mut children: Vec<u32> = Vec::with_capacity(edge_count);
    child_offsets.push(0u32);
    for &provisional in &dense_order {
        let successors = &mut adjacency[provisional as usize];
        if successors.rest.is_empty() {
            if successors.first != u32::MAX {
                children.push(rank[successors.first as usize]);
            }
        } else {
            // `rest` is only pushed to once `first` is set, so
            // `first` is a real successor here.
            successors.rest.push(successors.first);
            for child in successors.rest.iter_mut() {
                *child = rank[*child as usize];
            }
            successors.rest.sort_unstable();
            children.extend_from_slice(&successors.rest);
        }
        child_offsets.push(children.len() as u32);
    }
    drop(adjacency);
    drop(dense_order);
    drop(rank);
    let mut colors = vec![0u8; nodes.len()];
    let mut ordered = Vec::with_capacity(nodes.len());
    // Cursor frames `(node, next child slot)` instead of pushing
    // every child plus a finish marker: the old stack grew to
    // the graph's frontier (a hub pushed its whole successor
    // list at once, and an already-finished shared descendant
    // was pushed and popped once per parent), while a frame
    // stack is only as deep as the DFS tree and examines each
    // edge exactly once in place. Roots and children are still
    // visited in dense-id order and a node is appended when its
    // cursor runs out, so the postorder -- and therefore every
    // assigned index -- is unchanged. A gray child is an
    // ancestor of the current frame (finished nodes are black,
    // unvisited are white), so it is exactly the back edge the
    // old duplicate-push walk reported as `Cycle`.
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for root in 0..nodes.len() as u32 {
        if colors[root as usize] == 2 {
            continue;
        }
        colors[root as usize] = 1;
        stack.push((root, child_offsets[root as usize]));
        while let Some(&(node, next)) = stack.last() {
            if next < child_offsets[node as usize + 1] {
                if let Some(frame) = stack.last_mut() {
                    frame.1 += 1;
                }
                let child = children[next as usize];
                match colors[child as usize] {
                    2 => {}
                    1 => return Err(FeatureSortError::Cycle),
                    _ => {
                        colors[child as usize] = 1;
                        stack.push((child, child_offsets[child as usize]));
                    }
                }
            } else {
                colors[node as usize] = 2;
                ordered.push(node);
                stack.pop();
            }
        }
    }
    // Reserve each step's exact node count up front: building
    // the result from empty vectors/maps paid growth
    // reallocations and rehashes proportional to the step size.
    let mut step_counts = vec![0usize; steps];
    for &(step, _) in &nodes {
        step_counts[step] += 1;
    }
    let mut result = step_counts
        .into_iter()
        .map(|count| StepFeatureData {
            features: Vec::with_capacity(count),
            indices: FxHashMap::with_capacity_and_hasher(count, Default::default()),
        })
        .collect::<Vec<_>>();
    for node in ordered.into_iter().rev() {
        let (step, index) = nodes[node as usize];
        let feature = encountered[index];
        let data = &mut result[step];
        data.indices.insert(feature, data.features.len());
        data.features.push(feature);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> FeatureIdentity {
        FeatureIdentity(n)
    }

    #[test]
    fn shared_features_merge_respecting_every_biome() {
        // Biome A orders 1 before 2, biome B orders 1 before 3;
        // the merged step keeps 1 first and both followers once.
        let biomes = vec![
            vec![vec![id(1), id(2)]],
            vec![vec![id(1), id(3)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].features()[0], id(1));
        assert_eq!(steps[0].features().len(), 3);
        assert_eq!(steps[0].index(id(1)), Some(0));
        assert_eq!(steps[0].index(id(99)), None);
    }

    #[test]
    fn hashed_graph_keeps_exact_dfs_index_order() {
        // Regression for the hashed/dense graph storage: the
        // assigned order is the old tree-backed DFS order
        // (roots and children by step, then first-encounter
        // index), not hash iteration order and not a plain
        // topological sort. Edges are 9->3, 3->7, 3->5, 9->1
        // and 5->7, with encounter order 9, 3, 7, 5, 1; the
        // DFS finishes 7, 5, 3, 1, 9, so the step order (and
        // each `set_feature_seed` index) is exactly this.
        let biomes = vec![
            vec![vec![id(9), id(3), id(7)]],
            vec![vec![id(3), id(5)]],
            vec![vec![id(9), id(1)]],
            vec![vec![id(5), id(7)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].features(), &[id(9), id(1), id(3), id(5), id(7)]);
        for (index, feature) in steps[0].features().iter().enumerate() {
            assert_eq!(steps[0].index(*feature), Some(index));
        }
    }

    #[test]
    fn wide_adjacency_csr_keeps_sorted_child_order() {
        // Regression for building the CSR children by sorting
        // each adjacency list in place: a hub's successors are
        // visited in `(step, first-encounter index)` order,
        // not edge-insertion order. Encounter order here is
        // 1, 9, 8, 7, 6 (the step-1 row interns 9..6), while
        // the hub edges 1->6, 1->7, 1->8, 1->9 arrive in the
        // opposite order; sorted-child DFS finishes 9, 8, 7, 6
        // under the hub, so step 0 reverses to 1, 6, 7, 8, 9.
        // Insertion-order children would give 1, 9, 8, 7, 6.
        let biomes = vec![
            vec![vec![id(1)]],
            vec![vec![], vec![id(9), id(8), id(7), id(6)]],
            vec![vec![id(1), id(6)]],
            vec![vec![id(1), id(7)]],
            vec![vec![id(1), id(8)]],
            vec![vec![id(1), id(9)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].features(), &[id(1), id(6), id(7), id(8), id(9)]);
        assert_eq!(steps[1].features(), &[id(9), id(8), id(7), id(6)]);
        for (index, feature) in steps[0].features().iter().enumerate() {
            assert_eq!(steps[0].index(*feature), Some(index));
        }
    }

    #[test]
    fn single_and_extra_successors_keep_sorted_csr_order() {
        // Regression for storing a node's first successor inline
        // and only heap-allocating for extra successors: nodes
        // with zero, one and two successors must merge into the
        // same sorted CSR child slices as a plain adjacency list.
        // Edges are 1->2, 2->3, 1->4 and 2->5 (encounter order
        // 1..5), so sorted-child DFS finishes 3, 5, 2, 4, 1 and
        // the step order reverses to exactly this; dropping the
        // inline first successor would lose 2 and 3's positions,
        // dropping an extra would lose 4 or 5.
        let biomes = vec![
            vec![vec![id(1), id(2), id(3)]],
            vec![vec![id(1), id(4)]],
            vec![vec![id(2), id(5)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].features(), &[id(1), id(4), id(2), id(5), id(3)]);
        for (index, feature) in steps[0].features().iter().enumerate() {
            assert_eq!(steps[0].index(*feature), Some(index));
        }
    }

    #[test]
    fn repeat_inside_one_biome_step_is_one_feature_not_a_cycle() {
        // Holder-set semantics: `A A` and `A B A` schedule A once,
        // at its first position, instead of a self/return-edge
        // Cycle. A repeat in a later step is a separate node and
        // is kept, as is the same feature in another biome.
        let biomes = vec![
            vec![vec![id(1), id(1), id(2), id(1)], vec![id(1), id(1)]],
            vec![vec![id(3), id(1)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].features(), &[id(3), id(1), id(2)]);
        assert_eq!(steps[0].index(id(1)), Some(1));
        assert_eq!(steps[0].index(id(2)), Some(2));
        assert_eq!(steps[1].features(), &[id(1)]);
    }

    #[test]
    fn provisional_ids_rank_by_step_then_encounter_not_first_sight() {
        // Regression for provisional dense ids: a node's rank is
        // `(step, first-encounter index)`, not the order its
        // (step, feature) pair was first seen. Feature 5 is
        // encountered last yet must precede 10 and 20 in step 0
        // (edges 5->10, 5->20, 10->20), feature 10's step-1 node
        // is first seen in the last biome yet precedes 30 in
        // step 1, and the shared 5->10->20 chain repeated over
        // many biomes stays one edge each. Reading the DFS
        // result back through provisional order instead of the
        // ranked nodes would scramble both steps.
        let mut biomes = vec![
            vec![vec![id(10), id(20)], vec![id(30)]],
            vec![vec![id(5), id(10)]],
            vec![vec![id(5), id(20)]],
        ];
        for _ in 0..64 {
            biomes.push(vec![vec![id(5), id(10), id(20)]]);
        }
        biomes.push(vec![vec![], vec![id(10), id(30)]]);
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].features(), &[id(5), id(10), id(20)]);
        assert_eq!(steps[1].features(), &[id(10), id(30)]);
        for step in &steps {
            for (index, feature) in step.features().iter().enumerate() {
                assert_eq!(step.index(*feature), Some(index));
            }
        }
    }

    #[test]
    fn repeated_first_and_rest_successor_edges_keep_exact_order() {
        // Regression for deduping only `rest` edges in the hash
        // set and comparing the inline first successor directly:
        // 1->2 repeats before and after 1 gains extra successors
        // (1->3, 1->4, themselves repeated), and 3->5 hangs off
        // a rest successor. Encounter order is 1..5, children of
        // 1 sort to 2, 3, 4, so DFS finishes 2, 5, 3, 4, 1 and
        // the step order reverses to exactly this; losing the
        // first edge on its post-`rest` repeat, or a rest edge
        // on its repeat, would move 2, 3 or 4.
        let biomes = vec![
            vec![vec![id(1), id(2)]],
            vec![vec![id(1), id(2)]],
            vec![vec![id(1), id(3)]],
            vec![vec![id(1), id(2)]],
            vec![vec![id(1), id(3)]],
            vec![vec![id(1), id(4)]],
            vec![vec![id(1), id(2)]],
            vec![vec![id(1), id(3)]],
            vec![vec![id(1), id(4)]],
            vec![vec![id(3), id(5)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].features(), &[id(1), id(4), id(3), id(5), id(2)]);
        for (index, feature) in steps[0].features().iter().enumerate() {
            assert_eq!(steps[0].index(*feature), Some(index));
        }
    }

    #[test]
    fn cursor_dfs_keeps_wide_hub_shared_descendant_and_cycle_order() {
        // Regression for the cursor-frame DFS: a wide hub's
        // successors are consumed one cursor step at a time, in
        // dense-id (encounter) order, so they finish 2..=513
        // under the hub and the step reverses to 1, 513..=2. A
        // cursor that skipped or revisited a child would drop,
        // duplicate or reorder an entry here.
        let mut biomes = vec![vec![vec![id(1), id(2)]]];
        for feature in 3..=513u32 {
            biomes.push(vec![vec![id(1), id(feature)]]);
        }
        let steps = build_features_per_step(&biomes).unwrap();
        let mut expected = vec![id(1)];
        expected.extend((2..=513u32).rev().map(id));
        assert_eq!(steps[0].features(), expected.as_slice());
        for (index, feature) in steps[0].features().iter().enumerate() {
            assert_eq!(steps[0].index(*feature), Some(index));
        }
        // A descendant shared by several parents is finished
        // under the first parent and skipped (black) under the
        // rest, not re-entered or read as a cycle: encounter
        // order is 1, 2, 99, 3, 4, DFS finishes 99, 2, 3, 4, 1.
        let biomes = vec![
            vec![vec![id(1), id(2), id(99)]],
            vec![vec![id(1), id(3), id(99)]],
            vec![vec![id(1), id(4), id(99)]],
        ];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps[0].features(), &[id(1), id(4), id(3), id(2), id(99)]);
        // An edge back to a gray ancestor that is not the direct
        // parent is still a cycle, even with an unvisited
        // sibling (4) waiting behind it in the hub's list.
        let biomes = vec![
            vec![vec![id(1), id(2), id(3)]],
            vec![vec![id(3), id(1)]],
            vec![vec![id(1), id(4)]],
        ];
        assert_eq!(
            build_features_per_step(&biomes).unwrap_err(),
            FeatureSortError::Cycle
        );
    }

    #[test]
    fn cached_node_survives_step_alternation_and_repeats() {
        // Regression for the per-identity `(step, node)` cache:
        // feature 1 lives in both steps, so its cache entry is
        // evicted and re-resolved through the map on every
        // alternation, then hit by the repeated single-step
        // biomes. Keying the cache by identity alone would merge
        // 1's two step nodes; not refreshing it after a miss
        // would duplicate a node. Encounter order is 1..5 and
        // the chains are 1->2->1(step1)->3 and 1->4->1(step1)->5,
        // so sorted-child DFS finishes 3, 5, 1(step1), 2, 4,
        // 1(step0) and each step reverses to exactly this.
        let mut biomes = vec![
            vec![vec![id(1), id(2)], vec![id(1), id(3)]],
            vec![vec![id(1), id(4)], vec![id(1), id(5)]],
        ];
        for _ in 0..64 {
            biomes.push(vec![vec![id(1), id(2)]]);
            biomes.push(vec![vec![], vec![id(1), id(3)]]);
            biomes.push(vec![vec![id(1), id(4)], vec![id(1), id(5)]]);
        }
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].features(), &[id(1), id(4), id(2)]);
        assert_eq!(steps[1].features(), &[id(1), id(5), id(3)]);
        for step in &steps {
            for (index, feature) in step.features().iter().enumerate() {
                assert_eq!(step.index(*feature), Some(index));
            }
        }
    }

    #[test]
    fn contradictory_biome_orders_are_a_cycle() {
        let biomes = vec![
            vec![vec![id(1), id(2)]],
            vec![vec![id(2), id(1)]],
        ];
        assert_eq!(
            build_features_per_step(&biomes).unwrap_err(),
            FeatureSortError::Cycle
        );
    }

    #[test]
    fn empty_steps_stay_empty_and_steps_span_longest_biome() {
        let biomes = vec![vec![vec![], vec![id(7)]], vec![vec![id(8)]]];
        let steps = build_features_per_step(&biomes).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].features(), &[id(8)]);
        assert_eq!(steps[1].features(), &[id(7)]);
    }

    #[test]
    fn limit_accounting_matches_the_sort() {
        // One step listing WORK_LIMIT-1 features costs exactly the
        // budget; one more occurrence is over, duplicates included.
        assert!(check_input_limits(1, [[WORK_LIMIT - 1]]).is_ok());
        assert_eq!(
            check_input_limits(1, [[WORK_LIMIT]]),
            Err(FeatureSortError::WorkLimit)
        );
        assert_eq!(
            check_input_limits(MAX_BIOMES + 1, std::iter::empty::<[usize; 0]>()),
            Err(FeatureSortError::WorkLimit)
        );
        assert_eq!(
            check_input_limits(1, [vec![0usize; MAX_STEPS_PER_BIOME + 1]]),
            Err(FeatureSortError::WorkLimit)
        );
        assert_eq!(
            check_input_limits(1, [[usize::MAX]]),
            Err(FeatureSortError::WorkLimit)
        );
        // Empty biomes cost no work units, so the yielded count
        // itself is capped even when the declared count
        // undercounts it: exactly the cap is accepted, one
        // more (declared as none) is not, matching the sort.
        assert!(check_input_limits(
            0,
            std::iter::repeat_with(std::iter::empty::<usize>).take(MAX_BIOMES)
        )
        .is_ok());
        assert_eq!(
            check_input_limits(
                0,
                std::iter::repeat_with(std::iter::empty::<usize>).take(MAX_BIOMES + 1)
            ),
            Err(FeatureSortError::WorkLimit)
        );
    }
}

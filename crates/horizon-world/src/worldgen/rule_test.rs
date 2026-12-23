//! Registry-bound replacement predicates with ordered short-circuit evaluation.
use super::{
    DecodeError, Object, block_feature::FeatureBlockBindings, density::identifier, integer,
    number_text, required,
};
use crate::{
    block_properties::BoundBlockProperty,
    fluid::{FluidKind, FluidStateTable},
    registry::BlockStateId,
};
use horizon_core::random::RandomSource;
use serde_json::value::RawValue;
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Debug)]
pub struct RuleTest(Node);
#[derive(Clone, Debug)]
enum Node {
    True,
    False,
    Not(Box<RuleTest>),
    All(Vec<RuleTest>),
    Any(Vec<RuleTest>),
    States(Arc<[(u32, u32)]>),
    State(BlockStateId),
    RandomStates(Arc<[(u32, u32)]>, f32),
    RandomState(BlockStateId, f32),
    Height(i32, i32),
    Phase(Box<MatterPhase>),
}
/// `horizon:matter_phase`: Repurposed Structures' MatterPhaseRuleTest, which
/// its mineshafts and Nether monument use to match a block by what it is
/// made of (`phase_to_test_for`), optionally inverted (`invert_condition`).
#[derive(Clone, Debug)]
struct MatterPhase {
    phase: Phase,
    invert: bool,
    air: [BlockStateId; 3],
    fluids: Arc<FluidStateTable>,
    /// Only for `SOLID`.
    can_occlude: Option<BoundBlockProperty>,
    /// Blocks.RAIL and Blocks.CHAIN (26.3's iron chain), as state ranges;
    /// empty for the phases that never test it.
    rail_or_chain: Box<[(u32, u32)]>,
}
#[derive(Clone, Copy, Debug)]
enum Phase {
    Solid,
    Liquid,
    Air,
    AirRailOrChain,
    LiquidRailOrChain,
}
/// State sets are tested per placed block, so they are kept as sorted
/// inclusive id ranges: a block's states are contiguous ids, so a
/// `block_match` is one range and a `tag_match` is about one range per
/// block in the tag, instead of one entry per state copied at decode
/// and binary-searched (linear for a handful) on every test. Callers
/// build them only from `BTreeSet`s, whose iteration order is the
/// sorted order relied on here.
fn state_ranges(states: &BTreeSet<BlockStateId>) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for state in states {
        match ranges.last_mut() {
            Some((_, hi)) if hi.checked_add(1) == Some(state.0) => *hi = state.0,
            _ => ranges.push((state.0, state.0)),
        }
    }
    ranges
}
fn sorted_ranges(states: &BTreeSet<BlockStateId>) -> Arc<[(u32, u32)]> {
    state_ranges(states).into()
}
/// A block or tag with exactly one state needs no range set at all:
/// `test` runs per placed block, and the single-state node is one
/// equality check with no `Arc` deref or range scan, and decode skips
/// the range allocation. Empty and multi-state sets keep the range
/// nodes, so the empty set stays the constant-false node `constant`
/// and `pure_heights` rely on, and a random match still draws exactly
/// when the state matches.
fn states_node(states: &BTreeSet<BlockStateId>) -> Node {
    match states.len() {
        1 => Node::State(*states.iter().next().unwrap()),
        _ => Node::States(sorted_ranges(states)),
    }
}
fn random_states_node(states: &BTreeSet<BlockStateId>, probability: f32) -> Node {
    match states.len() {
        1 => Node::RandomState(*states.iter().next().unwrap(), probability),
        _ => Node::RandomStates(sorted_ranges(states), probability),
    }
}
fn contains_ranges(ranges: &[(u32, u32)], state: BlockStateId) -> bool {
    if ranges.len() <= 8 {
        // Ranges are sorted and disjoint, so the scan can stop at the
        // first range starting past the state instead of checking every
        // remaining range on a miss below or between ranges; this runs
        // per placed block.
        for &(lo, hi) in ranges {
            if state.0 < lo {
                return false;
            }
            if state.0 <= hi {
                return true;
            }
        }
        false
    } else {
        let past = ranges.partition_point(|&(lo, _)| lo <= state.0);
        past > 0 && state.0 <= ranges[past - 1].1
    }
}
/// A node whose result never depends on the state, position, or random
/// source (and so never draws): `always_true`, an empty state set (an
/// unknown `tag_match`, or a random match over no states, whose
/// short-circuit also skips the draw), an inverted height range, and a
/// height range spanning every `i32`.
fn constant(node: &Node) -> Option<bool> {
    match node {
        Node::True => Some(true),
        Node::False => Some(false),
        Node::States(states) | Node::RandomStates(states, _) if states.is_empty() => {
            Some(false)
        }
        Node::Height(min, max) if min > max => Some(false),
        Node::Height(i32::MIN, i32::MAX) => Some(true),
        _ => None,
    }
}
/// A node whose result depends only on the state: it never draws and
/// never reads the position, so discarding its evaluation is invisible
/// to both the random stream and `pure_heights`. An empty random match
/// qualifies (constant false, see `constant`), as do an inverted and
/// a full-span height range; a live height test does not, since
/// folding it away would drop its range from `pure_heights`.
fn state_only(node: &Node) -> bool {
    match node {
        Node::True | Node::False | Node::States(_) | Node::State(_) | Node::Phase(_) => true,
        Node::RandomStates(states, _) => states.is_empty(),
        Node::RandomState(..) => false,
        Node::Height(min, max) => {
            min > max || (*min == i32::MIN && *max == i32::MAX)
        }
        Node::Not(rule) => state_only(&rule.0),
        Node::All(rules) | Node::Any(rules) => rules.iter().all(|rule| state_only(&rule.0)),
    }
}
fn not_node(rule: RuleTest) -> Node {
    match constant(&rule.0) {
        Some(true) => Node::False,
        Some(false) => Node::True,
        None => match rule.0 {
            Node::Not(inner) => inner.0,
            node => Node::Not(Box::new(RuleTest(node))),
        },
    }
}
/// Decode-time normalization of `all_of`/`any_of`, preserving evaluation
/// order and every random draw exactly: nested junctions of the same
/// kind flatten, identity constants drop out, everything after an
/// absorbing constant is unreachable under short-circuit evaluation and
/// is truncated (the constant stays as terminator when earlier rules may
/// draw or read the height; when every earlier rule is `state_only` the
/// terminator decides the junction outright, so the whole junction
/// folds to that constant and a parent junction can then drop or
/// truncate on it), and a lone surviving rule replaces the junction.
/// `test` runs
/// per placed block, so each removed level is a recursive call saved on
/// every block; a truncated random rule also stops vetoing
/// `pure_heights` when it was the only one, since it could never draw
/// or decide anything. Flattening and filtering happen in one pass
/// straight into the kept list: no intermediate flattened list is
/// allocated, and subtrees after an absorbing constant are dropped
/// without being walked at all.
fn junction_node(rules: Vec<RuleTest>, all: bool) -> Node {
    /// Append the flattened survivors of `rules` to `kept`; returns
    /// `true` once an absorbing constant is reached, at which point
    /// every later rule (in this list and any enclosing one) is
    /// unreachable and left unvisited.
    fn collect(rules: Vec<RuleTest>, all: bool, kept: &mut Vec<RuleTest>) -> bool {
        for rule in rules {
            match rule.0 {
                Node::All(children) if all => {
                    if collect(children, all, kept) {
                        return true;
                    }
                }
                Node::Any(children) if !all => {
                    if collect(children, all, kept) {
                        return true;
                    }
                }
                node => match constant(&node) {
                    // Identity for this junction (`true` in all_of, `false` in any_of).
                    Some(value) if value == all => {}
                    // Absorbing: later rules are never evaluated.
                    Some(_) => return true,
                    None => kept.push(RuleTest(node)),
                },
            }
        }
        false
    }
    let mut kept: Vec<RuleTest> = Vec::with_capacity(rules.len());
    if collect(rules, all, &mut kept) {
        // Earlier rules that only read the state cannot change the
        // outcome, draw, or contribute a height range, so the junction
        // is the constant itself (this also covers no earlier rules).
        if kept.iter().all(|rule| state_only(&rule.0)) {
            return if all { Node::False } else { Node::True };
        }
        kept.push(RuleTest(if all { Node::False } else { Node::True }));
    }
    match kept.len() {
        0 => {
            if all {
                Node::True
            } else {
                Node::False
            }
        }
        1 => kept.pop().unwrap().0,
        _ if all => Node::All(kept),
        _ => Node::Any(kept),
    }
}

impl MatterPhase {
    fn decode(object: &Object, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let name: String = serde_json::from_str(required(object, "phase_to_test_for")?.get())?;
        let phase = match name.as_str() {
            "SOLID" => Phase::Solid,
            "LIQUID" => Phase::Liquid,
            "AIR" => Phase::Air,
            "AIR_RAIL_OR_CHAIN" => Phase::AirRailOrChain,
            "LIQUID_RAIL_OR_CHAIN" => Phase::LiquidRailOrChain,
            _ => return Err(DecodeError::Field("matter phase")),
        };
        let invert = match object.get("invert_condition") {
            Some(v) => serde_json::from_str(v.get())?,
            None => false,
        };
        let can_occlude = match phase {
            Phase::Solid => Some(
                bindings
                    .can_occlude
                    .clone()
                    .ok_or(DecodeError::Field("matter phase block properties"))?,
            ),
            _ => None,
        };
        // Only the rail-or-chain phases ever test this set; the others
        // neither build nor carry it.
        let rail_or_chain = match phase {
            Phase::AirRailOrChain | Phase::LiquidRailOrChain => {
                let mut states = BTreeSet::new();
                for name in ["minecraft:rail", "minecraft:iron_chain"] {
                    states.extend(bindings.blocks.get(name).into_iter().flat_map(|s| s.iter()));
                }
                state_ranges(&states).into_boxed_slice()
            }
            _ => Box::default(),
        };
        Ok(Self {
            phase,
            invert,
            air: bindings.air,
            fluids: bindings.fluids.table().clone(),
            can_occlude,
            rail_or_chain,
        })
    }
    fn test(&self, state: BlockStateId) -> bool {
        // Only the predicates this phase needs: the air phases never touch
        // the fluid table, the liquid phases never scan the air states,
        // and SOLID's fluid lookup runs only for occluding non-air.
        let air = || self.air.contains(&state);
        let liquid = || {
            self.fluids
                .get(state)
                .is_some_and(|f| f.kind() != FluidKind::Empty)
        };
        let rail_or_chain = || contains_ranges(&self.rail_or_chain, state);
        let matched = match self.phase {
            Phase::Solid => {
                !air()
                    && self.can_occlude.as_ref().is_some_and(|c| c.contains(state))
                    && !liquid()
            }
            Phase::Liquid => liquid(),
            Phase::Air => air(),
            Phase::AirRailOrChain => air() || rail_or_chain(),
            Phase::LiquidRailOrChain => liquid() || rail_or_chain(),
        };
        matched != self.invert
    }
}
impl RuleTest {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        Self::decode(json, bindings, 0, &mut 65536)
    }
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        if depth > 128 || *remaining == 0 {
            return Err(DecodeError::Field("replacement rule depth or node count"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let name = |field| -> Result<String, DecodeError> {
            identifier(&serde_json::from_str::<String>(
                required(&object, field)?.get(),
            )?)
        };
        let state = || {
            bindings
                .codec
                .decode(required(&object, "block_state")?.get(), false)
                .map_err(|e| DecodeError::Registry(e.to_string()))
        };
        let block = || {
            let name = name("block")?;
            bindings
                .blocks
                .get(&name)
                .cloned()
                .ok_or_else(|| DecodeError::Registry(format!("unknown block {name}")))
        };
        // These native codecs use unrestricted FLOAT, including out-of-range
        // probabilities. Matching the state still consumes a draw at zero/one.
        let probability = || {
            number_text(required(&object, "probability")?)?
                .parse::<f32>()
                .map_err(|_| DecodeError::Field("probability"))
        };
        let node = match name("predicate_type")?.as_str() {
            "minecraft:always_true" => Node::True,
            "minecraft:block_match" => states_node(&*block()?),
            "minecraft:blockstate_match" => Node::State(state()?),
            "minecraft:tag_match" => bindings
                .tags
                .get(&super::tags::identifier(&serde_json::from_str::<String>(
                    required(&object, "tag")?.get(),
                )?)?)
                .map(|states| states_node(states))
                .unwrap_or_else(|| Node::States(Vec::new().into())),
            "minecraft:random_block_match" => random_states_node(&*block()?, probability()?),
            "minecraft:random_blockstate_match" => Node::RandomState(state()?, probability()?),
            "minecraft:height_match" => Node::Height(
                integer(required(&object, "min_inclusive")?)?,
                integer(required(&object, "max_inclusive")?)?,
            ),
            "minecraft:not" => not_node(Self::decode(
                required(&object, "rule")?.get(),
                bindings,
                depth + 1,
                remaining,
            )?),
            kind @ ("minecraft:all_of" | "minecraft:any_of") => {
                let values: Vec<Box<RawValue>> =
                    serde_json::from_str(required(&object, "rules")?.get())?;
                if values.len() > 8192 {
                    return Err(DecodeError::Field("replacement rule list"));
                }
                let values = values
                    .iter()
                    .map(|v| Self::decode(v.get(), bindings, depth + 1, remaining))
                    .collect::<Result<_, _>>()?;
                junction_node(values, kind == "minecraft:all_of")
            }
            "horizon:matter_phase" => {
                Node::Phase(Box::new(MatterPhase::decode(&object, bindings)?))
            }
            _ => return Err(DecodeError::Field("replacement rule type")),
        };
        Ok(Self(node))
    }
    /// The Y ranges of its height tests (its only use of the position),
    /// or `None` when a test draws from the random source: then the result
    /// is not a function of the state and those ranges alone. On `None`
    /// `out` is left untouched, so a caller accumulating ranges across
    /// several rules never keeps a rejected rule's partial ranges.
    pub(crate) fn pure_heights(&self, out: &mut Vec<(i32, i32)>) -> Option<()> {
        // Collect first, merge only on success. Dedup goes through a set
        // seeded with `out`: scanning `out` per range was quadratic in
        // the number of distinct ranges, and decoding admits tens of
        // thousands of height tests in one rule. First-occurrence order
        // (existing entries, then this rule's) is preserved.
        let mut found = Vec::new();
        self.collect_heights(&mut found)?;
        // Most rules carry no height test at all: building the dedup set
        // from `out` then cost O(out log out) plus a tree allocation per
        // call for a merge that adds nothing. The small case likewise
        // dedups by linear scan, cheaper than allocating the set.
        if found.is_empty() {
            return Some(());
        }
        if out.len() + found.len() <= 16 {
            for range in found {
                if !out.contains(&range) {
                    out.push(range);
                }
            }
            return Some(());
        }
        let mut seen: BTreeSet<(i32, i32)> = out.iter().copied().collect();
        for range in found {
            if seen.insert(range) {
                out.push(range);
            }
        }
        Some(())
    }
    fn collect_heights(&self, out: &mut Vec<(i32, i32)>) -> Option<()> {
        match &self.0 {
            Node::True | Node::False | Node::States(_) | Node::State(_) | Node::Phase(_) => {
                Some(())
            }
            // An empty random match is constant false and never draws
            // (see `constant`), so it must not veto like a live random
            // test; a standalone one reaches here without junction
            // normalization dropping or truncating it.
            Node::RandomStates(states, _) if states.is_empty() => Some(()),
            Node::RandomStates(..) | Node::RandomState(..) => None,
            Node::Height(min, max) => {
                // An inverted range is constant false and a full-span
                // range constant true, both independent of position;
                // emitting the former would hand callers an invalid
                // `min > max` range to partition by, the latter a
                // range that partitions nothing.
                if min <= max && !(*min == i32::MIN && *max == i32::MAX) {
                    out.push((*min, *max));
                }
                Some(())
            }
            Node::Not(rule) => rule.collect_heights(out),
            Node::All(rules) | Node::Any(rules) => {
                rules.iter().try_for_each(|rule| rule.collect_heights(out))
            }
        }
    }
    pub fn test(
        &self,
        state: BlockStateId,
        position: [i32; 3],
        random: &mut impl RandomSource,
    ) -> bool {
        match &self.0 {
            Node::True => true,
            Node::False => false,
            Node::Not(rule) => !rule.test(state, position, random),
            Node::All(rules) => rules.iter().all(|rule| rule.test(state, position, random)),
            Node::Any(rules) => rules.iter().any(|rule| rule.test(state, position, random)),
            Node::States(states) => contains_ranges(states, state),
            Node::State(expected) => state == *expected,
            Node::RandomStates(states, probability) => {
                contains_ranges(states, state) && random.next_float() < *probability
            }
            Node::RandomState(expected, probability) => {
                state == *expected && random.next_float() < *probability
            }
            Node::Height(min, max) => *min <= position[1] && position[1] <= *max,
            Node::Phase(phase) => phase.test(state),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    fn states(ids: impl IntoIterator<Item = u32>) -> Arc<[(u32, u32)]> {
        sorted_ranges(&ids.into_iter().map(BlockStateId).collect())
    }

    #[test]
    fn contains_ranges_matches_set_membership() {
        for ids in [
            Vec::new(),
            vec![5],
            (0..=8).map(|i| i * 2).collect(),
            (0..2000).map(|i| i * 2).collect(),
            // Contiguous runs with gaps, ending at the id ceiling: the
            // run merge must not overflow past `u32::MAX`.
            [0, 1, 2, 4, 5, 9, u32::MAX - 1, u32::MAX].into(),
            (0..2000).collect(),
        ] {
            let set: BTreeSet<BlockStateId> = ids.iter().copied().map(BlockStateId).collect();
            let ranges = sorted_ranges(&set);
            // Ranges are disjoint, ordered, and never adjacent (adjacent
            // runs would have merged into one).
            assert!(
                ranges.windows(2).all(|w| {
                    w[0].0 <= w[0].1
                        && w[0]
                            .1
                            .checked_add(1)
                            .is_some_and(|next| next < w[1].0)
                }),
                "ranges {ranges:?}"
            );
            for probe in [
                0,
                1,
                2,
                3,
                4,
                5,
                9,
                16,
                17,
                1999,
                2000,
                3998,
                3999,
                4000,
                u32::MAX - 1,
                u32::MAX,
            ] {
                assert_eq!(
                    contains_ranges(&ranges, BlockStateId(probe)),
                    set.contains(&BlockStateId(probe)),
                    "len {} probe {probe}",
                    ids.len()
                );
            }
        }
        // A whole block's contiguous states collapse to a single range,
        // however many states it has.
        let block: BTreeSet<BlockStateId> = (100..5100).map(BlockStateId).collect();
        assert_eq!(&*sorted_ranges(&block), &[(100, 5099)]);
    }

    #[test]
    fn single_state_sets_use_single_state_nodes() {
        let set = |ids: &[u32]| -> BTreeSet<BlockStateId> {
            ids.iter().copied().map(BlockStateId).collect()
        };
        // Exactly one state: the equality node, matching only itself.
        let rule = RuleTest(states_node(&set(&[7])));
        assert!(matches!(rule.0, Node::State(BlockStateId(7))));
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert!(!rule.test(BlockStateId(6), [0; 3], &mut rng));
        assert!(!rule.test(BlockStateId(8), [0; 3], &mut rng));
        assert_eq!(rule.pure_heights(&mut Vec::new()), Some(()));

        // Empty stays the constant-false range node, and a contiguous
        // or split multi-state set stays a range node.
        let rule = RuleTest(states_node(&set(&[])));
        assert!(matches!(rule.0, Node::States(ref ranges) if ranges.is_empty()));
        assert_eq!(constant(&rule.0), Some(false));
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        for ids in [&[7, 8][..], &[7, 9][..]] {
            let rule = RuleTest(states_node(&set(ids)));
            assert!(matches!(rule.0, Node::States(_)), "{ids:?}");
            assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
            assert!(!rule.test(BlockStateId(10), [0; 3], &mut rng));
        }

        // Random single-state: still draws on a match (even at
        // probability zero), never on a miss, and still vetoes
        // pure_heights; the empty random set stays drawless.
        let rule = RuleTest(random_states_node(&set(&[7]), 0.0));
        assert!(matches!(
            rule.0,
            Node::RandomState(BlockStateId(7), probability) if probability == 0.0
        ));
        assert_eq!(rule.pure_heights(&mut Vec::new()), None);
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(8), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);

        let rule = RuleTest(random_states_node(&set(&[]), 1.0));
        assert!(matches!(
            rule.0,
            Node::RandomStates(ref ranges, _) if ranges.is_empty()
        ));
        assert_eq!(rule.pure_heights(&mut Vec::new()), Some(()));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);

        let rule = RuleTest(random_states_node(&set(&[7, 8]), 1.0));
        assert!(matches!(rule.0, Node::RandomStates(_, _)));
    }

    #[test]
    fn random_match_consumes_a_draw_only_on_a_state_match() {
        // Probability zero still draws when the state matches (the native
        // codecs allow it), and a non-matching state draws nothing.
        let rule = RuleTest(Node::RandomStates(states([7]), 0.0));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        let mut reference = LegacyRandom::new(42);
        let _ = reference.next_float();
        assert_eq!(rng.next_float(), reference.next_float());

        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(8), [0; 3], &mut rng));
        let mut reference = LegacyRandom::new(42);
        assert_eq!(rng.next_float(), reference.next_float());
    }

    #[test]
    fn all_any_short_circuit_before_a_random_draw() {
        let any = RuleTest(Node::Any(vec![
            RuleTest(Node::True),
            RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
        ]));
        let mut rng = LegacyRandom::new(42);
        assert!(any.test(BlockStateId(7), [0; 3], &mut rng));
        let mut reference = LegacyRandom::new(42);
        assert_eq!(rng.next_float(), reference.next_float());

        let all = RuleTest(Node::All(vec![
            RuleTest(Node::Height(10, 20)),
            RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
        ]));
        let mut rng = LegacyRandom::new(42);
        assert!(!all.test(BlockStateId(7), [0, 9, 0], &mut rng));
        let mut reference = LegacyRandom::new(42);
        assert_eq!(rng.next_float(), reference.next_float());
        assert!(all.test(BlockStateId(7), [0, 20, 0], &mut rng));
    }

    #[test]
    fn pure_heights_dedups_and_rejects_random_rules() {
        let rule = RuleTest(Node::All(vec![
            RuleTest(Node::Height(0, 10)),
            RuleTest(Node::Not(Box::new(RuleTest(Node::Height(0, 10))))),
            RuleTest(Node::Height(-5, 3)),
        ]));
        let mut out = Vec::new();
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(0, 10), (-5, 3)]);

        let random = RuleTest(Node::Any(vec![
            RuleTest(Node::Height(0, 10)),
            RuleTest(Node::RandomState(BlockStateId(7), 0.5)),
        ]));
        assert_eq!(random.pure_heights(&mut Vec::new()), None);
    }

    #[test]
    fn pure_heights_rejection_leaves_out_untouched_and_dedups_at_scale() {
        // A random test after height tests must not leak the partial
        // ranges into a caller's accumulator.
        let random = RuleTest(Node::All(vec![
            RuleTest(Node::Height(0, 10)),
            RuleTest(Node::Height(-5, 3)),
            RuleTest(Node::RandomStates(states([7]), 0.5)),
        ]));
        let mut out = vec![(100, 200)];
        assert_eq!(random.pure_heights(&mut out), None);
        assert_eq!(out, vec![(100, 200)]);

        // Thousands of distinct ranges (plus repeats of each other and
        // of the accumulator) dedup in first-occurrence order; the old
        // per-range scan of `out` made this quadratic.
        let mut rules: Vec<RuleTest> = (0..4096)
            .map(|i| RuleTest(Node::Height(i, i + 1)))
            .collect();
        rules.push(RuleTest(Node::Height(0, 1)));
        rules.push(RuleTest(Node::Height(100, 200)));
        let rule = RuleTest(Node::All(rules));
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out.len(), 1 + 4096);
        assert_eq!(out[0], (100, 200));
        assert!(out[1..]
            .iter()
            .enumerate()
            .all(|(i, range)| *range == (i as i32, i as i32 + 1)));
    }

    fn assert_draws(rng: &mut LegacyRandom, draws: usize) {
        let mut reference = LegacyRandom::new(42);
        for _ in 0..draws {
            let _ = reference.next_float();
        }
        assert_eq!(rng.next_float(), reference.next_float());
    }

    #[test]
    fn junction_normalization_preserves_order_and_draws() {
        // Nested all_of flattens and the identity `true` drops out, but
        // the height gate still runs before the random draw.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::All(vec![
                    RuleTest(Node::Height(10, 20)),
                    RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                ])),
                RuleTest(Node::True),
                RuleTest(Node::Height(0, 30)),
            ],
            true,
        ));
        assert!(matches!(rule.0, Node::All(ref rules) if rules.len() == 3));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0, 9, 0], &mut rng));
        assert_draws(&mut rng, 0);
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(7), [0, 15, 0], &mut rng));
        assert_draws(&mut rng, 1);

        // Empty junctions and a lone surviving rule collapse, drawing
        // nothing beyond the survivor itself.
        let mut rng = LegacyRandom::new(42);
        assert!(
            RuleTest(junction_node(Vec::new(), true)).test(BlockStateId(7), [0; 3], &mut rng)
        );
        assert!(
            !RuleTest(junction_node(Vec::new(), false)).test(BlockStateId(7), [0; 3], &mut rng)
        );
        let lone = RuleTest(junction_node(
            vec![
                RuleTest(Node::States(states([]))),
                RuleTest(Node::Height(20, 10)),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            false,
        ));
        assert!(matches!(lone.0, Node::RandomState(..)));
        assert!(lone.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);
    }

    #[test]
    fn junction_truncation_after_absorbing_constant_keeps_earlier_draws() {
        // An unknown tag (empty states) absorbs all_of: the random rule
        // before it still draws, the one after it never can.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::Height(0, 10)),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                RuleTest(Node::States(states([]))),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                RuleTest(Node::Height(20, 30)),
            ],
            true,
        ));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0, 5, 0], &mut rng));
        assert_draws(&mut rng, 1);

        // With no random rule before the absorbing constant, the
        // truncated one no longer vetoes pure_heights.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::Height(0, 10)),
                RuleTest(Node::States(states([]))),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                RuleTest(Node::Height(20, 30)),
            ],
            true,
        ));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0, 5, 0], &mut rng));
        assert_draws(&mut rng, 0);
        let mut out = Vec::new();
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(0, 10)]);

        // Same for any_of absorbing on `true`, and an absorbing
        // constant first collapses the whole junction with no draws.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::RandomState(BlockStateId(7), 0.0)),
                RuleTest(Node::True),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            false,
        ));
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);

        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::RandomStates(states([]), 1.0)),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            true,
        ));
        assert!(matches!(rule.0, Node::False));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
    }

    #[test]
    fn not_normalization_cancels_and_folds_constants() {
        let rule = RuleTest(not_node(RuleTest(not_node(RuleTest(Node::RandomState(
            BlockStateId(7),
            1.0,
        ))))));
        assert!(matches!(rule.0, Node::RandomState(..)));
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);

        let mut rng = LegacyRandom::new(42);
        let rule = RuleTest(not_node(RuleTest(Node::States(states([])))));
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        let rule = RuleTest(not_node(RuleTest(Node::Height(20, 10))));
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        let rule = RuleTest(not_node(RuleTest(Node::True)));
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
    }

    #[test]
    fn pure_heights_without_heights_leaves_out_exactly_as_is() {
        // The no-height fast path must not dedup or reorder a caller's
        // accumulator, duplicates included, and the small-case linear
        // dedup keeps first-occurrence order like the set path.
        let rule = RuleTest(Node::States(states([7])));
        let mut out = vec![(1, 2), (1, 2), (-5, 3)];
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(1, 2), (1, 2), (-5, 3)]);

        let rule = RuleTest(Node::All(vec![
            RuleTest(Node::Height(1, 2)),
            RuleTest(Node::Height(0, 10)),
            RuleTest(Node::Height(0, 10)),
        ]));
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(1, 2), (1, 2), (-5, 3), (0, 10)]);
    }

    #[test]
    fn contains_ranges_early_exit_and_constant_heights() {
        // Gapped ranges within the linear-scan size: probes below the
        // first range, in each gap, on both edges, and past the last
        // range exercise the sorted early exit.
        let ranges = states([10, 11, 20, 30, 31, 32]);
        assert_eq!(&*ranges, &[(10, 11), (20, 20), (30, 32)]);
        for (probe, expected) in [
            (0, false),
            (9, false),
            (10, true),
            (11, true),
            (12, false),
            (19, false),
            (20, true),
            (21, false),
            (29, false),
            (30, true),
            (32, true),
            (33, false),
            (u32::MAX, false),
        ] {
            assert_eq!(
                contains_ranges(&ranges, BlockStateId(probe)),
                expected,
                "probe {probe}"
            );
        }

        // A standalone inverted height is constant false: no invalid
        // range is emitted and the accumulator is left untouched.
        let rule = RuleTest(Node::Height(20, 10));
        let mut out = vec![(100, 200)];
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(100, 200)]);
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0, 15, 0], &mut rng));
        assert_draws(&mut rng, 0);

        // A standalone empty random match never draws, so it does not
        // veto pure_heights the way a live random test does.
        let rule = RuleTest(Node::RandomStates(states([]), 1.0));
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(100, 200)]);
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
    }

    #[test]
    fn junction_folds_when_rules_before_absorbing_constant_are_state_only() {
        // State-only rules before the terminator cannot change the
        // outcome or draw, so the junction folds to the constant and
        // the truncated random rule stays unreachable.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::States(states([7]))),
                RuleTest(Node::Not(Box::new(RuleTest(Node::State(BlockStateId(8)))))),
                RuleTest(Node::States(states([]))),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            true,
        ));
        assert!(matches!(rule.0, Node::False));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
        let mut out = vec![(100, 200)];
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(100, 200)]);

        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::State(BlockStateId(7))),
                RuleTest(Node::True),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            false,
        ));
        assert!(matches!(rule.0, Node::True));
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(8), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);

        // The folded constant then drops out of a parent junction as
        // its identity, leaving the parent's random rule to draw once.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(junction_node(
                    vec![
                        RuleTest(Node::States(states([7]))),
                        RuleTest(Node::States(states([]))),
                    ],
                    true,
                )),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            false,
        ));
        assert!(matches!(rule.0, Node::RandomState(..)));
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);

        // A live height test before the terminator keeps it (and its
        // pure_heights range), and a nested junction that may draw is
        // not state-only, so its draw still happens exactly once.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::Height(0, 10)),
                RuleTest(Node::States(states([]))),
            ],
            true,
        ));
        assert!(matches!(rule.0, Node::All(ref rules) if rules.len() == 2));
        let mut out = Vec::new();
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(0, 10)]);

        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::Any(vec![
                    RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                    RuleTest(Node::State(BlockStateId(8))),
                ])),
                RuleTest(Node::States(states([]))),
            ],
            true,
        ));
        assert!(matches!(rule.0, Node::All(ref rules) if rules.len() == 2));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);
    }
    #[test]
    fn junction_absorbing_inside_nested_junction_truncates_outer_rules() {
        // The absorbing empty state set sits inside a nested all_of:
        // flattening must still truncate everything after it, including
        // the outer junction's later random rule, while the height test
        // before it keeps its pure_heights range and the terminator.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::All(vec![
                    RuleTest(Node::Height(0, 10)),
                    RuleTest(Node::States(states([]))),
                    RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                ])),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                RuleTest(Node::Height(20, 30)),
            ],
            true,
        ));
        assert!(matches!(rule.0, Node::All(ref rules) if rules.len() == 2
            && matches!(rules[1].0, Node::False)));
        let mut rng = LegacyRandom::new(42);
        assert!(!rule.test(BlockStateId(7), [0, 5, 0], &mut rng));
        assert_draws(&mut rng, 0);
        let mut out = Vec::new();
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(0, 10)]);

        // Same through a nested any_of whose earlier rules are
        // state-only: the whole junction folds to `true` and neither
        // truncated random rule draws.
        let rule = RuleTest(junction_node(
            vec![
                RuleTest(Node::Any(vec![
                    RuleTest(Node::State(BlockStateId(7))),
                    RuleTest(Node::True),
                    RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
                ])),
                RuleTest(Node::RandomState(BlockStateId(7), 1.0)),
            ],
            false,
        ));
        assert!(matches!(rule.0, Node::True));
        let mut rng = LegacyRandom::new(42);
        assert!(rule.test(BlockStateId(8), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
    }

    #[test]
    fn full_span_height_is_constant_true() {
        // The dual of the inverted range: `i32::MIN..=i32::MAX` matches
        // every position, so it must fold like `always_true` instead of
        // being tested per block, vetoing `pure_heights` through a
        // random rule it makes unreachable, or emitting a range that
        // partitions nothing.
        let full = || RuleTest(Node::Height(i32::MIN, i32::MAX));
        let mut out = vec![(100, 200)];
        assert_eq!(full().pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(100, 200)]);
        let mut rng = LegacyRandom::new(42);
        for y in [i32::MIN, 0, i32::MAX] {
            assert!(full().test(BlockStateId(7), [0, y, 0], &mut rng));
        }
        assert!(matches!(not_node(full()), Node::False));

        // Absorbing in any_of: the random rule after it is unreachable,
        // so it is truncated, never draws, and no longer vetoes
        // pure_heights.
        let rule = RuleTest(junction_node(
            vec![full(), RuleTest(Node::RandomState(BlockStateId(7), 1.0))],
            false,
        ));
        assert!(matches!(rule.0, Node::True));
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 0);
        let mut out = Vec::new();
        assert_eq!(rule.pure_heights(&mut out), Some(()));
        assert!(out.is_empty());

        // Identity in all_of: it drops out, leaving the random rule to
        // draw exactly once; before an absorbing empty state set it is
        // state-only, so the junction folds outright.
        let rule = RuleTest(junction_node(
            vec![full(), RuleTest(Node::RandomState(BlockStateId(7), 1.0))],
            true,
        ));
        assert!(matches!(rule.0, Node::RandomState(..)));
        assert!(rule.test(BlockStateId(7), [0; 3], &mut rng));
        assert_draws(&mut rng, 1);
        let rule = RuleTest(junction_node(
            vec![full(), RuleTest(Node::States(states([])))],
            true,
        ));
        assert!(matches!(rule.0, Node::False));

        // One short of full span is still a live height test.
        let near = RuleTest(Node::Height(i32::MIN, i32::MAX - 1));
        assert!(!near.test(BlockStateId(7), [0, i32::MAX, 0], &mut rng));
        let mut out = Vec::new();
        assert_eq!(near.pure_heights(&mut out), Some(()));
        assert_eq!(out, vec![(i32::MIN, i32::MAX - 1)]);
    }
}

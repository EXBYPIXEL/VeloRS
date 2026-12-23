//! Nether delta patches with ordered rims, shifted contents and cavity checks.
//!
//! Copied from Horizon first (`DeltaFeature` decode/place,
//! cavity rule, rim-contents shift, draw order untouched),
//! then harmonized to Bedrock at the registry boundary:
//! the blocked set is named in Java ids, but a Bedrock
//! registry spells the spawner `minecraft:mob_spawner`,
//! so decode resolves that alias instead of failing the
//! whole feature. Production caller: `src/live48/delta.rs`
//! (`vanilla_delta_cells`) driven from `src/dimensions.rs`
//! nether decoration; it feeds a synthetic Java registry,
//! whose canonical names still resolve first.
use super::{
    DecodeError, Object, block_feature::FeatureBlockBindings, feature::FeatureWorld, required,
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::{
    geometry::Direction,
    random::{InvalidBound, RandomSource},
};
use std::{collections::BTreeSet, sync::Arc};
/// The seven cells a passed cavity check read: the
/// centre, then each neighbour in `Direction::ALL`
/// order. Retained so an overlapping shifted check
/// can reuse reads nothing has invalidated.
type ClearCells = [([i32; 3], BlockStateId); 7];
#[derive(Clone, Debug)]
pub struct DeltaFeature {
    contents: BlockStateId,
    rim: BlockStateId,
    size: IntProvider,
    rim_size: IntProvider,
    /// Sorted and deduplicated (decode collects it
    /// from a `BTreeSet`): the cavity check runs for
    /// every walked cell, so it binary-searches this
    /// contiguous slice instead of chasing `BTreeSet`
    /// nodes on each check.
    blocked: Arc<[BlockStateId]>,
    air: [BlockStateId; 3],
}
#[derive(Debug)]
pub enum DeltaError<E> {
    World(E),
    Random(InvalidBound),
}
impl<E: std::fmt::Display> std::fmt::Display for DeltaError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for DeltaError<E> {}
impl DeltaFeature {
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
            return Err(DecodeError::Field("delta depth or work"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let state = |name| {
            required(&object, name).and_then(|v| {
                bindings
                    .codec
                    .decode(v.get(), false)
                    .map_err(|e| DecodeError::Registry(e.to_string()))
            })
        };
        let contents = state("contents")?;
        let rim = state("rim")?;
        let mut provider = |name| {
            let p = IntProvider::decode(required(&object, name)?, depth + 1, remaining)?;
            if !delta_size_bounds_ok(delta_reachable_bounds(&p))
                || !delta_provider_sampleable(&p)
            {
                return Err(DecodeError::Field("delta size bounds"));
            }
            Ok(p)
        };
        let size = provider("size")?;
        let rim_size = provider("rim_size")?;
        let contents_name = &bindings
            .registry()
            .state(contents)
            .ok_or(DecodeError::Field("delta contents"))?
            .name;
        let mut blocked = BTreeSet::new();
        for name in BLOCKED_BLOCKS.iter().copied().chain([contents_name.as_str()]) {
            // Canonical (Java) spelling first; a Bedrock
            // registry only carries the alias spelling.
            let states = bindings
                .blocks
                .get(name)
                .or_else(|| bedrock_blocked_alias(name).and_then(|a| bindings.blocks.get(a)))
                .ok_or_else(|| DecodeError::Registry(format!("unknown delta block {name}")))?;
            blocked.extend(states.iter().copied());
        }
        Ok(Self {
            contents,
            rim,
            size,
            rim_size,
            blocked: blocked.into_iter().collect::<Vec<_>>().into(),
            air: bindings.air,
        })
    }
    pub fn place<W: FeatureWorld>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, DeltaError<W::Error>> {
        let draw_rim = random.next_double() < 0.9;
        let rim_x = if draw_rim {
            self.rim_size.sample(random).map_err(DeltaError::Random)?
        } else {
            0
        };
        let rim_z = if draw_rim {
            self.rim_size.sample(random).map_err(DeltaError::Random)?
        } else {
            0
        };
        let rim = draw_rim && rim_x != 0 && rim_z != 0;
        let rx = self.size.sample(random).map_err(DeltaError::Random)?;
        let rz = self.size.sample(random).map_err(DeltaError::Random)?;
        let mut any = false;
        for depth in 0..=rx.max(rz) {
            // Only `|x| >= depth - rz` keeps
            // `z = depth - |x|` within `rz`; walking the
            // whole `-max_x..=max_x` span and skipping
            // the interior costs O(rx^2) iterations for
            // O(rx) cells when `rx >> rz` (289 iterations
            // for 33 cells at `rx = 16, rz = 0`). The two
            // ranges below visit exactly the cells the
            // skip kept, still in ascending `x` order, so
            // the write order is unchanged.
            let (negative, positive) = delta_walk_x_ranges(depth, rx, rz);
            for x in negative.chain(positive) {
                let z = depth - x.abs();
                self.place_at(
                    world,
                    offset(origin, [x, 0, z]),
                    [rim_x, 0, rim_z],
                    rim,
                    &mut any,
                )?;
                if z != 0 {
                    self.place_at(
                        world,
                        offset(origin, [x, 0, -z]),
                        [rim_x, 0, rim_z],
                        rim,
                        &mut any,
                    )?;
                }
            }
        }
        Ok(any)
    }
    fn place_at<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        shift: [i32; 3],
        rim: bool,
        any: &mut bool,
    ) -> Result<(), DeltaError<W::Error>> {
        // Zero shift with no rim write (the rim chance
        // failed, or both rim components sampled zero):
        // the contents cell is `p` itself, nothing was
        // written since the check below, so rechecking
        // would repeat the same seven block reads and
        // reach the same answer. A shift of one or two
        // steps with no rim write overlaps that check
        // the same way -- the shifted centre and/or a
        // neighbour facing back at `p` were already
        // read and nothing was written since -- so the
        // retained reads are reused there too. A rim
        // write can change its own cell and, through
        // neighbour updates, adjacent ones, so retained
        // reads are dropped then; a shift of three or
        // more steps overlaps nothing. Only the reuse
        // case builds the retained-cells array: the
        // common rim path, the zero-shift shortcut and
        // long shifts would zero and fill seven tuples
        // just to drop them, so they take the plain
        // check that records nothing.
        let steps = i64::from(shift[0]).abs()
            + i64::from(shift[1]).abs()
            + i64::from(shift[2]).abs();
        let retain = !rim && steps <= 2 && shift != [0, 0, 0];
        let cells = if retain {
            let Some(cells) = self.clear_cells(world, p, None)? else {
                return Ok(());
            };
            Some(cells)
        } else {
            if !self.is_clear(world, p, None)? {
                return Ok(());
            }
            None
        };
        if rim {
            // A refused write (out of bounds / protected
            // cell at the Bedrock boundary) placed
            // nothing; `place` must not report success.
            *any |= world.set_block(p, self.rim, 3).map_err(DeltaError::World)?;
        }
        let shifted = offset(p, shift);
        // Unit shift with retained reads: the shifted
        // cell's neighbour facing back is `p` itself,
        // whose retained centre state already decides
        // that neighbour test -- air where a non-air
        // neighbour is required (every unit shift but
        // straight down, whose back neighbour is the
        // cell above and must be air), or the reverse.
        // When it already fails, the contents check
        // cannot pass, so skip reading the shifted
        // neighbours that precede it in `Direction`
        // order (four reads for an east shift with an
        // air centre, two for a south shift). Nothing
        // was written since the retained read (this is
        // the no-rim path), so the state is still exact.
        let back_neighbour_fails = steps == 1
            && cells.as_ref().is_some_and(|cells| {
                self.air.contains(&cells[0].1) != (shift == [0, -1, 0])
            });
        if (shift == [0, 0, 0] && !rim)
            || (!back_neighbour_fails
                && self.is_clear(world, shifted, cells.as_ref())?)
        {
            *any |= world
                .set_block(shifted, self.contents, 3)
                .map_err(DeltaError::World)?;
        }
        Ok(())
    }
    /// Cavity check at `p`, recording nothing: true
    /// when the centre is not blocked, the cell above
    /// is air and every other neighbour is not. A
    /// position present in `retained` is answered
    /// from there instead of reading the world again;
    /// the caller only retains reads no write since
    /// could have changed.
    fn is_clear<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        retained: Option<&ClearCells>,
    ) -> Result<bool, DeltaError<W::Error>> {
        self.check_clear(world, p, retained, None)
    }
    /// The same check, retaining every cell read so
    /// an overlapping shifted check can reuse them;
    /// `None` when the cavity check fails. Only the
    /// caller that will actually reuse the reads pays
    /// for building the array.
    fn clear_cells<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        retained: Option<&ClearCells>,
    ) -> Result<Option<ClearCells>, DeltaError<W::Error>> {
        let mut cells = [([0; 3], BlockStateId(0)); 7];
        let clear = self.check_clear(world, p, retained, Some(&mut cells))?;
        Ok(clear.then_some(cells))
    }
    fn check_clear<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        retained: Option<&ClearCells>,
        mut retain: Option<&mut ClearCells>,
    ) -> Result<bool, DeltaError<W::Error>> {
        let centre = Self::read(world, p, retained)?;
        if let Some(cells) = retain.as_deref_mut() {
            cells[0] = (p, centre);
        }
        if self.blocked.binary_search(&centre).is_ok() {
            return Ok(false);
        }
        for (index, direction) in Direction::ALL.into_iter().enumerate() {
            let neighbour = offset(p, direction.normal());
            let state = Self::read(world, neighbour, retained)?;
            if let Some(cells) = retain.as_deref_mut() {
                cells[index + 1] = (neighbour, state);
            }
            if self.air.contains(&state) != (direction == Direction::Up) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn read<W: FeatureWorld>(
        world: &mut W,
        p: [i32; 3],
        retained: Option<&ClearCells>,
    ) -> Result<BlockStateId, DeltaError<W::Error>> {
        if let Some(state) = retained.and_then(|cells| {
            cells
                .iter()
                .find(|(position, _)| *position == p)
                .map(|(_, state)| *state)
        }) {
            return Ok(state);
        }
        world.block(p).map_err(DeltaError::World)
    }
}
/// The `x` values at walk `depth` whose
/// `z = depth - |x|` lies in `0..=rz`, as the negative
/// then the positive range (either may be empty), in
/// ascending order overall. Sizes are decode-validated
/// to `0..=16`, so no subtraction here can overflow.
fn delta_walk_x_ranges(
    depth: i32,
    rx: i32,
    rz: i32,
) -> (std::ops::RangeInclusive<i32>, std::ops::RangeInclusive<i32>) {
    let max_x = rx.min(depth);
    let min_abs = (depth - rz).max(0);
    if min_abs == 0 {
        (-max_x..=max_x, 1..=0)
    } else if min_abs > max_x {
        (1..=0, 1..=0)
    } else {
        (-max_x..=-min_abs, min_abs..=max_x)
    }
}
fn offset(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| p[i].wrapping_add(d[i]))
}
/// A size/rim provider is only usable when every value
/// it can sample lies in `0..=16`. Checking the two
/// bounds separately is not enough: a clamped provider
/// whose clamp floor sits above its source ceiling
/// (e.g. source `0..=4`, clamp `100..=200`) reports
/// inverted bounds `[100, 4]`, which pass `min >= 0`
/// and `max <= 16` yet sample 100 — a walk/shift far
/// past the reach every caller budgets for. An empty
/// weighted list inverts the same way.
fn delta_size_bounds_ok([min, max]: [i32; 2]) -> bool {
    0 <= min && min <= max && max <= 16
}
/// Bounds of the values a provider can actually sample.
/// `IntProvider::bounds` folds in zero-weight weighted
/// entries, which `WeightedList::sample` can never pick
/// (its cumulative ends never advance past them), so a
/// dead entry like `Constant(100)` at weight 0 rejected
/// an otherwise valid size at decode -- contradicting
/// the sampleability walk below, which already accepts
/// zero-weight entries as unreachable. Recurse through
/// weighted lists (positive weights only) and clamps
/// (same intersection `bounds` computes, over reachable
/// source bounds); every other node keeps its bounds.
/// A weighted list with no positive entry folds to the
/// inverted `[i32::MAX, i32::MIN]` and stays rejected.
/// An inverted entry must stay inverted through the
/// fold, too: folding `Uniform(100..=0)` (which samples
/// its floor, 100) together with `Constant(2)` by plain
/// min/max yields `[2, 2]`, masking a size/shift of 100
/// behind bounds that pass `0..=16`. The same masking
/// hid an inverted clamp (`100..=0` samples its floor)
/// and inverted clamped-normal bounds, so any inverted
/// reachable entry poisons the whole list to the
/// sentinel, in either entry order.
fn delta_reachable_bounds(provider: &IntProvider) -> [i32; 2] {
    match provider {
        IntProvider::Weighted(list) => list
            .entries()
            .iter()
            .filter(|(_, weight)| *weight > 0)
            .fold(None::<[i32; 2]>, |bounds, (entry, _)| {
                let next = delta_reachable_bounds(entry);
                match bounds {
                    // An inverted entry, or the sentinel an
                    // earlier one left, poisons the list:
                    // plain min/max would mask it behind
                    // the other entries' bounds.
                    _ if next[0] > next[1] => Some([i32::MAX, i32::MIN]),
                    Some([lo, hi]) if lo <= hi => {
                        Some([lo.min(next[0]), hi.max(next[1])])
                    }
                    Some(sentinel) => Some(sentinel),
                    None => Some(next),
                }
            })
            .unwrap_or([i32::MAX, i32::MIN]),
        IntProvider::Clamped { source, min, max } => {
            let bounds = delta_reachable_bounds(source);
            [(*min).max(bounds[0]), (*max).min(bounds[1])]
        }
        _ => provider.bounds(),
    }
}
/// Bounds alone do not prove a provider can sample at
/// all: a trapezoid whose plateau sits below
/// `-(max - min) - 1` (the provider decoder only rejects a
/// plateau above the range) reports ordinary bounds
/// like `[0, 4]`, yet its slope exceeds the range, the
/// middle term goes negative, and samples escape
/// `[min, max]` (`0..=5` for plateau `-6` above). The
/// bad node can hide under a clamp (whose bounds
/// look fine) or a positive-weight weighted entry, so
/// walk those; a zero-weight entry is never sampled
/// and stays accepted. A plateau at or above
/// `-(max - min) - 1` (integer slope division) samples
/// inside `[min, max]` and also stays accepted. The
/// same hiding works for an over-wide uniform/biased
/// range: `0..=i32::MAX` under a `0..=4` clamp reports
/// reachable bounds `[0, 4]`, yet its sample width
/// `max - min + 1` exceeds `i32::MAX`, so the bounded
/// draw behind it fails on every attempt. Width exactly
/// `i32::MAX` still samples and stays accepted. A wide
/// trapezoid hides the same failure through wrapping
/// arithmetic: `0..=i32::MAX` with plateau `i32::MIN`
/// passes the plateau floor above, but its wrapping
/// slope is `0` and its middle term is `i32::MAX`, so
/// the `0..=middle` draw is wider than `i32::MAX` and
/// every sample fails -- `place` would error on every
/// attempt instead of the feature failing decode once.
/// The trapezoid arm therefore mirrors the wrapping
/// sample arithmetic exactly, without rejecting wide
/// trapezoids whose wrapping draws still succeed
/// (degenerate ones sampling their floor).
fn delta_provider_sampleable(provider: &IntProvider) -> bool {
    match provider {
        IntProvider::Trapezoid { min, max, plateau } => {
            // i64: min/max are provider-decoded, not yet
            // range-checked at this node (a clamp above
            // can hide a wide source).
            if i64::from(*plateau) < i64::from(*min) - i64::from(*max) - 1 {
                return false;
            }
            // Mirror `IntProvider::sample`'s wrapping
            // branches: each bounded draw fails exactly
            // when its width exceeds `i32::MAX` (or its
            // bound is non-positive).
            if *plateau == 0 && *max == min.wrapping_neg() {
                return max.wrapping_add(1) > 0;
            }
            let range = max.wrapping_sub(*min);
            if *plateau == range {
                // Uniform draw over `min..=max`.
                return i64::from(*max) - i64::from(*min)
                    < i64::from(i32::MAX);
            }
            let slope = range.wrapping_sub(*plateau) / 2;
            let middle = range.wrapping_sub(slope);
            // The slope draw always fits (`|slope|` is at
            // most `2^30`); the middle draw fails only at
            // `middle == i32::MAX` (width `i32::MAX + 1`).
            middle != i32::MAX
        }
        IntProvider::Uniform { min, max } => {
            i64::from(*max) - i64::from(*min) < i64::from(i32::MAX)
        }
        IntProvider::BiasedToBottom { min, max }
        | IntProvider::VeryBiasedToBottom { min, max } => {
            min <= max && i64::from(*max) - i64::from(*min) < i64::from(i32::MAX)
        }
        IntProvider::Clamped { source, .. } => delta_provider_sampleable(source),
        IntProvider::Weighted(list) => list
            .entries()
            .iter()
            .all(|(entry, weight)| *weight == 0 || delta_provider_sampleable(entry)),
        _ => true,
    }
}
/// Horizon's blocked set for the cavity check, in Java
/// ids; the contents block itself is added at decode.
const BLOCKED_BLOCKS: [&str; 7] = [
    "minecraft:bedrock",
    "minecraft:nether_bricks",
    "minecraft:nether_brick_fence",
    "minecraft:nether_brick_stairs",
    "minecraft:nether_wart",
    "minecraft:chest",
    "minecraft:spawner",
];
/// Bedrock spelling of a blocked block whose Java id
/// differs in the Bedrock catalog; `None` when both
/// catalogs spell it the same (or it is not blocked).
fn bedrock_blocked_alias(name: &str) -> Option<&'static str> {
    match name {
        "minecraft:spawner" => Some("minecraft:mob_spawner"),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spawner_resolves_under_its_bedrock_name() {
        assert_eq!(
            bedrock_blocked_alias("minecraft:spawner"),
            Some("minecraft:mob_spawner")
        );
        // Every other blocked block is spelled the same
        // in Bedrock; foreign ids are never guessed.
        for name in BLOCKED_BLOCKS {
            if name != "minecraft:spawner" {
                assert_eq!(bedrock_blocked_alias(name), None, "{name}");
            }
        }
        assert_eq!(bedrock_blocked_alias("custom:spawner"), None);
        assert_eq!(bedrock_blocked_alias("spawner"), None);
    }
    #[test]
    fn inverted_provider_bounds_are_rejected() {
        assert!(delta_size_bounds_ok([0, 4]));
        assert!(delta_size_bounds_ok([0, 16]));
        assert!(delta_size_bounds_ok([2, 2]));
        // Clamp floor above the source ceiling, and the
        // empty weighted list: both invert, both sample
        // outside 0..=16 despite each bound looking fine.
        assert!(!delta_size_bounds_ok([100, 4]));
        assert!(!delta_size_bounds_ok([i32::MAX, i32::MIN]));
        assert!(!delta_size_bounds_ok([-1, 4]));
        assert!(!delta_size_bounds_ok([0, 17]));
    }
    #[test]
    fn unsampleable_trapezoid_plateau_is_rejected() {
        let trapezoid = |plateau| IntProvider::Trapezoid {
            min: 0,
            max: 4,
            plateau,
        };
        // Bounds look fine either way; only the plateau
        // decides whether sampling can ever succeed.
        assert!(delta_size_bounds_ok(trapezoid(-100).bounds()));
        assert!(!delta_provider_sampleable(&trapezoid(-100)));
        assert!(!delta_provider_sampleable(&trapezoid(-6)));
        // Plateau at/above -(max - min) - 1 samples in
        // range (slope = (4 + 5) / 2 = 4, middle = 0).
        assert!(delta_provider_sampleable(&trapezoid(-5)));
        assert!(delta_provider_sampleable(&trapezoid(-4)));
        assert!(delta_provider_sampleable(&trapezoid(0)));
        assert!(delta_provider_sampleable(&trapezoid(4)));
        // Hidden under a clamp whose bounds pass.
        let clamped = IntProvider::Clamped {
            source: Box::new(trapezoid(-100)),
            min: 0,
            max: 4,
        };
        assert!(delta_size_bounds_ok(clamped.bounds()));
        assert!(!delta_provider_sampleable(&clamped));
        // Positive-weight weighted entry: reachable.
        // Zero-weight entry: never sampled, accepted.
        let weighted = |weight| {
            IntProvider::Weighted(
                super::super::weighted::WeightedList::new(vec![
                    (IntProvider::Constant(2), 1),
                    (trapezoid(-100), weight),
                ])
                .unwrap(),
            )
        };
        assert!(!delta_provider_sampleable(&weighted(1)));
        assert!(delta_provider_sampleable(&weighted(0)));
        assert!(delta_provider_sampleable(&IntProvider::Uniform {
            min: 0,
            max: 4,
        }));
    }
    #[test]
    fn over_wide_range_provider_is_rejected() {
        // Each source is wider than i32::MAX values, so
        // its bounded draw can never succeed; under a
        // 0..=4 clamp the reachable bounds still pass.
        for source in [
            IntProvider::Uniform {
                min: 0,
                max: i32::MAX,
            },
            IntProvider::BiasedToBottom {
                min: 0,
                max: i32::MAX,
            },
            IntProvider::VeryBiasedToBottom {
                min: -1,
                max: i32::MAX - 1,
            },
        ] {
            let clamped = IntProvider::Clamped {
                source: Box::new(source),
                min: 0,
                max: 4,
            };
            assert!(delta_size_bounds_ok(delta_reachable_bounds(&clamped)));
            assert!(!delta_provider_sampleable(&clamped));
            let mut random = horizon_core::random::LegacyRandom::new(1);
            assert!(clamped.sample(&mut random).is_err());
        }
        // Width exactly i32::MAX is the widest range the
        // bounded draw accepts; it stays sampleable.
        assert!(delta_provider_sampleable(&IntProvider::Uniform {
            min: 0,
            max: i32::MAX - 1,
        }));
        assert!(delta_provider_sampleable(
            &IntProvider::BiasedToBottom {
                min: 0,
                max: i32::MAX - 1,
            }
        ));
        // A zero-weight over-wide entry is never sampled.
        let weighted = IntProvider::Weighted(
            super::super::weighted::WeightedList::new(vec![
                (IntProvider::Constant(2), 1),
                (
                    IntProvider::Uniform {
                        min: 0,
                        max: i32::MAX,
                    },
                    0,
                ),
            ])
            .unwrap(),
        );
        assert!(delta_provider_sampleable(&weighted));
    }
    #[test]
    fn wrapping_trapezoid_under_clamp_is_rejected() {
        // Each source passes the plateau floor and, under
        // a 0..=4 clamp, the reachable-bounds check, yet
        // its wrapping sample arithmetic makes a bounded
        // draw wider than i32::MAX, so every sample
        // fails. Decode must reject it once instead.
        for source in [
            // Slope wraps to 0, middle is i32::MAX.
            IntProvider::Trapezoid {
                min: 0,
                max: i32::MAX,
                plateau: i32::MIN,
            },
            // Plateau equals the wrapping range: uniform
            // draw over a range wider than i32::MAX.
            IntProvider::Trapezoid {
                min: -1_073_741_824,
                max: 1_073_741_824,
                plateau: i32::MIN,
            },
            IntProvider::Trapezoid {
                min: -i32::MAX,
                max: 0,
                plateau: i32::MAX,
            },
            // Middle term lands exactly on i32::MAX.
            IntProvider::Trapezoid {
                min: -2_000_000_000,
                max: 4,
                plateau: -2_000_000_005,
            },
        ] {
            let clamped = IntProvider::Clamped {
                source: Box::new(source),
                min: 0,
                max: 4,
            };
            assert!(delta_size_bounds_ok(delta_reachable_bounds(&clamped)));
            assert!(!delta_provider_sampleable(&clamped));
            let mut random = horizon_core::random::LegacyRandom::new(1);
            assert!(clamped.sample(&mut random).is_err());
        }
        // One step up from the first case the wrapping
        // draws degenerate to the floor and sampling
        // succeeds; it must stay accepted.
        let degenerate = IntProvider::Clamped {
            source: Box::new(IntProvider::Trapezoid {
                min: 0,
                max: i32::MAX,
                plateau: i32::MIN + 1,
            }),
            min: 0,
            max: 4,
        };
        assert!(delta_provider_sampleable(&degenerate));
        let mut random = horizon_core::random::LegacyRandom::new(1);
        assert_eq!(degenerate.sample(&mut random), Ok(0));
        // A zero-weight wrapping trapezoid is never
        // sampled and stays accepted.
        let weighted = IntProvider::Weighted(
            super::super::weighted::WeightedList::new(vec![
                (IntProvider::Constant(2), 1),
                (
                    IntProvider::Trapezoid {
                        min: 0,
                        max: i32::MAX,
                        plateau: i32::MIN,
                    },
                    0,
                ),
            ])
            .unwrap(),
        );
        assert!(delta_provider_sampleable(&weighted));
    }
    #[test]
    fn zero_weight_entry_bounds_do_not_reject_provider() {
        let weighted = |dead: IntProvider, weight| {
            IntProvider::Weighted(
                super::super::weighted::WeightedList::new(vec![
                    (IntProvider::Constant(2), 1),
                    (dead, weight),
                ])
                .unwrap(),
            )
        };
        // The dead entry is never sampled, so its bounds
        // must not reject the provider -- even though the
        // plain bounds fold them in and would reject it.
        let dead = weighted(IntProvider::Constant(100), 0);
        assert!(!delta_size_bounds_ok(dead.bounds()));
        assert_eq!(delta_reachable_bounds(&dead), [2, 2]);
        assert!(delta_size_bounds_ok(delta_reachable_bounds(&dead)));
        // Same entry at positive weight is reachable and
        // still rejected; nested under a clamp too.
        let live = weighted(IntProvider::Constant(100), 1);
        assert_eq!(delta_reachable_bounds(&live), [2, 100]);
        assert!(!delta_size_bounds_ok(delta_reachable_bounds(&live)));
        let clamped_dead = IntProvider::Clamped {
            source: Box::new(dead),
            min: 0,
            max: 4,
        };
        assert_eq!(delta_reachable_bounds(&clamped_dead), [2, 2]);
        // A clamp cannot resurrect an inverted reachable
        // range: floor above the source ceiling samples
        // the floor (100), outside 0..=16.
        let inverted = IntProvider::Clamped {
            source: Box::new(IntProvider::Uniform { min: 0, max: 4 }),
            min: 100,
            max: 200,
        };
        assert!(!delta_size_bounds_ok(delta_reachable_bounds(&inverted)));
    }
    #[test]
    fn inverted_entry_bounds_are_not_masked_by_weighted_fold() {
        // An inverted uniform samples its floor: the
        // bounded draw returns `min` for `min >= max`.
        let inverted = IntProvider::Uniform { min: 100, max: 0 };
        let mut random = horizon_core::random::LegacyRandom::new(1);
        assert_eq!(inverted.sample(&mut random), Ok(100));
        let weighted = |entries: Vec<(IntProvider, i32)>| {
            IntProvider::Weighted(
                super::super::weighted::WeightedList::new(entries).unwrap(),
            )
        };
        // Folding the inverted entry with a sane one by
        // plain min/max gave [2, 2] and passed decode,
        // yet half the samples are 100. Either order
        // must stay rejected.
        for entries in [
            vec![(IntProvider::Constant(2), 1), (inverted.clone(), 1)],
            vec![(inverted.clone(), 1), (IntProvider::Constant(2), 1)],
            // An inverted clamp samples its floor the
            // same way and was masked identically.
            vec![
                (IntProvider::Constant(2), 1),
                (
                    IntProvider::Clamped {
                        source: Box::new(IntProvider::Constant(2)),
                        min: 100,
                        max: 0,
                    },
                    1,
                ),
            ],
        ] {
            let provider = weighted(entries);
            assert_eq!(
                delta_reachable_bounds(&provider),
                [i32::MAX, i32::MIN]
            );
            assert!(!delta_size_bounds_ok(delta_reachable_bounds(
                &provider
            )));
        }
        // A zero-weight inverted entry is never sampled
        // and stays accepted, like other dead entries.
        let dead = weighted(vec![
            (IntProvider::Constant(2), 1),
            (inverted, 0),
        ]);
        assert_eq!(delta_reachable_bounds(&dead), [2, 2]);
        assert!(delta_size_bounds_ok(delta_reachable_bounds(&dead)));
    }
    #[test]
    fn refused_writes_do_not_report_placement() {
        struct RefusingWorld;
        impl crate::worldgen::feature::FeatureWorld for RefusingWorld {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                // Air above the origin plane, solid on it:
                // the single walked cell is clear.
                Ok(BlockStateId(if position[1] > 31 { 0 } else { 12 }))
            }
            fn set_block(
                &mut self,
                _position: [i32; 3],
                _state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let feature = DeltaFeature {
            contents: BlockStateId(3),
            rim: BlockStateId(4),
            size: IntProvider::Constant(0),
            rim_size: IntProvider::Constant(0),
            blocked: Arc::from(&[] as &[BlockStateId]),
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        assert_eq!(
            feature.place(&mut RefusingWorld, &mut random, [0, 31, 0]),
            Ok(false)
        );
    }
    #[test]
    fn zero_shift_does_not_recheck_the_same_cell() {
        #[derive(Default)]
        struct CountingWorld {
            reads: usize,
            writes: Vec<([i32; 3], BlockStateId)>,
        }
        impl crate::worldgen::feature::FeatureWorld for CountingWorld {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                // Air above the origin plane, solid on it:
                // the single walked cell is clear.
                Ok(BlockStateId(if position[1] > 31 { 0 } else { 12 }))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                Ok(true)
            }
        }
        // Rim size zero: whether or not the rim chance
        // draws, both shift components are zero and no
        // rim is written, so the contents check targets
        // the cell the first check just cleared.
        let feature = DeltaFeature {
            contents: BlockStateId(3),
            rim: BlockStateId(4),
            size: IntProvider::Constant(0),
            rim_size: IntProvider::Constant(0),
            blocked: Arc::from(&[] as &[BlockStateId]),
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
        };
        let mut world = CountingWorld::default();
        let mut random = horizon_core::random::LegacyRandom::new(42);
        assert_eq!(
            feature.place(&mut world, &mut random, [0, 31, 0]),
            Ok(true)
        );
        assert_eq!(world.writes, vec![([0, 31, 0], BlockStateId(3))]);
        // One cavity check: the cell plus its six
        // neighbours. Rechecking the same cell for the
        // contents write would read all seven again.
        assert_eq!(world.reads, 7);
    }
    #[test]
    fn short_axis_shift_reuses_overlapping_reads() {
        #[derive(Default)]
        struct PlaneWorld {
            reads: usize,
            writes: Vec<([i32; 3], BlockStateId)>,
            overrides: std::collections::BTreeMap<[i32; 3], BlockStateId>,
        }
        impl crate::worldgen::feature::FeatureWorld for PlaneWorld {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                // Air above the origin plane, solid on it:
                // every walked cell on the plane is clear
                // until a write overrides it.
                Ok(self.overrides.get(&position).copied().unwrap_or(
                    BlockStateId(if position[1] > 31 { 0 } else { 12 }),
                ))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                self.overrides.insert(position, state);
                Ok(true)
            }
        }
        let feature = |rim| DeltaFeature {
            contents: BlockStateId(3),
            rim,
            size: IntProvider::Constant(0),
            rim_size: IntProvider::Constant(0),
            blocked: Arc::from(&[] as &[BlockStateId]),
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
        };
        // One-step shift, no rim write: the shifted
        // centre is the first check's east neighbour
        // and its west neighbour is the first centre,
        // so the second check reads five cells, not
        // seven (7 + 5 = 12, was 14).
        let mut world = PlaneWorld::default();
        let mut any = false;
        feature(BlockStateId(4))
            .place_at(&mut world, [0, 31, 0], [1, 0, 0], false, &mut any)
            .unwrap();
        assert!(any);
        assert_eq!(world.writes, vec![([1, 31, 0], BlockStateId(3))]);
        assert_eq!(world.reads, 12);
        // Two-step shift: only the neighbour facing
        // back at the first cell overlaps (7 + 6 = 13).
        let mut world = PlaneWorld::default();
        let mut any = false;
        feature(BlockStateId(4))
            .place_at(&mut world, [0, 31, 0], [2, 0, 0], false, &mut any)
            .unwrap();
        assert!(any);
        assert_eq!(world.writes, vec![([2, 31, 0], BlockStateId(3))]);
        assert_eq!(world.reads, 13);
        // A rim write invalidates retained reads: the
        // rim state here is air, so after writing it
        // the shifted cell's west neighbour is air and
        // its check must fail on a fresh read, not
        // pass on the solid state read before the
        // write. Contents are not written.
        let mut world = PlaneWorld::default();
        let mut any = false;
        feature(BlockStateId(0))
            .place_at(&mut world, [0, 31, 0], [1, 0, 0], true, &mut any)
            .unwrap();
        assert!(any);
        assert_eq!(world.writes, vec![([0, 31, 0], BlockStateId(0))]);
        // First check 7, second check centre + down +
        // up + north + south + west (fails there) = 13.
        assert_eq!(world.reads, 13);
    }

    #[test]
    fn air_centre_unit_shift_skips_the_doomed_contents_check() {
        struct PitWorld {
            reads: usize,
            writes: Vec<([i32; 3], BlockStateId)>,
            air_centre: bool,
        }
        impl crate::worldgen::feature::FeatureWorld for PitWorld {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                // Air above the origin plane, solid on it,
                // and optionally an air centre: a one-cell
                // pit whose cavity check still passes
                // (air centre, solid sides and floor).
                let air = position[1] > 31
                    || (self.air_centre && position == [0, 31, 0]);
                Ok(BlockStateId(if air { 0 } else { 12 }))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                Ok(true)
            }
        }
        let feature = DeltaFeature {
            contents: BlockStateId(3),
            rim: BlockStateId(4),
            size: IntProvider::Constant(0),
            rim_size: IntProvider::Constant(0),
            blocked: Arc::from(&[] as &[BlockStateId]),
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
        };
        let run = |air_centre, shift| {
            let mut world = PitWorld {
                reads: 0,
                writes: Vec::new(),
                air_centre,
            };
            let mut any = false;
            feature
                .place_at(&mut world, [0, 31, 0], shift, false, &mut any)
                .unwrap();
            (any, world.writes, world.reads)
        };
        // East unit shift from an air centre: the
        // shifted cell's west neighbour is that air
        // centre, so its cavity check cannot pass.
        // Only the first check reads (7); reading the
        // shifted down/up/north/south neighbours first
        // would make it 11 for the same no-write result.
        assert_eq!(run(true, [1, 0, 0]), (false, Vec::new(), 7));
        // South unit shift: the north neighbour is the
        // air centre; the doomed check would read the
        // shifted down/up neighbours first (9 total).
        assert_eq!(run(true, [0, 0, 1]), (false, Vec::new(), 7));
        // Two-step shift from the same air centre is
        // not doomed -- the back neighbour is the solid
        // east cell -- so contents still land, reading
        // the shifted check as before (7 + 6, west
        // retained).
        assert_eq!(
            run(true, [2, 0, 0]),
            (true, vec![([2, 31, 0], BlockStateId(3))], 13)
        );
        // Straight-down unit shift from a solid centre:
        // the back neighbour is the cell above, which
        // must be air, so this check is doomed the
        // other way and likewise reads nothing more.
        assert_eq!(run(false, [0, -1, 0]), (false, Vec::new(), 7));
    }
    #[test]
    fn rim_path_rechecks_shifted_cell_from_the_world() {
        #[derive(Default)]
        struct PlaneWorld {
            reads: usize,
            writes: Vec<([i32; 3], BlockStateId)>,
            overrides: std::collections::BTreeMap<[i32; 3], BlockStateId>,
        }
        impl crate::worldgen::feature::FeatureWorld for PlaneWorld {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                // Air above the origin plane, solid on it:
                // every cell on the plane is clear until a
                // write overrides it.
                Ok(self.overrides.get(&position).copied().unwrap_or(
                    BlockStateId(if position[1] > 31 { 0 } else { 12 }),
                ))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                self.overrides.insert(position, state);
                Ok(true)
            }
        }
        let feature = DeltaFeature {
            contents: BlockStateId(3),
            rim: BlockStateId(4),
            size: IntProvider::Constant(0),
            rim_size: IntProvider::Constant(0),
            blocked: Arc::from(&[] as &[BlockStateId]),
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
        };
        // Rim write with a diagonal one-step shift: the
        // shifted check overlaps the first check, but
        // the rim write invalidates those reads, so it
        // must read all seven cells again (7 + 7 = 14)
        // even though the first check now records
        // nothing on this path. Rim and contents both
        // land.
        let mut world = PlaneWorld::default();
        let mut any = false;
        feature
            .place_at(&mut world, [0, 31, 0], [1, 0, 1], true, &mut any)
            .unwrap();
        assert!(any);
        assert_eq!(
            world.writes,
            vec![
                ([0, 31, 0], BlockStateId(4)),
                ([1, 31, 1], BlockStateId(3)),
            ]
        );
        assert_eq!(world.reads, 14);
    }
    #[test]
    fn blocked_centre_lookup_hits_and_misses() {
        #[derive(Default)]
        struct PlaneWorld {
            writes: Vec<([i32; 3], BlockStateId)>,
        }
        impl crate::worldgen::feature::FeatureWorld for PlaneWorld {
            type Error = std::convert::Infallible;
            fn block(
                &mut self,
                position: [i32; 3],
            ) -> Result<BlockStateId, Self::Error> {
                // Air above the origin plane, solid (12)
                // on it: the single walked cell is clear
                // unless 12 is in the blocked slice.
                Ok(BlockStateId(if position[1] > 31 { 0 } else { 12 }))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                Ok(true)
            }
        }
        let feature = |blocked: &[BlockStateId]| DeltaFeature {
            contents: BlockStateId(3),
            rim: BlockStateId(4),
            size: IntProvider::Constant(0),
            rim_size: IntProvider::Constant(0),
            blocked: Arc::from(blocked),
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
        };
        // Sorted, as decode stores it, with the centre
        // state present: the binary search must hit
        // and nothing is placed.
        let mut world = PlaneWorld::default();
        let mut random = horizon_core::random::LegacyRandom::new(42);
        assert_eq!(
            feature(&[BlockStateId(5), BlockStateId(12), BlockStateId(20)])
                .place(&mut world, &mut random, [0, 31, 0]),
            Ok(false)
        );
        assert!(world.writes.is_empty());
        // Centre state absent between its neighbours:
        // the search must miss and contents are placed.
        let mut world = PlaneWorld::default();
        let mut random = horizon_core::random::LegacyRandom::new(42);
        assert_eq!(
            feature(&[BlockStateId(5), BlockStateId(11), BlockStateId(20)])
                .place(&mut world, &mut random, [0, 31, 0]),
            Ok(true)
        );
        assert_eq!(world.writes, vec![([0, 31, 0], BlockStateId(3))]);
    }
    #[test]
    fn walk_x_ranges_match_the_skipped_interior_walk() {
        // Exhaustive over every decode-valid size pair:
        // the pruned ranges must yield exactly the `x`
        // values the old full-span walk kept after its
        // `z > rz` skip, in the same ascending order
        // (the write order), with no duplicates at the
        // `min_abs == 0` seam.
        for rx in 0..=16i32 {
            for rz in 0..=16i32 {
                for depth in 0..=rx.max(rz) {
                    let max_x = rx.min(depth);
                    let expected: Vec<i32> = (-max_x..=max_x)
                        .filter(|x| depth - (*x).abs() <= rz)
                        .collect();
                    let (negative, positive) = delta_walk_x_ranges(depth, rx, rz);
                    let actual: Vec<i32> = negative.chain(positive).collect();
                    assert_eq!(actual, expected, "rx={rx} rz={rz} depth={depth}");
                }
            }
        }
        // The motivating case: a wide, flat delta walks
        // 33 cells, not 289 span iterations.
        let cells: usize = (0..=16)
            .map(|depth| {
                let (negative, positive) = delta_walk_x_ranges(depth, 16, 0);
                negative.count() + positive.count()
            })
            .sum();
        assert_eq!(cells, 33);
    }
}

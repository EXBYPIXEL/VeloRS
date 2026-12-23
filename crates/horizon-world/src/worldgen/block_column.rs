//! Ordered column obstruction checks, layer truncation and provider writes.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
    state_provider::{BlockStateProvider, StateProviderError},
    value_provider::IntProvider,
};
use horizon_core::{
    geometry::Direction,
    random::{InvalidBound, RandomSource},
};
use serde_json::value::RawValue;

#[derive(Clone, Debug)]
struct Layer {
    height: IntProvider,
    provider: BlockStateProvider,
}
#[derive(Clone, Debug)]
pub struct BlockColumnFeature {
    layers: Vec<Layer>,
    direction: Direction,
    allowed: BlockPredicate,
    prioritize_tip: bool,
}
#[derive(Debug)]
pub enum BlockColumnError<E> {
    Random(InvalidBound),
    Provider(StateProviderError<E>),
    Query(PlacementQueryError),
    World(E),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for BlockColumnError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random(e) => e.fmt(f),
            Self::Provider(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("block column work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BlockColumnError<E> {}
impl BlockColumnFeature {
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
            return Err(DecodeError::Field("block column depth or work"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let values: Vec<Box<RawValue>> = serde_json::from_str(required(&object, "layers")?.get())?;
        let mut layers = Vec::with_capacity(values.len());
        for raw in values {
            let layer: Object = serde_json::from_str(raw.get())?;
            let height = IntProvider::decode(required(&layer, "height")?, depth + 1, remaining)?;
            // Vanilla layer heights are non-negative int providers, but
            // IntProvider::bounds() is not the sample range: a clamped
            // provider whose window is disjoint from its source reports
            // an inverted interval (source 50 clamped to 0..=10 reports
            // [50, 10] yet always samples 10; source -1 clamped to
            // 5..=10 reports [5, -1] yet always samples 5), so rejecting
            // inverted bounds refuses valid vanilla data. The fold is
            // also unsound the other way: a weighted list mixing that
            // [5, -1] shape (source 5 clamped to -10..=-1, sampling -1)
            // with a constant 0 folds to [0, 0] and slips a negative
            // height through to place(). Validate the true sample range
            // instead, at decode, before any RNG draws are consumed.
            match height_sample_range(&height) {
                Some([low, _]) if low >= 0 => {}
                _ => return Err(DecodeError::Field("negative block column height")),
            }
            let (providers, catalog, _) = bindings
                .simple_blocks
                .as_ref()
                .ok_or(DecodeError::Field("block column provider bindings"))?;
            let provider = catalog.provider_with_budget(
                required(&layer, "provider")?.get(),
                providers,
                depth + 1,
                remaining,
            )?;
            layers.push(Layer { height, provider });
        }
        let name: String = serde_json::from_str(required(&object, "direction")?.get())?;
        let direction = match name.as_str() {
            "down" => Direction::Down,
            "up" => Direction::Up,
            "north" => Direction::North,
            "south" => Direction::South,
            "west" => Direction::West,
            "east" => Direction::East,
            _ => return Err(DecodeError::Field("block column direction")),
        };
        let allowed = BlockPredicate::decode_with_blocks(
            required(&object, "allowed_placement")?.get(),
            depth + 1,
            remaining,
            Some(bindings),
        )?;
        // Horizon/vanilla codec: `prioritize_tip` is
        // `optionalFieldOf(..., false)` — vanilla columns such as kelp
        // omit it entirely, so absence must decode, not error.
        let prioritize_tip = match optional(&object, "prioritize_tip") {
            Some(raw) => serde_json::from_str(raw.get())?,
            None => false,
        };
        Ok(Self {
            layers,
            direction,
            allowed,
            prioritize_tip,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, BlockColumnError<W::Error>> {
        // Vanilla columns have a handful of layers; keep sampled heights
        // on the stack and only spill to the heap for pathological layer
        // counts, so the common place() does no allocation.
        let mut inline_heights = [0_i32; 8];
        let mut spilled_heights;
        let heights: &mut [i32] = if self.layers.len() <= inline_heights.len() {
            &mut inline_heights[..self.layers.len()]
        } else {
            spilled_heights = vec![0_i32; self.layers.len()];
            &mut spilled_heights
        };
        let mut total = 0_i32;
        for (layer, slot) in self.layers.iter().zip(heights.iter_mut()) {
            let height = layer
                .height
                .sample(random)
                .map_err(BlockColumnError::Random)?;
            if height < 0 {
                return Err(BlockColumnError::WorkLimit);
            }
            total = total
                .checked_add(height)
                .ok_or(BlockColumnError::WorkLimit)?;
            *slot = height;
        }
        if total == 0 {
            return Ok(false);
        }
        let step = self.direction.normal();
        // Direction normals are unit-axis steps, so only one coordinate
        // moves. A step past the i32 coordinate edge is an obstruction,
        // never a wrap to the opposite side of the world.
        let axis = if step[0] != 0 {
            0
        } else if step[1] != 0 {
            1
        } else {
            2
        };
        let delta = step[axis];
        let advance = |p: [i32; 3]| -> Option<[i32; 3]> {
            let mut next = p;
            next[axis] = p[axis].checked_add(delta)?;
            Some(next)
        };
        let mut query_position = advance(origin);
        let mut budget = 1_048_576_usize;
        // Writes after truncation sum to exactly the allowed height
        // (truncate removes total - allowed), so track it directly
        // instead of re-folding every layer height.
        let mut remaining_writes = total;
        // Every query and every write spends one budget unit, so a
        // column can only finish when queries + writes <= budget.
        // Once `query_cap(budget)` queries have all passed, the
        // outcome is already decided: an obstruction any later caps
        // the column above what the remaining budget can write, and
        // no obstruction leaves `total` writes against even less
        // budget. Both end in the pre-write WorkLimit below, so
        // querying further only burns predicate tests on the world
        // (half the budget's worth for a pathological height).
        for index in 0..total.min(query_cap(budget)) {
            spend(&mut budget)?;
            // Horizon order: the first allowed-placement query is one step
            // beyond the origin, then one step per sampled block; the first
            // failing position (or the coordinate edge, which has no
            // supporting position to test) caps the column at `index`.
            let allowed = match query_position {
                Some(position) => self
                    .allowed
                    .test(world, position)
                    .map_err(BlockColumnError::Query)?,
                None => false,
            };
            if !allowed {
                truncate(heights, total, index, self.prioritize_tip);
                remaining_writes = index;
                break;
            }
            query_position = advance(query_position.expect("allowed position"));
        }
        // Fail before the first write if the (possibly truncated) column
        // cannot finish within the remaining budget; otherwise WorkLimit
        // would surface mid-column and leave a partial column placed.
        // This pre-check also makes a per-write budget spend redundant:
        // the write loop runs exactly remaining_writes times.
        if remaining_writes as i64 > budget as i64 {
            return Err(BlockColumnError::WorkLimit);
        }
        let mut position = origin;
        for (layer, height) in self.layers.iter().zip(heights.iter().copied()) {
            for _ in 0..height {
                let state = layer
                    .provider
                    .get_state(world, random, position)
                    .map_err(BlockColumnError::Provider)?;
                world
                    .set_block(position, state, 2)
                    .map_err(BlockColumnError::World)?;
                remaining_writes -= 1;
                if remaining_writes > 0 {
                    position = advance(position).ok_or(BlockColumnError::WorkLimit)?;
                }
            }
        }
        Ok(true)
    }
}
/// True inclusive range of values `sample()` can return, or `None` when
/// the provider can only fail (empty/zero-total weighted list, or an
/// inverted min/max window). Unlike `IntProvider::bounds()`, clamping is
/// applied to the source range itself, so a disjoint clamp window yields
/// the single value it always samples. Zero-weight entries never win a
/// weighted draw, so they do not widen the range; an entry that can only
/// fail likewise contributes no value. Nesting depth is already bounded
/// by the provider decoder, so the recursion is shallow.
fn height_sample_range(provider: &IntProvider) -> Option<[i32; 2]> {
    match provider {
        IntProvider::Constant(value) => Some([*value, *value]),
        IntProvider::Uniform { min, max }
        | IntProvider::BiasedToBottom { min, max }
        | IntProvider::VeryBiasedToBottom { min, max } => {
            // These sample through a single `next_int_bound(width)`
            // draw, and a width above `i32::MAX` cannot be expressed
            // as that bound: uniform rejects it outright and the
            // biased forms wrap it to a non-positive bound. Such a
            // provider can only fail, so it has no sample range —
            // reporting `[min, max]` let decode accept e.g. a uniform
            // `0..=i32::MAX` height clamped to `0..=10` that place()
            // could then never sample.
            (min <= max && i64::from(*max) - i64::from(*min) < i64::from(i32::MAX))
                .then_some([*min, *max])
        }
        IntProvider::Trapezoid { min, max, plateau } => {
            if min > max {
                return None;
            }
            // Mirror sample()'s wrapping arithmetic instead of assuming
            // [min, max]: a plateau at (or one below) an i32::MAX-wide
            // range draws through next_int_between_inclusive(0, i32::MAX)
            // or the equivalent uniform width, which always fails, so
            // reporting [min, max] let decode accept a height place()
            // could never sample (even clamped, the source errors
            // before the clamp). A very negative plateau (the decoder
            // only rejects plateau above the range) likewise wraps the
            // slope and samples well past max.
            if *plateau == 0 && *max == min.wrapping_neg() {
                // Symmetric form draws next_int_bound(max + 1) twice;
                // at max == i32::MAX that bound wraps negative.
                let bound = max.wrapping_add(1);
                // min == -max here; spelling it that way avoids
                // negating i32::MIN in the min == max == i32::MIN
                // corner, where the bound check already fails.
                return (bound > 0).then_some([*min, *max]);
            }
            let range = max.wrapping_sub(*min);
            if *plateau == range {
                // Degenerates to a uniform inclusive draw.
                return (i64::from(*max) - i64::from(*min) < i64::from(i32::MAX))
                    .then_some([*min, *max]);
            }
            let slope = range.wrapping_sub(*plateau) / 2;
            let middle = range.wrapping_sub(slope);
            if middle >= i32::MAX || slope >= i32::MAX {
                // Inclusive draw 0..=middle (or 0..=slope) is wider
                // than any expressible next_int_bound bound.
                return None;
            }
            // Left and right draws are independent intervals starting
            // at 0 (a negative end draws exactly 0), so their sum is
            // the contiguous interval below, wrapping past i32::MAX
            // only when it crosses the coordinate edge.
            let span = i64::from(middle.max(0)) + i64::from(slope.max(0));
            let high = i64::from(*min) + span;
            if high > i64::from(i32::MAX) {
                Some([i32::MIN, i32::MAX])
            } else {
                Some([*min, high as i32])
            }
        }
        IntProvider::ClampedNormal { min, max, .. } => {
            (min <= max).then_some([*min, *max])
        }
        IntProvider::Clamped { source, min, max } => {
            if min > max {
                return None;
            }
            let [low, high] = height_sample_range(source)?;
            // Clamping is monotone, so clamping the endpoints clamps
            // every value the source can sample.
            Some([low.clamp(*min, *max), high.clamp(*min, *max)])
        }
        IntProvider::Weighted(list) => {
            let mut range: Option<[i32; 2]> = None;
            for (entry, weight) in list.entries() {
                if *weight <= 0 {
                    continue;
                }
                if let Some([low, high]) = height_sample_range(entry) {
                    range = Some(match range {
                        None => [low, high],
                        Some([current_low, current_high]) => {
                            [current_low.min(low), current_high.max(high)]
                        }
                    });
                }
            }
            range
        }
    }
}
/// Most allowed-placement queries that can still lead to a placed
/// column under `budget`: obstruction at index `i` succeeds only
/// when `i` writes fit the budget left after `i + 1` queries
/// (`2i + 1 <= budget`), and an unobstructed column of `total`
/// succeeds only when `2 * total <= budget`, so queries past
/// `ceil(budget / 2)` cannot change the WorkLimit outcome.
fn query_cap(budget: usize) -> i32 {
    i32::try_from(budget.div_ceil(2)).unwrap_or(i32::MAX)
}
fn spend<E>(budget: &mut usize) -> Result<(), BlockColumnError<E>> {
    if *budget == 0 {
        return Err(BlockColumnError::WorkLimit);
    }
    *budget -= 1;
    Ok(())
}
fn truncate(heights: &mut [i32], total: i32, allowed: i32, prioritize_tip: bool) {
    // Horizon BlockColumnFeature.truncate: prioritize_tip removes from
    // the first (base) layer so the tip survives; otherwise removal
    // starts at the last (tip) layer.
    let mut remove = total.saturating_sub(allowed).max(0);
    let (mut index, step): (isize, isize) = if prioritize_tip {
        (0, 1)
    } else {
        (heights.len() as isize - 1, -1)
    };
    while remove > 0 && index >= 0 && (index as usize) < heights.len() {
        let height = &mut heights[index as usize];
        // Only positive heights absorb removal; a zero/negative entry
        // must never grow `remove` or be inflated by subtraction.
        let count = (*height).clamp(0, remove);
        remove -= count;
        *height -= count;
        index += step;
    }
}

#[cfg(test)]
mod truncate_tests {
    use super::truncate;

    #[test]
    fn truncate_removes_from_tip_or_base_and_sums_to_allowed() {
        // place() tracks remaining writes as the allowed height instead
        // of re-folding heights, so the truncated sum must equal it for
        // both priorities, including zero-height layers.
        for prioritize_tip in [false, true] {
            for allowed in 0..=7 {
                let mut heights = [0, 3, 0, 4];
                truncate(&mut heights, 7, allowed, prioritize_tip);
                assert_eq!(heights.iter().sum::<i32>(), allowed);
                assert!(heights.iter().all(|height| *height >= 0));
            }
        }
        // Without prioritize_tip the tip layer is cut first; with it the
        // base layer is cut first and the tip survives intact.
        let mut heights = [3, 4];
        truncate(&mut heights, 7, 5, false);
        assert_eq!(heights, [3, 2]);
        let mut heights = [3, 4];
        truncate(&mut heights, 7, 5, true);
        assert_eq!(heights, [1, 4]);
        // Obstruction at the first query trims everything to zero.
        let mut heights = [3, 4];
        truncate(&mut heights, 7, 0, true);
        assert_eq!(heights, [0, 0]);
    }
}

#[cfg(test)]
mod query_cap_tests {
    use super::query_cap;

    #[test]
    fn queries_past_the_cap_cannot_avoid_work_limit() {
        // Regression: place() queried up to the full budget before
        // the pre-write check rejected the column, wasting half the
        // budget on predicate tests whose outcome was already fixed.
        assert_eq!(query_cap(1_048_576), 524_288);
        // For every budget, the cap is exactly the last query count
        // that can still succeed: obstruction at cap - 1 leaves
        // cap - 1 writes fitting the budget after cap queries, while
        // obstruction at cap (or none, with total above the cap)
        // leaves more writes than the remaining budget allows.
        for budget in 1..=64_usize {
            let cap = query_cap(budget) as usize;
            assert_eq!(cap, budget.div_ceil(2));
            assert!(cap - 1 <= budget - cap, "budget {budget}");
            assert!(2 * cap + 1 > budget, "budget {budget}");
        }
        assert_eq!(query_cap(0), 0);
        assert_eq!(query_cap(usize::MAX), i32::MAX);
    }
}

#[cfg(test)]
mod height_range_tests {
    use super::{IntProvider, height_sample_range};
    use crate::worldgen::weighted::WeightedList;

    #[test]
    fn over_wide_bounded_providers_have_no_sample_range() {
        // Regression: a width above i32::MAX cannot be drawn through
        // next_int_bound, so these providers only ever fail sampling.
        // They must report no range (decode then rejects the height)
        // instead of [min, max], which let an unsamplable height
        // decode and only fail inside place().
        for provider in [
            IntProvider::Uniform {
                min: 0,
                max: i32::MAX,
            },
            IntProvider::BiasedToBottom {
                min: 0,
                max: i32::MAX,
            },
            IntProvider::VeryBiasedToBottom {
                min: i32::MIN,
                max: -1,
            },
            // Clamping cannot rescue an always-failing source: the
            // source is sampled first and errors before the clamp.
            IntProvider::Clamped {
                source: Box::new(IntProvider::Uniform {
                    min: 0,
                    max: i32::MAX,
                }),
                min: 0,
                max: 10,
            },
            // Nor can a weighted list whose only entry always fails.
            IntProvider::Weighted(
                WeightedList::new(vec![(
                    IntProvider::Uniform {
                        min: 0,
                        max: i32::MAX,
                    },
                    1,
                )])
                .unwrap(),
            ),
        ] {
            assert_eq!(height_sample_range(&provider), None, "{provider:?}");
        }
        // The widest drawable width (exactly i32::MAX values) still
        // reports its full range for every bounded form.
        for (provider, range) in [
            (
                IntProvider::Uniform {
                    min: 0,
                    max: i32::MAX - 1,
                },
                [0, i32::MAX - 1],
            ),
            (
                IntProvider::BiasedToBottom {
                    min: 0,
                    max: i32::MAX - 1,
                },
                [0, i32::MAX - 1],
            ),
            (
                IntProvider::VeryBiasedToBottom {
                    min: -1,
                    max: i32::MAX - 2,
                },
                [-1, i32::MAX - 2],
            ),
        ] {
            assert_eq!(height_sample_range(&provider), Some(range));
        }
    }

    #[test]
    fn over_wide_trapezoid_heights_have_no_sample_range() {
        // Regression: trapezoid sampling is not always [min, max]. A
        // plateau spanning an i32::MAX-wide range degenerates to a
        // uniform draw wider than next_int_bound can express, and a
        // plateau one below it draws 0..=i32::MAX inclusively; both
        // only ever fail, so decode must reject them (clamping cannot
        // rescue a source that errors before the clamp) instead of
        // place() failing after RNG draws.
        for provider in [
            IntProvider::Trapezoid {
                min: 0,
                max: i32::MAX,
                plateau: i32::MAX,
            },
            IntProvider::Trapezoid {
                min: 0,
                max: i32::MAX,
                plateau: i32::MAX - 1,
            },
            // Symmetric plateau-0 form: bound max + 1 wraps negative.
            IntProvider::Trapezoid {
                min: -i32::MAX,
                max: i32::MAX,
                plateau: 0,
            },
            IntProvider::Clamped {
                source: Box::new(IntProvider::Trapezoid {
                    min: 0,
                    max: i32::MAX,
                    plateau: i32::MAX,
                }),
                min: 0,
                max: 10,
            },
            // min == max == i32::MIN is its own wrapping negation;
            // the symmetric bound is negative there too (and must
            // not overflow computing the range).
            IntProvider::Trapezoid {
                min: i32::MIN,
                max: i32::MIN,
                plateau: 0,
            },
        ] {
            assert_eq!(height_sample_range(&provider), None, "{provider:?}");
        }
        // Neighbouring shapes still sample their full range and must
        // not be over-rejected: plateau two below the range, the
        // plain plateau-0 slope split, and a small symmetric form.
        for (provider, range) in [
            (
                IntProvider::Trapezoid {
                    min: 0,
                    max: i32::MAX,
                    plateau: i32::MAX - 2,
                },
                [0, i32::MAX],
            ),
            (
                IntProvider::Trapezoid {
                    min: 0,
                    max: i32::MAX,
                    plateau: 0,
                },
                [0, i32::MAX],
            ),
            (
                IntProvider::Trapezoid {
                    min: -5,
                    max: 5,
                    plateau: 0,
                },
                [-5, 5],
            ),
            (
                IntProvider::Trapezoid {
                    min: 2,
                    max: 9,
                    plateau: 3,
                },
                [2, 9],
            ),
            // The decoder admits a very negative plateau; its slope
            // arithmetic wraps and the true sample range extends past
            // max, which the reported range must reflect.
            (
                IntProvider::Trapezoid {
                    min: 0,
                    max: 10,
                    plateau: i32::MIN,
                },
                [0, 1_073_741_829],
            ),
        ] {
            assert_eq!(
                height_sample_range(&provider),
                Some(range),
                "{provider:?}"
            );
        }
    }
}

#[cfg(test)]
mod ceiling_tests {
    use super::*;
    use crate::{
        block_placement::BlockPlacementBindings,
        block_properties::BlockPropertiesRegistry,
        collision::CachedCollisionRegistry,
        registry::BlockRegistry,
        worldgen::state_provider::{StateProviderBindings, StateProviderCatalog},
    };
    use horizon_core::nbt::Tag;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn column_layer_ceiling() {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:stone",
        ];
        let mut states: Vec<Tag> = names
            .iter()
            .map(|name| Tag::String((*name).into()))
            .collect();
        // Placement binds all 2 * 3^4 moss transitions, even for columns that
        // only use stone. These are synthetic states, not prepared game data.
        for bottom in ["false", "true"] {
            for code in 0..81 {
                let mut n = code;
                let mut props = BTreeMap::from([("bottom".into(), Tag::String(bottom.into()))]);
                for side in ["north", "east", "south", "west"] {
                    props.insert(
                        side.into(),
                        Tag::String(["none", "low", "tall"][n % 3].into()),
                    );
                    n /= 3;
                }
                states.push(Tag::compound([
                    ("id", Tag::String("minecraft:pale_moss_carpet".into())),
                    ("properties", Tag::Compound(props)),
                ]));
            }
        }
        let mut defaults: BTreeMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).into(), Tag::Int(i as i32)))
            .collect();
        defaults.insert("minecraft:pale_moss_carpet".into(), Tag::Int(4));
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .unwrap();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(vec![])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let collision_tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; states.len()])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&collision_tag, &registry).unwrap();
        let blocks = names
            .iter()
            .copied()
            .chain(["minecraft:pale_moss_carpet"])
            .map(|name| (name.into(), Tag::Byte(0)))
            .collect();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("blocks", Tag::Compound(blocks)),
                ("occlusion", collision_tag),
            ]),
            &collisions,
        )
        .unwrap();
        let providers =
            StateProviderBindings::new(&registry, BTreeSet::new(), &BTreeMap::new()).unwrap();
        let catalog = StateProviderCatalog::from_resources(&BTreeMap::new()).unwrap();
        let placement =
            BlockPlacementBindings::new(&registry, &properties, &BTreeSet::new(), &BTreeSet::new())
                .unwrap();
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new())
            .unwrap()
            .with_state_providers(providers, catalog, placement)
            .unwrap();
        let layer = r#"{"height":0,"provider":{"id":"minecraft:stone"}}"#;
        let json = format!(
            r#"{{"layers":[{}],"direction":"up","allowed_placement":{{"type":"true"}},"prioritize_tip":false}}"#,
            vec![layer; 8193].join(",")
        );
        let feature = BlockColumnFeature::from_json(&json, &bindings).unwrap();
        assert_eq!(feature.layers.len(), 8193);
        assert_eq!(feature.layers.last().unwrap().height.bounds(), [0, 0]);
        assert!(!feature.prioritize_tip);
        // Vanilla shape: `prioritize_tip` omitted decodes as false;
        // explicit true is preserved.
        let omitted = format!(
            r#"{{"layers":[{}],"direction":"up","allowed_placement":{{"type":"true"}}}}"#,
            layer
        );
        assert!(
            !BlockColumnFeature::from_json(&omitted, &bindings)
                .unwrap()
                .prioritize_tip
        );
        let explicit = format!(
            r#"{{"layers":[{}],"direction":"down","allowed_placement":{{"type":"true"}},"prioritize_tip":true}}"#,
            layer
        );
        assert!(
            BlockColumnFeature::from_json(&explicit, &bindings)
                .unwrap()
                .prioritize_tip
        );
        // Inverted height bounds must not decode: this clamped
        // provider reports bounds [5, -1] (lower bound looks
        // non-negative) but samples -1.
        let inverted = r#"{"layers":[{"height":{"type":"minecraft:clamped","source":5,"min_inclusive":-10,"max_inclusive":-1},"provider":{"id":"minecraft:stone"}}],"direction":"up","allowed_placement":{"type":"true"}}"#;
        assert!(BlockColumnFeature::from_json(inverted, &bindings).is_err());
        // A sane clamp window around the same source still decodes.
        let clamped = r#"{"layers":[{"height":{"type":"minecraft:clamped","source":5,"min_inclusive":0,"max_inclusive":10},"provider":{"id":"minecraft:stone"}}],"direction":"up","allowed_placement":{"type":"true"}}"#;
        assert_eq!(
            BlockColumnFeature::from_json(clamped, &bindings)
                .unwrap()
                .layers[0]
                .height
                .bounds(),
            [5, 5]
        );
        // Regression: bounds() is not the sample range. A clamp window
        // disjoint from its source reports inverted bounds yet always
        // samples one non-negative value, so these valid heights must
        // decode (previously rejected as inverted/negative).
        for (height, range) in [
            // Window below source: always samples 10, bounds [50, 10].
            (
                r#"{"type":"minecraft:clamped","source":50,"min_inclusive":0,"max_inclusive":10}"#,
                [10, 10],
            ),
            // Window above source: always samples 10, bounds [10, 5].
            (
                r#"{"type":"minecraft:clamped","source":5,"min_inclusive":10,"max_inclusive":20}"#,
                [10, 10],
            ),
            // Negative source lifted by the window: always samples 5,
            // bounds [5, -1] — same bounds as the rejected case above,
            // opposite sample, so bounds alone cannot decide.
            (
                r#"{"type":"minecraft:clamped","source":-1,"min_inclusive":5,"max_inclusive":10}"#,
                [5, 5],
            ),
        ] {
            let json = format!(
                r#"{{"layers":[{{"height":{height},"provider":{{"id":"minecraft:stone"}}}}],"direction":"up","allowed_placement":{{"type":"true"}}}}"#
            );
            let feature = BlockColumnFeature::from_json(&json, &bindings).unwrap();
            assert_eq!(
                height_sample_range(&feature.layers[0].height),
                Some(range)
            );
        }
        // Regression, other direction: a weighted list must not mask a
        // negative-sampling entry. This folds to bounds [0, 0] (the
        // clamped entry reports [5, -1]) but can sample -1, so decode
        // must reject it instead of place() failing after RNG draws.
        let masked = r#"{"layers":[{"height":{"type":"minecraft:weighted_list","distribution":[{"data":{"type":"minecraft:clamped","source":5,"min_inclusive":-10,"max_inclusive":-1},"weight":1},{"data":0,"weight":1}]},"provider":{"id":"minecraft:stone"}}],"direction":"up","allowed_placement":{"type":"true"}}"#;
        assert!(BlockColumnFeature::from_json(masked, &bindings).is_err());
        // A zero-weight entry never wins the draw, so its negative
        // height must not reject an otherwise valid column.
        let zero_weight = r#"{"layers":[{"height":{"type":"minecraft:weighted_list","distribution":[{"data":-5,"weight":0},{"data":3,"weight":1}]},"provider":{"id":"minecraft:stone"}}],"direction":"up","allowed_placement":{"type":"true"}}"#;
        let feature = BlockColumnFeature::from_json(zero_weight, &bindings).unwrap();
        assert_eq!(
            height_sample_range(&feature.layers[0].height),
            Some([3, 3])
        );
    }
}

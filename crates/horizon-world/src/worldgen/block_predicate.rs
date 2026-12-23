//! Initial world-position predicates with ordered short-circuit evaluation.
//!
//! Horizon copy, harmonized to Bedrock through the production callers that decode
//! and evaluate it: placed-feature `block_predicate_filter` /
//! `environment_scan` (`worldgen::placement`), feature bodies
//! (`block_blob`, `block_column`, `cave`, `disk`, `fungus`, `root_system`,
//! `spike`, `vegetation`), `state_provider` rules and `feature_graph`, all
//! evaluated against the Bedrock placement adapter in `src/features.rs`
//! (block state/survival/sturdy-face/tag/biome queries over the Bedrock
//! palette), so predicate results decide real chunk writes. No local
//! predicate evaluator remains in production; `src/features.rs`
//! `validate_block_predicate` only bounds modifier reach before evaluation.
use super::anchor::VerticalAnchor;
use super::placement::{PlacementContext, PlacementQueryError};
use super::{DecodeError, Object, density::identifier, integer, optional, required};
use crate::{
    block_properties::{BlockProperty, BoundBlockProperty},
    registry::BlockStateId,
};
use horizon_core::geometry::Direction;
use serde_json::value::RawValue;
use std::{collections::BTreeSet, sync::Arc};

/// `predicate_property` for resolvers that hold the bound physical properties
/// (`block_feature` and `state_provider`), in `BlockProperty` order.
pub(super) fn bound_property(
    values: Option<&[BoundBlockProperty; 4]>,
    property: BlockProperty,
) -> Result<BoundBlockProperty, DecodeError> {
    let values = values.ok_or(DecodeError::Field("predicate block property registry"))?;
    Ok(values[match property {
        BlockProperty::Solid => 0,
        BlockProperty::Replaceable => 1,
        BlockProperty::Liquid => 2,
        BlockProperty::SolidRender => 3,
    }]
    .clone())
}

/// Resolve a block holder set against the same immutable registry used by world
/// queries. Unknown blocks/tags fail during decoding, even in unused branches.
pub trait PredicateBlockResolver {
    fn predicate_state(&self, _json: &str) -> Result<BlockStateId, DecodeError> {
        Err(DecodeError::Field("predicate block state registry"))
    }
    fn predicate_property(
        &self,
        _property: BlockProperty,
    ) -> Result<BoundBlockProperty, DecodeError> {
        Err(DecodeError::Field("predicate block property registry"))
    }
    fn predicate_biome_set(
        &self,
        _json: &str,
    ) -> Result<Arc<BTreeSet<super::biome::BiomeId>>, DecodeError> {
        Err(DecodeError::Field("predicate biome registry"))
    }
    fn predicate_fluid_set(
        &self,
        _json: &str,
    ) -> Result<super::fluid_predicate::BoundFluidSet, DecodeError> {
        Err(DecodeError::Field("predicate fluid registry"))
    }
    fn predicate_block_set(&self, json: &str) -> Result<Arc<BTreeSet<BlockStateId>>, DecodeError>;
}

#[derive(Clone, Debug)]
pub enum BlockPredicate {
    True,
    Unobstructed([i32; 3]),
    WouldSurvive {
        state: BlockStateId,
        offset: [i32; 3],
    },
    HasSturdyFace {
        direction: Direction,
        offset: [i32; 3],
    },
    Property {
        property: BoundBlockProperty,
        offset: [i32; 3],
    },
    MatchingBiomes(Arc<BTreeSet<super::biome::BiomeId>>),
    MatchingFluids {
        fluids: super::fluid_predicate::BoundFluidSet,
        offset: [i32; 3],
    },
    MatchingBlocks {
        states: Arc<BTreeSet<BlockStateId>>,
        offset: [i32; 3],
    },
    MatchingBlockTag {
        tag: String,
        offset: [i32; 3],
    },
    HeightRange {
        min: VerticalAnchor,
        max: VerticalAnchor,
    },
    Volume {
        min: [i32; 3],
        max: [i32; 3],
        predicate: Box<Self>,
    },
    Not(Box<Self>),
    All(Vec<Self>),
    Any(Vec<Self>),
    InsideWorldBounds([i32; 3]),
}
impl BlockPredicate {
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        Self::decode(json, 0, &mut 65536)
    }
    pub(crate) fn decode(
        json: &str,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        Self::decode_with_blocks(json, depth, remaining, None)
    }
    pub fn from_json_with_blocks(
        json: &str,
        blocks: &impl PredicateBlockResolver,
    ) -> Result<Self, DecodeError> {
        Self::decode_with_blocks(json, 0, &mut 65536, Some(blocks))
    }
    pub(crate) fn decode_with_blocks(
        json: &str,
        depth: usize,
        remaining: &mut usize,
        blocks: Option<&dyn PredicateBlockResolver>,
    ) -> Result<Self, DecodeError> {
        if depth > 256 || *remaining == 0 {
            return Err(DecodeError::Field("block predicate depth or node count"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let kind = identifier(&serde_json::from_str::<String>(
            required(&object, "type")?.get(),
        )?)?;
        match kind.as_str() {
            "minecraft:would_survive" => Ok(Self::WouldSurvive {
                state: blocks
                    .ok_or(DecodeError::Field("predicate block state registry"))?
                    .predicate_state(required(&object, "state")?.get())?,
                offset: opt_offset(&object)?,
            }),
            "minecraft:has_sturdy_face" => {
                let name: String = serde_json::from_str(required(&object, "direction")?.get())?;
                let direction = match name.as_str() {
                    "down" => Direction::Down,
                    "up" => Direction::Up,
                    "north" => Direction::North,
                    "south" => Direction::South,
                    "west" => Direction::West,
                    "east" => Direction::East,
                    _ => return Err(DecodeError::Field("predicate direction")),
                };
                Ok(Self::HasSturdyFace {
                    direction,
                    offset: opt_offset(&object)?,
                })
            }

            "minecraft:solid" | "minecraft:replaceable" => Ok(Self::Property {
                property: blocks
                    .ok_or(DecodeError::Field("predicate block property registry"))?
                    .predicate_property(if kind == "minecraft:solid" {
                        BlockProperty::Solid
                    } else {
                        BlockProperty::Replaceable
                    })?,
                offset: opt_offset(&object)?,
            }),
            // Vanilla evaluates the offset cell; decoding then discarding
            // the offset silently tested the origin cell instead.
            "minecraft:unobstructed" => Ok(Self::Unobstructed(opt_offset(&object)?)),
            "minecraft:matching_biomes" => Ok(Self::MatchingBiomes(
                blocks
                    .ok_or(DecodeError::Field("predicate biome registry"))?
                    .predicate_biome_set(required(&object, "biomes")?.get())?,
            )),
            "minecraft:matching_fluids" => Ok(Self::MatchingFluids {
                fluids: blocks
                    .ok_or(DecodeError::Field("predicate fluid registry"))?
                    .predicate_fluid_set(required(&object, "fluids")?.get())?,
                offset: opt_offset(&object)?,
            }),
            "minecraft:matching_blocks" => Ok(Self::MatchingBlocks {
                states: blocks
                    .ok_or(DecodeError::Field("predicate block registry"))?
                    .predicate_block_set(required(&object, "blocks")?.get())?,
                offset: opt_offset(&object)?,
            }),
            "minecraft:matching_block_tag" => Ok(Self::MatchingBlockTag {
                tag: super::tags::identifier(&serde_json::from_str::<String>(
                    required(&object, "tag")?.get(),
                )?)?,
                offset: opt_offset(&object)?,
            }),
            "minecraft:height_range" => Ok(Self::HeightRange {
                min: VerticalAnchor::from_json(required(&object, "min_inclusive")?.get())?,
                max: VerticalAnchor::from_json(required(&object, "max_inclusive")?.get())?,
            }),
            "minecraft:volume_match" => {
                let min = offset(required(&object, "min")?)?;
                let max = offset(required(&object, "max")?)?;
                if (0..3).any(|i| min[i] > max[i]) {
                    return Err(DecodeError::Field("predicate volume bounds"));
                }
                Ok(Self::Volume {
                    min,
                    max,
                    predicate: Box::new(Self::decode_with_blocks(
                        required(&object, "match")?.get(),
                        depth + 1,
                        remaining,
                        blocks,
                    )?),
                })
            }
            "minecraft:true" => Ok(Self::True),
            "minecraft:not" => Ok(Self::Not(Box::new(Self::decode_with_blocks(
                required(&object, "predicate")?.get(),
                depth + 1,
                remaining,
                blocks,
            )?))),
            "minecraft:all_of" | "minecraft:any_of" => {
                let values: Vec<Box<RawValue>> =
                    serde_json::from_str(required(&object, "predicates")?.get())?;
                if values.len() > 8192 {
                    return Err(DecodeError::Field("predicate list"));
                }
                let values = values
                    .iter()
                    .map(|v| Self::decode_with_blocks(v.get(), depth + 1, remaining, blocks))
                    .collect::<Result<_, _>>()?;
                Ok(if kind == "minecraft:all_of" {
                    Self::All(values)
                } else {
                    Self::Any(values)
                })
            }
            "minecraft:inside_world_bounds" => {
                Ok(Self::InsideWorldBounds(opt_offset(&object)?))
            }
            _ => Err(DecodeError::Field("block predicate type")),
        }
    }
    pub fn test(
        &self,
        world: &mut impl PlacementContext,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        self.test_inner(world, position, 0, &mut 65536)
    }
    pub(crate) fn test_inner(
        &self,
        world: &mut impl PlacementContext,
        position: [i32; 3],
        depth: usize,
        remaining: &mut usize,
    ) -> Result<bool, PlacementQueryError> {
        if depth > 256 || *remaining == 0 {
            return Err(PlacementQueryError::WorkLimit);
        }
        *remaining -= 1;
        match self {
            Self::WouldSurvive { state, offset } => world.block_survives(
                *state,
                std::array::from_fn(|i| position[i].wrapping_add(offset[i])),
            ),
            Self::Property { property, offset } => {
                let state = world
                    .block_state(std::array::from_fn(|i| position[i].wrapping_add(offset[i])))?;
                Ok(property.contains(state))
            }
            Self::HasSturdyFace { direction, offset } => world.face_sturdy(
                std::array::from_fn(|i| position[i].wrapping_add(offset[i])),
                *direction,
            ),
            Self::Unobstructed(offset) => world.unobstructed_block(std::array::from_fn(|i| {
                position[i].wrapping_add(offset[i])
            })),
            Self::MatchingBiomes(biomes) => Ok(biomes.contains(&world.biome_identity(position)?)),
            Self::MatchingFluids { fluids, offset } => {
                let state = world
                    .block_state(std::array::from_fn(|i| position[i].wrapping_add(offset[i])))?;
                Ok(fluids.contains(state))
            }
            Self::MatchingBlocks { states, offset } => {
                let state = world
                    .block_state(std::array::from_fn(|i| position[i].wrapping_add(offset[i])))?;
                Ok(states.contains(&state))
            }
            Self::MatchingBlockTag { tag, offset } => world.block_matches_tag(
                std::array::from_fn(|i| position[i].wrapping_add(offset[i])),
                tag,
            ),
            Self::HeightRange { min, max } => {
                let context = world.predicate_generation()?;
                let min = min.resolve(context);
                let max = max.resolve(context);
                Ok(position[1] >= min && position[1] <= max)
            }
            Self::Volume {
                min,
                max,
                predicate,
            } => {
                // Native BlockPos.betweenClosed order: x fastest, then y,
                // then z slowest (as in cave/block_blob). Visit order is
                // observable: it decides which cell fails or errors first
                // and how many queries run before the early `false`.
                // Each child shares the evaluation budget, including nested
                // volumes and early-failing queries.
                for z in min[2]..=max[2] {
                    for y in min[1]..=max[1] {
                        for x in min[0]..=max[0] {
                            let offset = [x, y, z];
                            let p = std::array::from_fn(|i| position[i].wrapping_add(offset[i]));
                            if !predicate.test_inner(world, p, depth + 1, remaining)? {
                                return Ok(false);
                            }
                        }
                    }
                }
                Ok(true)
            }
            Self::True => Ok(true),
            Self::Not(value) => Ok(!value.test_inner(world, position, depth + 1, remaining)?),
            Self::All(values) | Self::Any(values) => {
                let all = matches!(self, Self::All(_));
                for value in values {
                    let result = value.test_inner(world, position, depth + 1, remaining)?;
                    if result != all {
                        return Ok(result);
                    }
                }
                Ok(all)
            }
            Self::InsideWorldBounds(offset) => world
                .inside_build_height(std::array::from_fn(|i| position[i].wrapping_add(offset[i]))),
        }
    }
}

/// The one optional-offset decode every offset-bearing predicate shares:
/// absent means the origin cell, present means the bounded codec offset.
fn opt_offset(object: &Object) -> Result<[i32; 3], DecodeError> {
    optional(object, "offset")
        .map(offset)
        .transpose()
        .map(|value| value.unwrap_or([0; 3]))
}

fn vector(raw: &RawValue) -> Result<[i32; 3], DecodeError> {
    let values: Vec<Box<RawValue>> = serde_json::from_str(raw.get())?;
    if values.len() != 3 {
        return Err(DecodeError::Field("predicate offset"));
    }
    let mut result = [0; 3];
    for (out, value) in result.iter_mut().zip(values.iter()) {
        *out = integer(value)?;
    }
    Ok(result)
}

fn offset(raw: &RawValue) -> Result<[i32; 3], DecodeError> {
    let result = vector(raw)?;
    // Native Math.abs(MIN_VALUE) wraps and passes this codec.
    if result.iter().any(|v| v.wrapping_abs() > 16) {
        return Err(DecodeError::Field("predicate offset"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::{
        anchor::WorldGenerationContext, biome::BiomeId, placement::PlacementQueryError,
    };
    use crate::heightmap::HeightmapType;

    struct Resolver;
    impl PredicateBlockResolver for Resolver {
        fn predicate_state(&self, _json: &str) -> Result<BlockStateId, DecodeError> {
            Ok(BlockStateId(7))
        }
        fn predicate_biome_set(
            &self,
            _json: &str,
        ) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
            Ok(Arc::new(BTreeSet::from([BiomeId(3)])))
        }
        fn predicate_block_set(
            &self,
            _json: &str,
        ) -> Result<Arc<BTreeSet<BlockStateId>>, DecodeError> {
            Ok(Arc::new(BTreeSet::from([BlockStateId(7)])))
        }
    }

    #[derive(Default)]
    struct World {
        queries: Vec<[i32; 3]>,
    }
    impl PlacementContext for World {
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(319)
        }
        fn height(
            &mut self,
            _kind: HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
        fn block_state(
            &mut self,
            position: [i32; 3],
        ) -> Result<BlockStateId, PlacementQueryError> {
            self.queries.push(position);
            Ok(BlockStateId(if position == [1, 65, 2] { 7 } else { 0 }))
        }
        fn block_survives(
            &mut self,
            state: BlockStateId,
            position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(state == BlockStateId(7) && position == [0, 64, 0])
        }
        fn face_sturdy(
            &mut self,
            position: [i32; 3],
            direction: Direction,
        ) -> Result<bool, PlacementQueryError> {
            Ok(position == [0, 63, 0] && direction == Direction::Up)
        }
        fn unobstructed_block(
            &mut self,
            position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(position == [0, 64, 0])
        }
        fn biome_identity(
            &mut self,
            _position: [i32; 3],
        ) -> Result<BiomeId, PlacementQueryError> {
            Ok(BiomeId(3))
        }
        fn block_matches_tag(
            &mut self,
            position: [i32; 3],
            tag: &str,
        ) -> Result<bool, PlacementQueryError> {
            Ok(position == [0, 64, 0] && tag == "minecraft:logs")
        }
    }

    fn decode(json: &str) -> BlockPredicate {
        BlockPredicate::from_json_with_blocks(json, &Resolver).unwrap()
    }

    #[test]
    fn bedrock_position_predicates_decode_and_evaluate() {
        let mut world = World::default();
        for (json, expected) in [
            (r#"{"type":"minecraft:true"}"#, true),
            (r#"{"type":"minecraft:unobstructed"}"#, true),
            (
                r#"{"type":"minecraft:would_survive","state":{"id":"minecraft:oak_sapling"}}"#,
                true,
            ),
            (
                r#"{"type":"minecraft:has_sturdy_face","direction":"up","offset":[0,-1,0]}"#,
                true,
            ),
            (
                r#"{"type":"minecraft:matching_blocks","blocks":"minecraft:stone","offset":[1,1,2]}"#,
                true,
            ),
            (
                r#"{"type":"minecraft:matching_block_tag","tag":"minecraft:logs"}"#,
                true,
            ),
            (
                r#"{"type":"minecraft:matching_biomes","biomes":"minecraft:plains"}"#,
                true,
            ),
            (
                r#"{"type":"minecraft:height_range","min_inclusive":{"absolute":0},"max_inclusive":{"absolute":100}}"#,
                true,
            ),
            (r#"{"type":"minecraft:inside_world_bounds"}"#, true),
            (
                r#"{"type":"minecraft:inside_world_bounds","offset":[0,16,0]}"#,
                true,
            ),
            // Offset cell [0,65,0] is obstructed; ignoring the offset would test [0,64,0] and pass.
            (
                r#"{"type":"minecraft:unobstructed","offset":[0,1,0]}"#,
                false,
            ),
            (
                r#"{"type":"minecraft:not","predicate":{"type":"minecraft:true"}}"#,
                false,
            ),
        ] {
            assert_eq!(
                decode(json).test(&mut world, [0, 64, 0]).unwrap(),
                expected,
                "{json}"
            );
        }
    }

    #[test]
    fn all_any_short_circuit_and_volume_order() {
        let mut world = World::default();
        let all = decode(
            r#"{"type":"minecraft:all_of","predicates":[{"type":"minecraft:not","predicate":{"type":"minecraft:true"}},{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}]}"#,
        );
        assert!(!all.test(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty(), "all_of must short-circuit");
        let any = decode(
            r#"{"type":"minecraft:any_of","predicates":[{"type":"minecraft:true"},{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}]}"#,
        );
        assert!(any.test(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty(), "any_of must short-circuit");

        // Volume iterates x fastest, then y, then z (betweenClosed order).
        let volume = BlockPredicate::Volume {
            min: [0, 0, 0],
            max: [1, 1, 1],
            predicate: Box::new(BlockPredicate::MatchingBlocks {
                states: Arc::new(BTreeSet::from([BlockStateId(0)])),
                offset: [0; 3],
            }),
        };
        assert!(volume.test(&mut world, [10, 64, 10]).unwrap());
        assert_eq!(
            world.queries,
            vec![
                [10, 64, 10],
                [11, 64, 10],
                [10, 65, 10],
                [11, 65, 10],
                [10, 64, 11],
                [11, 64, 11],
                [10, 65, 11],
                [11, 65, 11],
            ]
        );
    }

    #[test]
    fn volume_match_first_failure_follows_between_closed_order() {
        // Regression: the volume used to visit y fastest / x slowest, so
        // it queried the z=3 plane before reaching the failing cell.
        // World returns state 7 only at [1, 65, 2]; matching state 0 over
        // [0,64,2]..=[1,65,3] must fail on the 4th betweenClosed cell
        // (x fastest, then y, then z) without ever touching z=3.
        let mut world = World::default();
        let volume = BlockPredicate::Volume {
            min: [0, 0, 0],
            max: [1, 1, 1],
            predicate: Box::new(BlockPredicate::MatchingBlocks {
                states: Arc::new(BTreeSet::from([BlockStateId(0)])),
                offset: [0; 3],
            }),
        };
        assert!(!volume.test(&mut world, [0, 64, 2]).unwrap());
        assert_eq!(
            world.queries,
            vec![[0, 64, 2], [1, 64, 2], [0, 65, 2], [1, 65, 2]]
        );
    }

    #[test]
    fn decode_rejects_unknown_type_bad_offset_and_missing_registry() {
        assert!(BlockPredicate::from_json(r#"{"type":"minecraft:nope"}"#).is_err());
        assert!(decode_err(
            r#"{"type":"minecraft:matching_blocks","blocks":"minecraft:stone","offset":[17,0,0]}"#
        ));
        // solid/replaceable/matching_fluids need a bound registry resolver;
        // without one they fail closed instead of guessing Bedrock states.
        assert!(BlockPredicate::from_json(r#"{"type":"minecraft:solid"}"#).is_err());
        assert!(BlockPredicate::from_json(r#"{"type":"minecraft:replaceable"}"#).is_err());
        assert!(
            BlockPredicate::from_json(
                r#"{"type":"minecraft:matching_fluids","fluids":"minecraft:water"}"#
            )
            .is_err()
        );
    }

    fn decode_err(json: &str) -> bool {
        BlockPredicate::from_json_with_blocks(json, &Resolver).is_err()
    }
}

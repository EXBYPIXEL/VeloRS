//! Initial block-writing features. Full feature registries and block behavior
//! remain separate work; world access supplies mutation and update semantics.
//!
//! Provenance: copied from Horizon, then harmonized to Bedrock. The copied
//! `FeatureWorld`/`FeatureBlocks`/`BasicFeature` core above the Bedrock
//! section is untouched; Bedrock plain-data adapters live at the bottom and
//! derive their geometry by running the copied `place` bodies, so each
//! feature shape keeps exactly one owner.
use super::{DecodeError, Object, density::identifier, required};
use crate::registry::{BlockRegistry, BlockStateId};
use horizon_core::random::{InvalidBound, RandomSource};
#[derive(Clone, Copy, Debug)]
pub struct FeatureBlocks {
    pub air: BlockStateId,
    pub stone: BlockStateId,
    pub cobblestone: BlockStateId,
    pub end_stone: BlockStateId,
    pub obsidian: BlockStateId,
}
impl FeatureBlocks {
    pub fn from_registry(registry: &BlockRegistry) -> Result<Self, DecodeError> {
        let get = |name| {
            registry
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown feature block {name}")))
        };
        Ok(Self {
            air: get("minecraft:air")?,
            stone: get("minecraft:stone")?,
            cobblestone: get("minecraft:cobblestone")?,
            end_stone: get("minecraft:end_stone")?,
            obsidian: get("minecraft:obsidian")?,
        })
    }
}
pub trait FeatureWorld {
    type Error;
    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error>;
    /// Walk the column from `position` by `step` (1 or -1) while `keep`
    /// holds for the block there, reading at most `limit` blocks. Returns the
    /// y it stopped at: the first refused block, or the one after the last
    /// read. `keep` must depend only on the state (it may be skipped for a
    /// run of blocks known to be identical).
    fn scan_column(
        &mut self,
        position: [i32; 3],
        step: i32,
        limit: i32,
        mut keep: impl FnMut(BlockStateId) -> bool,
    ) -> Result<i32, Self::Error>
    where
        Self: Sized,
    {
        let mut p = position;
        for _ in 0..limit {
            if !keep(self.block(p)?) {
                break;
            }
            p[1] = p[1].wrapping_add(step);
        }
        Ok(p[1])
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        flags: i32,
    ) -> Result<bool, Self::Error>;
}
#[derive(Debug)]
pub enum FeatureError<E> {
    Random(InvalidBound),
    World(E),
}
impl<E: std::fmt::Display> std::fmt::Display for FeatureError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FeatureError<E> {}
impl<E> From<InvalidBound> for FeatureError<E> {
    fn from(e: InvalidBound) -> Self {
        Self::Random(e)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum BasicFeature {
    VoidStartPlatform,
    EndIsland,
    EndPlatform,
}
impl BasicFeature {
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        // Pack-authored JSON may carry one leading UTF-8 BOM, which
        // `serde_json` rejects; strip it like every other worldgen JSON
        // entry point (`feature_graph`, `feature_catalog`, `density`).
        let object: Object =
            serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        match identifier(&serde_json::from_str::<String>(
            required(&object, "type")?.get(),
        )?)?
        .as_str()
        {
            "minecraft:void_start_platform" => Ok(Self::VoidStartPlatform),
            "minecraft:end_island" => Ok(Self::EndIsland),
            "minecraft:end_platform" => Ok(Self::EndPlatform),
            _ => Err(DecodeError::Field("basic feature type")),
        }
    }
    pub fn place<W: FeatureWorld>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
        blocks: FeatureBlocks,
    ) -> Result<bool, FeatureError<W::Error>> {
        let [x, y, z] = origin;
        match self {
            Self::VoidStartPlatform => {
                let (cx, cz) = (x >> 4, z >> 4);
                if cx.wrapping_abs().max(cz.wrapping_abs()) > 1 {
                    return Ok(true);
                }
                let y = y.wrapping_add(3);
                for z in cz.wrapping_shl(4)..=cz.wrapping_shl(4).wrapping_add(15) {
                    for x in cx.wrapping_shl(4)..=cx.wrapping_shl(4).wrapping_add(15) {
                        if 8_i32
                            .wrapping_sub(x)
                            .wrapping_abs()
                            .max(8_i32.wrapping_sub(z).wrapping_abs())
                            <= 16
                        {
                            let state = if x == 8 && z == 8 {
                                blocks.cobblestone
                            } else {
                                blocks.stone
                            };
                            world
                                .set_block([x, y, z], state, 2)
                                .map_err(FeatureError::World)?;
                        }
                    }
                }
            }
            Self::EndIsland => {
                let mut radius = random.next_int_bound(3)? as f32 + 4.;
                let mut dy = 0_i32;
                while radius > 0.5 {
                    let low = (-radius).floor() as i32;
                    let high = radius.ceil() as i32;
                    for dx in low..=high {
                        for dz in low..=high {
                            if (dx * dx + dz * dz) as f32 <= (radius + 1.) * (radius + 1.) {
                                world
                                    .set_block(
                                        [
                                            x.wrapping_add(dx),
                                            y.wrapping_add(dy),
                                            z.wrapping_add(dz),
                                        ],
                                        blocks.end_stone,
                                        3,
                                    )
                                    .map_err(FeatureError::World)?;
                            }
                        }
                    }
                    radius -= random.next_int_bound(2)? as f32 + 0.5;
                    dy -= 1;
                }
            }
            Self::EndPlatform => {
                for dz in -2..=2 {
                    for dx in -2..=2 {
                        for dy in -1..3 {
                            let p = [x.wrapping_add(dx), y.wrapping_add(dy), z.wrapping_add(dz)];
                            let state = if dy == -1 {
                                blocks.obsidian
                            } else {
                                blocks.air
                            };
                            // Both target blocks have one state in the pinned registry.
                            if world.block(p).map_err(FeatureError::World)? != state {
                                world.set_block(p, state, 3).map_err(FeatureError::World)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(true)
    }
}

/// Bedrock plain-data form of the blocks a basic feature can stamp, for
/// callers that store canonical Bedrock names instead of registry state ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockFeatureBlock {
    Air,
    Stone,
    Cobblestone,
    EndStone,
    Obsidian,
}

impl BedrockFeatureBlock {
    /// Every variant, in `FeatureBlocks` field order. The recording
    /// adapter below uses the index in this table as the sentinel state
    /// id, so the name table and the sentinel mapping cannot drift.
    const ALL: [Self; 5] = [
        Self::Air,
        Self::Stone,
        Self::Cobblestone,
        Self::EndStone,
        Self::Obsidian,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Air => "minecraft:air",
            Self::Stone => "minecraft:stone",
            Self::Cobblestone => "minecraft:cobblestone",
            Self::EndStone => "minecraft:end_stone",
            Self::Obsidian => "minecraft:obsidian",
        }
    }

    fn sentinel(self) -> BlockStateId {
        BlockStateId(self as u32)
    }
}

/// Recording `FeatureWorld` that captures every write a copied feature body
/// makes. Reads report a sentinel id distinct from every stamped block, so
/// conditional writes (the end platform only rewrites cells that differ)
/// are all recorded: the result is the feature's full cell set.
struct RecordingWorld {
    cells: Vec<([i32; 3], BlockStateId)>,
}

impl FeatureWorld for RecordingWorld {
    type Error = std::convert::Infallible;

    fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
        Ok(BlockStateId(u32::MAX))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.cells.push((position, state));
        Ok(true)
    }
}

/// Cells of Horizon's `minecraft:end_platform` feature in Bedrock terms:
/// a 5x5 obsidian floor one block below `origin` (the feet cell) with
/// three air layers above it, regenerated on every End entry. Geometry is
/// owned by the copied `BasicFeature::EndPlatform::place` body above; this
/// adapter only records its writes and maps them to Bedrock block names,
/// so the shape can never drift from the feature definition.
pub fn bedrock_end_platform_cells(
    origin: [i32; 3],
) -> Vec<([i32; 3], BedrockFeatureBlock)> {
    // Distinct sentinel ids, one per FeatureBlocks slot, so each recorded
    // write maps back to exactly one Bedrock block.
    let blocks = FeatureBlocks {
        air: BedrockFeatureBlock::Air.sentinel(),
        stone: BedrockFeatureBlock::Stone.sentinel(),
        cobblestone: BedrockFeatureBlock::Cobblestone.sentinel(),
        end_stone: BedrockFeatureBlock::EndStone.sentinel(),
        obsidian: BedrockFeatureBlock::Obsidian.sentinel(),
    };
    let mut world = RecordingWorld { cells: Vec::new() };
    // EndPlatform consumes no randomness; the generator is only there to
    // satisfy the copied `place` signature.
    let mut random = horizon_core::random::LegacyRandom::new(0);
    let placed = BasicFeature::EndPlatform.place(&mut world, &mut random, origin, blocks);
    debug_assert!(matches!(placed, Ok(true)));
    world
        .cells
        .into_iter()
        // The copied body steps with wrapping arithmetic (Java `BlockPos`
        // offsets); a Bedrock caller stamping these cells must never
        // write the wrapped cell on the opposite side of the world.
        // Drop any cell whose offset from the origin overflowed, the
        // way a bounds-checked `setBlock` refuses it.
        .filter(|(position, _)| {
            position.iter().zip(origin).all(|(&cell, base)| {
                base.checked_add(cell.wrapping_sub(base)) == Some(cell)
            })
        })
        .map(|(position, state)| {
            let block = BedrockFeatureBlock::ALL[state.0 as usize];
            (position, block)
        })
        .collect()
}

#[cfg(test)]
mod bedrock_tests {
    use super::{BasicFeature, BedrockFeatureBlock, bedrock_end_platform_cells};

    #[test]
    fn end_platform_is_obsidian_floor_under_three_air_layers() {
        // Bedrock End spawn: feet at (100, 50, 0), obsidian floor at y=49.
        let cells = bedrock_end_platform_cells([100, 50, 0]);
        assert_eq!(cells.len(), 100);
        let obsidian: Vec<_> = cells
            .iter()
            .filter(|(_, block)| *block == BedrockFeatureBlock::Obsidian)
            .collect();
        assert_eq!(obsidian.len(), 25);
        assert!(obsidian
            .iter()
            .all(|([x, y, z], _)| (98..=102).contains(x) && *y == 49 && (-2..=2).contains(z)));
        let air: Vec<_> = cells
            .iter()
            .filter(|(_, block)| *block == BedrockFeatureBlock::Air)
            .collect();
        assert_eq!(air.len(), 75);
        assert!(air.iter().all(|([x, y, z], _)| {
            (98..=102).contains(x) && (50..=52).contains(y) && (-2..=2).contains(z)
        }));
        // Every cell of the 5x5x4 box is stamped exactly once.
        let mut positions: Vec<_> = cells.iter().map(|(position, _)| *position).collect();
        positions.sort_unstable();
        positions.dedup();
        assert_eq!(positions.len(), 100);
    }

    #[test]
    fn end_platform_cells_never_wrap_past_the_world_edge() {
        // Origin in the corner: offsets past i32::MAX / below i32::MIN
        // are dropped, never wrapped to the opposite side.
        let cells = bedrock_end_platform_cells([i32::MAX, 50, i32::MIN]);
        assert_eq!(cells.len(), 36);
        assert!(cells.iter().all(|([x, y, z], _)| {
            *x >= i32::MAX - 2 && (49..=52).contains(y) && *z <= i32::MIN + 2
        }));
        // Same on the vertical axis: only the floor and feet layers fit.
        let cells = bedrock_end_platform_cells([100, i32::MAX, 0]);
        assert_eq!(cells.len(), 50);
        assert!(cells
            .iter()
            .all(|([_, y, _], _)| *y == i32::MAX - 1 || *y == i32::MAX));
    }

    #[test]
    fn basic_feature_from_json_accepts_one_leading_bom() {
        // A pack file saved with a UTF-8 BOM must decode the same as the
        // bare document, for every basic feature type.
        assert!(matches!(
            BasicFeature::from_json("\u{feff}{\"type\":\"minecraft:void_start_platform\"}"),
            Ok(BasicFeature::VoidStartPlatform)
        ));
        assert!(matches!(
            BasicFeature::from_json("\u{feff}{\"type\":\"minecraft:end_island\"}"),
            Ok(BasicFeature::EndIsland)
        ));
        assert!(matches!(
            BasicFeature::from_json("\u{feff}{\"type\":\"minecraft:end_platform\"}"),
            Ok(BasicFeature::EndPlatform)
        ));
        // Only one BOM is stripped: a doubled BOM is still invalid JSON.
        assert!(
            BasicFeature::from_json("\u{feff}\u{feff}{\"type\":\"minecraft:end_platform\"}")
                .is_err()
        );
    }

    #[test]
    fn bedrock_block_names_are_canonical() {
        assert_eq!(BedrockFeatureBlock::Air.name(), "minecraft:air");
        assert_eq!(BedrockFeatureBlock::Obsidian.name(), "minecraft:obsidian");
        assert_eq!(BedrockFeatureBlock::EndStone.name(), "minecraft:end_stone");
    }
}

//! Registered fluid contents, flow tags and native block support composition.
//!
//! Horizon copy: [`FluidRegistry`] is the per-state table (fluid contents,
//! `#minecraft:blocks_fluid_flow` membership, `IceBlock` class membership)
//! and [`RegistryFluidWorld`] composes it with block support for the flow,
//! height and immersion queries. Bedrock harmonization: the live Bedrock
//! server holds no Java-shaped registry/support bundle, so
//! [`BedrockFluidCell`] is the plain-data form of one table row -- the same
//! three facts, classified from the Bedrock block name by this module (the
//! single owner) plus the caller's full-face-sturdy fact. The mob immersion
//! path (`entity_fluid::bedrock_immersion`, driven per tick from
//! `src/entities.rs`) reads cells, so flow drop-hiding, ice exemption and
//! falling-fluid wall deflection see real values instead of constant
//! `false` stubs.
use crate::{
    block_support::{BlockSupportRegistry, SupportQueryError, SupportType},
    compression::invalid,
    dynamic_support::DynamicSupportWorld,
    fluid::{FluidHeightWorld, FluidState},
    fluid_flow::FluidFlowWorld,
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::{geometry::Direction, position::BlockPos};
use std::{collections::BTreeSet, fmt, io};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidBlock {
    id: BlockStateId,
    fluid: FluidState,
    blocks_flow: bool,
    ice: bool,
}
impl FluidBlock {
    pub fn id(self) -> BlockStateId {
        self.id
    }
    pub fn fluid(self) -> FluidState {
        self.fluid
    }
    pub fn blocks_flow(self) -> bool {
        self.blocks_flow
    }
    pub fn ice(self) -> bool {
        self.ice
    }
}
pub struct FluidRegistry<'r> {
    registry: &'r BlockRegistry,
    states: Vec<FluidBlock>,
}
impl<'r> FluidRegistry<'r> {
    /// Rebuild on BLOCKS_FLUID_FLOW tag reload. Ice names come from actual class
    /// membership; name suffixes do not distinguish ice from packed/blue ice.
    pub fn new(
        registry: &'r BlockRegistry,
        blocks_flow: &BTreeSet<String>,
        ice: &BTreeSet<String>,
    ) -> io::Result<Self> {
        // Member names resolve through the registry first: `default_state`
        // accepts the Bedrock bare spelling (`ladder`) and the empty
        // namespace (`:ladder`) for `minecraft:ladder`, while an exact
        // registered name (a mod block literally named `stone`) wins over
        // the canonical one. Membership below compares against the
        // registered state name, so an unresolved spelling would validate
        // here and then silently never match a state.
        let resolve = |names: &BTreeSet<String>| -> io::Result<BTreeSet<String>> {
            names
                .iter()
                .map(|name| {
                    registry
                        .default_state(name)
                        .and_then(|id| registry.state(id))
                        .map(|state| state.name.clone())
                        .ok_or_else(|| invalid("unknown fluid block member"))
                })
                .collect()
        };
        let blocks_flow = resolve(blocks_flow)?;
        let ice = resolve(ice)?;
        let states = (0..registry.len())
            .map(|i| {
                let id = BlockStateId(i as u32);
                let s = registry.state(id).unwrap();
                Ok(FluidBlock {
                    id,
                    fluid: FluidState::from_block(s)?,
                    blocks_flow: blocks_flow.contains(&s.name),
                    ice: ice.contains(&s.name),
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self { registry, states })
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    fn state(&self, id: BlockStateId) -> io::Result<FluidBlock> {
        self.states
            .get(id.0 as usize)
            .copied()
            .ok_or_else(|| invalid("fluid block state outside registry"))
    }
    pub fn fluid(&self, id: BlockStateId) -> io::Result<FluidState> {
        Ok(self.state(id)?.fluid)
    }
    pub fn blocks_flow(&self, id: BlockStateId) -> io::Result<bool> {
        Ok(self.state(id)?.blocks_flow)
    }
    pub fn ice(&self, id: BlockStateId) -> io::Result<bool> {
        Ok(self.state(id)?.ice)
    }
}
/// Both queries return state IDs from the same registry. Separate entry points
/// preserve native world dispatch when reading a block versus its fluid cell.
pub trait FluidBlockWorld: DynamicSupportWorld {
    fn block_state(&mut self, position: BlockPos) -> Result<BlockStateId, Self::Error>;
    fn fluid_block_state(&mut self, position: BlockPos) -> Result<BlockStateId, Self::Error>;
}
#[derive(Debug)]
pub enum FluidQueryError<E> {
    World(E),
    Data(io::Error),
    Support(SupportQueryError<E>),
}
impl<E: fmt::Display> fmt::Display for FluidQueryError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Data(e) => e.fmt(f),
            Self::Support(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FluidQueryError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::World(e) => Some(e),
            Self::Data(e) => Some(e),
            Self::Support(e) => Some(e),
        }
    }
}
pub struct RegistryFluidWorld<'a, 'r, W> {
    registry: &'a FluidRegistry<'r>,
    support: &'a BlockSupportRegistry<'r>,
    world: &'a mut W,
}
impl<'a, 'r, W> RegistryFluidWorld<'a, 'r, W> {
    pub fn new(
        registry: &'a FluidRegistry<'r>,
        support: &'a BlockSupportRegistry<'r>,
        world: &'a mut W,
    ) -> io::Result<Self> {
        if !std::ptr::eq(registry.registry(), support.registry()) {
            return Err(invalid("fluid and support registry identities differ"));
        }
        Ok(Self {
            registry,
            support,
            world,
        })
    }
}
impl<W: FluidBlockWorld> FluidFlowWorld for RegistryFluidWorld<'_, '_, W> {
    type Error = FluidQueryError<W::Error>;
    type Block = FluidBlock;
    fn fluid(&mut self, p: BlockPos) -> Result<FluidState, Self::Error> {
        let id = self
            .world
            .fluid_block_state(p)
            .map_err(FluidQueryError::World)?;
        self.registry.fluid(id).map_err(FluidQueryError::Data)
    }
    fn block(&mut self, p: BlockPos) -> Result<FluidBlock, Self::Error> {
        let id = self.world.block_state(p).map_err(FluidQueryError::World)?;
        self.registry.state(id).map_err(FluidQueryError::Data)
    }
    fn blocks_fluid_flow(&self, s: FluidBlock) -> bool {
        s.blocks_flow
    }
    fn is_ice_class(&self, s: FluidBlock) -> bool {
        s.ice
    }
    fn is_face_sturdy(
        &mut self,
        s: FluidBlock,
        p: BlockPos,
        d: Direction,
    ) -> Result<bool, Self::Error> {
        self.support
            .is_face_sturdy(self.world, s.id, [p.x, p.y, p.z], d, SupportType::Full)
            .map_err(FluidQueryError::Support)
    }
}
impl<W: FluidBlockWorld> FluidHeightWorld for RegistryFluidWorld<'_, '_, W> {
    type Error = FluidQueryError<W::Error>;
    fn fluid(&mut self, p: [i32; 3]) -> Result<FluidState, Self::Error> {
        FluidFlowWorld::fluid(self, BlockPos::new(p[0], p[1], p[2]))
    }
    fn sturdy_down(&mut self, p: [i32; 3]) -> Result<bool, Self::Error> {
        let p = BlockPos::new(p[0], p[1], p[2]);
        let s = FluidFlowWorld::block(self, p)?;
        self.is_face_sturdy(s, p, Direction::Down)
    }
}

use crate::entity_fluid::{FluidInteractionWorld, FluidMembership, FluidSections, FluidTagId};
use horizon_core::geometry::{Aabb, Vec3};
/// Entity fields and loaded chunk views needed by the registered immersion scan.
/// Cell height/current behavior comes from this module's registry/support binding.
pub trait FluidEntityWorld: FluidBlockWorld + FluidMembership {
    type Chunk: Copy;
    fn interaction_box(&mut self) -> Result<Option<Aabb>, Self::Error>;
    fn loaded_chunk(&mut self, x: i32, z: i32) -> Result<Option<Self::Chunk>, Self::Error>;
    fn chunk_sections(&mut self, chunk: Self::Chunk) -> Result<FluidSections<'_>, Self::Error>;
    fn bounding_box_min_y(&self) -> f64;
    fn block_x(&self) -> i32;
    fn eye_y(&mut self) -> Result<f64, Self::Error>;
    fn block_z(&self) -> i32;
}
impl<W: FluidMembership> FluidMembership for RegistryFluidWorld<'_, '_, W> {
    fn fluid_in_tag(&self, fluid: crate::fluid::FluidKind, tag: FluidTagId) -> bool {
        self.world.fluid_in_tag(fluid, tag)
    }
}
impl<W: FluidEntityWorld> FluidInteractionWorld for RegistryFluidWorld<'_, '_, W> {
    type Error = FluidQueryError<W::Error>;
    type Chunk = W::Chunk;
    fn interaction_box(&mut self) -> Result<Option<Aabb>, Self::Error> {
        self.world.interaction_box().map_err(FluidQueryError::World)
    }
    fn loaded_chunk(&mut self, x: i32, z: i32) -> Result<Option<Self::Chunk>, Self::Error> {
        self.world
            .loaded_chunk(x, z)
            .map_err(FluidQueryError::World)
    }
    fn chunk_sections(&mut self, c: Self::Chunk) -> Result<FluidSections<'_>, Self::Error> {
        self.world.chunk_sections(c).map_err(FluidQueryError::World)
    }
    fn bounding_box_min_y(&self) -> f64 {
        self.world.bounding_box_min_y()
    }
    fn block_x(&self) -> i32 {
        self.world.block_x()
    }
    fn eye_y(&mut self) -> Result<f64, Self::Error> {
        self.world.eye_y().map_err(FluidQueryError::World)
    }
    fn block_z(&self) -> i32 {
        self.world.block_z()
    }
    fn fluid_state(&mut self, p: BlockPos) -> Result<FluidState, Self::Error> {
        FluidFlowWorld::fluid(self, p)
    }
    fn fluid_height(&mut self, s: FluidState, p: BlockPos) -> Result<f32, Self::Error> {
        s.height_at(self, [p.x, p.y, p.z])
    }
    fn camera_height(&mut self, s: FluidState, p: BlockPos) -> Result<f32, Self::Error> {
        s.camera_height_at(self, [p.x, p.y, p.z])
    }
    fn flow(&mut self, s: FluidState, p: BlockPos) -> Result<Vec3, Self::Error> {
        crate::fluid_flow::flow_at(self, s, p)
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: one plain-data row of the table above.
// ---------------------------------------------------------------------------

/// Bare vanilla name, or `None` for a foreign namespace: a mod block that
/// happens to share a vanilla suffix is never guessed vanilla (same rule as
/// `dynamic_support::from_state`). The empty namespace is not foreign: it
/// is the vanilla shorthand the registry half of this module already
/// resolves through `default_state` (`:ice` is `minecraft:ice` there), so
/// a cell spelled `:ladder` / `:ice` must carry the same row facts instead
/// of classifying as neither flow-blocking nor ice. A `[state=...]` suffix
/// does not change the block, matching `entity_fluid::bedrock_fluid_state`,
/// which reads the same caller-supplied name: without stripping it, a
/// state-carrying `minecraft:ladder[...]` / `minecraft:ice[...]` cell
/// classified as neither flow-blocking nor ice while its fluid contents
/// still resolved.
fn bedrock_bare_name(name: &str) -> Option<&str> {
    let name = name.split('[').next().unwrap_or(name);
    match name.split_once(':') {
        Some(("minecraft" | "", bare)) => Some(bare),
        Some(_) => None,
        None => Some(name),
    }
}

/// `#minecraft:blocks_fluid_flow` membership by Bedrock block name. The
/// vanilla tag is exactly ladder, sugar cane and bubble column; Bedrock
/// spells sugar cane `reeds` (the Java spelling is accepted too, as other
/// Bedrock tables in this tree carry both).
pub fn bedrock_blocks_fluid_flow(name: &str) -> bool {
    bedrock_classify(name).0
}

/// Exact bare-name membership: `(blocks_flow, ice)`, or `None` for a
/// non-member. The two name sets are disjoint, so one match decides
/// both facts.
fn bedrock_classify_exact(bare: &str) -> Option<(bool, bool)> {
    match bare {
        "ladder" | "reeds" | "sugar_cane" | "bubble_column" => Some((true, false)),
        "ice" | "frosted_ice" => Some((false, true)),
        _ => None,
    }
}

/// Both row facts from one name parse: `(blocks_flow, ice)`. A cell is
/// built per scanned block on the immersion path, and the caller there
/// hands over the canonical `minecraft:` spelling with no state
/// suffix, so that spelling is decided by the prefix strip plus the
/// exact match alone -- the general parse scanned the whole name for
/// `[` and then again for `:` before matching, on every scanned cell,
/// member or not. A `[state=...]` suffix can only make `rest` a member
/// when the `[` sits exactly at that member's end (member names contain
/// no `[`), and every member starts with a distinct byte, so the first
/// byte names the one candidate and a single byte check at its length
/// rejects the common non-member (`stone`, `sand`, `bedrock`, ...) --
/// scanning `rest` for a `[` that is not there, as a `split_once`
/// strip did, cost a full-name scan on every such cell. Only a `[` at
/// the candidate boundary pays for the prefix compare. Every other
/// spelling -- bare, empty-namespace, foreign -- keeps the general
/// [`bedrock_bare_name`] parse unchanged.
fn bedrock_classify(name: &str) -> (bool, bool) {
    if let Some(rest) = name.strip_prefix("minecraft:") {
        if let Some(hit) = bedrock_classify_exact(rest) {
            return hit;
        }
        let (member, hit) = match rest.as_bytes().first() {
            Some(b'l') => ("ladder", (true, false)),
            Some(b'r') => ("reeds", (true, false)),
            Some(b's') => ("sugar_cane", (true, false)),
            Some(b'b') => ("bubble_column", (true, false)),
            Some(b'i') => ("ice", (false, true)),
            Some(b'f') => ("frosted_ice", (false, true)),
            _ => return (false, false),
        };
        return if rest.as_bytes().get(member.len()) == Some(&b'[')
            && rest.starts_with(member)
        {
            hit
        } else {
            (false, false)
        };
    }
    match bedrock_bare_name(name) {
        Some(bare) => bedrock_classify_exact(bare).unwrap_or((false, false)),
        None => (false, false),
    }
}

/// `IceBlock` class membership by Bedrock block name: ice and its one
/// vanilla subclass, frosted ice (which inherits the melt-on-break
/// behaviour). Packed and blue ice are plain blocks in vanilla -- they
/// never melt and mining them never leaves water -- so they are not
/// `IceBlock`s however slippery they are: as sturdy full cubes they are
/// solid faces a falling current deflects off, where ice/frosted ice
/// are exempt (`fluid_flow`'s wall test). Name suffixes alone do not
/// decide this in the registry table (see [`FluidRegistry::new`]); here
/// the two vanilla class members are enumerated exactly.
pub fn bedrock_is_ice_class(name: &str) -> bool {
    bedrock_classify(name).1
}

/// One Bedrock cell as the fluid queries read it: the harmonized
/// [`FluidBlock`] row. `fluid` comes from the caller's name/`liquid_depth`
/// mapping (`entity_fluid::bedrock_fluid_state`); `blocks_flow`/`ice` are
/// classified here from the block name; `sturdy` is the caller's
/// `isFaceSturdy(FULL)` fact for the cell (the Bedrock server derives it
/// from its collision-shape table: a known partial shape is not full-face
/// sturdy, a solid full cube is -- orientation-specific sturdy faces of
/// partial blocks are the documented limit of that derivation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockFluidCell {
    pub fluid: FluidState,
    pub blocks_flow: bool,
    pub ice: bool,
    pub sturdy: bool,
}
impl BedrockFluidCell {
    pub fn new(name: &str, fluid: FluidState, sturdy: bool) -> Self {
        let (blocks_flow, ice) = bedrock_classify(name);
        Self {
            fluid,
            blocks_flow,
            ice,
            sturdy,
        }
    }
    /// A dry, non-blocking, non-sturdy cell (air and everything unknown).
    pub const EMPTY: Self = Self {
        fluid: FluidState::EMPTY,
        blocks_flow: false,
        ice: false,
        sturdy: false,
    };
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn flow_tag_and_ice_class_classify_by_bedrock_name() {
        for name in [
            "minecraft:ladder",
            "ladder",
            "minecraft:reeds",
            "minecraft:sugar_cane",
            "minecraft:bubble_column",
        ] {
            assert!(bedrock_blocks_fluid_flow(name), "{name}");
            assert!(!bedrock_is_ice_class(name), "{name}");
        }
        for name in ["minecraft:ice", "ice", "minecraft:frosted_ice"] {
            assert!(bedrock_is_ice_class(name), "{name}");
            assert!(!bedrock_blocks_fluid_flow(name), "{name}");
        }
        // Packed/blue ice are plain vanilla blocks, not `IceBlock`s:
        // sturdy walls for a falling current, not ice-exempt.
        for name in ["minecraft:packed_ice", "minecraft:blue_ice"] {
            assert!(!bedrock_is_ice_class(name), "{name}");
            assert!(!bedrock_blocks_fluid_flow(name), "{name}");
        }
        // A `[state=...]` suffix does not change the block (the same
        // name contract as `entity_fluid::bedrock_fluid_state`).
        for name in [
            "minecraft:ladder[facing_direction=2]",
            "ladder[facing_direction=2]",
            "minecraft:reeds[age=0]",
            "minecraft:bubble_column[drag_down=1]",
        ] {
            assert!(bedrock_blocks_fluid_flow(name), "{name}");
            assert!(!bedrock_is_ice_class(name), "{name}");
        }
        for name in ["minecraft:ice[age=0]", "frosted_ice[age=0]"] {
            assert!(bedrock_is_ice_class(name), "{name}");
            assert!(!bedrock_blocks_fluid_flow(name), "{name}");
        }
        // The empty namespace is the vanilla shorthand the registry
        // table above resolves (`:ice` -> `minecraft:ice`); the cell
        // classification must agree with that row, state suffix or not.
        for name in [":ladder", ":ladder[facing_direction=2]", ":reeds"] {
            assert!(bedrock_blocks_fluid_flow(name), "{name}");
            assert!(!bedrock_is_ice_class(name), "{name}");
        }
        for name in [":ice", ":frosted_ice[age=0]"] {
            assert!(bedrock_is_ice_class(name), "{name}");
            assert!(!bedrock_blocks_fluid_flow(name), "{name}");
        }
        assert_eq!(
            BedrockFluidCell::new(":ladder", FluidState::WATER, false),
            BedrockFluidCell::new("minecraft:ladder", FluidState::WATER, false)
        );
        // Foreign namespaces and near-miss suffixes are never guessed.
        for name in [
            "mod:ladder",
            "mod:ladder[facing_direction=2]",
            "mod:ice",
            "mod:ice[age=0]",
            "minecraft:iceberg",
            "minecraft:stone",
        ] {
            assert!(!bedrock_blocks_fluid_flow(name), "{name}");
            assert!(!bedrock_is_ice_class(name), "{name}");
        }
    }

    #[test]
    fn a_cell_carries_the_table_row_facts() {
        let ladder = BedrockFluidCell::new("minecraft:ladder", FluidState::WATER, false);
        assert_eq!(
            (ladder.fluid, ladder.blocks_flow, ladder.ice, ladder.sturdy),
            (FluidState::WATER, true, false, false)
        );
        let state_ladder = BedrockFluidCell::new(
            "minecraft:ladder[facing_direction=2]",
            FluidState::WATER,
            false,
        );
        assert_eq!(state_ladder, ladder);
        let ice = BedrockFluidCell::new("minecraft:frosted_ice", FluidState::EMPTY, true);
        assert!(ice.ice && ice.sturdy && !ice.blocks_flow);
        // Packed ice keeps its sturdy wall fact without the ice exemption.
        let packed = BedrockFluidCell::new("minecraft:packed_ice", FluidState::EMPTY, true);
        assert!(!packed.ice && packed.sturdy && !packed.blocks_flow);
        assert_eq!(
            BedrockFluidCell::new("minecraft:air", FluidState::EMPTY, false),
            BedrockFluidCell::EMPTY
        );
    }

    #[test]
    fn single_parse_cell_classification_matches_the_public_queries() {
        // `BedrockFluidCell::new` classifies in one bare-name parse
        // instead of calling both public queries; every spelling class
        // must keep the exact pair those queries return, and the two
        // facts stay mutually exclusive.
        for name in [
            "minecraft:ladder",
            "ladder[facing_direction=2]",
            ":reeds",
            "minecraft:sugar_cane",
            "minecraft:bubble_column[drag_down=1]",
            "minecraft:ice",
            ":frosted_ice[age=0]",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "mod:ladder",
            "mod:ice[age=0]",
            "minecraft:iceberg",
            "minecraft:stone",
            "minecraft:air",
            "",
            "minecraft:",
            ":",
            "[age=0]",
        ] {
            let cell = BedrockFluidCell::new(name, FluidState::EMPTY, true);
            assert_eq!(
                (cell.blocks_flow, cell.ice),
                (bedrock_blocks_fluid_flow(name), bedrock_is_ice_class(name)),
                "{name}"
            );
            assert!(!(cell.blocks_flow && cell.ice), "{name}");
            assert!(cell.sturdy, "{name}");
        }
    }

    #[test]
    fn canonical_fast_path_keeps_the_general_parse_answers() {
        // The canonical `minecraft:` spelling is classified without
        // the general two-scan parse; pin its answers explicitly --
        // including the suffix-strip branch (closed, unclosed and
        // trailing-junk suffixes), member-prefix near misses that
        // share a member's first byte, and non-members the fast path
        // rejects on that byte -- so a fast-path slip cannot hide
        // behind the cell/query agreement test above, where both
        // sides read the same classification.
        for (name, blocks_flow, ice) in [
            ("minecraft:ladder", true, false),
            ("minecraft:reeds", true, false),
            ("minecraft:sugar_cane", true, false),
            ("minecraft:bubble_column", true, false),
            ("minecraft:ice", false, true),
            ("minecraft:frosted_ice", false, true),
            ("minecraft:ladder[facing_direction=2]", true, false),
            ("minecraft:ladder[age", true, false),
            ("minecraft:ladder[", true, false),
            ("minecraft:reeds[age=0]x", true, false),
            ("minecraft:ladder[x]:ice", true, false),
            ("minecraft:ice[age=0]", false, true),
            ("minecraft:stone", false, false),
            ("minecraft:stone[age=0]", false, false),
            ("minecraft:sand", false, false),
            ("minecraft:birch_log", false, false),
            ("minecraft:iron_block", false, false),
            ("minecraft:fern", false, false),
            ("minecraft:lever", false, false),
            ("minecraft:rail", false, false),
            ("minecraft:ladderx", false, false),
            // The `[` must sit exactly at the candidate member's end:
            // past it (a longer bare name) or at it with a near-miss
            // prefix of the same length, the cell is not a member.
            ("minecraft:ladderx[age=0]", false, false),
            ("minecraft:laddex[age=0]", false, false),
            ("minecraft:reedx[age=0]", false, false),
            ("minecraft:sugar_canx[age=0]", false, false),
            ("minecraft:bubble_columx[drag_down=1]", false, false),
            ("minecraft:icx[age=0]", false, false),
            ("minecraft:frosted_icx[age=0]", false, false),
            ("minecraft:stone_bricks[age=0]", false, false),
            ("minecraft:iceberg", false, false),
            ("minecraft:iceberg[age=0]", false, false),
            ("minecraft:frosted_icex", false, false),
            ("minecraft:packed_ice", false, false),
            ("minecraft:", false, false),
            ("minecraft:[", false, false),
            ("minecraft:[ladder]", false, false),
            ("minecraft::ladder", false, false),
            ("minecraft:LADDER", false, false),
            ("MINECRAFT:ladder", false, false),
        ] {
            assert_eq!(
                (bedrock_blocks_fluid_flow(name), bedrock_is_ice_class(name)),
                (blocks_flow, ice),
                "{name}"
            );
            let cell = BedrockFluidCell::new(name, FluidState::EMPTY, false);
            assert_eq!((cell.blocks_flow, cell.ice), (blocks_flow, ice), "{name}");
        }
    }
}

#[cfg(test)]
mod registry_tests {
    use super::*;
    use horizon_core::nbt::Tag;

    fn registry() -> BlockRegistry {
        let names = [
            "minecraft:air",
            "minecraft:ladder",
            "minecraft:ice",
            "minecraft:stone",
            "stone",
        ];
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
            ),
            (
                "defaults",
                Tag::compound(
                    names
                        .iter()
                        .enumerate()
                        .map(|(id, name)| (*name, Tag::Int(id as i32))),
                ),
            ),
        ]))
        .unwrap()
    }

    #[test]
    fn member_names_resolve_to_the_registered_state_name() {
        let registry = registry();
        // Bare and empty-namespace spellings validate through
        // `default_state`; they must also match the state row.
        let blocks_flow = BTreeSet::from(["ladder".to_owned()]);
        let ice = BTreeSet::from([":ice".to_owned()]);
        let fluid = FluidRegistry::new(&registry, &blocks_flow, &ice).unwrap();
        assert!(fluid.blocks_flow(BlockStateId(1)).unwrap());
        assert!(!fluid.blocks_flow(BlockStateId(0)).unwrap());
        assert!(fluid.ice(BlockStateId(2)).unwrap());
        assert!(!fluid.ice(BlockStateId(1)).unwrap());
        let block = fluid.state(BlockStateId(1)).unwrap();
        assert_eq!(block.id(), BlockStateId(1));
        assert_eq!(block.fluid(), FluidState::EMPTY);
        assert!(block.blocks_flow() && !block.ice());
    }

    #[test]
    fn exact_registered_name_wins_over_the_canonical_one() {
        let registry = registry();
        let blocks_flow = BTreeSet::from(["stone".to_owned()]);
        let fluid = FluidRegistry::new(&registry, &blocks_flow, &BTreeSet::new()).unwrap();
        // The bare `stone` block, not `minecraft:stone`.
        assert!(fluid.blocks_flow(BlockStateId(4)).unwrap());
        assert!(!fluid.blocks_flow(BlockStateId(3)).unwrap());
        assert!(FluidRegistry::new(
            &registry,
            &BTreeSet::from(["minecraft:nope".to_owned()]),
            &BTreeSet::new(),
        )
        .is_err());
        assert!(FluidRegistry::new(
            &registry,
            &BTreeSet::new(),
            &BTreeSet::from(["nope".to_owned()]),
        )
        .is_err());
    }

    #[test]
    fn query_error_keeps_its_source() {
        use std::error::Error as _;
        let error = FluidQueryError::<io::Error>::Data(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad fluid row",
        ));
        assert_eq!(error.source().unwrap().to_string(), "bad fluid row");
        let support = FluidQueryError::<io::Error>::Support(SupportQueryError::Unsupported(
            BlockStateId(7),
        ));
        assert!(support.source().is_some());
    }
}

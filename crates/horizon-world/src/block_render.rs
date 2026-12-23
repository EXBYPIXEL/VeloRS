//! Neighbor face visibility over immutable block definitions and occlusion grids.
//! This decides whether a culled model face is emitted; it does not shade it or
//! implement translucent sorting, fluid meshing, or block updates.
//!
//! Bedrock harmonization: this is Horizon's client meshing rule
//! (`Block.shouldRenderFace` / `skipRendering` overrides) copied as-is. A
//! Bedrock server never meshes: it sends block states in chunk packets and
//! the Bedrock client culls faces itself, so there is no server-side output
//! for this module to own and no local duplicate to delete. The only honest
//! production instance on a server is `FaceVisibility::empty`; a real
//! caller needs a mesher plus the generated render definitions
//! (`render-definitions.json` + `occlusion.nbt` upstream), neither of which
//! exists in this tree yet. Do not wire a synthetic caller to fake liveness.
//! No production caller exists anywhere in the live tree, so the types
//! below are `pub(crate)` (dead-code allowed) until a mesher wires them;
//! re-promote then, do not widen the surface ahead of a caller.
use crate::{
    collision::CachedCollisionRegistry,
    compression::invalid,
    fluid::{FluidKind, FluidState},
    registry::BlockStateId,
};
use horizon_core::{
    fast_hash::FxHashMap,
    geometry::{Direction, ShapeOp, VoxelShape},
};
use std::{collections::BTreeMap, io, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum SkipRendering {
    Never,
    SameBlock,
    Bars,
    Leaves,
    Liquid,
    MangroveRoots,
}
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub(crate) struct RenderDefinition {
    pub(crate) skip: SkipRendering,
    pub(crate) can_occlude: bool,
    pub(crate) bars_tag: bool,
}
#[derive(Clone, Copy)]
struct State {
    block: BlockStateId,
    faces: [u32; 6],
    definition: RenderDefinition,
    connections: u8,
    fluid: FluidKind,
}
/// Prepared face geometry and a bounded cache shared across state pairs. Geometry
/// is deduplicated by the imported immutable shape, not copied for every state.
/// A clone (each meshing worker keeps one, with its own cache) shares the states
/// and faces, which never change once made.
#[derive(Clone)]
#[allow(dead_code)]
pub(crate) struct FaceVisibility {
    states: Arc<[State]>,
    faces: Arc<[VoxelShape]>,
    // FxHash, not std SipHash: a mesher asks this per culled face, keyed
    // by two small face IDs no attacker controls (the tree's hot-map
    // convention, e.g. `block_entities`). The pair packs into one `u64`
    // word so each lookup hashes a single integer, not a tuple.
    cache: FxHashMap<u64, bool>,
}
impl FaceVisibility {
    /// No state's faces, for a server, which draws nothing: every lookup
    /// answers "unknown render state".
    #[allow(dead_code)]
    pub(crate) fn empty() -> Self {
        Self {
            states: Arc::new([]),
            faces: Arc::new([VoxelShape::empty(), VoxelShape::block()]),
            cache: FxHashMap::default(),
        }
    }
    /// [`Self::empty`]: no state is known.
    #[allow(dead_code)]
    pub(crate) fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
    #[allow(dead_code)]
    pub(crate) fn new(
        occlusion: &CachedCollisionRegistry<'_>,
        definitions: &BTreeMap<String, RenderDefinition>,
    ) -> io::Result<Self> {
        let registry = occlusion.registry();
        let mut states = Vec::with_capacity(registry.len());
        // IDs 0 and 1 represent the canonical empty/full face singletons used
        // by BlockState.initCache; other empty-like shapes retain their identity.
        let mut faces = vec![VoxelShape::empty(), VoxelShape::block()];
        let mut shape_faces = FxHashMap::default();
        // States arrive grouped by block, and both the render definition
        // and the block identity are pure functions of the block name, so
        // cache the previous name's pair of lookups: the two BTreeMap
        // traversals then happen once per run of a block instead of once
        // per state. Keyed by name equality, so interleaved blocks simply
        // miss and re-lookup; grouping is never assumed for correctness.
        // The two caches resolve at the points the lookups always did, so
        // error order against the shape and fluid checks is unchanged.
        let mut last_definition: Option<(&str, RenderDefinition)> = None;
        let mut last_block: Option<(&str, BlockStateId)> = None;
        for id in 0..registry.len() {
            let id = BlockStateId(id as u32);
            let state = registry
                .state(id)
                .ok_or_else(|| invalid("unknown render state"))?;
            let definition = match last_definition {
                Some((name, definition)) if name == state.name.as_str() => definition,
                _ => {
                    let definition = *definitions
                        .get(&state.name)
                        .ok_or_else(|| invalid("missing render definition"))?;
                    last_definition = Some((state.name.as_str(), definition));
                    definition
                }
            };
            // A block that cannot occlude has empty occlusion faces whatever
            // its shape is, so it needs no cached geometry: a state whose
            // shape is behaviour-dependent (`cached_shape` is `None`, e.g. a
            // moving piston or end portal) must not fail the whole table.
            // Only an occluding state actually reads its shape.
            let shape = if definition.can_occlude {
                Some(
                    occlusion
                        .cached_shape(id)?
                        .ok_or_else(|| invalid("missing occlusion geometry"))?,
                )
            } else {
                None
            };
            let face_ids = if shape.is_none_or(|shape| shape.is_empty()) {
                [0; 6]
            } else if let Some(ids) =
                shape_faces.get(&std::ptr::from_ref(shape.expect("occluding shape")))
            {
                *ids
            } else {
                let shape = shape.expect("occluding shape");
                let mut ids = [1; 6];
                if shape
                    .join_is_not_empty(&faces[1], ShapeOp::XOR)
                    .map_err(|e| invalid(e.to_string()))?
                {
                    // Partial faces already recorded for this shape. A
                    // shape that is cube-like along an axis returns itself
                    // as that axis's faces, so e.g. a slab's four side
                    // faces are one identity; recording each under its own
                    // ID would defeat the identical-face cull in
                    // `should_render_face` and send every such pair
                    // through the join and the pair cache instead.
                    let mut recorded = [0u32; 6];
                    let mut recorded_len = 0;
                    for direction in Direction::ALL {
                        // Transient: the faces are kept in this table, so
                        // they must not also be cached on the shared
                        // occlusion shape, where they would be retained
                        // for the registry's whole lifetime even after
                        // this table is dropped.
                        let face = shape
                            .face_shape_transient(direction)
                            .map_err(|e| invalid(e.to_string()))?;
                        ids[direction as usize] = if face.is_empty_identity() {
                            0
                        } else if face.is_block() {
                            1
                        } else if let Some(id) = recorded[..recorded_len]
                            .iter()
                            .copied()
                            .find(|&id| faces[id as usize].same_identity(&face))
                        {
                            id
                        } else {
                            let id = faces.len() as u32;
                            faces.push(face);
                            recorded[recorded_len] = id;
                            recorded_len += 1;
                            id
                        };
                    }
                }
                shape_faces.insert(std::ptr::from_ref(shape), ids);
                ids
            };
            // Connections are read only by the bars skip rule: on the own
            // side (a `Bars` state) and on the neighbour side, where the
            // neighbour is the same block (hence the same definition) or
            // carries the bars tag. Every other state would pay four
            // property lookups for bits nothing ever reads.
            let mut connections = 0;
            let mut connection_properties = 0;
            if definition.skip == SkipRendering::Bars || definition.bars_tag {
                for (name, direction) in [
                    ("north", Direction::North),
                    ("south", Direction::South),
                    ("west", Direction::West),
                    ("east", Direction::East),
                ] {
                    if let Some(value @ ("false" | "true")) =
                        state.properties.get(name).map(String::as_str)
                    {
                        connection_properties |= 1 << direction as u8;
                        if value == "true" {
                            connections |= 1 << direction as u8;
                        }
                    }
                }
            }
            // The property mask is construction validation only: the skip
            // rule reads `connections` alone (a missing property is simply
            // unconnected), so the mask is not stored per state.
            if definition.skip == SkipRendering::Bars && connection_properties != 0b111100 {
                return Err(invalid("bars rendering requires four boolean connections"));
            }
            let block = match last_block {
                Some((name, block)) if name == state.name.as_str() => block,
                _ => {
                    let block = registry
                        .default_state(&state.name)
                        .ok_or_else(|| invalid("missing render block identity"))?;
                    last_block = Some((state.name.as_str(), block));
                    block
                }
            };
            states.push(State {
                block,
                faces: face_ids,
                definition,
                connections,
                fluid: FluidState::from_block(state)?.kind(),
            });
        }
        Ok(Self {
            states: states.into(),
            faces: faces.into(),
            cache: FxHashMap::default(),
        })
    }
    fn state(&self, id: BlockStateId) -> io::Result<State> {
        self.states
            .get(id.0 as usize)
            .copied()
            .ok_or_else(|| invalid("unknown render state ID"))
    }
    fn skips(a: State, b: State, direction: Direction, cutout_leaves: bool) -> bool {
        let vertical = matches!(direction, Direction::Down | Direction::Up);
        let bit = 1 << direction as u8;
        let opposite = 1 << direction.opposite() as u8;
        match a.definition.skip {
            SkipRendering::Never => false,
            SkipRendering::SameBlock => a.block == b.block,
            SkipRendering::Leaves => !cutout_leaves && b.definition.skip == SkipRendering::Leaves,
            // `LiquidBlock`: the neighbour's fluid `isSame` this block's;
            // an empty fluid is same as nothing, not even empty.
            SkipRendering::Liquid => a.fluid != FluidKind::Empty && a.fluid.same_family(b.fluid),
            SkipRendering::MangroveRoots => a.block == b.block && vertical,
            // `IronBarsBlock`: same block, or a `BARS`-tagged neighbour.
            // Vertically that alone skips, whatever horizontal connection
            // properties the neighbour carries; horizontally both sides
            // must be connected toward each other, so a tagged neighbour
            // without the facing property (never connected) does not skip.
            SkipRendering::Bars => {
                (a.block == b.block || b.definition.bars_tag)
                    && (vertical || (a.connections & bit != 0 && b.connections & opposite != 0))
            }
        }
    }
    /// The state's occlusion face toward `direction` (`getFaceOcclusionShape`) and
    /// its shared ID: 0 is the empty singleton, 1 the full-block singleton.
    #[allow(dead_code)]
    pub(crate) fn occlusion_face(
        &self,
        state: BlockStateId,
        direction: Direction,
    ) -> Option<(u32, &VoxelShape)> {
        let id = self.states.get(state.0 as usize)?.faces[direction as usize];
        Some((id, &self.faces[id as usize]))
    }
    #[allow(dead_code)]
    pub(crate) fn skip_rendering(
        &self,
        state: BlockStateId,
        neighbor: BlockStateId,
        direction: Direction,
        cutout_leaves: bool,
    ) -> io::Result<bool> {
        Ok(Self::skips(
            self.state(state)?,
            self.state(neighbor)?,
            direction,
            cutout_leaves,
        ))
    }
    #[allow(dead_code)]
    pub(crate) fn should_render_face(
        &mut self,
        state: BlockStateId,
        neighbor: BlockStateId,
        direction: Direction,
        cutout_leaves: bool,
    ) -> io::Result<bool> {
        let a = self.state(state)?;
        let b = self.state(neighbor)?;
        // Horizon's `Block.shouldRenderFace` culls when the skip rule
        // fires, and otherwise, against an occluding neighbour, when the
        // join of the two faces (`ONLY_FIRST`) is empty. Two face-ID
        // cases decide that join without computing it: a full-cube
        // neighbour face covers any non-empty own face, and identical
        // partial faces subtract to nothing (runs of the same slab,
        // stair, or fence make that common in a mesher). Both return
        // `false` with no side effect, so they run before the skip rule:
        // a full-cube neighbour is the mesher's dominant case, and it
        // now answers without evaluating the skip rule at all.
        // The full-cube cull must not fire for an empty own face, though:
        // vanilla special-cases that to render, before the join, because
        // an empty occlusion face means the shape does not reach the
        // boundary (a bottom slab's up face), or the block does not
        // occlude at all (glass), so its model face is not buried in the
        // neighbour however full that neighbour is. The slab's top face
        // still shows in the half-block gap under a full block above.
        let neighbor_face = b.faces[direction.opposite() as usize];
        let own_face = a.faces[direction as usize];
        if (neighbor_face == 1 && own_face != 0)
            || (own_face == neighbor_face && own_face > 1)
        {
            return Ok(false);
        }
        if Self::skips(a, b, direction, cutout_leaves) {
            return Ok(false);
        }
        // Past the skip rule vanilla renders whenever the neighbour does
        // not occlude, and, against an occluding neighbour, whenever the
        // own face is empty (the special case above). Construction
        // stores empty faces for every non-occluding state, so a stored
        // neighbour face of 0 is exactly the non-occluding case plus an
        // occluding neighbour whose face is empty, against which a
        // partial own face's join is non-empty anyway. All three render,
        // and none reaches the pair cache.
        if own_face == 0 || neighbor_face == 0 {
            return Ok(true);
        }
        let key = (u64::from(own_face) << 32) | u64::from(neighbor_face);
        if let Some(value) = self.cache.get(&key) {
            return Ok(*value);
        }
        let visible = self.faces[own_face as usize]
            .join_is_not_empty(&self.faces[neighbor_face as usize], ShapeOp::ONLY_FIRST)
            .map_err(|e| invalid(e.to_string()))?;
        // Cache policy affects speed only. Keep bounded memory while retaining
        // more shared face pairs than the native 256-entry per-thread cache.
        // Evict half the entries instead of clearing the whole cache: a
        // mesher whose working set crosses the bound would otherwise lose
        // every hot pair at once and recompute all of their joins, while
        // retaining every second entry (hash order, so an arbitrary half)
        // keeps half of them hitting and still admits the new phase's
        // pairs. The retain scan is amortized over the inserts that refill
        // the freed half.
        while self.cache.len() >= 4096 {
            let mut keep = false;
            self.cache.retain(|_, _| {
                keep = !keep;
                keep
            });
        }
        self.cache.insert(key, visible);
        Ok(visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server's empty visibility knows no state: lookups fail instead of
    /// panicking.
    #[test]
    fn empty_visibility_knows_no_state() {
        let mut visibility = FaceVisibility::empty();
        assert!(visibility.is_empty());
        let stone = BlockStateId(1);
        assert!(visibility.occlusion_face(stone, Direction::Up).is_none());
        assert!(
            visibility
                .skip_rendering(stone, stone, Direction::Up, true)
                .is_err()
        );
        assert!(
            visibility
                .should_render_face(stone, stone, Direction::Up, true)
                .is_err()
        );
    }

    fn state(block: u32, skip: SkipRendering, fluid: FluidKind) -> State {
        State {
            block: BlockStateId(block),
            faces: [0; 6],
            definition: RenderDefinition {
                skip,
                can_occlude: false,
                bars_tag: false,
            },
            connections: 0,
            fluid,
        }
    }
    fn visibility(states: Vec<State>) -> FaceVisibility {
        FaceVisibility {
            states: states.into(),
            faces: vec![VoxelShape::empty(), VoxelShape::block()].into(),
            cache: FxHashMap::default(),
        }
    }
    fn skips(v: &FaceVisibility, a: u32, b: u32, d: Direction, cutout: bool) -> bool {
        v.skip_rendering(BlockStateId(a), BlockStateId(b), d, cutout)
            .unwrap()
    }

    /// Every `skipRendering` override Horizon copies: never, same-block
    /// (glass/ice), leaves (fancy vs cutout), liquid family, mangrove
    /// roots (vertical only), and bars (connected both ways / bars tag).
    #[test]
    fn skip_rules_match_horizon_overrides() {
        use Direction::{East, North, South, Up, West};
        use SkipRendering::{Bars, Leaves, Liquid, MangroveRoots, Never, SameBlock};
        let mut bars = state(5, Bars, FluidKind::Empty);
        bars.connections = (1 << North as u8) | (1 << South as u8);
        bars.definition.bars_tag = true;
        let mut bars_south = bars;
        bars_south.connections = 1 << South as u8;
        let mut tagged = state(6, Never, FluidKind::Empty);
        tagged.definition.bars_tag = true;
        tagged.connections = 1 << South as u8;
        // Bars class, but (in these synthetic definitions) not itself tagged.
        let mut pane = state(8, Bars, FluidKind::Empty);
        pane.connections = 1 << North as u8;
        let v = visibility(vec![
            state(0, Never, FluidKind::Empty),
            state(1, SameBlock, FluidKind::Empty),
            state(1, SameBlock, FluidKind::Empty),
            state(2, SameBlock, FluidKind::Empty),
            state(3, Leaves, FluidKind::Empty),
            state(3, Leaves, FluidKind::Empty),
            state(4, Liquid, FluidKind::Water),
            state(4, Liquid, FluidKind::FlowingWater),
            state(4, Liquid, FluidKind::Lava),
            state(7, MangroveRoots, FluidKind::Empty),
            state(7, MangroveRoots, FluidKind::Empty),
            bars,
            bars_south,
            tagged,
            pane,
            state(9, Liquid, FluidKind::Empty),
            state(9, Liquid, FluidKind::Empty),
        ]);
        assert!(!skips(&v, 0, 0, North, false));
        assert!(skips(&v, 1, 2, North, false));
        assert!(!skips(&v, 1, 3, North, false));
        assert!(skips(&v, 4, 5, North, false));
        assert!(!skips(&v, 4, 5, North, true));
        assert!(!skips(&v, 4, 0, North, false));
        assert!(skips(&v, 6, 7, North, false));
        assert!(!skips(&v, 6, 8, North, false));
        assert!(skips(&v, 9, 10, Up, false));
        assert!(!skips(&v, 9, 10, North, false));
        // Bars: connected toward each other skips; unconnected side does not;
        // vertical same-block skips; a bars-tag neighbour counts as bars.
        assert!(skips(&v, 11, 12, North, false));
        assert!(!skips(&v, 11, 12, East, false));
        assert!(!skips(&v, 11, 12, West, false));
        assert!(skips(&v, 11, 12, Up, false));
        assert!(skips(&v, 11, 13, North, false));
        assert!(!skips(&v, 11, 13, South, false));
        // The pane is not tagged, but its tagged neighbour is: still
        // skips, exactly as `IronBarsBlock.skipRendering` reads.
        assert!(skips(&v, 14, 13, North, false));
        // A tagged neighbour carrying no connection properties at all
        // still skips vertically, and never connects horizontally.
        let mut tagged_bare = state(10, Never, FluidKind::Empty);
        tagged_bare.definition.bars_tag = true;
        let v_bare = visibility(vec![bars, tagged_bare]);
        assert!(skips(&v_bare, 0, 1, Up, false));
        assert!(!skips(&v_bare, 0, 1, North, false));
        // Empty fluid is `isSame` as nothing, not even another empty.
        assert!(!skips(&v, 15, 16, North, false));
    }

    /// `shouldRenderFace`: full neighbour face culls, empty neighbour face
    /// emits, skip rule culls first, partial faces compare by shape and the
    /// pair result is cached.
    #[test]
    fn should_render_face_culls_and_caches() {
        use horizon_core::geometry::{Aabb, Vec3};
        let half = |x0: f64, x1: f64| {
            VoxelShape::from_box(Aabb::new(Vec3::new(x0, 0.0, 0.0), Vec3::new(x1, 1.0, 1.0)))
                .unwrap()
        };
        let mut own = state(0, SkipRendering::Never, FluidKind::Empty);
        own.faces = [2; 6];
        let mut full = state(1, SkipRendering::Never, FluidKind::Empty);
        full.faces = [1; 6];
        let mut same_half = state(2, SkipRendering::Never, FluidKind::Empty);
        same_half.faces = [2; 6];
        let mut other_half = state(3, SkipRendering::Never, FluidKind::Empty);
        other_half.faces = [3; 6];
        // A full-faced neighbour of the same block as the skip states.
        let mut full_same = state(4, SkipRendering::SameBlock, FluidKind::Empty);
        full_same.faces = [1; 6];
        let mut v = FaceVisibility {
            states: vec![
                own,
                full,
                same_half,
                other_half,
                state(4, SkipRendering::SameBlock, FluidKind::Empty),
                state(4, SkipRendering::SameBlock, FluidKind::Empty),
                // Empty own face (every non-occluding block), and the
                // full-faced same-block neighbour above.
                state(5, SkipRendering::Never, FluidKind::Empty),
                full_same,
            ]
            .into(),
            faces: vec![
                VoxelShape::empty(),
                VoxelShape::block(),
                half(0.0, 0.5),
                half(0.5, 1.0),
            ]
            .into(),
            cache: FxHashMap::default(),
        };
        let (a, up) = (BlockStateId(0), Direction::Up);
        assert!(!v.should_render_face(a, BlockStateId(1), up, false).unwrap());
        assert!(!v.should_render_face(a, BlockStateId(2), up, false).unwrap());
        assert!(v.should_render_face(a, BlockStateId(3), up, false).unwrap());
        // Only the differing pair is cached; the identical pair above
        // culled without a cache entry.
        assert_eq!(v.cache.len(), 1);
        assert!(v.should_render_face(a, BlockStateId(3), up, false).unwrap());
        assert_eq!(v.cache.len(), 1);
        assert!(
            !v.should_render_face(BlockStateId(4), BlockStateId(5), up, false)
                .unwrap()
        );
        // Empty own face (every non-occluding block, e.g. glass, and any
        // shape that does not reach the boundary, e.g. a bottom slab's
        // up face) renders even against a full neighbour face (stone):
        // vanilla `shouldRenderFace` special-cases the empty own face
        // to render before the join, so the slab's top face shows in
        // the gap under the block above.
        assert!(
            v.should_render_face(BlockStateId(6), BlockStateId(1), up, false)
                .unwrap()
        );
        assert!(
            v.should_render_face(BlockStateId(6), BlockStateId(3), up, false)
                .unwrap()
        );
        assert!(
            v.should_render_face(BlockStateId(6), BlockStateId(4), up, false)
                .unwrap()
        );
        assert!(
            !v.should_render_face(BlockStateId(4), BlockStateId(7), up, false)
                .unwrap()
        );
        assert_eq!(v.occlusion_face(a, up).unwrap().0, 2);
        assert!(v.occlusion_face(BlockStateId(99), up).is_none());
    }

    /// Identical partial faces cull without touching the pair cache: the
    /// same shape minus itself is empty, so no join is computed and no
    /// entry is stored for the pair.
    #[test]
    fn identical_partial_faces_cull_without_caching() {
        use horizon_core::geometry::{Aabb, Vec3};
        let half = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, 1.0),
        ))
        .unwrap();
        let mut own = state(0, SkipRendering::Never, FluidKind::Empty);
        own.faces = [2; 6];
        let mut neighbor = state(1, SkipRendering::Never, FluidKind::Empty);
        neighbor.faces = [2; 6];
        let mut v = FaceVisibility {
            states: vec![own, neighbor].into(),
            faces: vec![VoxelShape::empty(), VoxelShape::block(), half].into(),
            cache: FxHashMap::default(),
        };
        for direction in Direction::ALL {
            assert!(
                !v.should_render_face(BlockStateId(0), BlockStateId(1), direction, false)
                    .unwrap()
            );
        }
        assert!(v.cache.is_empty());
    }

    /// An empty own face renders against every neighbour the skip rule
    /// lets through, occluding or not, full-faced or not: vanilla
    /// `shouldRenderFace` returns `true` for the empty own face before
    /// the join, because the shape does not reach the boundary (a
    /// bottom slab's up face) or does not occlude (glass), so the model
    /// face is not buried. Only a firing skip rule still culls it. A
    /// partial own face against an occluding empty neighbour face also
    /// renders. None of these reach the pair cache.
    #[test]
    fn empty_own_face_renders_against_occluding_neighbor() {
        use horizon_core::geometry::{Aabb, Vec3};
        let half = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, 1.0),
        ))
        .unwrap();
        let faced = |mut s: State, face: u32, can_occlude: bool| {
            s.faces = [face; 6];
            s.definition.can_occlude = can_occlude;
            s
        };
        let mut v = FaceVisibility {
            states: vec![
                // Empty own face (non-occluding, e.g. glass).
                faced(state(0, SkipRendering::Never, FluidKind::Empty), 0, false),
                // Occluding neighbour, partial face (e.g. a slab).
                faced(state(1, SkipRendering::Never, FluidKind::Empty), 2, true),
                // Occluding neighbour, empty face.
                faced(state(2, SkipRendering::Never, FluidKind::Empty), 0, true),
                // Non-occluding neighbour, partial face.
                faced(state(3, SkipRendering::Never, FluidKind::Empty), 2, false),
                // Partial own face.
                faced(state(4, SkipRendering::Never, FluidKind::Empty), 2, true),
                // Occluding neighbour, full face (e.g. stone above a
                // bottom slab).
                faced(state(5, SkipRendering::Never, FluidKind::Empty), 1, true),
                // Empty own face whose same-block skip rule fires
                // against the next state.
                faced(
                    state(6, SkipRendering::SameBlock, FluidKind::Empty),
                    0,
                    false,
                ),
                faced(
                    state(6, SkipRendering::SameBlock, FluidKind::Empty),
                    1,
                    true,
                ),
            ]
            .into(),
            faces: vec![VoxelShape::empty(), VoxelShape::block(), half].into(),
            cache: FxHashMap::default(),
        };
        let up = Direction::Up;
        assert!(
            v.should_render_face(BlockStateId(0), BlockStateId(1), up, false)
                .unwrap()
        );
        assert!(
            v.should_render_face(BlockStateId(0), BlockStateId(2), up, false)
                .unwrap()
        );
        assert!(
            v.should_render_face(BlockStateId(0), BlockStateId(3), up, false)
                .unwrap()
        );
        assert!(
            v.should_render_face(BlockStateId(0), BlockStateId(5), up, false)
                .unwrap()
        );
        assert!(
            v.should_render_face(BlockStateId(4), BlockStateId(2), up, false)
                .unwrap()
        );
        // The empty-face render stays after the skip rule: a firing
        // skip rule culls even against a full neighbour face.
        assert!(
            !v.should_render_face(BlockStateId(6), BlockStateId(7), up, false)
                .unwrap()
        );
        assert!(v.cache.is_empty());
    }

    /// The face-ID culls run before the skip rule, so every combination
    /// must still agree with it: a firing skip rule plus a full neighbour
    /// or identical partial faces culls, the skip rule still overrides
    /// the empty-neighbour render, and a non-firing skip rule still lets
    /// differing partial faces reach the shape join.
    #[test]
    fn face_id_culls_agree_with_skip_rule() {
        use horizon_core::geometry::{Aabb, Vec3};
        let half = |x0: f64, x1: f64| {
            VoxelShape::from_box(Aabb::new(Vec3::new(x0, 0.0, 0.0), Vec3::new(x1, 1.0, 1.0)))
                .unwrap()
        };
        let faced = |mut s: State, face: u32| {
            s.faces = [face; 6];
            s
        };
        let mut v = FaceVisibility {
            states: vec![
                // Liquid skip fires against same-family water (1).
                faced(state(0, SkipRendering::Liquid, FluidKind::Water), 2),
                faced(state(0, SkipRendering::Liquid, FluidKind::FlowingWater), 1),
                // Same-block skip fires against 3 and 4.
                faced(state(1, SkipRendering::SameBlock, FluidKind::Empty), 2),
                faced(state(1, SkipRendering::SameBlock, FluidKind::Empty), 2),
                faced(state(1, SkipRendering::SameBlock, FluidKind::Empty), 0),
                // Leaves skip fires against 6 only without cutout.
                faced(state(2, SkipRendering::Leaves, FluidKind::Empty), 2),
                faced(state(2, SkipRendering::Leaves, FluidKind::Empty), 3),
            ]
            .into(),
            faces: vec![
                VoxelShape::empty(),
                VoxelShape::block(),
                half(0.0, 0.5),
                half(0.5, 1.0),
            ]
            .into(),
            cache: FxHashMap::default(),
        };
        let up = Direction::Up;
        // Skip fires and the neighbour face is full: cull.
        assert!(
            !v.should_render_face(BlockStateId(0), BlockStateId(1), up, false)
                .unwrap()
        );
        // Skip fires and the partial faces are identical: cull.
        assert!(
            !v.should_render_face(BlockStateId(2), BlockStateId(3), up, false)
                .unwrap()
        );
        // Skip fires against an empty neighbour face: still cull, the
        // empty-face render does not override the skip rule.
        assert!(
            !v.should_render_face(BlockStateId(2), BlockStateId(4), up, false)
                .unwrap()
        );
        // Leaves skip fires without cutout, differing partial faces: cull.
        assert!(
            !v.should_render_face(BlockStateId(5), BlockStateId(6), up, false)
                .unwrap()
        );
        assert!(v.cache.is_empty());
        // With cutout the skip rule does not fire, so the differing
        // partial faces reach the join and render (and cache).
        assert!(
            v.should_render_face(BlockStateId(5), BlockStateId(6), up, true)
                .unwrap()
        );
        assert_eq!(v.cache.len(), 1);
    }

    /// The pair cache stays bounded at 4096 entries however many distinct
    /// face pairs a mesher asks about, and answers stay correct across the
    /// clear that bound forces (a cleared pair recomputes, never answers
    /// stale). Distinct own-face IDs over one shared half shape stand in
    /// for the many partial faces of a real registry.
    #[test]
    fn pair_cache_stays_bounded_and_correct_across_clear() {
        use horizon_core::geometry::{Aabb, Vec3};
        let half = |x0: f64, x1: f64| {
            VoxelShape::from_box(Aabb::new(Vec3::new(x0, 0.0, 0.0), Vec3::new(x1, 1.0, 1.0)))
                .unwrap()
        };
        let own_count = 4100u32;
        let neighbor_face = own_count + 2;
        let mut faces = vec![VoxelShape::empty(), VoxelShape::block()];
        faces.resize_with(neighbor_face as usize, || half(0.0, 0.5));
        faces.push(half(0.5, 1.0));
        let mut states: Vec<State> = (0..own_count)
            .map(|i| {
                let mut own = state(i, SkipRendering::Never, FluidKind::Empty);
                own.faces = [i + 2; 6];
                own
            })
            .collect();
        let mut neighbor = state(own_count, SkipRendering::Never, FluidKind::Empty);
        neighbor.faces = [neighbor_face; 6];
        states.push(neighbor);
        let mut v = FaceVisibility {
            states: states.into(),
            faces: faces.into(),
            cache: FxHashMap::default(),
        };
        let neighbor_id = BlockStateId(own_count);
        for i in 0..own_count {
            assert!(
                v.should_render_face(BlockStateId(i), neighbor_id, Direction::Up, false)
                    .unwrap(),
                "pair {i}"
            );
            assert!(v.cache.len() <= 4096, "pair {i}: cache {}", v.cache.len());
        }
        // Some of the first pairs were evicted at the bound; asking again
        // recomputes the same answer instead of serving a stale entry.
        assert!(
            v.should_render_face(BlockStateId(0), neighbor_id, Direction::Up, false)
                .unwrap()
        );
        assert!(v.cache.len() <= 4096);
    }

    /// Crossing the pair-cache bound evicts only half the entries, not the
    /// whole cache: the retained half keeps hitting instead of every hot
    /// pair recomputing its join after one new pair arrives.
    #[test]
    fn pair_cache_eviction_retains_half_the_entries() {
        use horizon_core::geometry::{Aabb, Vec3};
        let half = |x0: f64, x1: f64| {
            VoxelShape::from_box(Aabb::new(Vec3::new(x0, 0.0, 0.0), Vec3::new(x1, 1.0, 1.0)))
                .unwrap()
        };
        let mut own = state(0, SkipRendering::Never, FluidKind::Empty);
        own.faces = [2; 6];
        let mut neighbor = state(1, SkipRendering::Never, FluidKind::Empty);
        neighbor.faces = [3; 6];
        let mut v = FaceVisibility {
            states: vec![own, neighbor].into(),
            faces: vec![
                VoxelShape::empty(),
                VoxelShape::block(),
                half(0.0, 0.5),
                half(0.5, 1.0),
            ]
            .into(),
            cache: FxHashMap::default(),
        };
        // Fill the cache exactly to its bound with other pairs.
        for i in 100..4196u64 {
            v.cache.insert((i << 32) | 999, i % 2 == 0);
        }
        assert_eq!(v.cache.len(), 4096);
        // One new pair crosses the bound: half the old entries survive
        // alongside the new one, instead of a clear leaving only it.
        assert!(
            v.should_render_face(BlockStateId(0), BlockStateId(1), Direction::Up, false)
                .unwrap()
        );
        assert_eq!(v.cache.len(), 2049);
        assert_eq!(v.cache.get(&((2u64 << 32) | 3)), Some(&true));
        // The new pair now hits without further eviction.
        assert!(
            v.should_render_face(BlockStateId(0), BlockStateId(1), Direction::Up, false)
                .unwrap()
        );
        assert_eq!(v.cache.len(), 2049);
    }

    /// A non-occluding state needs no cached occlusion geometry: its faces
    /// are empty whatever its (possibly behaviour-dependent, hence absent)
    /// shape is, so it must not fail construction of the whole table. An
    /// occluding state with no cached shape still errors.
    #[test]
    fn non_occluding_state_needs_no_cached_shape() {
        use crate::registry::BlockRegistry;
        use horizon_core::nbt::Tag;
        let states = vec![
            Tag::String("minecraft:air".into()),
            Tag::String("minecraft:stone".into()),
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            (
                "defaults",
                Tag::Compound(BTreeMap::from([
                    ("minecraft:air".into(), Tag::Int(0)),
                    ("minecraft:stone".into(), Tag::Int(1)),
                ])),
            ),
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
        // Neither state has a cached shape (`-1`).
        let occlusion = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty])),
                ("cached_shapes", Tag::IntArray(vec![-1, -1])),
            ]),
            &registry,
        )
        .unwrap();
        let definition = |can_occlude| RenderDefinition {
            skip: SkipRendering::Never,
            can_occlude,
            bars_tag: false,
        };
        let definitions = BTreeMap::from([
            ("minecraft:air".into(), definition(false)),
            ("minecraft:stone".into(), definition(false)),
        ]);
        let mut visibility = FaceVisibility::new(&occlusion, &definitions).unwrap();
        assert_eq!(
            visibility
                .occlusion_face(BlockStateId(1), Direction::Up)
                .unwrap()
                .0,
            0
        );
        assert!(
            visibility
                .should_render_face(BlockStateId(1), BlockStateId(0), Direction::Up, false)
                .unwrap()
        );
        let occluding = BTreeMap::from([
            ("minecraft:air".into(), definition(false)),
            ("minecraft:stone".into(), definition(true)),
        ]);
        assert!(FaceVisibility::new(&occlusion, &occluding).is_err());
    }

    /// Building the table records each occluding state's faces in the
    /// table itself; it must not also cache them on the shared occlusion
    /// shape, where they would outlive the table. A cached west face
    /// would make every later transient lookup return that same identity.
    #[test]
    fn building_table_does_not_cache_faces_on_occlusion_shape() {
        use crate::registry::BlockRegistry;
        use horizon_core::nbt::Tag;
        let states = vec![
            Tag::String("minecraft:air".into()),
            Tag::String("minecraft:stone".into()),
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            (
                "defaults",
                Tag::Compound(BTreeMap::from([
                    ("minecraft:air".into(), Tag::Int(0)),
                    ("minecraft:stone".into(), Tag::Int(1)),
                ])),
            ),
        ]))
        .unwrap();
        // A quarter block: x/y in [0, 0.5], z in [0, 1], so its west face
        // is a partial (non-singleton) face that calculation must produce.
        let bits = |values: [f64; 3]| {
            Tag::LongArray(values.iter().map(|v| v.to_bits() as i64).collect())
        };
        let quarter = Tag::compound([
            ("x", bits([0.0, 0.5, 1.0])),
            ("y", bits([0.0, 0.5, 1.0])),
            (
                "z",
                Tag::LongArray(vec![0.0f64.to_bits() as i64, 1.0f64.to_bits() as i64]),
            ),
            ("occupied", Tag::ByteArray(vec![1, 0, 0, 0])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let occlusion = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![quarter])),
                ("cached_shapes", Tag::IntArray(vec![-1, 0])),
            ]),
            &registry,
        )
        .unwrap();
        let definition = |can_occlude| RenderDefinition {
            skip: SkipRendering::Never,
            can_occlude,
            bars_tag: false,
        };
        let definitions = BTreeMap::from([
            ("minecraft:air".into(), definition(false)),
            ("minecraft:stone".into(), definition(true)),
        ]);
        let mut visibility = FaceVisibility::new(&occlusion, &definitions).unwrap();
        // The partial west face is recorded in the table...
        let (west_id, west_face) = visibility
            .occlusion_face(BlockStateId(1), Direction::West)
            .unwrap();
        assert!(west_id > 1 && !west_face.is_empty());
        // The shape is cube-like along z, so its north and south faces
        // are the shape itself: one identity, recorded under one ID
        // (not the west face's), so the pair culls by identical ID
        // without a join or a pair-cache entry.
        let north_id = visibility
            .occlusion_face(BlockStateId(1), Direction::North)
            .unwrap()
            .0;
        let south_id = visibility
            .occlusion_face(BlockStateId(1), Direction::South)
            .unwrap()
            .0;
        assert!(north_id > 1);
        assert_eq!(north_id, south_id);
        assert_ne!(north_id, west_id);
        assert!(
            !visibility
                .should_render_face(BlockStateId(1), BlockStateId(1), Direction::North, false)
                .unwrap()
        );
        assert!(visibility.cache.is_empty());
        // ...but not cached on the occlusion shape: transient lookups
        // still calculate a fresh face each time.
        let shape = occlusion.cached_shape(BlockStateId(1)).unwrap().unwrap();
        let first = shape.face_shape_transient(Direction::West).unwrap();
        let second = shape.face_shape_transient(Direction::West).unwrap();
        assert!(!first.same_identity(&second));
    }

    /// Construction caches the previous block name's definition and block
    /// identity and scans connection properties only for bars/tagged
    /// states. Interleaved blocks must miss the name cache and still get
    /// their own definition and identity, a consecutive repeat must hit
    /// it with the same result, and a bars-tagged neighbour whose own
    /// skip rule is not `Bars` must still have its connections read, or
    /// the bars rule would stop skipping against it.
    #[test]
    fn construction_name_cache_and_tagged_connections() {
        use crate::registry::BlockRegistry;
        use horizon_core::nbt::Tag;
        let connected = |name: &str, north: bool, south: bool, waterlogged: bool| {
            let flag = |on: bool| Tag::String(if on { "true" } else { "false" }.into());
            Tag::compound([
                ("id", Tag::String(name.into())),
                (
                    "properties",
                    Tag::compound([
                        ("north", flag(north)),
                        ("south", flag(south)),
                        ("west", flag(false)),
                        ("east", flag(false)),
                        ("waterlogged", flag(waterlogged)),
                    ]),
                ),
            ])
        };
        // Bars, a tagged non-bars neighbour, then bars again (interleaved
        // name-cache miss) and once more consecutively (cache hit).
        let states = vec![
            connected("minecraft:iron_bars", true, false, false),
            connected("minecraft:stone", false, true, false),
            connected("minecraft:iron_bars", false, true, false),
            // Waterlogged only so this repeat is not a duplicate state.
            connected("minecraft:iron_bars", true, false, true),
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            (
                "defaults",
                Tag::Compound(BTreeMap::from([
                    ("minecraft:iron_bars".into(), Tag::Int(0)),
                    ("minecraft:stone".into(), Tag::Int(1)),
                ])),
            ),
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
        let occlusion = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty])),
                ("cached_shapes", Tag::IntArray(vec![-1; 4])),
            ]),
            &registry,
        )
        .unwrap();
        let definitions = BTreeMap::from([
            (
                "minecraft:iron_bars".into(),
                RenderDefinition {
                    skip: SkipRendering::Bars,
                    can_occlude: false,
                    bars_tag: true,
                },
            ),
            (
                "minecraft:stone".into(),
                RenderDefinition {
                    skip: SkipRendering::Never,
                    can_occlude: false,
                    bars_tag: true,
                },
            ),
        ]);
        let visibility = FaceVisibility::new(&occlusion, &definitions).unwrap();
        let skips = |a: u32, b: u32, direction: Direction| {
            visibility
                .skip_rendering(BlockStateId(a), BlockStateId(b), direction, false)
                .unwrap()
        };
        // The tagged neighbour's south connection is read even though its
        // own skip rule is `Never`: bars connected north skips against it.
        assert!(skips(0, 1, Direction::North));
        assert!(!skips(0, 1, Direction::South));
        // Interleaved bars state: same block identity as state 0, so the
        // south-connected state skips against the north-connected one.
        assert!(skips(2, 0, Direction::South));
        assert!(!skips(2, 1, Direction::North));
        // Consecutive repeat (name-cache hit) behaves like state 0.
        assert!(skips(3, 1, Direction::North));
        assert!(skips(3, 2, Direction::North));
    }
}

//! Immutable block-definition flags and legacy solidity. Velors copy,
//! harmonized to the Bedrock registry. Production caller:
//! `worldgen::generator_blocks::read_tables` loads this table via
//! `from_table` into `BlockBehavior.properties`, which decoration/live
//! generation bind through `with_block_properties` (placement, survival,
//! predicates, occlusion-face consumers); no duplicate solidity table
//! exists elsewhere in the live tree. Solidity follows Java
//! `BlockStateBase.calculateSolid` — force flags first, otherwise the
//! no-context collision shape at `EmptyBlockGetter` / `BlockPos.ZERO`
//! (the cached shape when present, the dynamic behaviour's empty-getter
//! shape when the cache is absent). Replacement with an item/fluid
//! context is separate behavior. Occlusion faces likewise read the
//! exported occlusion shape; the dynamic families that export none
//! derive their empty-getter mask below (a moving piston's is empty
//! there, so its in-world entity shape is not represented).
use velors_core::geometry::{Direction, ShapeError, ShapeOp, VoxelShape};
use std::{
    collections::{
        BTreeMap, HashMap, btree_map::Entry as BTreeEntry, hash_map::Entry as HashEntry,
    },
    convert::Infallible,
    io,
    sync::Arc,
};
use {
    crate::{
        DATA_VERSION,
        chunk::BlockState,
        collision::CachedCollisionRegistry,
        compression::invalid,
        dynamic_support::{DynamicSupport, DynamicSupportError, DynamicSupportWorld},
        registry::{BlockRegistry, BlockStateId, BlockTable, java_integer},
    },
    velors_core::nbt::Tag,
};

/// Java's `EmptyBlockGetter.INSTANCE`: no block entities, so a shulker
/// box reads closed and a moving piston has no entity shape.
struct EmptyBlockGetter;
impl DynamicSupportWorld for EmptyBlockGetter {
    type Error = Infallible;
    fn shulker_is_closed(&mut self, _position: [i32; 3]) -> Result<Option<bool>, Infallible> {
        Ok(None)
    }
    fn moving_piston_shape(
        &mut self,
        _position: [i32; 3],
    ) -> Result<Option<VoxelShape>, Infallible> {
        Ok(None)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BlockDefinitionProperties {
    pub force_solid_on: bool,
    pub force_solid_off: bool,
    pub replaceable: bool,
    pub liquid: bool,
    pub can_occlude: bool,
}
impl BlockDefinitionProperties {
    /// `Block.isFaceFull(occlusionShape, direction)` per direction.
    /// Unlike `solidRender` and the light/render `faceOcclusionShapes`
    /// cache, Java does not gate this on `canOcclude`: a glass cube
    /// (no-occlusion, full shape) is face-full on every side, which is
    /// what underwater-magma's `isOccluded` and the pillar processors'
    /// full-cube test ask. Java's test is
    /// `!joinIsNotEmpty(block, face, ONLY_FIRST)` — the face must cover
    /// the unit square, not equal it: a face extending past the square
    /// (an oversized shape) is still full, where an XOR equality test
    /// called it not full.
    pub(crate) fn calculate_full_occlusion_faces(self, occlusion: &VoxelShape) -> Result<u8, ShapeError> {
        // Identity fast paths, as in `block_support`'s face tests: the
        // canonical empty/block shapes are the occlusion shapes most
        // states share (the collision loader canonicalizes exported
        // empty/cube shapes to those identities), and deriving either
        // paid six transient faces plus six joins — each allocating a
        // merged grid — for a known mask. A fresh-identity empty/block
        // shape misses the shortcut and still gets the same answer
        // from the joins below.
        if occlusion.is_empty_identity() {
            return Ok(0);
        }
        if occlusion.is_block() {
            return Ok(0b11_1111);
        }
        let mut mask = 0;
        // One unit-cube shape for all six joins, not a fresh
        // construction per direction.
        let block = VoxelShape::block();
        for direction in Direction::ALL {
            // Transient: the only production caller is the table
            // loader's one-off pass (already cached per distinct shape
            // there), and only this mask is kept. The caching
            // `face_shape` retained all six faces on every distinct
            // occlusion shape until the loader's occlusion registry
            // dropped, inflating peak load memory for faces nothing
            // asks for again — the same reason the render/support
            // table loaders read their faces transiently.
            let face = occlusion.face_shape_transient(direction)?;
            // `calculate_face` already returns the canonical
            // empty/block singletons for an absent or unit-square
            // face, so those directions need no join either; only a
            // partial face pays for one.
            let full = if face.is_block() {
                true
            } else if face.is_empty_identity() {
                false
            } else {
                !block.join_is_not_empty(&face, ShapeOp::ONLY_FIRST)?
            };
            if full {
                mask |= 1 << direction as u8;
            }
        }
        Ok(mask)
    }
    pub(crate) fn calculate_solid_render(self, occlusion: &VoxelShape) -> Result<bool, ShapeError> {
        Ok(self.can_occlude && Self::occlusion_covers_block(occlusion)?)
    }
    /// The shape half of `calculate_solid_render`, split out so the
    /// loader can cache it per distinct occlusion shape: the join is
    /// the expensive part and thousands of states share one shape,
    /// while `can_occlude` is per definition and must stay out of the
    /// cache key (stone and glass share the cube shape but differ in
    /// solid-render). Java's `Shapes.blockOccludes` is a cover test,
    /// `!joinIsNotEmpty(shape, block, ONLY_SECOND)`: an occlusion
    /// shape extending past the unit cube still occludes it, where
    /// an XOR equality test called it not solid-render — the same
    /// oversized-shape case `calculate_full_occlusion_faces` already
    /// answers by covering, not equality.
    fn occlusion_covers_block(occlusion: &VoxelShape) -> Result<bool, ShapeError> {
        // Same identity fast paths as the face mask above: the
        // canonical block covers itself and the canonical empty shape
        // covers nothing, so neither pays for the cover join.
        if occlusion.is_block() {
            return Ok(true);
        }
        if occlusion.is_empty_identity() {
            return Ok(false);
        }
        Ok(!occlusion.join_is_not_empty(&VoxelShape::block(), ShapeOp::ONLY_SECOND)?)
    }

    /// Force-on wins even if both definition flags are set.
    pub(crate) fn calculate_solid(self, collision_shape: &VoxelShape) -> bool {
        if self.force_solid_on {
            return true;
        }
        if self.force_solid_off {
            return false;
        }
        collision_shape.bounds().is_some_and(|bounds| {
            bounds.average_size() >= 0.7291666666666666 || bounds.size().y >= 1.0
        })
    }

    /// `calculateSolid` for one state: the force flags answer without a
    /// shape; otherwise the cached collision shape, or — for the dynamic
    /// families the cache leaves out (bamboo, pointed dripstone, shulker
    /// boxes, …) — that behaviour's shape in the empty getter at the
    /// origin, exactly as Java evaluates it. A state with neither is a
    /// missing collision implementation, never silently non-solid.
    fn calculate_solid_for_state(
        self,
        state: &BlockState,
        cached_shape: Option<&VoxelShape>,
    ) -> io::Result<bool> {
        if self.force_solid_on || self.force_solid_off {
            return Ok(self.force_solid_on);
        }
        if let Some(shape) = cached_shape {
            return Ok(self.calculate_solid(shape));
        }
        let dynamic = DynamicSupport::from_state(state)?.ok_or_else(|| {
            invalid(format!(
                "missing block collision shape for {} solidity",
                state.name
            ))
        })?;
        let shape = dynamic
            .shape(&mut EmptyBlockGetter, [0, 0, 0])
            .map_err(|error| match error {
                DynamicSupportError::World(never) => match never {},
                DynamicSupportError::Shape(error) => invalid(error.to_string()),
            })?;
        Ok(self.calculate_solid(&shape))
    }

    /// `liquid()` for one state (`!fluidState.isEmpty()`), not a
    /// definition flag: a waterloggable block holds water exactly in
    /// its waterlogged states, whatever the definition bit says (dry
    /// slab false, wet slab true), while blocks with no such property
    /// (water, lava, kelp, bubble column) keep the definition bit.
    /// Bedrock spells the flag `waterlogged_bit` (`1`/`0`, also
    /// `true`/`false`); an explicit Java `waterlogged` wins over it,
    /// and an undecodable value of either is a data error, never
    /// silently the definition bit — the same reading `fluid.rs`
    /// gives the flag. Reading only `waterlogged` made every
    /// Bedrock-spelled wet state non-liquid for the cane survival
    /// rule and the liquid block predicate.
    fn calculate_liquid(self, state: &BlockState) -> io::Result<bool> {
        match state.properties.get("waterlogged").map(String::as_str) {
            Some("true" | "1") => Ok(true),
            Some("false" | "0") => Ok(false),
            Some(_) => Err(invalid("invalid waterlogged block property")),
            None => match state.properties.get("waterlogged_bit").map(|v| v.trim()) {
                None => Ok(self.liquid),
                Some("1") => Ok(true),
                Some("0") => Ok(false),
                Some(value) if value.eq_ignore_ascii_case("true") => Ok(true),
                Some(value) if value.eq_ignore_ascii_case("false") => Ok(false),
                Some(_) => Err(invalid("invalid waterlogged_bit block property")),
            },
        }
    }
}

/// Empty-getter occlusion facts for the dynamic families that export
/// no occlusion shape but whose `getOcclusionShape` there is known:
/// `(full-face mask, occlusion shape is the full cube)`. A closed
/// shulker box (no block entity in the empty getter) and powder snow
/// occlude as the full cube — borrowing powder snow's empty collision
/// shape, or publishing mask 0, made both non-face-full for
/// underwater-magma and the pillar full-cube test. Scaffolding's
/// plate is full only on the side it sits: stable (`distance`/
/// `stability` 0) on top, unstable underneath. The remaining dynamic
/// families need no derivation: bamboo and pointed dripstone are
/// narrower than a face in the empty getter and a moving piston has
/// no entity shape there, so their mask is already 0.
fn derived_empty_getter_occlusion(state: &BlockState) -> io::Result<Option<(u8, bool)>> {
    // The empty namespace is the Bedrock spelling of `minecraft:`
    // (`:powder_snow`), the same reading `bare_name` gives the dynamic
    // support/collision owners and `bedrock_canonical_name` gives the
    // registry: refusing it here left a can-occlude powder snow with
    // no occlusion shape (failing the whole table load) and published
    // mask 0 for scaffolding/shulker boxes, while solidity through
    // `DynamicSupport` read the same states fine. A foreign namespace
    // is still a different block.
    let Some(name) = crate::block_collision::bare_name(&state.name) else {
        return Ok(None);
    };
    Ok(Some(match name {
        "powder_snow" => (0b11_1111, true),
        // Exact registered names only, the same list `DynamicSupport`
        // selects shulker boxes by (the undyed/silver Bedrock spellings
        // included): a suffix test also claimed any
        // `minecraft:<anything>_shulker_box`, publishing the full-cube
        // mask — and bypassing the missing-occlusion-shape error for a
        // can-occlude definition — for a block that is not a shulker box.
        name if matches!(
            name,
            "shulker_box"
                | "undyed_shulker_box"
                | "white_shulker_box"
                | "orange_shulker_box"
                | "magenta_shulker_box"
                | "light_blue_shulker_box"
                | "yellow_shulker_box"
                | "lime_shulker_box"
                | "pink_shulker_box"
                | "gray_shulker_box"
                | "light_gray_shulker_box"
                | "silver_shulker_box"
                | "cyan_shulker_box"
                | "purple_shulker_box"
                | "blue_shulker_box"
                | "brown_shulker_box"
                | "green_shulker_box"
                | "red_shulker_box"
                | "black_shulker_box"
        ) => (0b11_1111, true),
        "scaffolding" => {
            // Java `distance`, Bedrock `stability`: the same reading
            // `DynamicSupport` and `ScaffoldingCollision::from_state`
            // give the descriptor, so occlusion cannot disagree with
            // support/collision on it. A readable Java distance wins
            // even when out of range — that is invalid data, not an
            // unreadable spelling the Bedrock fallback may mask into
            // (possibly stable) scaffolding. Only an absent/unreadable
            // Java spelling falls back to `stability`, and both read
            // through `java_integer` (so a BMP-digit spelling the
            // other owners accept is not refused here).
            let parsed = |property: &str| {
                state
                    .properties
                    .get(property)
                    .and_then(|value| java_integer(value))
            };
            let distance = match parsed("distance").or_else(|| parsed("stability")) {
                Some(distance) if (0..=7).contains(&distance) => distance,
                _ => return Err(invalid("invalid scaffolding distance")),
            };
            let direction = if distance == 0 {
                Direction::Up
            } else {
                Direction::Down
            };
            (1 << direction as u8, false)
        }
        _ => return Ok(None),
    }))
}

/// The loader's two shape-only occlusion facts for one distinct
/// exported shape: `(full-face mask, shape covers the unit cube)`.
/// The cover join runs only when the mask is full on every side: a
/// shape covering the unit cube is face-full everywhere (each face
/// slice just inside the boundary covers the unit square), so any
/// missing face already proves it does not cover the cube and the
/// join — merger construction plus a merged-grid scan, per distinct
/// partial shape (slabs, stairs, fences, …) — was redundant work
/// whose answer was known. A full mask still needs the join: a
/// hollow shell is face-full everywhere yet covers nothing inside.
fn occlusion_shape_facts(
    properties: BlockDefinitionProperties,
    shape: &VoxelShape,
) -> io::Result<(u8, bool)> {
    let mask = properties
        .calculate_full_occlusion_faces(shape)
        .map_err(|e| invalid(e.to_string()))?;
    let covers_block = if mask == 0b11_1111 {
        BlockDefinitionProperties::occlusion_covers_block(shape)
            .map_err(|e| invalid(e.to_string()))?
    } else {
        false
    };
    Ok((mask, covers_block))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockProperty {
    Solid,
    Replaceable,
    Liquid,
    SolidRender,
}
impl BlockProperty {
    fn mask(self) -> u8 {
        match self {
            Self::Solid => 1,
            Self::Replaceable => 2,
            Self::Liquid => 4,
            Self::SolidRender => 8,
        }
    }
}
/// An immutable property selection, shared by decoded block predicates.
#[derive(Clone, Debug)]
pub struct BoundBlockProperty {
    states: Arc<[u8]>,
    mask: u8,
}
impl BoundBlockProperty {
    pub fn contains(&self, id: BlockStateId) -> bool {
        self.states
            .get(id.0 as usize)
            .is_some_and(|flags| flags & self.mask != 0)
    }
}
/// The per-state flag of the block definition's `canOcclude`, past the
/// [`BlockProperty`] bits.
const CAN_OCCLUDE: u8 = 16;

/// Immutable `Block.isFaceFull(getOcclusionShape(..), direction)` results
/// per state, independent of support/collision and of `canOcclude` (the
/// gated light/render face cache is `block_render`'s, not this table's).
#[derive(Clone, Debug)]
pub struct BoundOcclusionFaces {
    pub(crate) states: Arc<[u8]>,
}
impl BoundOcclusionFaces {
    pub fn is_full(&self, state: BlockStateId, direction: Direction) -> io::Result<bool> {
        self.states
            .get(state.0 as usize)
            .map(|mask| mask & (1 << direction as u8) != 0)
            .ok_or_else(|| invalid("unknown occlusion state ID"))
    }
}

pub struct BlockPropertiesRegistry<'r> {
    pub(crate) registry: &'r BlockRegistry,
    pub(crate) definitions: BTreeMap<String, BlockDefinitionProperties>,
    pub(crate) states: Arc<[u8]>,
    pub(crate) occlusion_faces: BoundOcclusionFaces,
}
impl<'r> BlockPropertiesRegistry<'r> {
    pub fn from_nbt(tag: &Tag, collisions: &CachedCollisionRegistry<'r>) -> io::Result<Self> {
        Self::from_table(
            BlockTable::check(tag, collisions.registry(), "block property")?,
            collisions,
        )
    }
    pub fn from_table(
        table: BlockTable<'_, '_>,
        collisions: &CachedCollisionRegistry<'r>,
    ) -> io::Result<Self> {
        let registry = collisions.registry();
        if !std::ptr::eq(table.registry(), registry) {
            return Err(invalid(
                "block properties and collisions use other registries",
            ));
        }
        let tag = table.tag();
        if tag.get("DataVersion") != Some(&Tag::Int(DATA_VERSION)) {
            return Err(invalid("block properties DataVersion mismatch"));
        }
        // The table schema is fixed, as in the collision table: an
        // unknown root field (say a newer exporter's per-state
        // replaceable/liquid overrides) must not be silently dropped
        // while the definition flags are published as the whole
        // property set.
        const TABLE_KEYS: [&str; 4] = ["DataVersion", "states", "blocks", "occlusion"];
        let Tag::Compound(fields) = tag else {
            return Err(invalid("block properties table is not a compound"));
        };
        if fields.keys().any(|key| {
            key.to_string()
                .map_or(true, |key| !TABLE_KEYS.contains(&key.as_str()))
        }) {
            return Err(invalid("unknown block properties table field"));
        }
        let Some(Tag::Compound(blocks)) = tag.get("blocks") else {
            return Err(invalid("missing block definition properties"));
        };
        let mut definitions = BTreeMap::new();
        for (name, flags) in blocks {
            let name = name.to_string().map_err(|e| invalid(e.to_string()))?;
            let Tag::Byte(flags @ 0..=31) = flags else {
                return Err(invalid("invalid block definition flags"));
            };
            // `default_state` resolves a bare Bedrock spelling (`stone`)
            // to the registered id, so store the definition under that
            // canonical name: keying it by the raw spelling left the
            // per-state lookup below (by `state.name`) missing it, and a
            // second spelling of the same block silently overwrote the
            // first instead of being refused as a duplicate.
            let Some(default) = registry.default_state(&name) else {
                return Err(invalid("unknown block definition properties"));
            };
            let name = registry
                .state(default)
                .ok_or_else(|| invalid("unknown block definition properties"))?
                .name
                .clone();
            // One BTree walk decides duplicate-vs-insert; the
            // contains-then-insert pair walked it twice per block.
            match definitions.entry(name) {
                BTreeEntry::Occupied(_) => {
                    return Err(invalid("duplicate block definition properties"));
                }
                BTreeEntry::Vacant(entry) => {
                    entry.insert(BlockDefinitionProperties {
                        force_solid_on: flags & 1 != 0,
                        force_solid_off: flags & 2 != 0,
                        replaceable: flags & 4 != 0,
                        liquid: flags & 8 != 0,
                        can_occlude: flags & 16 != 0,
                    });
                }
            }
        }
        let occlusion = CachedCollisionRegistry::from_table(
            table.nested("occlusion", "block occlusion shapes")?,
        )?;
        let mut result = Vec::with_capacity(registry.len());
        let mut faces = Vec::with_capacity(registry.len());
        let mut face_cache = HashMap::new();
        // Consecutive states of one block share its definition, so
        // reuse the previous lookup instead of walking the BTree (a
        // string comparison per level) for every state. A name change
        // falls back to the ordinary lookup — and its missing-
        // definition error — so an interleaved registry reads exactly
        // the definition each state names, never a stale neighbour's.
        let mut last_definition: Option<(&str, BlockDefinitionProperties)> = None;
        // Likewise consecutive states usually share one occlusion
        // shape, so keep its facts beside the hash cache: a pointer
        // comparison answers the common repeat instead of hashing
        // the pointer for every state. The facts are shape-only
        // (`can_occlude` stays per state below), and a shapeless
        // state in between does not stale them — the pointer still
        // names the same live shape in the occlusion registry.
        let mut last_face_facts: Option<(*const VoxelShape, (u8, bool))> = None;
        for id in 0..registry.len() {
            let id = BlockStateId(id as u32);
            let state: &'r BlockState = registry.state(id).unwrap();
            let properties = match last_definition {
                Some((name, properties)) if name == state.name.as_str() => properties,
                _ => {
                    let properties = *definitions
                        .get(&state.name)
                        .ok_or_else(|| invalid("missing block definition properties"))?;
                    last_definition = Some((state.name.as_str(), properties));
                    properties
                }
            };
            // Face-fullness reads the exported occlusion shape whenever
            // one exists, can-occlude or not (glass is face-full);
            // `calculateSolidRender` alone short-circuits on can-occlude.
            // A state without an exported shape derives its known
            // empty-getter occlusion (closed shulker box, powder snow,
            // scaffolding plate) instead of publishing mask 0 or
            // borrowing its collision shape, which is a different Java
            // shape (powder snow collides empty, occludes full). Any
            // other can-occlude state without a shape is a bundle
            // error, as before; the rest keep mask 0.
            let shape = occlusion.cached_shape(id)?;
            let (mask, solid_render) = match shape {
                Some(shape) => {
                    // Cache the two shape-only facts (face mask and
                    // covers-the-full-cube) per distinct shape; the
                    // mask was already cached but solid-render's
                    // cover join ran again for every state sharing
                    // the shape. `can_occlude` is applied per state
                    // below, never baked into the cached value, and
                    // `occlusion_shape_facts` skips that join entirely
                    // for a shape whose mask is not full everywhere.
                    let key = std::ptr::from_ref(shape);
                    let (mask, covers_block) = match last_face_facts {
                        Some((last_key, facts)) if last_key == key => facts,
                        _ => {
                            // Entry API: one hash decides hit-vs-insert
                            // where get-then-insert hashed twice on a
                            // miss. A computation error inserts nothing
                            // and still aborts the load, as before.
                            let facts = match face_cache.entry(key) {
                                HashEntry::Occupied(entry) => *entry.get(),
                                HashEntry::Vacant(entry) => {
                                    *entry.insert(occlusion_shape_facts(properties, shape)?)
                                }
                            };
                            last_face_facts = Some((key, facts));
                            facts
                        }
                    };
                    (mask, properties.can_occlude && covers_block)
                }
                None => match derived_empty_getter_occlusion(state)? {
                    Some((mask, full_cube)) => (mask, properties.can_occlude && full_cube),
                    None if properties.can_occlude => {
                        return Err(invalid("missing block occlusion shape"));
                    }
                    None => (0, false),
                },
            };
            faces.push(mask);
            let bit = |property: BlockProperty, value: bool| {
                if value { property.mask() } else { 0 }
            };
            let liquid = properties.calculate_liquid(state)?;
            result.push(
                bit(
                    BlockProperty::Solid,
                    properties.calculate_solid_for_state(state, collisions.cached_shape(id)?)?,
                ) | bit(BlockProperty::Replaceable, properties.replaceable)
                    | bit(BlockProperty::Liquid, liquid)
                    | bit(BlockProperty::SolidRender, solid_render)
                    | if properties.can_occlude {
                        CAN_OCCLUDE
                    } else {
                        0
                    },
            );
        }
        Ok(Self {
            registry,
            definitions,
            states: result.into(),
            occlusion_faces: BoundOcclusionFaces {
                states: faces.into(),
            },
        })
    }
    /// Derive the property table from the prepared behaviour facts when
    /// the bundle carries no exported `blocks/` tables. Per-state bits are
    /// the exported vanilla answers (solid / replaceable / liquid /
    /// solid-render / can-occlude); definition flags come from each
    /// block's default state. Occlusion face-fullness uses the cached
    /// collision shape's full faces (the prepared resources export no
    /// separate occlusion shape), with the known empty-getter masks for
    /// the dynamic families. This is the java-engine route when only the
    /// prepared resources are installed; an exported table, when present,
    /// still wins in the loader.
    pub fn from_behaviours(
        registry: &'r BlockRegistry,
        behaviours: &crate::level::Behaviours,
    ) -> io::Result<Self> {
        use crate::level::data::state_flags as flags;
        if behaviours.table.state_count() != registry.len() {
            return Err(invalid(
                "block behaviours and registry state counts differ",
            ));
        }
        let mut definitions = BTreeMap::new();
        for id in 0..registry.len() {
            let state = registry.state(BlockStateId(id as u32)).unwrap();
            if definitions.contains_key(&state.name) {
                continue;
            }
            let default = registry
                .default_state(&state.name)
                .ok_or_else(|| invalid("missing block default state"))?;
            let f = behaviours.facts(default).flags;
            definitions.insert(
                state.name.clone(),
                BlockDefinitionProperties {
                    force_solid_on: false,
                    force_solid_off: false,
                    replaceable: f & flags::REPLACEABLE != 0,
                    liquid: f & flags::LIQUID != 0,
                    can_occlude: f & flags::CAN_OCCLUDE != 0,
                },
            );
        }
        let mut states = Vec::with_capacity(registry.len());
        let mut faces = Vec::with_capacity(registry.len());
        for id in 0..registry.len() {
            let id = BlockStateId(id as u32);
            let f = behaviours.facts(id).flags;
            let bit = |mask: u8, flag: u32| if f & flag != 0 { mask } else { 0 };
            states.push(
                bit(BlockProperty::Solid.mask(), flags::SOLID)
                    | bit(BlockProperty::Replaceable.mask(), flags::REPLACEABLE)
                    | bit(BlockProperty::Liquid.mask(), flags::LIQUID)
                    | bit(BlockProperty::SolidRender.mask(), flags::SOLID_RENDER)
                    | bit(CAN_OCCLUDE, flags::CAN_OCCLUDE),
            );
            let state = registry.state(id).unwrap();
            let mask = match derived_empty_getter_occlusion(state)? {
                Some((mask, _)) if behaviours.collision_shape(id).is_none() => mask,
                _ => behaviours.shape_info(id).full_faces,
            };
            faces.push(mask);
        }
        Ok(Self {
            registry,
            definitions,
            states: states.into(),
            occlusion_faces: BoundOcclusionFaces {
                states: faces.into(),
            },
        })
    }
    pub fn bind_occlusion_faces(&self) -> BoundOcclusionFaces {
        self.occlusion_faces.clone()
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    pub fn definition(&self, name: &str) -> Option<BlockDefinitionProperties> {
        if let Some(definition) = self.definitions.get(name) {
            return Some(*definition);
        }
        // The same bare-Bedrock resolution the loader canonicalizes by,
        // so `stone` and `minecraft:stone` read the one definition. An
        // exact registered name (a mod block literally named `stone`)
        // already answered above and is never shadowed.
        let canonical = &self.registry.state(self.registry.default_state(name)?)?.name;
        self.definitions.get(canonical).copied()
    }
    pub(crate) fn property(&self, id: BlockStateId, property: BlockProperty) -> io::Result<bool> {
        self.states
            .get(id.0 as usize)
            .map(|flags| flags & property.mask() != 0)
            .ok_or_else(|| invalid("block property state outside registry"))
    }
    pub fn bind(&self, property: BlockProperty) -> BoundBlockProperty {
        BoundBlockProperty {
            states: Arc::clone(&self.states),
            mask: property.mask(),
        }
    }
    /// The states whose block definition can occlude (BlockState.canOcclude).
    pub fn bind_can_occlude(&self) -> BoundBlockProperty {
        BoundBlockProperty {
            states: Arc::clone(&self.states),
            mask: CAN_OCCLUDE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_state_properties::BlockProperties;

    fn definition(force_solid_on: bool, force_solid_off: bool) -> BlockDefinitionProperties {
        BlockDefinitionProperties {
            force_solid_on,
            force_solid_off,
            replaceable: false,
            liquid: false,
            can_occlude: false,
        }
    }
    fn state(name: &str, properties: &[(&str, &str)]) -> BlockState {
        let mut map = BlockProperties::new();
        for (key, value) in properties {
            map.insert((*key).to_owned(), (*value).to_owned());
        }
        BlockState {
            name: name.to_owned(),
            properties: map,
        }
    }

    #[test]
    fn uncached_dynamic_solidity_uses_the_empty_getter_shape() {
        // Pointed dripstone has no cached collision shape (its shape is
        // offset by position): the full-height base is legacy-solid, the
        // 11/16 tip is not. Treating a missing cache as non-solid got the
        // base wrong.
        let plain = definition(false, false);
        let base = state(
            "minecraft:pointed_dripstone",
            &[("vertical_direction", "up"), ("thickness", "base")],
        );
        let tip = state(
            "minecraft:pointed_dripstone",
            &[("vertical_direction", "up"), ("thickness", "tip")],
        );
        assert!(plain.calculate_solid_for_state(&base, None).unwrap());
        assert!(!plain.calculate_solid_for_state(&tip, None).unwrap());
        // A shulker box in the empty getter is closed: the full cube.
        let shulker = state("minecraft:shulker_box", &[("facing", "up")]);
        assert!(plain.calculate_solid_for_state(&shulker, None).unwrap());
    }

    #[test]
    fn force_flags_answer_without_a_shape_and_unknown_dynamic_errors() {
        let unknown = state("example:dynamic_block", &[]);
        assert!(
            definition(true, true)
                .calculate_solid_for_state(&unknown, None)
                .unwrap()
        );
        assert!(
            !definition(false, true)
                .calculate_solid_for_state(&unknown, None)
                .unwrap()
        );
        assert!(
            definition(false, false)
                .calculate_solid_for_state(&unknown, None)
                .is_err()
        );
        // The cached shape still decides ordinary states.
        assert!(
            definition(false, false)
                .calculate_solid_for_state(&unknown, Some(&VoxelShape::block()))
                .unwrap()
        );
        assert!(
            !definition(false, false)
                .calculate_solid_for_state(&unknown, Some(&VoxelShape::empty()))
                .unwrap()
        );
    }

    #[test]
    fn face_full_ignores_can_occlude_but_solid_render_needs_it() {
        let mut occluding = definition(false, false);
        occluding.can_occlude = true;
        assert_eq!(
            occluding
                .calculate_full_occlusion_faces(&VoxelShape::block())
                .unwrap(),
            0b11_1111
        );
        assert!(
            occluding
                .calculate_solid_render(&VoxelShape::block())
                .unwrap()
        );
        assert!(
            !occluding
                .calculate_solid_render(&VoxelShape::empty())
                .unwrap()
        );
        // Glass: no-occlusion definition, full occlusion shape. Java's
        // isFaceFull answers true on every side; solidRender stays false.
        let plain = definition(false, false);
        assert_eq!(
            plain
                .calculate_full_occlusion_faces(&VoxelShape::block())
                .unwrap(),
            0b11_1111
        );
        assert_eq!(
            plain
                .calculate_full_occlusion_faces(&VoxelShape::empty())
                .unwrap(),
            0
        );
        assert!(
            !plain
                .calculate_solid_render(&VoxelShape::block())
                .unwrap()
        );
        // A face extending past the unit square still covers it:
        // Java's ONLY_FIRST test is full where XOR equality was not.
        let oversized = VoxelShape::from_box(velors_core::geometry::Aabb::new(
            velors_core::geometry::Vec3::new(-0.5, 0.0, -0.5),
            velors_core::geometry::Vec3::new(1.5, 1.0, 1.5),
        ))
        .unwrap();
        assert_eq!(
            plain.calculate_full_occlusion_faces(&oversized).unwrap(),
            0b11_1111
        );
        // Likewise `Shapes.blockOccludes` is a cover test
        // (ONLY_SECOND), not cube equality: the oversized shape
        // solid-renders for a can-occlude definition, and still not
        // for a no-occlusion one.
        assert!(occluding.calculate_solid_render(&oversized).unwrap());
        assert!(!plain.calculate_solid_render(&oversized).unwrap());
    }

    #[test]
    fn full_occlusion_faces_do_not_retain_faces_on_the_shape() {
        // The loader keeps only the mask, so deriving it must not
        // cache the six faces on the occlusion shape. An oversized
        // box is a complex shape with a lazy face cache: if the
        // derivation populated it, later transient reads would return
        // that one cached face (same identity twice); uncached, each
        // transient read builds its own.
        let oversized = VoxelShape::from_box(velors_core::geometry::Aabb::new(
            velors_core::geometry::Vec3::new(-0.5, -0.5, -0.5),
            velors_core::geometry::Vec3::new(1.5, 1.5, 1.5),
        ))
        .unwrap();
        assert_eq!(
            definition(false, false)
                .calculate_full_occlusion_faces(&oversized)
                .unwrap(),
            0b11_1111
        );
        let first = oversized.face_shape_transient(Direction::Down).unwrap();
        let second = oversized.face_shape_transient(Direction::Down).unwrap();
        assert!(!first.same_identity(&second));
        assert_eq!(first.boxes(), second.boxes());
    }

    #[test]
    fn identity_occlusion_shapes_keep_the_join_answers() {
        // The canonical empty/block occlusion shapes (and a face that
        // `calculate_face` returns as one of those singletons) answer
        // without a join; fresh-identity copies of the same shapes
        // miss the shortcut and must still get the join's answer, so
        // the fast path can never publish a different mask or
        // solid-render than the general path.
        let mut occluding = definition(false, false);
        occluding.can_occlude = true;
        for shape in [VoxelShape::block(), VoxelShape::block().fresh_identity()] {
            assert_eq!(
                occluding.calculate_full_occlusion_faces(&shape).unwrap(),
                0b11_1111
            );
            assert!(occluding.calculate_solid_render(&shape).unwrap());
        }
        for shape in [VoxelShape::empty(), VoxelShape::empty().fresh_identity()] {
            assert_eq!(
                occluding.calculate_full_occlusion_faces(&shape).unwrap(),
                0
            );
            assert!(!occluding.calculate_solid_render(&shape).unwrap());
        }
        // A half-width box exercises all three face paths in one
        // shape: its west face is the unit square (block singleton),
        // its east face is absent (empty singleton, the box never
        // reaches that side), and the remaining faces are partial
        // and still go through the join. Only west is face-full, and
        // the box does not cover the cube for solid-render.
        let half = VoxelShape::from_box(velors_core::geometry::Aabb::new(
            velors_core::geometry::Vec3::new(0.0, 0.0, 0.0),
            velors_core::geometry::Vec3::new(0.5, 1.0, 1.0),
        ))
        .unwrap();
        assert_eq!(
            occluding.calculate_full_occlusion_faces(&half).unwrap(),
            1 << Direction::West as u8
        );
        assert!(!occluding.calculate_solid_render(&half).unwrap());
    }

    #[test]
    fn occlusion_shape_facts_cover_answer_matches_the_join() {
        // The loader skips the cover join when the face mask is not
        // full everywhere (a covering shape is face-full on every
        // side, so a missing face proves non-covering). The published
        // pair must still equal mask + join for every shape class:
        // partial, oversized covering, fresh-identity empty/block,
        // and a hollow shell — full mask, yet not covering, so the
        // join still decides there and must answer false.
        let plain = definition(false, false);
        let half = VoxelShape::from_box(velors_core::geometry::Aabb::new(
            velors_core::geometry::Vec3::new(0.0, 0.0, 0.0),
            velors_core::geometry::Vec3::new(0.5, 1.0, 1.0),
        ))
        .unwrap();
        assert_eq!(
            occlusion_shape_facts(plain, &half).unwrap(),
            (1 << Direction::West as u8, false)
        );
        let oversized = VoxelShape::from_box(velors_core::geometry::Aabb::new(
            velors_core::geometry::Vec3::new(-0.5, -0.5, -0.5),
            velors_core::geometry::Vec3::new(1.5, 1.5, 1.5),
        ))
        .unwrap();
        assert_eq!(
            occlusion_shape_facts(plain, &oversized).unwrap(),
            (0b11_1111, true)
        );
        assert_eq!(
            occlusion_shape_facts(plain, &VoxelShape::empty().fresh_identity()).unwrap(),
            (0, false)
        );
        assert_eq!(
            occlusion_shape_facts(plain, &VoxelShape::block().fresh_identity()).unwrap(),
            (0b11_1111, true)
        );
        let mut shell_occupied = vec![true; 27];
        shell_occupied[13] = false;
        let shell = VoxelShape::from_cube([3, 3, 3], &shell_occupied).unwrap();
        assert_eq!(
            occlusion_shape_facts(plain, &shell).unwrap(),
            (0b11_1111, false)
        );
    }

    #[test]
    fn unexported_dynamic_occlusion_derives_the_empty_getter_mask() {
        // No state exports an occlusion (or collision) shape here.
        // Closed shulker box and powder snow are face-full everywhere
        // (powder snow solid-renders too when it can occlude; the
        // shulker definition cannot, so it does not), scaffolding is
        // full only on its plate side, and bamboo stays mask 0.
        let states = [
            state("minecraft:shulker_box", &[("facing", "up")]),
            state("minecraft:powder_snow", &[]),
            state(
                "minecraft:scaffolding",
                &[("distance", "0"), ("waterlogged", "false")],
            ),
            state(
                "minecraft:scaffolding",
                &[("distance", "3"), ("waterlogged", "false")],
            ),
            state("minecraft:bamboo", &[("leaves", "large")]),
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(states.iter().map(BlockState::to_nbt).collect()),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:shulker_box", Tag::Int(0)),
                    ("minecraft:powder_snow", Tag::Int(1)),
                    ("minecraft:scaffolding", Tag::Int(2)),
                    ("minecraft:bamboo", Tag::Int(4)),
                ]),
            ),
        ]))
        .unwrap();
        let shapes = Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(states.iter().map(BlockState::to_nbt).collect()),
            ),
            ("shapes", Tag::List(Vec::new())),
            ("cached_shapes", Tag::IntArray(vec![-1; states.len()])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&shapes, &registry).unwrap();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("states", shapes.get("states").unwrap().clone()),
                (
                    "blocks",
                    Tag::compound([
                        // Force-solid, no occlusion (the shulker definition).
                        ("minecraft:shulker_box", Tag::Byte(1)),
                        // Can-occlude, no force flags (powder snow).
                        ("minecraft:powder_snow", Tag::Byte(16)),
                        ("minecraft:scaffolding", Tag::Byte(0)),
                        ("minecraft:bamboo", Tag::Byte(1)),
                    ]),
                ),
                ("occlusion", shapes.clone()),
            ]),
            &collisions,
        )
        .unwrap();
        let faces = properties.bind_occlusion_faces();
        for id in [0, 1] {
            for direction in Direction::ALL {
                assert!(
                    faces.is_full(BlockStateId(id), direction).unwrap(),
                    "state {id} direction {direction:?}"
                );
            }
        }
        assert!(
            !properties
                .property(BlockStateId(0), BlockProperty::SolidRender)
                .unwrap()
        );
        assert!(
            properties
                .property(BlockStateId(1), BlockProperty::SolidRender)
                .unwrap()
        );
        // Stable scaffolding: top plate only. Unstable: bottom only.
        for (id, full) in [(2, Direction::Up), (3, Direction::Down)] {
            for direction in Direction::ALL {
                assert_eq!(
                    faces.is_full(BlockStateId(id), direction).unwrap(),
                    direction == full,
                    "state {id} direction {direction:?}"
                );
            }
        }
        for direction in Direction::ALL {
            assert!(!faces.is_full(BlockStateId(4), direction).unwrap());
        }
    }

    #[test]
    fn scaffolding_occlusion_distance_matches_support_and_collision_reading() {
        let scaffold = |properties: &[(&str, &str)]| {
            derived_empty_getter_occlusion(&state("minecraft:scaffolding", properties))
        };
        let up = Some((1 << Direction::Up as u8, false));
        let down = Some((1 << Direction::Down as u8, false));
        // A readable but out-of-range Java distance is invalid data:
        // the Bedrock fallback must not mask it into stable
        // scaffolding (mirrors `DynamicSupport` /
        // `ScaffoldingCollision::from_state`).
        assert!(scaffold(&[("distance", "8"), ("stability", "0")]).is_err());
        assert!(scaffold(&[("distance", "-1"), ("stability", "0")]).is_err());
        assert!(scaffold(&[("stability", "8")]).is_err());
        // Only an absent/unreadable Java spelling falls back, and a
        // readable one wins over a bogus Bedrock key.
        assert_eq!(
            scaffold(&[("distance", "bogus"), ("stability", "0")]).unwrap(),
            up
        );
        assert_eq!(
            scaffold(&[("distance", "0"), ("stability", "8")]).unwrap(),
            up
        );
        assert_eq!(scaffold(&[("stability", "3")]).unwrap(), down);
        // `java_integer` spellings the other owners accept (BMP
        // digits) read the same here instead of erroring.
        assert_eq!(scaffold(&[("distance", "０")]).unwrap(), up);
    }

    #[test]
    fn bare_bedrock_definition_name_canonicalizes_and_duplicates_are_refused() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![Tag::String("minecraft:stone".into())]),
            ),
            (
                "defaults",
                Tag::compound([("minecraft:stone", Tag::Int(0))]),
            ),
        ]))
        .unwrap();
        let empty_shape = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let shapes = Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![registry.state(BlockStateId(0)).unwrap().to_nbt()]),
            ),
            ("shapes", Tag::List(vec![empty_shape])),
            ("cached_shapes", Tag::IntArray(vec![0])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&shapes, &registry).unwrap();
        let properties_tag = |blocks: Vec<(&str, Tag)>| {
            Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("states", shapes.get("states").unwrap().clone()),
                ("blocks", Tag::compound(blocks)),
                ("occlusion", shapes.clone()),
            ])
        };
        // Force-solid under the bare spelling must reach the state,
        // whose registered name is `minecraft:stone`.
        let properties = BlockPropertiesRegistry::from_nbt(
            &properties_tag(vec![("stone", Tag::Byte(1))]),
            &collisions,
        )
        .unwrap();
        assert!(
            properties
                .property(BlockStateId(0), BlockProperty::Solid)
                .unwrap()
        );
        assert!(properties.definition("stone").unwrap().force_solid_on);
        assert!(
            properties
                .definition("minecraft:stone")
                .unwrap()
                .force_solid_on
        );
        assert!(properties.definition("example:stone").is_none());
        // Both spellings at once are one block defined twice.
        assert!(
            BlockPropertiesRegistry::from_nbt(
                &properties_tag(vec![
                    ("stone", Tag::Byte(1)),
                    ("minecraft:stone", Tag::Byte(0)),
                ]),
                &collisions,
            )
            .is_err()
        );
        // An unknown root field is refused, not silently dropped: a
        // newer exporter's per-state overrides must not vanish while
        // the definition flags publish as the whole property set.
        assert!(
            BlockPropertiesRegistry::from_nbt(
                &Tag::compound([
                    ("DataVersion", Tag::Int(DATA_VERSION)),
                    ("states", shapes.get("states").unwrap().clone()),
                    ("blocks", Tag::compound([("stone", Tag::Byte(1))])),
                    ("occlusion", shapes.clone()),
                    ("replaceable_overrides", Tag::List(Vec::new())),
                ]),
                &collisions,
            )
            .is_err()
        );
    }

    #[test]
    fn liquid_is_per_state_waterlogged_not_the_definition_bit() {
        let dry = state("minecraft:oak_slab", &[("waterlogged", "false")]);
        let wet = state("minecraft:oak_slab", &[("waterlogged", "true")]);
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![dry.to_nbt(), wet.to_nbt()]),
            ),
            (
                "defaults",
                Tag::compound([("minecraft:oak_slab", Tag::Int(0))]),
            ),
        ]))
        .unwrap();
        let empty_shape = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let shapes = Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![dry.to_nbt(), wet.to_nbt()]),
            ),
            ("shapes", Tag::List(vec![empty_shape])),
            ("cached_shapes", Tag::IntArray(vec![0, 0])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&shapes, &registry).unwrap();
        // Either definition-bit convention: off (only liquid blocks
        // carry it) or on (every waterloggable block carries it), the
        // per-state answer is the waterlogged property alone.
        for flags in [0, 8] {
            let properties = BlockPropertiesRegistry::from_nbt(
                &Tag::compound([
                    ("DataVersion", Tag::Int(DATA_VERSION)),
                    ("states", shapes.get("states").unwrap().clone()),
                    (
                        "blocks",
                        Tag::compound([("minecraft:oak_slab", Tag::Byte(flags))]),
                    ),
                    ("occlusion", shapes.clone()),
                ]),
                &collisions,
            )
            .unwrap();
            assert!(
                !properties
                    .property(BlockStateId(0), BlockProperty::Liquid)
                    .unwrap(),
                "dry slab, definition flags {flags}"
            );
            assert!(
                properties
                    .property(BlockStateId(1), BlockProperty::Liquid)
                    .unwrap(),
                "wet slab, definition flags {flags}"
            );
            assert!(!properties.bind(BlockProperty::Liquid).contains(BlockStateId(0)));
            assert!(properties.bind(BlockProperty::Liquid).contains(BlockStateId(1)));
        }
    }

    #[test]
    fn liquid_reads_bedrock_waterlogged_bit_and_rejects_invalid_values() {
        let slab = |properties: &[(&str, &str)]| state("minecraft:oak_slab", properties);
        for definition_liquid in [false, true] {
            let mut definition = definition(false, false);
            definition.liquid = definition_liquid;
            // The Bedrock spelling decides per state, overriding the
            // definition bit either way.
            assert!(definition
                .calculate_liquid(&slab(&[("waterlogged_bit", "1")]))
                .unwrap());
            assert!(!definition
                .calculate_liquid(&slab(&[("waterlogged_bit", "0")]))
                .unwrap());
            assert!(definition
                .calculate_liquid(&slab(&[("waterlogged_bit", "true")]))
                .unwrap());
            assert!(!definition
                .calculate_liquid(&slab(&[("waterlogged_bit", "FALSE")]))
                .unwrap());
            // An explicit Java `waterlogged` wins over the bit.
            assert!(!definition
                .calculate_liquid(&slab(&[
                    ("waterlogged", "false"),
                    ("waterlogged_bit", "1"),
                ]))
                .unwrap());
            assert!(definition
                .calculate_liquid(&slab(&[
                    ("waterlogged", "true"),
                    ("waterlogged_bit", "0"),
                ]))
                .unwrap());
            // No waterlogged property at all: the definition bit.
            assert_eq!(
                definition.calculate_liquid(&slab(&[])).unwrap(),
                definition_liquid
            );
            // Undecodable values are data errors, never silently dry
            // or silently the definition bit.
            assert!(definition
                .calculate_liquid(&slab(&[("waterlogged", "banana")]))
                .is_err());
            assert!(definition
                .calculate_liquid(&slab(&[("waterlogged_bit", "banana")]))
                .is_err());
        }
    }

    #[test]
    fn shared_occlusion_shape_keeps_can_occlude_per_definition() {
        // Stone and glass share the one exported cube occlusion shape
        // (same cached-shape index), so the loader's per-shape cache
        // serves both: face-full everywhere for both, but solid-render
        // only for the can-occlude definition. Baking solid-render
        // into the shape cache would publish whichever definition
        // was read first for both.
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::String("minecraft:stone".into()),
                    Tag::String("minecraft:glass".into()),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:stone", Tag::Int(0)),
                    ("minecraft:glass", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap();
        let block_shape = Tag::compound([
            ("x", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("y", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("z", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(1)),
            ("cube_axes", Tag::Byte(7)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let shapes = Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    registry.state(BlockStateId(0)).unwrap().to_nbt(),
                    registry.state(BlockStateId(1)).unwrap().to_nbt(),
                ]),
            ),
            ("shapes", Tag::List(vec![block_shape])),
            ("cached_shapes", Tag::IntArray(vec![0, 0])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&shapes, &registry).unwrap();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("states", shapes.get("states").unwrap().clone()),
                (
                    "blocks",
                    Tag::compound([
                        // Force-solid + can-occlude (stone).
                        ("minecraft:stone", Tag::Byte(17)),
                        // Force-solid, no occlusion (glass).
                        ("minecraft:glass", Tag::Byte(1)),
                    ]),
                ),
                ("occlusion", shapes.clone()),
            ]),
            &collisions,
        )
        .unwrap();
        let faces = properties.bind_occlusion_faces();
        for id in [0, 1] {
            for direction in Direction::ALL {
                assert!(
                    faces.is_full(BlockStateId(id), direction).unwrap(),
                    "state {id} direction {direction:?}"
                );
            }
        }
        assert!(
            properties
                .property(BlockStateId(0), BlockProperty::SolidRender)
                .unwrap()
        );
        assert!(
            !properties
                .property(BlockStateId(1), BlockProperty::SolidRender)
                .unwrap()
        );
        assert!(properties.bind_can_occlude().contains(BlockStateId(0)));
        assert!(!properties.bind_can_occlude().contains(BlockStateId(1)));
    }

    #[test]
    fn empty_namespace_dynamic_occlusion_derives_like_minecraft() {
        // Bedrock bundles may spell the namespace empty (`:powder_snow`);
        // every other owner (`bare_name`, the registry canonicalizer)
        // reads that as `minecraft:`. This derivation refused it, so a
        // can-occlude powder snow failed the table load as missing its
        // occlusion shape and scaffolding/shulker boxes published
        // mask 0, while solidity read the same states fine.
        assert_eq!(
            derived_empty_getter_occlusion(&state(":powder_snow", &[])).unwrap(),
            Some((0b11_1111, true))
        );
        assert_eq!(
            derived_empty_getter_occlusion(&state(":shulker_box", &[("facing", "up")])).unwrap(),
            Some((0b11_1111, true))
        );
        assert_eq!(
            derived_empty_getter_occlusion(&state(
                ":scaffolding",
                &[("distance", "0"), ("waterlogged", "false")],
            ))
            .unwrap(),
            Some((1 << Direction::Up as u8, false))
        );
        // A foreign namespace is still a different block.
        assert_eq!(
            derived_empty_getter_occlusion(&state("example:powder_snow", &[])).unwrap(),
            None
        );
    }

    #[test]
    fn derived_occlusion_claims_only_registered_shulker_names() {
        // Every registered shulker box (undyed and legacy silver
        // included) derives the closed-box full-cube occlusion, and
        // nothing else does: the old `_shulker_box` suffix test also
        // claimed `minecraft:fake_shulker_box` and friends, publishing
        // mask 0b11_1111 for a block `DynamicSupport` does not select
        // as a shulker box at all.
        for name in [
            "shulker_box",
            "undyed_shulker_box",
            "white_shulker_box",
            "orange_shulker_box",
            "magenta_shulker_box",
            "light_blue_shulker_box",
            "yellow_shulker_box",
            "lime_shulker_box",
            "pink_shulker_box",
            "gray_shulker_box",
            "light_gray_shulker_box",
            "silver_shulker_box",
            "cyan_shulker_box",
            "purple_shulker_box",
            "blue_shulker_box",
            "brown_shulker_box",
            "green_shulker_box",
            "red_shulker_box",
            "black_shulker_box",
        ] {
            assert_eq!(
                derived_empty_getter_occlusion(&state(
                    &format!("minecraft:{name}"),
                    &[("facing", "up")],
                ))
                .unwrap(),
                Some((0b11_1111, true)),
                "{name}"
            );
        }
        for name in [
            "minecraft:fake_shulker_box",
            "minecraft:_shulker_box",
            "minecraft:reddish_shulker_box",
            "minecraft:shulker_box_extra",
        ] {
            assert_eq!(
                derived_empty_getter_occlusion(&state(name, &[("facing", "up")])).unwrap(),
                None,
                "{name}"
            );
        }
    }

    #[test]
    fn interleaved_states_read_their_own_definition_not_a_cached_neighbour() {
        // The loader reuses the previous state's definition for a
        // consecutive same-name state. Interleaving two blocks (with
        // a consecutive repeat of the first) must still publish each
        // state's own flags: serving the cached neighbour after a
        // name change would flip solid/replaceable on the returns.
        let states = [
            state("minecraft:stone", &[]),
            state("minecraft:stone", &[("variant", "a")]),
            state("minecraft:glass", &[]),
            state("minecraft:stone", &[("variant", "b")]),
            state("minecraft:glass", &[("variant", "a")]),
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(states.iter().map(BlockState::to_nbt).collect()),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:stone", Tag::Int(0)),
                    ("minecraft:glass", Tag::Int(2)),
                ]),
            ),
        ]))
        .unwrap();
        let empty_shape = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let shapes = Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(states.iter().map(BlockState::to_nbt).collect()),
            ),
            ("shapes", Tag::List(vec![empty_shape])),
            ("cached_shapes", Tag::IntArray(vec![0; states.len()])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&shapes, &registry).unwrap();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("states", shapes.get("states").unwrap().clone()),
                (
                    "blocks",
                    Tag::compound([
                        // Force-solid only (stone).
                        ("minecraft:stone", Tag::Byte(1)),
                        // Replaceable only; the empty collision shape
                        // keeps it non-solid (glass).
                        ("minecraft:glass", Tag::Byte(4)),
                    ]),
                ),
                ("occlusion", shapes.clone()),
            ]),
            &collisions,
        )
        .unwrap();
        for (id, solid, replaceable) in [
            (0, true, false),
            (1, true, false),
            (2, false, true),
            (3, true, false),
            (4, false, true),
        ] {
            assert_eq!(
                properties
                    .property(BlockStateId(id), BlockProperty::Solid)
                    .unwrap(),
                solid,
                "state {id} solid"
            );
            assert_eq!(
                properties
                    .property(BlockStateId(id), BlockProperty::Replaceable)
                    .unwrap(),
                replaceable,
                "state {id} replaceable"
            );
        }
    }

    #[test]
    fn consecutive_and_returning_occlusion_shapes_keep_per_state_can_occlude() {
        // The loader answers a repeated occlusion shape from the
        // previous state's facts, and a shape returned to after a
        // different one from the hash cache. Both caches hold only
        // shape facts: stone/glass/stone sharing the cube shape
        // consecutively, then an empty shape, then glass on the cube
        // again must publish face-fullness from the shape each state
        // names and solid-render from its own `can_occlude` — never
        // the neighbour's, and never stale facts after the detour.
        let states = [
            state("minecraft:stone", &[]),
            state("minecraft:glass", &[]),
            state("minecraft:stone", &[("variant", "a")]),
            state("minecraft:air", &[]),
            state("minecraft:glass", &[("variant", "a")]),
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(states.iter().map(BlockState::to_nbt).collect()),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:stone", Tag::Int(0)),
                    ("minecraft:glass", Tag::Int(1)),
                    ("minecraft:air", Tag::Int(3)),
                ]),
            ),
        ]))
        .unwrap();
        let block_shape = Tag::compound([
            ("x", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("y", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("z", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(1)),
            ("cube_axes", Tag::Byte(7)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let empty_shape = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let shapes = Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(states.iter().map(BlockState::to_nbt).collect()),
            ),
            ("shapes", Tag::List(vec![block_shape, empty_shape])),
            ("cached_shapes", Tag::IntArray(vec![0, 0, 0, 1, 0])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&shapes, &registry).unwrap();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("states", shapes.get("states").unwrap().clone()),
                (
                    "blocks",
                    Tag::compound([
                        // Force-solid + can-occlude (stone).
                        ("minecraft:stone", Tag::Byte(17)),
                        // Force-solid, no occlusion (glass).
                        ("minecraft:glass", Tag::Byte(1)),
                        ("minecraft:air", Tag::Byte(0)),
                    ]),
                ),
                ("occlusion", shapes.clone()),
            ]),
            &collisions,
        )
        .unwrap();
        let faces = properties.bind_occlusion_faces();
        for (id, face_full, solid_render, can_occlude) in [
            (0, true, true, true),
            (1, true, false, false),
            (2, true, true, true),
            (3, false, false, false),
            (4, true, false, false),
        ] {
            for direction in Direction::ALL {
                assert_eq!(
                    faces.is_full(BlockStateId(id), direction).unwrap(),
                    face_full,
                    "state {id} direction {direction:?}"
                );
            }
            assert_eq!(
                properties
                    .property(BlockStateId(id), BlockProperty::SolidRender)
                    .unwrap(),
                solid_render,
                "state {id} solid-render"
            );
            assert_eq!(
                properties.bind_can_occlude().contains(BlockStateId(id)),
                can_occlude,
                "state {id} can-occlude"
            );
        }
    }
}

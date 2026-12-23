//! Bind the native cursor to actual registry behavior and chunk providers.
//!
//! Horizon copy: `RegistryCollisionWorld` is the one owner that turns a
//! resident chunk provider plus the registry's collision/suffocation
//! bindings into the `BlockCollisionWorld` the vanilla `BlockCollisions`
//! cursor walks. Bedrock harmonization is [`RegistryCollisionWorld::bedrock`]:
//! the live resident world binds only the collision registry (the bundle
//! carries no suffocation definitions or `causes_suffocation` tag), so
//! `is_suffocating` runs the plain-data Bedrock classification
//! ([`crate::suffocation::bedrock_is_suffocating`]) over the registry
//! state's name/properties and its real collision shape, and its chunk
//! map cannot change during a scan, so missing chunks stay missing.
//! Binding a [`SuffocationRegistry`] through
//! [`RegistryCollisionWorld::new`] replaces that answer when the data lands.
use crate::{
    block_collision::{BlockCollisionRegistry, CollisionQueryError, DynamicCollisionWorld},
    block_collision_scan::{BlockCollisionWorld, CollisionBlock},
    collision_context::CollisionContext,
    liquid_collision::LiquidCollisionWorld,
    powder_snow_collision::PowderSnowWorld,
    registry::BlockStateId,
    suffocation::{SuffocationRegistry, bedrock_is_suffocating},
};
use horizon_core::{
    geometry::{ShapeOp, VoxelShape},
    position::{BlockPos, ChunkPos},
};
use std::borrow::Cow;

/// A collision world's resident chunk access. State IDs must belong to the
/// binding's registry. Handles remain valid for the
/// duration of a scan. The chunk-local block-entity provider is deliberately
/// distinct from the global world used for contextual collision shapes.
pub trait CollisionChunks: DynamicCollisionWorld {
    type Chunk: Copy;
    type ChunkWorld: DynamicCollisionWorld<Error = Self::Error>;
    fn collision_chunk(&mut self, position: ChunkPos) -> Result<Option<Self::Chunk>, Self::Error>;
    fn block_state(
        &mut self,
        chunk: Self::Chunk,
        position: BlockPos,
    ) -> Result<BlockStateId, Self::Error>;
    /// Borrowing the provider must not perform a world query. Constant
    /// suffocation predicates do not read any block entity.
    fn chunk_world(&mut self, chunk: Self::Chunk) -> &mut Self::ChunkWorld;
}

pub struct RegistryCollisionWorld<'a, 'b, 'r, W> {
    collisions: &'a BlockCollisionRegistry<'r>,
    suffocation: Option<&'a SuffocationRegistry<'r>>,
    missing_chunks_stay_missing: bool,
    world: &'b mut W,
}
impl<'a, 'b, 'r, W> RegistryCollisionWorld<'a, 'b, 'r, W> {
    pub fn new(
        binding: &'a SuffocationRegistry<'r>,
        world: &'b mut W,
    ) -> std::io::Result<Self> {
        if !binding
            .collisions()
            .cached_shapes()
            .has_canonical_identities()
        {
            return Err(crate::compression::invalid(
                "collision scanning requires canonical shape identities",
            ));
        }
        Ok(Self {
            collisions: binding.collisions(),
            suffocation: Some(binding),
            missing_chunks_stay_missing: false,
            world,
        })
    }

    /// The Bedrock resident binding: collision registry only, over a chunk
    /// map that is stable for the scan. No canonical-identity requirement:
    /// the resident scan clones cached shapes and never compares their
    /// identity, and refusing older exports here would stop movement the
    /// previous scene binding already served. Suffocation is the Bedrock
    /// plain-data classification over the same registry; see the module doc.
    pub fn bedrock(collisions: &'a BlockCollisionRegistry<'r>, world: &'b mut W) -> Self {
        Self {
            collisions,
            suffocation: None,
            missing_chunks_stay_missing: true,
            world,
        }
    }
}
/// The name form [`bedrock_is_suffocating`] reads: the registry state's
/// classifier-read properties embedded in the name — a piston's
/// `extended=true/false` and a slab's `type=double/top/bottom`. The
/// registry keeps both in the property map under a bare name, so
/// passing the name through verbatim would drop them: an extended
/// piston base would read as unextended, and a double slab would lose
/// its Always answer (a top/bottom slab its Never) to whatever shape
/// fact the caller's table reports for the slab family. Bedrock states
/// are typed, so a byte property may reach the registry in its numeric
/// spelling (`1`/`0`, see `saved_property_values` in `registry`); that
/// spelling is normalized here. Only the slab values the classifier
/// reads are embedded — other blocks carry a `type` property with
/// unrelated values (a piston's `sticky`/`normal`). The property map
/// is authoritative over any bracketed suffix the stored name already
/// carries, so the suffix is rebuilt from the bare name instead of
/// appended after it — including when the map's `type` is a non-slab
/// value, which strips a stale slab `type` from the stored suffix
/// instead of letting it reach the classifier.
fn bedrock_suffocation_name<'a>(
    name: &'a str,
    extended: Option<&str>,
    type_value: Option<&str>,
) -> Cow<'a, str> {
    let slab_type = type_value.filter(|value| matches!(*value, "double" | "top" | "bottom"));
    if extended.is_none() && slab_type.is_none() {
        // A present but non-slab `type` still denies any slab state a
        // stored suffix claims: strip only the classifier-read slab
        // entries, keeping other embedded properties (a piston's
        // `extended`) intact. With no `type` in the map at all, the
        // stored name remains the fallback and is kept verbatim.
        if type_value.is_some() {
            if let Some((base, rest)) = name.split_once('[') {
                let props = rest.trim_end_matches(']');
                let is_slab_type = |prop: &str| {
                    matches!(prop.trim(), "type=double" | "type=top" | "type=bottom")
                };
                if props.split(',').any(is_slab_type) {
                    let kept: Vec<&str> = props
                        .split(',')
                        .map(str::trim)
                        .filter(|prop| !prop.is_empty() && !is_slab_type(prop))
                        .collect();
                    return if kept.is_empty() {
                        base.to_owned().into()
                    } else {
                        format!("{base}[{}]", kept.join(",")).into()
                    };
                }
            }
        }
        return name.into();
    }
    let mut props = Vec::with_capacity(2);
    if let Some(extended) = extended {
        let extended = match extended {
            "1" => "true",
            "0" => "false",
            other => other,
        };
        props.push(format!("extended={extended}"));
    }
    if let Some(slab_type) = slab_type {
        props.push(format!("type={slab_type}"));
    }
    let base = name.split('[').next().unwrap_or(name);
    format!("{base}[{}]", props.join(",")).into()
}

impl<W, E> BlockCollisionWorld for RegistryCollisionWorld<'_, '_, '_, W>
where
    W: CollisionChunks<Error = E> + LiquidCollisionWorld<Error = E> + PowderSnowWorld<Error = E>,
{
    type Error = CollisionQueryError<E>;
    type Chunk = W::Chunk;
    fn collision_chunk(&mut self, position: ChunkPos) -> Result<Option<Self::Chunk>, Self::Error> {
        self.world
            .collision_chunk(position)
            .map_err(CollisionQueryError::Context)
    }
    fn collision_block(
        &mut self,
        chunk: Self::Chunk,
        position: BlockPos,
    ) -> Result<CollisionBlock, Self::Error> {
        let state = self
            .world
            .block_state(chunk, position)
            .map_err(CollisionQueryError::Context)?;
        self.collisions
            .collision_block(state)
            .map_err(CollisionQueryError::Data)
    }
    fn is_suffocating(
        &mut self,
        chunk: Self::Chunk,
        block: CollisionBlock,
        position: BlockPos,
    ) -> Result<bool, Self::Error> {
        match self.suffocation {
            Some(binding) => binding.is_suffocating(
                self.world.chunk_world(chunk),
                block.state,
                [position.x, position.y, position.z],
            ),
            // No suffocation definitions bound (Bedrock resident world):
            // the plain-data classification over the registry state. The
            // `extended` and slab `type` properties ride embedded in the
            // name, the form the classifier reads for
            // `NotExtendedPiston` and double/top/bottom slabs; the shape
            // fact is the registry form's full-cube XOR test on the
            // state's real (possibly dynamic, e.g. shulker-lid) shape,
            // never shape identity, which older exports do not carry.
            None => {
                let state = self
                    .collisions
                    .registry()
                    .state(block.state)
                    .ok_or_else(|| {
                        CollisionQueryError::Data(crate::compression::invalid(
                            "suffocation state outside registry",
                        ))
                    })?;
                let name = bedrock_suffocation_name(
                    &state.name,
                    state.properties.get("extended").map(String::as_str),
                    state.properties.get("type").map(String::as_str),
                );
                // A scan-empty shape is partial by definition, the
                // same shortcut the cursor itself takes, so its answer
                // needs only the partial-shape classification.
                if block.empty_shape {
                    return Ok(bedrock_is_suffocating(&name, true));
                }
                // Always/Never definitions answer the same for either
                // shape fact, so they never pay (or fail on) the dynamic
                // shape query; only shape-dependent states resolve it.
                // Both answers are kept: the resolved shape fact picks
                // one instead of classifying the name a third time.
                let full_cube_answer = bedrock_is_suffocating(&name, false);
                let partial_answer = bedrock_is_suffocating(&name, true);
                if full_cube_answer == partial_answer {
                    return Ok(full_cube_answer);
                }
                let partial_shape = self
                    .collisions
                    .collision_shape(
                        self.world,
                        block.state,
                        [position.x, position.y, position.z],
                    )?
                    .join_is_not_empty(&VoxelShape::block(), ShapeOp::XOR)
                    .map_err(|error| {
                        CollisionQueryError::Data(crate::compression::invalid(
                            error.to_string(),
                        ))
                    })?;
                Ok(if partial_shape {
                    partial_answer
                } else {
                    full_cube_answer
                })
            }
        }
    }
    fn context_shape(
        &mut self,
        block: CollisionBlock,
        position: BlockPos,
        context: &CollisionContext<'_>,
    ) -> Result<VoxelShape, Self::Error> {
        self.collisions.collision_shape_with_context(
            self.world,
            block.state,
            position,
            context,
        )
    }
    fn missing_chunks_stay_missing(&self) -> bool {
        self.missing_chunks_stay_missing
    }
}

impl<W: crate::world_movement::EntityMovementWorld> crate::world_movement::EntityMovementWorld
    for RegistryCollisionWorld<'_, '_, '_, W>
{
    type Error = CollisionQueryError<W::Error>;
    fn entity_collisions(
        &mut self,
        entity: crate::entity_obstruction::EntityIdentity,
        bounds: horizon_core::geometry::Aabb,
    ) -> Result<Vec<VoxelShape>, Self::Error> {
        self.world
            .entity_collisions(entity, bounds)
            .map_err(CollisionQueryError::Context)
    }
    fn movement_border(
        &mut self,
        entity: crate::entity_obstruction::EntityIdentity,
        bounds: horizon_core::geometry::Aabb,
    ) -> Result<Option<VoxelShape>, Self::Error> {
        self.world
            .movement_border(entity, bounds)
            .map_err(CollisionQueryError::Context)
    }
}

impl<W: crate::fluid_occupancy::FluidOccupancyWorld> crate::fluid_occupancy::FluidOccupancyWorld
    for RegistryCollisionWorld<'_, '_, '_, W>
{
    type Error = CollisionQueryError<W::Error>;
    type Chunk = W::Chunk;
    fn minimum_section_y(&mut self) -> Result<i32, Self::Error> {
        self.world
            .minimum_section_y()
            .map_err(CollisionQueryError::Context)
    }
    fn maximum_section_y(&mut self) -> Result<i32, Self::Error> {
        self.world
            .maximum_section_y()
            .map_err(CollisionQueryError::Context)
    }
    fn chunk(&mut self, x: i32, z: i32) -> Result<Self::Chunk, Self::Error> {
        self.world.chunk(x, z).map_err(CollisionQueryError::Context)
    }
    fn section(
        &mut self,
        chunk: Self::Chunk,
        y: i32,
    ) -> Result<&crate::chunk::BlockSection<'_>, Self::Error> {
        self.world
            .section(chunk, y)
            .map_err(CollisionQueryError::Context)
    }
    fn minimum_y(&mut self) -> Result<i32, Self::Error> {
        self.world.minimum_y().map_err(CollisionQueryError::Context)
    }
    fn maximum_y(&mut self) -> Result<i32, Self::Error> {
        self.world.maximum_y().map_err(CollisionQueryError::Context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        block_collision::ShulkerCollisionState,
        collision::CachedCollisionRegistry,
        dynamic_support::DynamicSupportWorld,
        entity_obstruction::EntityIdentity,
        fluid::FluidState,
        powder_snow_collision::PowderSnowEntity,
        registry::BlockRegistry,
    };
    use horizon_core::nbt::Tag;
    use std::{io, sync::Arc};

    /// A resident world with one chunk at the origin: stone above y=0, an
    /// out-of-registry state below it.
    struct Resident;
    impl DynamicSupportWorld for Resident {
        type Error = io::Error;
        fn shulker_is_closed(&mut self, _: [i32; 3]) -> io::Result<Option<bool>> {
            Ok(None)
        }
        fn moving_piston_shape(
            &mut self,
            _: [i32; 3],
        ) -> io::Result<Option<VoxelShape>> {
            Ok(None)
        }
    }
    impl DynamicCollisionWorld for Resident {
        fn shulker_collision_state(
            &mut self,
            _: [i32; 3],
        ) -> io::Result<Option<ShulkerCollisionState>> {
            Ok(None)
        }
    }
    impl LiquidCollisionWorld for Resident {
        type Error = io::Error;
        fn entity_liquid_shape(&mut self, _: EntityIdentity) -> io::Result<VoxelShape> {
            Ok(VoxelShape::empty())
        }
        fn fluid(&mut self, _: BlockPos) -> io::Result<FluidState> {
            Ok(FluidState::EMPTY)
        }
        fn entity_can_stand(
            &mut self,
            _: EntityIdentity,
            _: FluidState,
        ) -> io::Result<bool> {
            Ok(false)
        }
    }
    impl PowderSnowWorld for Resident {
        type Error = io::Error;
        fn powder_snow_entity(
            &mut self,
            _: EntityIdentity,
        ) -> io::Result<PowderSnowEntity> {
            Ok(PowderSnowEntity {
                fall_distance: 0.0,
                falling_block: false,
            })
        }
        fn powder_snow_walkable_tag(&mut self, _: EntityIdentity) -> io::Result<bool> {
            Ok(false)
        }
        fn feet_are_leather_boots(&mut self, _: EntityIdentity) -> io::Result<bool> {
            Ok(false)
        }
    }
    impl CollisionChunks for Resident {
        type Chunk = ();
        type ChunkWorld = Self;
        fn collision_chunk(&mut self, p: ChunkPos) -> io::Result<Option<()>> {
            Ok(((p.x, p.z) == (0, 0)).then_some(()))
        }
        fn block_state(&mut self, _: (), p: BlockPos) -> io::Result<BlockStateId> {
            Ok(if p.y < 0 {
                BlockStateId(99)
            } else {
                BlockStateId(1)
            })
        }
        fn chunk_world(&mut self, _: ()) -> &mut Self {
            self
        }
    }

    fn collisions() -> &'static BlockCollisionRegistry<'static> {
        let names = ["minecraft:air", "minecraft:stone"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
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
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        // Stone's full cube, untagged: geometry without the canonical
        // `Shapes.block()` identity older exports lack.
        let unit = vec![0.0f64.to_bits() as i64, 1.0f64.to_bits() as i64];
        let full = Tag::compound([
            ("x", Tag::LongArray(unit.clone())),
            ("y", Tag::LongArray(unit.clone())),
            ("z", Tag::LongArray(unit)),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(1)),
            ("cube_axes", Tag::Byte(7)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty, full])),
                ("cached_shapes", Tag::IntArray(vec![0, 1])),
            ]),
            registry,
        )
        .unwrap();
        Box::leak(Box::new(
            BlockCollisionRegistry::new(Arc::new(cached)).unwrap(),
        ))
    }

    #[test]
    fn bedrock_binding_serves_the_resident_scan_with_bedrock_suffocation() {
        let mut resident = Resident;
        let mut world = RegistryCollisionWorld::bedrock(collisions(), &mut resident);
        assert!(world.missing_chunks_stay_missing());
        assert_eq!(
            world.collision_chunk(ChunkPos::new(0, 0)).unwrap(),
            Some(())
        );
        assert_eq!(
            world.collision_chunk(ChunkPos::new(1, 0)).unwrap(),
            None
        );
        let block = world
            .collision_block((), BlockPos::new(0, 64, 0))
            .unwrap();
        assert_eq!(block.state, BlockStateId(1));
        assert!(!block.empty_shape);
        assert!(
            world
                .is_suffocating((), block, BlockPos::new(0, 64, 0))
                .unwrap(),
            "a full-cube stone suffocates under the Bedrock classification, \
             canonical shape identity or not"
        );
        let air = CollisionBlock {
            state: BlockStateId(0),
            large_collision_shape: false,
            moving_piston: false,
            empty_shape: true,
        };
        assert!(
            !world
                .is_suffocating((), air, BlockPos::new(0, 64, 0))
                .unwrap(),
            "air never suffocates"
        );
        // A scan-empty shape is partial by definition: even a
        // shape-dependent state whose full cube suffocates (the stone
        // above) does not suffocate with an empty shape, and that
        // answer must not resolve the dynamic shape query.
        let empty_stone = CollisionBlock {
            empty_shape: true,
            ..block
        };
        assert!(
            !world
                .is_suffocating((), empty_stone, BlockPos::new(0, 64, 0))
                .unwrap(),
            "an empty shape is partial, so it never suffocates like a full cube"
        );
        let shape = world
            .context_shape(
                block,
                BlockPos::new(0, 64, 0),
                &CollisionContext::position(64.0),
            )
            .unwrap();
        assert!(!shape.is_empty());
        // A state outside the registry is a data error, never air.
        assert!(matches!(
            world.collision_block((), BlockPos::new(0, -1, 0)),
            Err(CollisionQueryError::Data(_))
        ));
    }

    #[test]
    fn bedrock_suffocation_name_normalizes_typed_extended() {
        // Typed Bedrock byte spellings and the string spelling agree.
        assert_eq!(
            bedrock_suffocation_name("minecraft:piston", Some("1"), None),
            "minecraft:piston[extended=true]"
        );
        assert_eq!(
            bedrock_suffocation_name("minecraft:sticky_piston", Some("0"), None),
            "minecraft:sticky_piston[extended=false]"
        );
        assert_eq!(
            bedrock_suffocation_name("minecraft:piston", Some("true"), None),
            "minecraft:piston[extended=true]"
        );
        // A stored bracketed suffix is replaced, never stacked after.
        assert_eq!(
            bedrock_suffocation_name("minecraft:piston[extended=false]", Some("1"), None),
            "minecraft:piston[extended=true]"
        );
        // No property: the stored name (embedded form included) is kept.
        assert_eq!(
            bedrock_suffocation_name("minecraft:piston[extended=true]", None, None),
            "minecraft:piston[extended=true]"
        );
        assert_eq!(
            bedrock_suffocation_name("minecraft:stone", None, None),
            "minecraft:stone"
        );
        // The normalized form is what the classifier acts on.
        assert!(!bedrock_is_suffocating(
            &bedrock_suffocation_name("minecraft:piston", Some("1"), None),
            false
        ));
        assert!(bedrock_is_suffocating(
            &bedrock_suffocation_name("minecraft:piston", Some("0"), None),
            false
        ));
    }

    #[test]
    fn bedrock_suffocation_name_embeds_slab_type_from_property_map() {
        // The registry keeps slab type in the property map under a bare
        // name; dropping it would leave the answer to the shape fact
        // alone, so a double slab in a shrunk slab-family table would
        // not suffocate and a top slab in a solid table would.
        assert_eq!(
            bedrock_suffocation_name("minecraft:oak_slab", None, Some("double")),
            "minecraft:oak_slab[type=double]"
        );
        assert!(bedrock_is_suffocating(
            &bedrock_suffocation_name("minecraft:oak_slab", None, Some("double")),
            true
        ));
        assert!(!bedrock_is_suffocating(
            &bedrock_suffocation_name("minecraft:oak_slab", None, Some("top")),
            false
        ));
        assert!(!bedrock_is_suffocating(
            &bedrock_suffocation_name("minecraft:oak_slab", None, Some("bottom")),
            false
        ));
        // The property map wins over a stored bracketed suffix.
        assert_eq!(
            bedrock_suffocation_name("minecraft:oak_slab[type=bottom]", None, Some("double")),
            "minecraft:oak_slab[type=double]"
        );
        // A non-slab `type` value is not embedded.
        assert_eq!(
            bedrock_suffocation_name("minecraft:piston", Some("0"), Some("sticky")),
            "minecraft:piston[extended=false]"
        );
        assert_eq!(
            bedrock_suffocation_name("minecraft:stone", None, Some("granite")),
            "minecraft:stone"
        );
        // A non-slab `type` in the map denies a stale slab suffix: the
        // stored `type=double` must not reach the classifier, or this
        // state would suffocate like a double slab at any shape.
        assert_eq!(
            bedrock_suffocation_name("minecraft:oak_slab[type=double]", None, Some("granite")),
            "minecraft:oak_slab"
        );
        assert!(!bedrock_is_suffocating(
            &bedrock_suffocation_name("minecraft:oak_slab[type=double]", None, Some("granite")),
            true
        ));
        assert_eq!(
            bedrock_suffocation_name(
                "minecraft:oak_slab[type=top,facing=north]",
                None,
                Some("granite")
            ),
            "minecraft:oak_slab[facing=north]"
        );
        // Stripping the stale slab entry keeps other embedded
        // properties, and no `type` in the map keeps the stored
        // suffix as the fallback.
        assert_eq!(
            bedrock_suffocation_name(
                "minecraft:piston[extended=true,type=double]",
                None,
                Some("sticky")
            ),
            "minecraft:piston[extended=true]"
        );
        assert_eq!(
            bedrock_suffocation_name("minecraft:oak_slab[type=double]", None, None),
            "minecraft:oak_slab[type=double]"
        );
    }
}

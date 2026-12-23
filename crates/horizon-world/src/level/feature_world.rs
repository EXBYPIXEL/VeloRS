//! The live level as a feature-placement world (`ServerLevel` passed to
//! `Feature.place`): reads and writes go through the behaviour library, so
//! features placed by saplings, fungi and bone meal get vanilla's
//! `Level.setBlock` update semantics for the flags they request.
//!
//! Bedrock harmonization: this is the live-level side of the Horizon copy;
//! the Bedrock server reaches it through `HorizonBridge`'s tick drive
//! (random ticks grow saplings/fungi here, and every write goes back
//! through the bridge level into the Bedrock world). `placed` therefore
//! records *every* cell this world changes -- direct writes, section and
//! chunk writes, shape updates and destroys alike -- because
//! `structure_grow` is told the blocks the feature changed, in order.
use super::{LevelAccess, Sim, data::state_flags, update::rel};
use crate::{
    fluid::{FluidKind, FluidState},
    heightmap::{HeightmapState, HeightmapType},
    registry::BlockStateId,
    worldgen::{
        anchor::WorldGenerationContext,
        biome::BiomeId,
        biome_temperature::BiomeTemperature,
        feature::FeatureWorld,
        live::LiveFeatures,
        placement::{LayerBlock, PlacementContext, PlacementQueryError},
    },
};
use horizon_core::{geometry::Direction, position::BlockPos, random::RandomSource};

pub(crate) struct LevelFeatureWorld<'s, 'a, L: LevelAccess + ?Sized> {
    pub sim: &'s mut Sim<'a, L>,
    pub features: &'s LiveFeatures,
    /// The entities a structure template placed (`add_entity`), for the caller
    /// to spawn.
    pub entities: Vec<horizon_core::nbt::Compound>,
    /// The positions this feature changed, in order, for `structure_grow`.
    pub placed: Vec<[i32; 3]>,
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos::new(x, y, z)
}

/// Bedrock tag-query spellings (`logs`, `:logs`, `#logs`,
/// `#minecraft:logs`) for the canonical stored key, as the generation
/// region's `block_matches_tag` canonicalizes them; foreign namespaces
/// are never rewritten to vanilla, and only one leading `#` is the tag
/// marker (a second one is part of a name no stored tag has).
fn canonical_tag_query(tag: &str) -> std::borrow::Cow<'_, str> {
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    if let Some(bare) = tag.strip_prefix(':') {
        if !bare.is_empty() && !bare.contains(':') {
            return format!("minecraft:{bare}").into();
        }
    } else if !tag.is_empty() && !tag.contains(':') {
        return format!("minecraft:{tag}").into();
    }
    tag.into()
}

impl<L: LevelAccess + ?Sized> LevelFeatureWorld<'_, '_, L> {
    fn sea(&self) -> i32 {
        self.sim.level.sea_level()
    }
    fn in_tag(&self, state: BlockStateId, tag: &str) -> bool {
        // The open world's tags, not only the prepared vanilla bundle:
        // `in_world_tag` is the single owner of the datapack merge, so a
        // pack that empties or extends a tag governs live feature
        // predicates (bone meal, sapling growth) exactly as it governs
        // the rest of the live level and generation. The query spelling
        // canonicalizes first, as in the generation region, so a bare
        // Bedrock tag name matches here too instead of silently never
        // matching.
        self.sim.b.in_world_tag(state, &canonical_tag_query(tag))
    }
}

impl<L: LevelAccess + ?Sized> FeatureWorld for LevelFeatureWorld<'_, '_, L> {
    type Error = PlacementQueryError;
    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
        Ok(self.sim.state(pos(position)))
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        flags: i32,
    ) -> Result<bool, Self::Error> {
        let changed = self.sim.set_block(pos(position), state, flags);
        if changed {
            self.placed.push(position);
        }
        Ok(changed)
    }
}

impl<L: LevelAccess + ?Sized> PlacementContext for LevelFeatureWorld<'_, '_, L> {
    fn block_registry(&self) -> Option<&crate::registry::BlockRegistry> {
        Some(self.features.block_registry())
    }
    /// `BlockEntity.loadWithComponents` on the block a template just placed.
    fn set_block_entity(
        &mut self,
        position: [i32; 3],
        nbt: horizon_core::nbt::Compound,
    ) -> Result<(), PlacementQueryError> {
        self.sim.level.load_block_entity(pos(position), nbt);
        Ok(())
    }
    fn add_entity(&mut self, nbt: horizon_core::nbt::Compound) -> Result<(), PlacementQueryError> {
        self.entities.push(nbt);
        Ok(())
    }
    /// `StructureTemplate.updateShapeAtEdge` for one face.
    fn update_shape_at_face(
        &mut self,
        position: [i32; 3],
        direction: Direction,
        flags: i32,
    ) -> Result<(), PlacementQueryError> {
        let place = pos(position);
        let neighbour_pos = rel(place, direction);
        let state = self.sim.state(place);
        let neighbour = self.sim.state(neighbour_pos);
        let new_state = self
            .sim
            .update_shape(state, place, direction, neighbour_pos, neighbour);
        if new_state != state && self.sim.set_block(place, new_state, flags & !1) {
            self.placed.push(position);
        }
        let new_neighbour = self.sim.update_shape(
            neighbour,
            neighbour_pos,
            direction.opposite(),
            place,
            new_state,
        );
        if new_neighbour != neighbour
            && self
                .sim
                .set_block(neighbour_pos, new_neighbour, flags & !1)
        {
            self.placed
                .push([neighbour_pos.x, neighbour_pos.y, neighbour_pos.z]);
        }
        Ok(())
    }
    /// `StructureTemplate.placeInWorld`'s pass over a placed block:
    /// `Block.updateFromNeighbourShapes`, written with `flags` when it
    /// changes, then `ServerLevel.updateNeighborsAt` for the new block.
    fn update_from_neighbour_shapes(
        &mut self,
        position: [i32; 3],
        flags: i32,
    ) -> Result<(), PlacementQueryError> {
        let place = pos(position);
        let state = self.sim.state(place);
        let new_state = self.sim.update_from_neighbour_shapes(state, place);
        if new_state != state && self.sim.set_block(place, new_state, flags) {
            self.placed.push(position);
        }
        let block = self.sim.b.block(new_state);
        self.sim.update_neighbors_at(place, block);
        Ok(())
    }
    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        let at = pos(position);
        // `set_raw` answers None when nothing could be stored (unloaded
        // chunk, outside the build height, unknown state on the Bedrock
        // bridge): such a write changed no cell, so it must not be
        // reported to `structure_grow` as a placed block.
        let changed = matches!(
            self.sim.level.set_raw(at, state),
            Some(previous) if previous != state
        );
        if changed {
            self.placed.push(position);
        }
        Ok(())
    }
    /// LevelChunk.setBlockState without neighbour or shape updates.
    fn set_chunk_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        if self.sim.set_block(pos(position), state, 2 | 16) {
            self.placed.push(position);
        }
        Ok(())
    }
    fn collision_full_block(
        &mut self,
        state: BlockStateId,
        _position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        Ok(self.sim.b.full_collision(state))
    }
    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        Ok(self.sim.level.world_seed())
    }
    fn state_collision_empty(
        &mut self,
        state: BlockStateId,
        _position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        Ok(self.sim.b.has_flag(state, state_flags::COLLISION_EMPTY))
    }
    fn can_occlude(&mut self, state: BlockStateId) -> Result<bool, PlacementQueryError> {
        Ok(self.sim.b.has_flag(state, state_flags::CAN_OCCLUDE))
    }
    /// `MonsterRoomFeature.place`: create only the missing live entity;
    /// the feature already chose its type and wrote its spawner block.
    fn configure_spawner(
        &mut self,
        position: [i32; 3],
        entity: &str,
    ) -> Result<(), PlacementQueryError> {
        let at = pos(position);
        if self
            .sim
            .b
            .instance_of(self.sim.state(at), super::classes::Class::Spawner)
        {
            self.sim
                .level
                .create_feature_spawner(at, crate::worldgen::cave::dungeon_spawner_nbt(entity));
        }
        Ok(())
    }
    /// BeehiveDecorator's bees go into the nest's block entity:
    /// `getBlockEntity(pos, BEEHIVE)` -- only a bee nest or beehive
    /// actually there takes them, as in the generation world; any other
    /// block (the nest write did not land) is a no-op instead of a
    /// phantom occupant load onto an unrelated block entity.
    fn store_beehive_occupants(
        &mut self,
        position: [i32; 3],
        ticks_in_hive: &[i32],
    ) -> Result<(), PlacementQueryError> {
        let at = pos(position);
        if !matches!(
            self.sim.b.table.name(self.sim.state(at)),
            "minecraft:bee_nest" | "minecraft:beehive"
        ) {
            return Ok(());
        }
        let nbt = crate::worldgen::tree::beehive_occupants(ticks_in_hive);
        self.sim.level.load_block_entity(at, nbt);
        Ok(())
    }
    /// `RandomizableContainer.setBlockEntityLootTable`: a randomizable
    /// container at `position` takes the table and a seed from `random`
    /// (`setLootTable(table, random.nextLong())`); any other block draws nothing.
    fn set_block_entity_loot_table(
        &mut self,
        position: [i32; 3],
        table: &str,
        random: &mut impl RandomSource,
    ) -> Result<(), PlacementQueryError> {
        let at = pos(position);
        let name = self.sim.b.table.name(self.sim.state(at));
        if let Some(nbt) =
            crate::worldgen::generator_decoration::loot_table_nbt_for(name, table, random)
        {
            self.sim.level.load_block_entity(at, nbt);
        }
        Ok(())
    }
    /// `SpikeFeature.placeSpike`: `level.addFreshEntity(endCrystal)`. The
    /// crystal goes to the caller with the template entities, to spawn.
    fn spawn_end_crystal(
        &mut self,
        position: [f64; 3],
        yaw: f32,
        beam_target: Option<[i32; 3]>,
        invulnerable: bool,
    ) -> Result<(), PlacementQueryError> {
        self.entities
            .push(crate::worldgen::generator_decoration::end_crystal_nbt(
                position,
                yaw,
                beam_target,
                invulnerable,
            ));
        Ok(())
    }
    /// `EndGatewayFeature.place`: `getBlockEntity(pos) instanceof
    /// TheEndGatewayBlockEntity` → `setExitPosition(exit, exact)`.
    fn configure_end_gateway(
        &mut self,
        position: [i32; 3],
        exit: [i32; 3],
        exact: bool,
    ) -> Result<(), PlacementQueryError> {
        let at = pos(position);
        if self.sim.b.table.name(self.sim.state(at)) == "minecraft:end_gateway" {
            let nbt = crate::worldgen::generator_decoration::end_gateway_exit_nbt(exit, exact);
            self.sim.level.load_block_entity(at, nbt);
        }
        Ok(())
    }
    /// `Biome.shouldFreeze(level, pos, requireEdge)` on the live level.
    fn biome_should_freeze(
        &mut self,
        biome: BiomeId,
        position: [i32; 3],
        require_edge: bool,
    ) -> Result<bool, PlacementQueryError> {
        let features = self.features;
        let weather = features
            .biome_weather()
            .ok_or(PlacementQueryError::Unavailable)?;
        let settings = features
            .biome_temperature(biome)
            .ok_or(PlacementQueryError::Unavailable)?;
        if crate::worldgen::generator_decoration::cannot_freeze_fast(
            settings,
            position[1],
            self.sea(),
        ) {
            return Ok(false);
        }
        let mut temperature = BiomeTemperature::new(settings);
        weather.should_freeze(self, &mut temperature, position, require_edge)
    }
    /// `Biome.shouldSnow(level, pos)` on the live level.
    fn biome_should_snow(
        &mut self,
        biome: BiomeId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        let features = self.features;
        let weather = features
            .biome_weather()
            .ok_or(PlacementQueryError::Unavailable)?;
        let settings = features
            .biome_temperature(biome)
            .ok_or(PlacementQueryError::Unavailable)?;
        if crate::worldgen::generator_decoration::cannot_snow_fast(
            settings,
            position[1],
            self.sea(),
        ) {
            return Ok(false);
        }
        let mut temperature = BiomeTemperature::new(settings);
        weather.should_snow(self, &mut temperature, position)
    }
    fn block_brightness(&mut self, position: [i32; 3]) -> Result<i32, PlacementQueryError> {
        Ok(self.sim.level.block_light(pos(position)))
    }
    fn fluid_state(&mut self, position: [i32; 3]) -> Result<FluidState, PlacementQueryError> {
        Ok(self.sim.fluid_at(pos(position)))
    }
    fn destroy_block_without_entity(
        &mut self,
        position: [i32; 3],
        drop_resources: bool,
    ) -> Result<bool, PlacementQueryError> {
        let destroyed = self.sim.destroy_block(
            pos(position),
            drop_resources,
            super::flags::UPDATE_LIMIT,
        );
        if destroyed {
            self.placed.push(position);
        }
        Ok(destroyed)
    }
    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.sea())
    }
    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.sim.schedule_fluid_tick(pos(position), fluid, delay);
        Ok(())
    }
    /// Live chunks are already post-processed.
    fn mark_postprocessing(&mut self, _position: [i32; 3]) -> Result<(), PlacementQueryError> {
        Ok(())
    }
    fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        let kind = self.sim.fluid_at(pos(position)).kind();
        Ok(self.sim.b.is_water_fluid(kind))
    }
    fn attachment_at(
        &mut self,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        let neighbour = self.sim.state(rel(pos(position), direction));
        Ok(self.sim.b.multiface_can_attach(neighbour, direction))
    }
    fn next_world_boolean(&mut self) -> Result<bool, PlacementQueryError> {
        Ok(self.sim.random().next_boolean())
    }
    fn next_world_float(&mut self) -> Result<f32, PlacementQueryError> {
        Ok(self.sim.random().next_float())
    }
    fn next_world_int(&mut self, bound: i32) -> Result<i32, PlacementQueryError> {
        self.sim
            .random()
            .next_int_bound(bound)
            .map_err(|e| PlacementQueryError::Failed(e.to_string()))
    }
    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: BlockStateId,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        let block = self.sim.b.block(block);
        self.sim.schedule_tick(pos(position), block, delay);
        Ok(())
    }
    fn block_survives(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        Ok(self.sim.can_survive(state, pos(position)))
    }
    fn state_face_sturdy(
        &mut self,
        state: BlockStateId,
        _position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        Ok(self.sim.b.is_face_sturdy(state, direction))
    }
    fn face_sturdy(
        &mut self,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        let state = self.sim.state(pos(position));
        Ok(self.sim.b.is_face_sturdy(state, direction))
    }
    fn center_sturdy(
        &mut self,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        let state = self.sim.state(pos(position));
        Ok(self.sim.b.is_face_sturdy_center(state, direction))
    }
    fn unobstructed_block(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        let stone = self.sim.b.default_of(self.sim.b.named.stone);
        Ok(self.sim.level.is_unobstructed(pos(position), stone))
    }
    fn biome_identity(&mut self, position: [i32; 3]) -> Result<BiomeId, PlacementQueryError> {
        self.sim
            .level
            .biome_name(pos(position))
            .and_then(|name| self.features.biome_id(name))
            .ok_or(PlacementQueryError::Unavailable)
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.sim.state(pos(position)))
    }
    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<bool, PlacementQueryError> {
        let state = self.sim.state(pos(position));
        Ok(self.in_tag(state, tag))
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.sim.level.max_y() - 1)
    }
    fn layer_block(&mut self, position: [i32; 3]) -> Result<LayerBlock, PlacementQueryError> {
        let state = self.sim.state(pos(position));
        let b = self.sim.b;
        let block = b.block(state);
        Ok(
            if b.is_air(state) || block == b.named.water || block == b.named.lava {
                LayerBlock::Empty
            } else if b.table.name(state) == "minecraft:bedrock" {
                LayerBlock::Bedrock
            } else {
                LayerBlock::Ground
            },
        )
    }
    fn generation(&self) -> WorldGenerationContext {
        let min_y = self.sim.level.min_y();
        WorldGenerationContext::new(min_y, self.sim.level.max_y() - min_y, self.sea())
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.sim.level.min_y())
    }
    /// `Level.getHeight(type, x, z)`: one above the highest matching block;
    /// outside ±30000000 it is the sea level + 1 instead of a scan.
    fn height(&mut self, kind: HeightmapType, x: i32, z: i32) -> Result<i32, PlacementQueryError> {
        if !(x >= -30000000 && z >= -30000000 && x < 30000000 && z < 30000000) {
            return Ok(self.sea() + 1);
        }
        let (min, max) = (self.sim.level.min_y(), self.sim.level.max_y());
        // The predicate itself is `HeightmapType::is_opaque`'s (one owner
        // for the six types); this world only supplies the live facts, with
        // the two motion tags resolved once instead of per scanned cell.
        let b = self.sim.b;
        let motion = b.tag("minecraft:blocks_motion_in_heightmap");
        let motion_no_leaves = b.tag("minecraft:blocks_motion_in_heightmap_no_leaves");
        for y in (min..max).rev() {
            let state = self.sim.state(BlockPos::new(x, y, z));
            let block = b.block(state);
            let facts = HeightFacts {
                air: b.is_air(state),
                air_block: b.table.name(state) == "minecraft:air",
                fluid: b.fluid(state).kind() != FluidKind::Empty,
                motion: motion.is_some_and(|set| set.contains(block)),
                motion_no_leaves: motion_no_leaves
                    .is_some_and(|set| set.contains(block)),
            };
            if kind.is_opaque(facts) {
                return Ok(y + 1);
            }
        }
        Ok(min)
    }
}

/// The live level's facts for one state, in the shape
/// [`HeightmapType::is_opaque`] reads them.
#[derive(Clone, Copy)]
struct HeightFacts {
    air: bool,
    air_block: bool,
    fluid: bool,
    motion: bool,
    motion_no_leaves: bool,
}
impl HeightmapState for HeightFacts {
    fn is_air(self) -> bool {
        self.air
    }
    fn is_air_block(self) -> bool {
        self.air_block
    }
    fn has_fluid(self) -> bool {
        self.fluid
    }
    fn blocks_motion_in_heightmap(self) -> bool {
        self.motion
    }
    fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
        self.motion_no_leaves
    }
}

#[cfg(test)]
mod tag_query_tests {
    use super::canonical_tag_query;
    #[test]
    fn bedrock_tag_spellings_canonicalize_like_generation() {
        // Every spelling the generation region accepts for a vanilla tag
        // resolves to the same stored key on the live level; before this,
        // only the `#minecraft:`/`minecraft:` forms could ever match.
        for spelling in ["logs", ":logs", "#logs", "#minecraft:logs", "minecraft:logs"] {
            assert_eq!(&*canonical_tag_query(spelling), "minecraft:logs", "{spelling}");
        }
        // Foreign namespaces are never rewritten to vanilla.
        assert_eq!(&*canonical_tag_query("#custom:logs"), "custom:logs");
        assert_eq!(&*canonical_tag_query("custom:logs"), "custom:logs");
        // Only one leading `#` is the marker: a doubled one stays in the
        // name, which no stored tag has, instead of matching.
        assert_eq!(&*canonical_tag_query("##minecraft:logs"), "#minecraft:logs");
        assert_eq!(&*canonical_tag_query(""), "");
        assert_eq!(&*canonical_tag_query("#"), "");
    }
}

#[cfg(test)]
mod height_facts_tests {
    use super::*;
    #[test]
    fn height_scan_answers_through_the_heightmap_predicate_owner() {
        let water = HeightFacts {
            air: false,
            air_block: false,
            fluid: true,
            motion: false,
            motion_no_leaves: false,
        };
        // Water stops MOTION_BLOCKING (fluid) but not OCEAN_FLOOR, and is
        // not air for WORLD_SURFACE -- the old hand-rolled match's answers,
        // now the predicate owner's.
        assert!(HeightmapType::MotionBlocking.is_opaque(water));
        assert!(!HeightmapType::OceanFloor.is_opaque(water));
        assert!(HeightmapType::WorldSurface.is_opaque(water));
        let leaves = HeightFacts {
            air: false,
            air_block: false,
            fluid: false,
            motion: true,
            motion_no_leaves: false,
        };
        assert!(HeightmapType::MotionBlocking.is_opaque(leaves));
        assert!(!HeightmapType::MotionBlockingNoLeaves.is_opaque(leaves));
        let air = HeightFacts {
            air: true,
            air_block: true,
            fluid: false,
            motion: false,
            motion_no_leaves: false,
        };
        for kind in HeightmapType::ALL {
            assert!(!kind.is_opaque(air), "{kind:?}");
        }
    }
}

#[cfg(test)]
mod dungeon_spawner_default_tests {
    use super::*;
    use horizon_core::random::LegacyRandom;
    struct Unbound {
        random: LegacyRandom,
        loads: usize,
    }
    impl crate::level::BlockEntityNeighbors for Unbound {}
    impl LevelAccess for Unbound {
        fn block_state(&self, _: BlockPos) -> BlockStateId {
            BlockStateId(0)
        }
        fn set_raw(&mut self, _: BlockPos, _: BlockStateId) -> Option<BlockStateId> {
            panic!("default callback must not write")
        }
        fn is_loaded(&self, _: BlockPos) -> bool {
            true
        }
        fn random(&mut self) -> &mut LegacyRandom {
            &mut self.random
        }
        fn game_time(&self) -> i64 {
            0
        }
        fn load_block_entity(&mut self, _: BlockPos, _: horizon_core::nbt::Compound) {
            self.loads += 1;
        }
    }
    #[test]
    fn unbound_level_keeps_the_optional_creation_callback_noop() {
        let mut level = Unbound {
            random: LegacyRandom::new(173),
            loads: 0,
        };
        let before = level.random.clone().next_long();
        level.create_feature_spawner(
            BlockPos::new(1, 2, 3),
            crate::worldgen::cave::dungeon_spawner_nbt("minecraft:zombie"),
        );
        assert_eq!(level.loads, 0);
        assert_eq!(level.random.next_long(), before);
    }
}

#[cfg(test)]
mod level_get_height_tests {
    use super::*;
    use crate::{
        level::{
            Ticks,
            tests::{TestLevel, fixture},
        },
        worldgen::{generator::GeneratorData, live::LiveFeatures},
    };
    use horizon_core::random::LegacyRandom;

    /// A test level at a fixed sea level, so the expected answers do not
    /// depend on the registered sea levels other tests set.
    const SEA_LEVEL: i32 = 17;

    struct FixedSeaLevel<'a> {
        inner: &'a mut TestLevel,
    }
    impl crate::level::BlockEntityNeighbors for FixedSeaLevel<'_> {}
    impl LevelAccess for FixedSeaLevel<'_> {
        fn sea_level(&self) -> i32 {
            SEA_LEVEL
        }
        fn block_state(&self, pos: BlockPos) -> BlockStateId {
            self.inner.block_state(pos)
        }
        fn set_raw(&mut self, pos: BlockPos, state: BlockStateId) -> Option<BlockStateId> {
            // Like the Bedrock bridge: nothing is stored above the build
            // height, and the write answers None.
            if pos.y >= 320 {
                return None;
            }
            self.inner.set_raw(pos, state)
        }
        fn is_loaded(&self, pos: BlockPos) -> bool {
            self.inner.is_loaded(pos)
        }
        fn random(&mut self) -> &mut LegacyRandom {
            self.inner.random()
        }
        fn game_time(&self) -> i64 {
            self.inner.game_time()
        }
    }

    /// `Level.getHeight`: inside -30000000 <= x,z < 30000000 the column is
    /// scanned (height of an all-air column is the minimum Y, -64); outside
    /// it the answer is the sea level + 1, for every heightmap type.
    /// Needs the prepared resources, like the other level tests.
    #[test]
    #[ignore = "daily"]
    fn height_outside_the_world_edge_is_sea_level_plus_one() {
        let f = fixture();
        let root = crate::test_prepared::mandatory_prepared_root("worldgen/world_presets.json");
        let data = GeneratorData::load(&root.join("worldgen"), &f.registry).expect("worldgen data");
        let features = LiveFeatures::new(&data)
            .expect("features")
            .expect("feature bundle");
        let mut level = TestLevel::new(&f.behaviours);
        let mut ticks = Ticks::new(0);
        let mut wrapper = FixedSeaLevel { inner: &mut level };
        let mut sim = f.behaviours.sim(&mut wrapper, &mut ticks);
        let mut world = LevelFeatureWorld {
            sim: &mut sim,
            features: &features,
            entities: Vec::new(),
            placed: Vec::new(),
        };
        for kind in [
            HeightmapType::WorldSurface,
            HeightmapType::OceanFloor,
            HeightmapType::MotionBlocking,
            HeightmapType::MotionBlockingNoLeaves,
        ] {
            for (x, z) in [
                (30_000_000, 0),
                (0, 30_000_000),
                (30_000_000, 30_000_000),
                (-30_000_001, 0),
                (0, -30_000_001),
            ] {
                assert_eq!(
                    world.height(kind, x, z).expect("height"),
                    SEA_LEVEL + 1,
                    "{kind:?} at ({x}, {z})"
                );
            }
        }
        for (x, z) in [(-30_000_000, -30_000_000), (29_999_999, 29_999_999), (0, 0)] {
            assert_eq!(
                world
                    .height(HeightmapType::WorldSurface, x, z)
                    .expect("height"),
                -64,
                "all-air column at ({x}, {z}) scans to the minimum Y"
            );
        }
    }

    /// A section write the level could not store (`set_raw` answers
    /// None above the build height, as the Bedrock bridge does) changed
    /// no cell and must not be recorded in `placed` for
    /// `structure_grow`; a stored write is recorded once, and rewriting
    /// the same state records nothing.
    /// Needs the prepared resources, like the other level tests.
    #[test]
    #[ignore = "daily"]
    fn unstored_section_write_is_not_recorded_as_placed() {
        let f = fixture();
        let root = crate::test_prepared::mandatory_prepared_root("worldgen/world_presets.json");
        let data = GeneratorData::load(&root.join("worldgen"), &f.registry).expect("worldgen data");
        let features = LiveFeatures::new(&data)
            .expect("features")
            .expect("feature bundle");
        let stone = f.registry.default_state("minecraft:stone").unwrap();
        let mut level = TestLevel::new(&f.behaviours);
        let mut ticks = Ticks::new(0);
        let mut wrapper = FixedSeaLevel { inner: &mut level };
        let mut sim = f.behaviours.sim(&mut wrapper, &mut ticks);
        let mut world = LevelFeatureWorld {
            sim: &mut sim,
            features: &features,
            entities: Vec::new(),
            placed: Vec::new(),
        };
        world
            .set_section_block([0, 320, 0], stone)
            .expect("section write above the build height");
        assert!(world.placed.is_empty(), "unstored write recorded");
        world
            .set_section_block([0, 64, 0], stone)
            .expect("stored section write");
        world
            .set_section_block([0, 64, 0], stone)
            .expect("same-state section write");
        assert_eq!(world.placed, vec![[0, 64, 0]]);
    }
}

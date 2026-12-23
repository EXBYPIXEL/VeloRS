//! Biome weather queries for a live level: `ServerLevel.tickPrecipitation`'s
//! inputs (`Biome.shouldFreeze`, `shouldSnow`, `getPrecipitationAt`) and
//! `Level.isRainingAt`, from the biome temperatures of the worldgen bundle.
use super::{Behaviours, LevelAccess, Precipitation, PrecipitationKind};
use crate::{
    fluid::FluidKind,
    worldgen::{
        biome_temperature::{
            BiomeTemperatureSettings, Precipitation as BiomePrecipitation, TemperatureModifier,
        },
        biome_weather::{FreezeFacts, should_freeze_facts, should_snow_gate},
    },
};
use horizon_core::{geometry::Direction, position::BlockPos};

fn sea_level<L: LevelAccess + ?Sized>(level: &L) -> i32 {
    level.sea_level()
}

/// Vanilla climate settings by biome name, for when no worldgen bundle
/// answers (the Bedrock server ships none): precipitation and
/// `isRainingAt` still answer instead of silently never raining.
/// Keyed by both the Java name and the Bedrock definition spelling the
/// live server actually emits (`ice_plains` for `snowy_plains`,
/// `cold_taiga` for `snowy_taiga`, `hell` for `nether_wastes`, `mesa`
/// for `badlands`, ...); keying only the Java names left every snowy
/// and dry Bedrock biome on the warm-rain default. Only the arms that
/// can change the cold/precipitation decision inside the build height
/// are listed; every other overworld biome is >= 0.6 base with
/// precipitation, where the warm default is exact. A bundle, when it
/// knows the biome, overrides this table whole. Where the editions'
/// climates differ, the values are the Bedrock definition's, since
/// this table answers for the Bedrock server: savanna is 1.2, meadow
/// and cherry grove are 0.3 (snow above ~Y200, not Java's 0.5), and
/// the lush/dripstone cave biomes are arid with no precipitation
/// (Java rains in both, dripstone at the 0.8 warm default).
fn fallback_biome_settings(bare: &str) -> BiomeTemperatureSettings {
    let (base_temperature, modifier, has_precipitation, downfall) = match bare {
        "snowy_plains" | "ice_spikes" | "snowy_mountains" | "frozen_river" | "ice_plains"
        | "ice_plains_spikes" | "ice_mountains" => {
            (0.0, TemperatureModifier::None, true, 0.5)
        }
        "snowy_taiga" | "snowy_taiga_hills" | "cold_taiga" | "cold_taiga_hills"
        | "cold_taiga_mutated" => (-0.5, TemperatureModifier::None, true, 0.4),
        "grove" => (-0.2, TemperatureModifier::None, true, 0.8),
        "snowy_slopes" => (-0.3, TemperatureModifier::None, true, 0.9),
        "jagged_peaks" | "frozen_peaks" => (-0.7, TemperatureModifier::None, true, 0.9),
        "snowy_beach" | "cold_beach" => (0.05, TemperatureModifier::None, true, 0.3),
        "frozen_ocean" | "deep_frozen_ocean" | "legacy_frozen_ocean" => {
            (0.0, TemperatureModifier::Frozen, true, 0.5)
        }
        "windswept_hills" | "windswept_gravelly_hills" | "windswept_forest" | "stony_shore"
        | "extreme_hills" | "extreme_hills_edge" | "extreme_hills_mutated"
        | "extreme_hills_plus_trees" | "extreme_hills_plus_trees_mutated" | "stone_beach" => {
            (0.2, TemperatureModifier::None, true, 0.3)
        }
        "taiga" | "taiga_hills" | "old_growth_spruce_taiga" | "taiga_mutated"
        | "redwood_taiga_mutated" | "redwood_taiga_hills_mutated" => {
            (0.25, TemperatureModifier::None, true, 0.8)
        }
        "old_growth_pine_taiga" | "old_growth_pine_taiga_hills" | "mega_taiga"
        | "mega_taiga_hills" => (0.3, TemperatureModifier::None, true, 0.8),
        "meadow" | "cherry_grove" => (0.3, TemperatureModifier::None, true, 0.8),
        // Bedrock cave biomes are arid: no precipitation, and
        // dripstone's 0.2 base freezes exposed water above ~Y120.
        "lush_caves" => (0.9, TemperatureModifier::None, false, 0.0),
        "dripstone_caves" => (0.2, TemperatureModifier::None, false, 0.0),
        "river" | "ocean" | "deep_ocean" | "lukewarm_ocean" | "deep_lukewarm_ocean"
        | "cold_ocean" | "deep_cold_ocean" | "warm_ocean" | "deep_warm_ocean" => {
            (0.5, TemperatureModifier::None, true, 0.5)
        }
        "birch_forest" | "birch_forest_hills" | "old_growth_birch_forest"
        | "birch_forest_mutated" | "birch_forest_hills_mutated" => {
            (0.6, TemperatureModifier::None, true, 0.6)
        }
        "forest" | "forest_hills" | "dark_forest" | "roofed_forest" | "roofed_forest_mutated"
        | "flower_forest" | "pale_garden" => (0.7, TemperatureModifier::None, true, 0.8),
        "swamp" | "swampland" | "swampland_mutated" | "mangrove_swamp" => {
            (0.8, TemperatureModifier::None, true, 0.9)
        }
        "mushroom_fields" | "mushroom_island" | "mushroom_island_shore" => {
            (0.9, TemperatureModifier::None, true, 1.0)
        }
        "jungle" | "jungle_hills" | "jungle_mutated" | "bamboo_jungle"
        | "bamboo_jungle_hills" => (0.95, TemperatureModifier::None, true, 0.9),
        "sparse_jungle" | "jungle_edge" | "jungle_edge_mutated" => {
            (0.95, TemperatureModifier::None, true, 0.8)
        }
        "stony_peaks" => (1.0, TemperatureModifier::None, true, 0.3),
        "desert" | "desert_hills" | "desert_mutated" | "badlands" | "eroded_badlands"
        | "wooded_badlands" | "badlands_plateau" | "mesa" | "mesa_bryce" | "mesa_plateau"
        | "mesa_plateau_stone" | "mesa_plateau_mutated" | "mesa_plateau_stone_mutated" => {
            (2.0, TemperatureModifier::None, false, 0.0)
        }
        "savanna" => (1.2, TemperatureModifier::None, false, 0.0),
        "savanna_plateau" | "savanna_plateau_mutated" => {
            (1.0, TemperatureModifier::None, false, 0.0)
        }
        "windswept_savanna" | "savanna_mutated" => {
            (1.1, TemperatureModifier::None, false, 0.0)
        }
        // Nether and End biomes never precipitate.
        "nether_wastes" | "hell" | "soul_sand_valley" | "soulsand_valley" | "crimson_forest"
        | "warped_forest" | "basalt_deltas" | "the_end" | "end_highlands" | "end_midlands"
        | "small_end_islands" | "end_barrens" | "the_void" => {
            (2.0, TemperatureModifier::None, false, 0.0)
        }
        _ => (0.8, TemperatureModifier::None, true, 0.4),
    };
    BiomeTemperatureSettings {
        base_temperature,
        modifier,
        has_precipitation,
        downfall,
    }
}

impl Behaviours {
    fn biome_settings<L: LevelAccess + ?Sized>(
        &self,
        level: &L,
        pos: BlockPos,
    ) -> Option<BiomeTemperatureSettings> {
        // Bedrock harmonization: the live server names biomes by their
        // Bedrock definition spelling (`ice_plains`, `cold_taiga`,
        // `hell`, `mesa`, ...), a bundle by the Java name
        // (`minecraft:snowy_plains`); accept both spellings.
        let name = level.biome_name(pos)?;
        let bare = name.strip_prefix("minecraft:").unwrap_or(name);
        if let Some(features) = self.live_features() {
            if let Some(settings) = features
                .biome_id(name)
                .or_else(|| features.biome_id(&format!("minecraft:{bare}")))
                .and_then(|biome| features.biome_temperature(biome))
            {
                return Some(settings);
            }
            // A bundle that does not know this (Bedrock-spelled) biome
            // must not silence precipitation whole: fall through to
            // the vanilla table below, keyed by both spellings.
        }
        Some(fallback_biome_settings(bare))
    }
    /// `getHeightmapPos(MOTION_BLOCKING, pos)`: the sea level + 1 outside
    /// -30000000 <= x, z < 30000000 (`Level.getHeight`), else scanning down
    /// from the world surface (air neither blocks motion nor holds a fluid).
    pub fn motion_blocking_top<L: LevelAccess + ?Sized>(
        &self,
        level: &L,
        pos: BlockPos,
    ) -> BlockPos {
        if !(pos.x >= -30000000 && pos.z >= -30000000 && pos.x < 30000000 && pos.z < 30000000) {
            return pos.at_y(sea_level(level).wrapping_add(1));
        }
        let blocks = self.tag("minecraft:blocks_motion_in_heightmap");
        let top = level.world_surface(pos.x, pos.z).min(level.max_y());
        for y in (level.min_y()..top).rev() {
            let state = level.block_state(pos.at_y(y));
            let fluid = self.fluid(state).kind() != FluidKind::Empty;
            if fluid || blocks.is_some_and(|t| t.contains(self.block(state))) {
                return pos.at_y(y + 1);
            }
        }
        pos.at_y(level.min_y())
    }
    /// Answers for one `ServerLevel.tickPrecipitation` at the column of `pos`;
    /// None only without a biome name.
    pub fn precipitation_info<L: LevelAccess + ?Sized>(
        &self,
        level: &L,
        pos: BlockPos,
    ) -> Option<Precipitation> {
        let top = self.motion_blocking_top(level, pos);
        let below = top.at_y(top.y - 1);
        let settings = self.biome_settings(level, top)?;
        let sea = sea_level(level);
        let inside = |p: BlockPos| p.y >= level.min_y() && p.y < level.max_y();
        // Biome.shouldFreeze(level, below, true) and
        // Biome.shouldSnow(level, top): the decision chain is owned by
        // `worldgen::biome_weather`; this adapter only gathers the live
        // level's boundary facts (liquid-block identity is water/lava,
        // so flowing water freezes and waterlogged blocks do not).
        let below_state = level.block_state(below);
        let below_block = self.block(below_state);
        let freezes_below = should_freeze_facts(FreezeFacts {
            warm_enough_to_rain: settings.warm_enough_to_rain_at(below, sea),
            inside_build_height: inside(below),
            block_brightness: level.block_light(below),
            fluid_is_water: self.is_water_fluid(self.fluid(below_state).kind()),
            is_liquid_block: below_block == self.named.water || below_block == self.named.lava,
            require_edge: true,
            neighbour_water: [
                Direction::West,
                Direction::East,
                Direction::North,
                Direction::South,
            ]
            .map(|d| {
                let n = super::update::rel(below, d);
                self.is_water_fluid(self.fluid(level.block_state(n)).kind())
            }),
        });
        let top_state = level.block_state(top);
        let snows_at_top = should_snow_gate(
            settings.precipitation_at(top, sea),
            inside(top),
            level.block_light(top),
            self.is_air(top_state) || self.block(top_state) == self.named.snow,
        ) && self.snow_survives(level, top);
        let kind = match settings.precipitation_at(below, sea) {
            BiomePrecipitation::None => PrecipitationKind::None,
            BiomePrecipitation::Rain => PrecipitationKind::Rain,
            BiomePrecipitation::Snow => PrecipitationKind::Snow,
        };
        Some(Precipitation {
            top,
            freezes_below,
            snows_at_top,
            kind,
        })
    }
    /// `SnowLayerBlock.canSurvive` for a default snow layer at `pos`.
    fn snow_survives<L: LevelAccess + ?Sized>(&self, level: &L, pos: BlockPos) -> bool {
        let below = level.block_state(BlockPos::new(pos.x, pos.y - 1, pos.z));
        let block = self.block(below);
        if self.tags.cannot_support_snow_layer.contains(block) {
            return false;
        }
        if self.tags.support_override_snow_layer.contains(block) {
            return true;
        }
        self.collision_face_full(below, Direction::Up)
            || (block == self.named.snow && self.table.int(below, self.props.layers) == 8)
    }
    /// `Level.isRainingAt(pos)`.
    pub fn is_raining_at<L: LevelAccess + ?Sized>(&self, level: &L, pos: BlockPos) -> bool {
        if !level.is_raining() || level.sky_light(pos) < 15 {
            return false;
        }
        if self.motion_blocking_top(level, pos).y > pos.y {
            return false;
        }
        self.biome_settings(level, pos).is_some_and(|s| {
            s.precipitation_at(pos, sea_level(level)) == BiomePrecipitation::Rain
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_table_answers_bedrock_definition_spellings() {
        // The live server emits Bedrock definition names, not Java
        // names: snowy/dry/nether biomes must not fall through to the
        // warm-rain default.
        for name in ["ice_plains", "ice_mountains", "ice_plains_spikes"] {
            let s = fallback_biome_settings(name);
            assert_eq!(s.base_temperature, 0.0, "{name}");
            assert!(s.has_precipitation, "{name}");
        }
        assert_eq!(
            fallback_biome_settings("cold_taiga").base_temperature,
            -0.5
        );
        assert_eq!(
            fallback_biome_settings("legacy_frozen_ocean").modifier,
            TemperatureModifier::Frozen
        );
        assert_eq!(
            fallback_biome_settings("extreme_hills").base_temperature,
            0.2
        );
        for name in ["hell", "soulsand_valley", "mesa", "mesa_plateau", "desert_mutated"] {
            assert!(!fallback_biome_settings(name).has_precipitation, "{name}");
        }
        // Warm biomes keep their exact base temperature, so the
        // altitude snow line is not shifted by the 0.8 default.
        assert_eq!(fallback_biome_settings("jungle").base_temperature, 0.95);
        assert_eq!(
            fallback_biome_settings("mushroom_island").base_temperature,
            0.9
        );
        assert_eq!(fallback_biome_settings("birch_forest").base_temperature, 0.6);
    }

    #[test]
    fn fallback_table_answers_bedrock_climate_where_editions_differ() {
        // This table answers for the Bedrock server (no bundle), so
        // biomes whose Bedrock climate differs from Java's must not
        // carry the Java values: lush/dripstone caves are arid in
        // Bedrock (Java rains in both; dripstone previously fell
        // through to the 0.8 warm-rain default), and meadow/cherry
        // grove are 0.3, snowing above ~Y200 instead of Java's 0.5.
        let lush = fallback_biome_settings("lush_caves");
        assert_eq!(lush.base_temperature, 0.9);
        assert!(!lush.has_precipitation);
        assert_eq!(lush.downfall, 0.0);
        let dripstone = fallback_biome_settings("dripstone_caves");
        assert_eq!(dripstone.base_temperature, 0.2);
        assert!(!dripstone.has_precipitation);
        assert_eq!(dripstone.downfall, 0.0);
        for name in ["meadow", "cherry_grove"] {
            let s = fallback_biome_settings(name);
            assert_eq!(s.base_temperature, 0.3, "{name}");
            assert!(s.has_precipitation, "{name}");
            assert_eq!(s.downfall, 0.8, "{name}");
        }
    }
}

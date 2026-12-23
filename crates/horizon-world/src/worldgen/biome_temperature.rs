//! Biome temperature sampling and a worker-local vanilla temperature cache.
use super::{DecodeError, Object, number_text, optional, required};
use horizon_core::{
    fast_hash::FxHashMap,
    noise::{Noise, NoiseStack, SimplexNoise},
    position::BlockPos,
    random::LegacyRandom,
};
use std::{
    collections::{VecDeque, hash_map::Entry},
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemperatureModifier {
    None,
    Frozen,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precipitation {
    None,
    Rain,
    Snow,
}
#[derive(Clone, Copy, Debug)]
pub struct BiomeTemperatureSettings {
    pub base_temperature: f32,
    pub modifier: TemperatureModifier,
    pub has_precipitation: bool,
    pub downfall: f32,
}
struct TemperatureNoises {
    height: SimplexNoise,
    frozen: NoiseStack,
    info: SimplexNoise,
}
fn noises() -> &'static TemperatureNoises {
    static NOISES: OnceLock<TemperatureNoises> = OnceLock::new();
    NOISES.get_or_init(|| {
        let mut random = LegacyRandom::new(3456);
        let mut frozen = NoiseStack::builder();
        for (frequency, amplitude) in [
            (1.0, 1.0f32 / 7.0),
            (0.5, 2.0f32 / 7.0),
            (0.25, 4.0f32 / 7.0),
        ] {
            frozen.add(
                Arc::new(SimplexNoise::with_skipped_offsets(&mut random, true)),
                frequency,
                amplitude,
            );
        }
        TemperatureNoises {
            height: SimplexNoise::with_skipped_offsets(&mut LegacyRandom::new(1234), true),
            frozen: frozen.build().expect("fixed finite noise layers"),
            info: SimplexNoise::with_skipped_offsets(&mut LegacyRandom::new(2345), true),
        }
    })
}
impl TemperatureModifier {
    pub fn modify(self, position: BlockPos, base: f32) -> f32 {
        if self == Self::Frozen {
            let sources = noises();
            let x = f64::from(position.x);
            let z = f64::from(position.z);
            let frozen = f64::from(sources.frozen.get2(x * 0.05, z * 0.05) * 7.0);
            let info = f64::from(sources.info.get2(x * 0.2, z * 0.2));
            if frozen + info < 0.3 && f64::from(sources.info.get2(x * 0.09, z * 0.09)) < 0.8 {
                return 0.2;
            }
        }
        base
    }
}
impl BiomeTemperatureSettings {
    /// Decode the climate fields of a biome. Other biome fields are ignored,
    /// matching the native ClimateSettings map codec rather than the full biome.
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let float = |name| {
            number_text(required(&object, name)?)?
                .parse::<f32>()
                .map_err(|_| DecodeError::Field(name))
        };
        let modifier = match optional(&object, "temperature_modifier") {
            None => TemperatureModifier::None,
            Some(raw) => match serde_json::from_str::<String>(raw.get())?.as_str() {
                "none" => TemperatureModifier::None,
                "frozen" => TemperatureModifier::Frozen,
                _ => return Err(DecodeError::Field("temperature_modifier")),
            },
        };
        Ok(Self {
            base_temperature: float("temperature")?,
            downfall: float("downfall")?,
            has_precipitation: serde_json::from_str(required(&object, "has_precipitation")?.get())?,
            modifier,
        })
    }

    pub fn height_adjusted(self, position: BlockPos, sea_level: i32) -> f32 {
        let base = self.modifier.modify(position, self.base_temperature);
        let start = super::snow_line::height_cooling_start(sea_level);
        if position.y > start {
            // Vanilla divides the integer coordinates in double precision.
            // Going through f32 first rounds odd coordinates beyond 2^24
            // (inside the Bedrock world border) onto their even neighbour,
            // sampling the height noise an eighth of a block away.
            let variation = noises().height.get2(
                f64::from(position.x) / 8.0,
                f64::from(position.z) / 8.0,
            ) * 8.0;
            base - ((variation + position.y as f32 - start as f32) * 0.05 / 40.0)
        } else {
            base
        }
    }

    /// `Biome.getTemperature(pos, seaLevel)` without the worker cache:
    /// modifier-adjusted base temperature with height cooling above the
    /// snow line. Cached callers use [`BiomeTemperature::temperature`].
    pub fn temperature_at(self, position: BlockPos, sea_level: i32) -> f32 {
        self.height_adjusted(position, sea_level)
    }
    /// `Biome.warmEnoughToRain(pos, seaLevel)`: temperature at least 0.15.
    /// A NaN temperature is not warm, exactly as in Horizon/vanilla.
    pub fn warm_enough_to_rain_at(self, position: BlockPos, sea_level: i32) -> bool {
        warm_enough_to_rain(self.temperature_at(position, sea_level))
    }
    /// `Biome.coldEnoughToSnow(pos, seaLevel)`: the negation of
    /// [`Self::warm_enough_to_rain_at`], so NaN counts as cold (snow),
    /// not as rain.
    pub fn cold_enough_to_snow_at(self, position: BlockPos, sea_level: i32) -> bool {
        !self.warm_enough_to_rain_at(position, sea_level)
    }
    /// `Biome.getPrecipitationAt(pos, seaLevel)` for plain settings:
    /// `None` when the biome has no precipitation, else snow when cold
    /// enough, rain otherwise. The cached
    /// [`BiomeTemperature::precipitation_at`] answers identically through
    /// the same decision below.
    pub fn precipitation_at(self, position: BlockPos, sea_level: i32) -> Precipitation {
        if !self.has_precipitation {
            Precipitation::None
        } else {
            self.precipitation_for(self.temperature_at(position, sea_level))
        }
    }
    /// The one precipitation decision, shared by the plain-settings and
    /// cached queries: snow below the warm-enough threshold (NaN counts
    /// as cold), rain at or above it. Callers gate `has_precipitation`
    /// first, so a dry biome never samples a temperature.
    fn precipitation_for(self, temperature: f32) -> Precipitation {
        if warm_enough_to_rain(temperature) {
            Precipitation::Rain
        } else {
            Precipitation::Snow
        }
    }
}

/// Vanilla's `warmEnoughToRain` threshold, the single owner of the 0.15
/// comparison both the plain-settings and cached queries make.
fn warm_enough_to_rain(temperature: f32) -> bool {
    temperature >= 0.15
}

/// Keep one instance per biome per worker, matching vanilla's thread-local map.
/// Hits do not reorder entries. The packed-position key deliberately omits sea
/// level, so a cached value survives queries with a different sea level.
#[derive(Debug)]
pub struct BiomeTemperature {
    settings: BiomeTemperatureSettings,
    values: FxHashMap<i64, f32>,
    order: VecDeque<i64>,
    /// Entries kept before the oldest goes: vanilla's 1,024 ([`Self::new`]).
    limit: usize,
}
/// Vanilla's `Biome.temperatureCache` size.
const VANILLA_TEMPERATURE_CACHE: usize = 1024;
/// A generation worker's cache size ([`BiomeTemperature::for_generation`]).
pub const GENERATION_TEMPERATURE_CACHE: usize = 256;
impl BiomeTemperature {
    pub fn new(settings: BiomeTemperatureSettings) -> Self {
        // Empty until used: a decoration region makes one per biome, and
        // most biomes never ask for a temperature.
        Self::with_limit(settings, VANILLA_TEMPERATURE_CACHE)
    }
    /// A generation worker's cache: [`GENERATION_TEMPERATURE_CACHE`] entries. Within one generator the
    /// sea level never changes, so a value is a pure function of the position and the cache only saves
    /// work; a worker keeps one per biome for good, which at vanilla's size held tens of MB.
    pub fn for_generation(settings: BiomeTemperatureSettings) -> Self {
        Self::with_limit(settings, GENERATION_TEMPERATURE_CACHE)
    }
    fn with_limit(settings: BiomeTemperatureSettings, limit: usize) -> Self {
        Self {
            settings,
            values: FxHashMap::default(),
            order: VecDeque::new(),
            limit,
        }
    }
    pub fn settings(&self) -> BiomeTemperatureSettings {
        self.settings
    }
    pub fn temperature(&mut self, position: BlockPos, sea_level: i32) -> f32 {
        let key = position.pack();
        if let Some(value) = self
            .values
            .get(&key)
            .copied()
            .filter(|value| !value.is_nan())
        {
            return value;
        }
        let value = self.settings.height_adjusted(position, sea_level);
        // A cache that is still filling at 32 entries is a generation
        // worker's (or a busy decoration region's), not a one-off live
        // query: size both stores for the limit once instead of rehashing
        // and copying the order queue at every growth step on the way
        // there. One-off caches never reach the threshold, so they keep
        // the small allocation the empty-until-used constructors promise;
        // a cache that shrinks back through it (the NaN quirk below)
        // already has the capacity, so reserving again allocates nothing.
        if self.values.len() == 32 && self.limit > 32 {
            self.values.reserve(self.limit - 32);
            self.order.reserve(self.limit - 32);
        }
        // NaN is both the missing-value sentinel and a possible stored value.
        // Recomputing an existing NaN at capacity still evicts the oldest key.
        if self.values.len() >= self.limit {
            let first = self.order.pop_front().expect("full cache has entries");
            self.values.remove(&first);
        }
        match self.values.entry(key) {
            Entry::Occupied(mut entry) => {
                entry.insert(value);
            }
            Entry::Vacant(entry) => {
                entry.insert(value);
                self.order.push_back(key);
            }
        }
        value
    }
    pub fn warm_enough_to_rain(&mut self, position: BlockPos, sea_level: i32) -> bool {
        warm_enough_to_rain(self.temperature(position, sea_level))
    }
    pub fn cold_enough_to_snow(&mut self, position: BlockPos, sea_level: i32) -> bool {
        !self.warm_enough_to_rain(position, sea_level)
    }
    pub fn should_melt_frozen_ocean_iceberg_slightly(
        &mut self,
        position: BlockPos,
        sea_level: i32,
    ) -> bool {
        self.temperature(position, sea_level) > 0.1
    }
    pub fn precipitation_at(&mut self, position: BlockPos, sea_level: i32) -> Precipitation {
        if !self.settings.has_precipitation {
            Precipitation::None
        } else {
            self.settings
                .precipitation_for(self.temperature(position, sea_level))
        }
    }
    pub fn cached_temperatures(&self) -> impl ExactSizeIterator<Item = (i64, f32)> + '_ {
        self.order.iter().map(|key| (*key, self.values[key]))
    }
}

/// Fixed biome-information noise shared by temperature and placement rules.
pub fn biome_info_noise(x: f64, z: f64) -> f32 {
    noises().info.get2(x, z)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generation worker's smaller cache answers what vanilla's does, position by position, whatever it
    /// still holds: within one generator the value depends only on the position.
    #[test]
    fn a_generation_cache_answers_as_vanillas() {
        let settings = BiomeTemperatureSettings {
            base_temperature: 0.2,
            modifier: TemperatureModifier::Frozen,
            has_precipitation: true,
            downfall: 0.5,
        };
        let mut vanilla = BiomeTemperature::new(settings);
        let mut small = BiomeTemperature::for_generation(settings);
        let mut seed = 0x9e37_79b9_u32;
        for _ in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            // A small area, so positions come back after the small cache let them go.
            let at = BlockPos::new(
                (seed % 40) as i32 - 20,
                60 + (seed >> 8) as i32 % 60,
                (seed >> 16) as i32 % 40 - 20,
            );
            assert_eq!(
                small.temperature(at, 63).to_bits(),
                vanilla.temperature(at, 63).to_bits(),
                "{at:?}"
            );
        }
        assert_eq!(
            small.cached_temperatures().len(),
            GENERATION_TEMPERATURE_CACHE
        );
        assert_eq!(
            vanilla.cached_temperatures().len(),
            VANILLA_TEMPERATURE_CACHE
        );
    }

    fn settings(base_temperature: f32, has_precipitation: bool) -> BiomeTemperatureSettings {
        BiomeTemperatureSettings {
            base_temperature,
            modifier: TemperatureModifier::None,
            has_precipitation,
            downfall: 0.5,
        }
    }

    /// Horizon's `Biome.ClimateSettings` map codec: the four climate fields
    /// decode, other biome fields are ignored, a missing modifier is `none`,
    /// and an unknown modifier or a missing required field is an error.
    #[test]
    fn climate_settings_decode_from_biome_json() {
        let frozen = BiomeTemperatureSettings::from_json(
            r#"{"has_precipitation":true,"temperature":0.0,
                "temperature_modifier":"frozen","downfall":0.5,
                "effects":{},"spawners":{}}"#,
        )
        .expect("frozen ocean climate");
        assert_eq!(frozen.base_temperature, 0.0);
        assert_eq!(frozen.modifier, TemperatureModifier::Frozen);
        assert!(frozen.has_precipitation);
        assert_eq!(frozen.downfall, 0.5);

        let plain = BiomeTemperatureSettings::from_json(
            r#"{"has_precipitation":false,"temperature":2.0,"downfall":0.0}"#,
        )
        .expect("desert climate");
        assert_eq!(plain.modifier, TemperatureModifier::None);
        assert!(!plain.has_precipitation);

        assert!(BiomeTemperatureSettings::from_json(
            r#"{"has_precipitation":true,"temperature":0.5,
                "temperature_modifier":"scorched","downfall":0.5}"#
        )
        .is_err());
        assert!(BiomeTemperatureSettings::from_json(
            r#"{"has_precipitation":true,"downfall":0.5}"#
        )
        .is_err());
    }

    /// `warmEnoughToRain` / `coldEnoughToSnow` / `getPrecipitationAt`
    /// thresholds at sea level, where no height cooling applies: exactly
    /// 0.15 rains, dry biomes never precipitate, and a NaN temperature is
    /// not warm, so it snows.
    #[test]
    fn precipitation_thresholds_match_vanilla() {
        let pos = BlockPos::new(3, 63, -7);
        let mut at = |base, wet| BiomeTemperature::new(settings(base, wet));
        assert_eq!(at(0.15, true).precipitation_at(pos, 63), Precipitation::Rain);
        assert!(at(0.15, true).warm_enough_to_rain(pos, 63));
        assert_eq!(
            at(0.149, true).precipitation_at(pos, 63),
            Precipitation::Snow
        );
        assert!(at(0.149, true).cold_enough_to_snow(pos, 63));
        assert_eq!(
            at(-0.5, false).precipitation_at(pos, 63),
            Precipitation::None
        );
        assert_eq!(
            at(f32::NAN, true).precipitation_at(pos, 63),
            Precipitation::Snow
        );
        // Frozen-ocean iceberg melt is strictly above 0.1.
        assert!(!at(0.1, true).should_melt_frozen_ocean_iceberg_slightly(pos, 63));
        assert!(at(0.11, true).should_melt_frozen_ocean_iceberg_slightly(pos, 63));
    }

    /// Height cooling starts strictly above `sea_level + 17`: at the snow
    /// line the base temperature stands, and 40 blocks above it the
    /// `(variation + 40) * 0.05 / 40` term (variation within ±8) cools by
    /// 0.04..=0.06 whatever the column.
    #[test]
    fn height_cooling_starts_above_the_snow_line() {
        let warm = settings(0.8, true);
        for x in [-1000, -8, 0, 37, 4096] {
            let at_line = BlockPos::new(x, 80, -x);
            assert_eq!(warm.height_adjusted(at_line, 63), 0.8, "{at_line:?}");
            let high = BlockPos::new(x, 120, -x);
            let cooled = warm.height_adjusted(high, 63);
            assert!((0.735..=0.765).contains(&cooled), "{high:?} -> {cooled}");
        }
    }

    /// Height-noise coordinates are divided in double precision, as in
    /// vanilla: odd coordinates beyond 2^24 (inside the world border)
    /// must not round onto their even neighbour before sampling, and
    /// the plain-settings queries answer exactly as the cached ones.
    #[test]
    fn height_noise_uses_exact_far_coordinates() {
        let warm = settings(0.8, true);
        for x in [16_777_217, 29_999_999, -29_999_999] {
            let pos = BlockPos::new(x, 120, -x);
            let variation = noises().height.get2(f64::from(x) / 8.0, f64::from(-x) / 8.0) * 8.0;
            let expected = 0.8 - ((variation + 120.0 - 80.0) * 0.05 / 40.0);
            assert_eq!(warm.height_adjusted(pos, 63), expected, "{pos:?}");
            assert_eq!(warm.temperature_at(pos, 63), expected, "{pos:?}");
            assert_eq!(
                warm.precipitation_at(pos, 63),
                BiomeTemperature::new(warm).precipitation_at(pos, 63),
                "{pos:?}"
            );
            assert_eq!(
                warm.warm_enough_to_rain_at(pos, 63),
                !warm.cold_enough_to_snow_at(pos, 63),
                "{pos:?}"
            );
        }
        // A dry biome answers None without sampling, NaN base or not.
        let dry = settings(f32::NAN, false);
        assert_eq!(
            dry.precipitation_at(BlockPos::new(0, 200, 0), 63),
            Precipitation::None
        );
    }

    /// The frozen modifier only ever substitutes 0.2 for the base
    /// temperature (the open cracks in a frozen ocean); `none` is identity.
    #[test]
    fn frozen_modifier_only_substitutes_point_two() {
        for x in (-512..512).step_by(37) {
            for z in (-512..512).step_by(53) {
                let pos = BlockPos::new(x, 63, z);
                let modified = TemperatureModifier::Frozen.modify(pos, -0.5);
                assert!(modified == -0.5 || modified == 0.2, "{pos:?} -> {modified}");
                assert_eq!(TemperatureModifier::None.modify(pos, -0.5), -0.5);
            }
        }
        assert!(biome_info_noise(1.5, -2.5).is_finite());
        assert_eq!(biome_info_noise(1.5, -2.5), biome_info_noise(1.5, -2.5));
    }

    /// A cache that keeps filling past 32 entries is sized for its limit
    /// in one reserve instead of rehashing at every growth step, while a
    /// one-off cache (a single live freeze/snow query) stays small.
    #[test]
    fn a_filling_cache_reserves_its_limit_once() {
        let pos = |x| BlockPos::new(x, 63, 0);
        let mut one_off = BiomeTemperature::new(settings(0.8, true));
        assert_eq!(one_off.temperature(pos(1), 63), 0.8);
        assert!(one_off.values.capacity() < 64, "{}", one_off.values.capacity());

        let mut filling = BiomeTemperature::with_limit(settings(0.8, true), 64);
        for x in 0..33 {
            assert_eq!(filling.temperature(pos(x), 63), 0.8);
        }
        assert!(
            filling.values.capacity() >= 64,
            "{}",
            filling.values.capacity()
        );
        assert!(filling.order.capacity() >= 64, "{}", filling.order.capacity());
        // Reserving changed no answer and no eviction order.
        let keys: Vec<i64> = filling.cached_temperatures().map(|(key, _)| key).collect();
        assert_eq!(keys, (0..33).map(|x| pos(x).pack()).collect::<Vec<_>>());
    }

    /// Vanilla's `Long2FloatLinkedOpenHashMap` cache: hits do not reorder,
    /// eviction takes the oldest insertion, the key omits sea level, and
    /// recomputing a stored NaN at capacity still evicts the oldest entry
    /// even though the put itself adds nothing.
    #[test]
    fn cache_keeps_vanilla_eviction_and_key_quirks() {
        let pos = |x| BlockPos::new(x, 63, 0);
        let mut cache = BiomeTemperature::with_limit(settings(0.8, true), 3);
        for x in [1, 2, 3] {
            assert_eq!(cache.temperature(pos(x), 63), 0.8);
        }
        // A hit on the oldest entry does not save it from eviction.
        assert_eq!(cache.temperature(pos(1), 63), 0.8);
        assert_eq!(cache.temperature(pos(4), 63), 0.8);
        let keys: Vec<i64> = cache.cached_temperatures().map(|(key, _)| key).collect();
        assert_eq!(keys, [pos(2).pack(), pos(3).pack(), pos(4).pack()]);

        // The packed key omits sea level: a value cached under one sea
        // level answers queries under another, even above the snow line
        // where the uncached values would differ.
        let high = BlockPos::new(9, 200, 9);
        let mut cache = BiomeTemperature::new(settings(0.8, true));
        let cached = cache.temperature(high, 63);
        assert_ne!(cached, settings(0.8, true).height_adjusted(high, -64));
        assert_eq!(cache.temperature(high, -64), cached);

        // NaN is the missing-value sentinel, so a stored NaN recomputes;
        // at capacity that recompute evicts the oldest key first.
        let mut cache = BiomeTemperature::with_limit(settings(f32::NAN, true), 2);
        assert!(cache.temperature(pos(1), 63).is_nan());
        assert!(cache.temperature(pos(2), 63).is_nan());
        assert!(cache.temperature(pos(2), 63).is_nan());
        let keys: Vec<i64> = cache.cached_temperatures().map(|(key, _)| key).collect();
        assert_eq!(keys, [pos(2).pack()]);
    }
}

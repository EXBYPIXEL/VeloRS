//! Multi-noise biome resolution over an imported immutable parameter table.
//! Vanilla biome JSON codecs and built-in preset builders remain separate work.
//!
//! Production path (grep-verified, no cargo in this lane): mounted at
//! `worldgen.rs` `pub mod biome;`; `MultiNoiseBiomeSource`/`BiomeResolver`
//! are consumed by `biome_source::{runtime,region_selector}` and thence
//! `generator.rs` chunk biome fill, and by `src/live48/biome.rs`
//! (`BedrockBiomeSource`) via `src/biome_params.rs`; `BEDROCK_BIOME_IDS`
//! is the single id<->name owner delegated to by `src/biome_params.rs`.
//! Honest limits: `BiomeColors` is decoded/stored by `generator::data`
//! but no Bedrock output reads it yet (data-parked, see its doc), and
//! the temperature re-exports below have no caller through this module
//! yet — live weather imports `biome_temperature` directly.
use super::{
    DecodeError, Object, integer, optional, required,
    climate::{
        ClimateIndex, ClimateSampler, ClimateSearch, ClimateVolume, IndexError, Parameter,
        ParameterPoint,
    },
    density::identifier,
};
use horizon_core::density::{SampleError, SamplerContext};

/// Temperature / precipitation / downfall: Horizon's `Biome.ClimateSettings`
/// (`has_precipitation`, `temperature`, `temperature_modifier`, `downfall`)
/// and its `getTemperature` / `warmEnoughToRain` / `coldEnoughToSnow` /
/// `getPrecipitationAt` queries, harmonized to Bedrock positions. The single
/// owner of the sampled values and of the uncached settings-level queries
/// stays [`super::biome_temperature`] (modifier noise, height cooling,
/// worker cache); this section only re-exports those types under `biome`
/// for in-crate convenience. No production caller uses this path yet
/// (live weather imports `biome_temperature` directly), so the
/// re-export is crate-private until an integrator wires one.
pub(crate) use super::biome_temperature::{
    BiomeTemperature, BiomeTemperatureSettings, Precipitation, TemperatureModifier,
};

/// Identity within an immutable biome registry snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BiomeId(pub u32);

/// Bedrock numeric id <-> Horizon (Java) biome name for every
/// biome Horizon can produce, sorted by id: 63 entries, no
/// duplicate id or name. This module's names are Horizon
/// names (`minecraft:plains` etc.), so this is the mapping
/// from a resolved name to the id Bedrock chunk data carries
/// — note `windswept_gravelly_hills` is 131
/// (`extreme_hills_mutated`), never 20 (`extreme_hills_edge`,
/// which has no Horizon counterpart). Java-only End names
/// (`end_highlands`, `end_midlands`, `small_end_islands`,
/// `end_barrens`, `the_void`) have no distinct Bedrock id and
/// are deliberately absent: lookups return `None` rather
/// than collapsing them to `the_end` (9). Bedrock-only
/// hill/mutated definition ids are likewise not rows here.
/// Same for `ice_caves` (Bedrock 196): it exists in the
/// 1.26.70 Bedrock registry — the substitute table
/// (`tools/helix-sidecar/substitutes/biomes-1.26.70-to-1.21.50.tsv`)
/// carries a curated downgrade 196 -> 188 (`dripstone_caves`)
/// for 1.21.50 clients — but the Horizon bundle cannot
/// produce it: no `ice_caves` definition in
/// `worldgen-bundle/biomes.json`, no entry in
/// `worldgen-bundle/biome_parameters/overworld.json`, and no
/// row in `worldgen-bundle/geyser_biomes.json` (unlike
/// `sulfur_caves`/`dappled_forest`, present in all three).
/// A row here would claim producibility (the derived
/// overworld subset in `src/biome_params.rs` would carry
/// it) with no climate parameters or definition behind it,
/// so none is fabricated; lookups return `None` until the
/// bundle gains the biome, at which point the row and the
/// derived subset sizes land together.
/// `src/biome_params.rs` derives its overworld/nether subsets
/// from this table at compile time and delegates its Java-name
/// lookups here, so no literal duplicate row lives there.
pub static BEDROCK_BIOME_IDS: &[(i32, &str)] = &[
    (0, "ocean"),
    (1, "plains"),
    (2, "desert"),
    (3, "windswept_hills"),
    (4, "forest"),
    (5, "taiga"),
    (6, "swamp"),
    (7, "river"),
    (8, "nether_wastes"),
    (9, "the_end"),
    (11, "frozen_river"),
    (12, "snowy_plains"),
    (13, "snowy_mountains"),
    (14, "mushroom_fields"),
    (16, "beach"),
    (21, "jungle"),
    (23, "sparse_jungle"),
    (24, "deep_ocean"),
    (25, "stony_shore"),
    (26, "snowy_beach"),
    (27, "birch_forest"),
    (29, "dark_forest"),
    (30, "snowy_taiga"),
    (32, "old_growth_pine_taiga"),
    (34, "windswept_forest"),
    (35, "savanna"),
    (36, "savanna_plateau"),
    (37, "badlands"),
    (38, "wooded_badlands"),
    (40, "warm_ocean"),
    (42, "lukewarm_ocean"),
    (43, "deep_lukewarm_ocean"),
    (44, "cold_ocean"),
    (45, "deep_cold_ocean"),
    (46, "frozen_ocean"),
    (47, "deep_frozen_ocean"),
    (48, "bamboo_jungle"),
    (129, "sunflower_plains"),
    (131, "windswept_gravelly_hills"),
    (132, "flower_forest"),
    (140, "ice_spikes"),
    (155, "old_growth_birch_forest"),
    (160, "old_growth_spruce_taiga"),
    (163, "windswept_savanna"),
    (165, "eroded_badlands"),
    (178, "soul_sand_valley"),
    (179, "crimson_forest"),
    (180, "warped_forest"),
    (181, "basalt_deltas"),
    (182, "jagged_peaks"),
    (183, "frozen_peaks"),
    (184, "snowy_slopes"),
    (185, "grove"),
    (186, "meadow"),
    (187, "lush_caves"),
    (188, "dripstone_caves"),
    (189, "stony_peaks"),
    (190, "deep_dark"),
    (191, "mangrove_swamp"),
    (192, "cherry_grove"),
    (193, "pale_garden"),
    // The bundle's two newest overworld biomes (the overworld
    // parameter list targets both): Bedrock 194/195, per the
    // in-repo 1.26.70 substitute table
    // (`tools/helix-sidecar/substitutes/biomes-1.26.70-to-1.21.50.tsv`,
    // which downgrades them for 1.21.50 clients). Omitting them
    // made every name->id lookup for a produced
    // `sulfur_caves`/`dappled_forest` quart return `None`.
    (194, "sulfur_caves"),
    (195, "dappled_forest"),
    // No (196, "ice_caves") row: Bedrock-only for now, see
    // the table doc above — absence pinned by test below.
];

/// Indices into [`BEDROCK_BIOME_IDS`] sorted by biome name, built at
/// compile time from the table itself — the table stays the single
/// owner, with no second hand-written name list to drift — so name
/// lookup binary-searches instead of linearly scanning every row
/// with a string compare each. Id lookup needs no index: the table
/// is already sorted by id (pinned by test below).
const BEDROCK_BIOME_NAME_ORDER: [usize; BEDROCK_BIOME_IDS.len()] = {
    // Byte order is `str` order, which is what the binary search
    // below compares with.
    const fn name_before(a: &str, b: &str) -> bool {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        let mut i = 0;
        while i < a.len() && i < b.len() {
            if a[i] != b[i] {
                return a[i] < b[i];
            }
            i += 1;
        }
        a.len() < b.len()
    }
    let mut order = [0usize; BEDROCK_BIOME_IDS.len()];
    let mut i = 0;
    while i < order.len() {
        order[i] = i;
        i += 1;
    }
    // Insertion sort: a few dozen rows, compile time only.
    let mut i = 1;
    while i < order.len() {
        let mut j = i;
        while j > 0
            && name_before(
                BEDROCK_BIOME_IDS[order[j]].1,
                BEDROCK_BIOME_IDS[order[j - 1]].1,
            )
        {
            let moved = order[j];
            order[j] = order[j - 1];
            order[j - 1] = moved;
            j -= 1;
        }
        i += 1;
    }
    order
};

/// Bedrock numeric id for a Horizon biome name, bare
/// (`plains`) or with exactly one `minecraft:` prefix;
/// `None` for unknown or Java-only names, never a
/// substituted id.
pub fn bedrock_biome_id(name: &str) -> Option<i32> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    BEDROCK_BIOME_NAME_ORDER
        .binary_search_by(|&index| BEDROCK_BIOME_IDS[index].1.cmp(name))
        .ok()
        .map(|position| BEDROCK_BIOME_IDS[BEDROCK_BIOME_NAME_ORDER[position]].0)
}

/// Horizon biome name (bare, no namespace) for a Bedrock
/// numeric id, or `None` for ids no Horizon biome maps to.
pub fn bedrock_biome_name(id: i32) -> Option<&'static str> {
    BEDROCK_BIOME_IDS
        .binary_search_by_key(&id, |(row_id, _)| *row_id)
        .ok()
        .map(|position| BEDROCK_BIOME_IDS[position].1)
}

#[derive(Debug)]
pub enum BiomeError {
    Decode(DecodeError),
    Index(IndexError),
    Sample(SampleError),
    OutsideVolume,
}
impl std::fmt::Display for BiomeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(e) => e.fmt(f),
            Self::Index(e) => e.fmt(f),
            Self::Sample(e) => e.fmt(f),
            Self::OutsideVolume => f.write_str("biome query is outside the prepared quart volume"),
        }
    }
}
impl std::error::Error for BiomeError {}
impl From<DecodeError> for BiomeError {
    fn from(e: DecodeError) -> Self {
        Self::Decode(e)
    }
}
impl From<IndexError> for BiomeError {
    fn from(e: IndexError) -> Self {
        Self::Index(e)
    }
}
impl From<SampleError> for BiomeError {
    fn from(e: SampleError) -> Self {
        Self::Sample(e)
    }
}

#[derive(Debug)]
pub struct MultiNoiseBiomeSource {
    parameters: ClimateIndex<String>,
}
impl MultiNoiseBiomeSource {
    pub fn new(entries: Vec<(ParameterPoint, String)>) -> Result<Self, BiomeError> {
        let entries = entries
            .into_iter()
            .map(|(point, name)| Ok((point, identifier(&name)?)))
            .collect::<Result<_, DecodeError>>()?;
        Ok(Self {
            parameters: ClimateIndex::new(entries)?,
        })
    }
    /// Horizon's quantized import format, not the vanilla biome definition
    /// codec: [{"coordinates":[[min,max]; six],"offset":long,"biome":id}].
    /// Built-in numeric tables stay private and are authenticated by the runner.
    pub fn from_quantized_json(json: &str) -> Result<Self, BiomeError> {
        let input: serde_json::Value = serde_json::from_str(json).map_err(DecodeError::from)?;
        let mut entries = Vec::new();
        for entry in input
            .as_array()
            .ok_or(DecodeError::Field("biome parameter list"))?
        {
            let raw = entry["coordinates"]
                .as_array()
                .filter(|v| v.len() == 6)
                .ok_or(DecodeError::Field("climate coordinates"))?;
            let mut coordinates = [Parameter::new(0, 0); 6];
            for (coordinate, raw) in coordinates.iter_mut().zip(raw) {
                let raw = raw
                    .as_array()
                    .filter(|v| v.len() == 2)
                    .ok_or(DecodeError::Field("climate interval"))?;
                *coordinate = Parameter::new(
                    raw[0]
                        .as_i64()
                        .ok_or(DecodeError::Field("climate minimum"))?,
                    raw[1]
                        .as_i64()
                        .ok_or(DecodeError::Field("climate maximum"))?,
                );
            }
            let offset = entry["offset"]
                .as_i64()
                .ok_or(DecodeError::Field("climate offset"))?;
            let biome = entry["biome"]
                .as_str()
                .ok_or(DecodeError::Field("biome identifier"))?;
            entries.push((
                ParameterPoint {
                    coordinates,
                    offset,
                },
                biome.to_owned(),
            ));
        }
        Self::new(entries)
    }
    pub fn parameters(&self) -> &ClimateIndex<String> {
        &self.parameters
    }
    pub fn resolver<'a>(&'a self, climate: &'a ClimateSampler) -> BiomeResolver<'a> {
        BiomeResolver {
            climate,
            search: self.parameters.searcher(),
        }
    }
}
#[derive(Debug)]
pub struct BiomeResolver<'a> {
    climate: &'a ClimateSampler,
    search: ClimateSearch<'a, String>,
}
impl<'a> BiomeResolver<'a> {
    pub fn sample(
        &mut self,
        context: &mut SamplerContext,
        quart: [i32; 3],
    ) -> Result<&'a str, BiomeError> {
        Ok(self
            .search
            .find(self.climate.sample(context, quart)?)?
            .as_str())
    }
    pub fn prepare_volume(
        &self,
        context: &mut SamplerContext,
        minimum: [i32; 3],
        extents: [i32; 3],
    ) -> Result<ClimateVolume, BiomeError> {
        Ok(self.climate.sample_volume(context, minimum, extents)?)
    }
    pub(crate) fn prepare_volume_with_buffers(
        &self,
        context: &mut SamplerContext,
        minimum: [i32; 3],
        extents: [i32; 3],
        storage: &mut [Vec<f32>; 6],
    ) -> Result<ClimateVolume, BiomeError> {
        Ok(self
            .climate
            .sample_volume_with_buffers(context, minimum, extents, storage)?)
    }
    /// Query order shares the same previous-leaf state as scalar resolution.
    pub fn sample_prepared(
        &mut self,
        volume: &ClimateVolume,
        quart: [i32; 3],
    ) -> Result<&'a str, BiomeError> {
        let target = volume.target(quart).ok_or(BiomeError::OutsideVolume)?;
        Ok(self.search.find(target)?.as_str())
    }
}

// ---- Biome colors (Horizon `BiomeSpecialEffects`) ----

/// Horizon's `GrassColorModifier`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GrassColorModifier {
    #[default]
    None,
    DarkForest,
    Swamp,
}
impl GrassColorModifier {
    /// `modifyColor(x, z, color)`; `swamp_noise` is Horizon's biome-info
    /// noise sampled at `(x * 0.0225, z * 0.0225)` (only Swamp reads it),
    /// supplied by the caller so the noise keeps its single owner in
    /// `biome_temperature`.
    pub fn modify(self, color: i32, swamp_noise: f64) -> i32 {
        match self {
            Self::None => color,
            // ((color & 0xFEFEFE) + 0x28340A) / 2
            Self::DarkForest => ((color & 16_711_422) + 2_634_762) / 2,
            Self::Swamp => {
                if swamp_noise < -0.1 {
                    5_011_004
                } else {
                    6_975_545
                }
            }
        }
    }
}

/// The color fields of Horizon's `BiomeSpecialEffects`, the single owner of
/// biome water/fog/sky/grass/foliage colors. Honest limit: these are
/// decoded and stored per biome by `generator::data`, but no Bedrock
/// output path reads them yet — the client takes biome rendering from
/// the shipped BiomeDefinitionList blob — so this section is
/// data-parked, not output-live, until that blob is generated from
/// these values. Defaults are the Horizon
/// builder defaults; grass/foliage fall back to the temperature/downfall
/// colormap value the caller samples, exactly as Horizon falls back to
/// `GrassColor.get` / `FoliageColor.get` when no override is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BiomeColors {
    pub fog_color: i32,
    pub water_color: i32,
    pub water_fog_color: i32,
    pub sky_color: i32,
    pub foliage_color_override: Option<i32>,
    pub dry_foliage_color_override: Option<i32>,
    pub grass_color_override: Option<i32>,
    pub grass_color_modifier: GrassColorModifier,
}
impl Default for BiomeColors {
    fn default() -> Self {
        Self {
            fog_color: 12_638_463,
            water_color: 4_159_204,
            water_fog_color: 329_011,
            sky_color: 7_907_327,
            foliage_color_override: None,
            dry_foliage_color_override: None,
            grass_color_override: None,
            grass_color_modifier: GrassColorModifier::None,
        }
    }
}
impl BiomeColors {
    /// Decode the `effects` object of a biome JSON. Absent `effects` yields
    /// the builder defaults. In the current Horizon bundle the effects
    /// object carries only `water_color` (required, present in all 67
    /// shipped biomes) plus optional foliage/dry-foliage/grass/modifier:
    /// fog, water-fog and sky moved to environment attributes
    /// (`visual/fog_color`, `visual/water_fog_color`, `visual/sky_color`,
    /// owned by `environment_attributes`), so those three are optional
    /// here and fall back to the builder defaults when absent, while an
    /// older effects object that still spells them keeps decoding.
    /// Colors use Horizon's `STRING_RGB_VEC3_COLOR` codec: an integer, a
    /// `"#RRGGBB"` string (exactly six digits; an alpha byte is not part of
    /// this codec and is rejected, not masked away), or `[r, g, b]` float
    /// channels. All three land in the same packed-RGB `i32` the defaults
    /// and the integer form already carry.
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        // Horizon's codec defaults only *absent* optional fields; an
        // explicit JSON null is a present value its effects/color/
        // modifier codecs reject. `optional` cannot tell the two
        // apart, so a null here would silently fall back to the
        // builder defaults / no override and render different colors
        // instead of failing the biome definition (the same guard
        // `decode_noise` applies to its optional fields).
        if object
            .get("effects")
            .is_some_and(|raw| raw.get() == "null")
        {
            return Err(DecodeError::Field("effects"));
        }
        let Some(raw) = optional(&object, "effects") else {
            return Ok(Self::default());
        };
        let effects: Object = serde_json::from_str(raw.get())?;
        for name in [
            "fog_color",
            "water_color",
            "water_fog_color",
            "sky_color",
            "foliage_color",
            "dry_foliage_color",
            "grass_color",
            "grass_color_modifier",
        ] {
            if effects.get(name).is_some_and(|raw| raw.get() == "null") {
                return Err(DecodeError::Field(name));
            }
        }
        let color = |name: &'static str| -> Result<i32, DecodeError> {
            decode_color(required(&effects, name)?, name)
        };
        let override_color = |name: &'static str| -> Result<Option<i32>, DecodeError> {
            optional(&effects, name)
                .map(|raw| decode_color(raw, name))
                .transpose()
        };
        let grass_color_modifier = match optional(&effects, "grass_color_modifier") {
            None => GrassColorModifier::None,
            Some(raw) => match serde_json::from_str::<String>(raw.get())?.as_str() {
                "none" => GrassColorModifier::None,
                "dark_forest" => GrassColorModifier::DarkForest,
                "swamp" => GrassColorModifier::Swamp,
                _ => return Err(DecodeError::Field("grass_color_modifier")),
            },
        };
        let defaults = Self::default();
        Ok(Self {
            fog_color: override_color("fog_color")?.unwrap_or(defaults.fog_color),
            water_color: color("water_color")?,
            water_fog_color: override_color("water_fog_color")?
                .unwrap_or(defaults.water_fog_color),
            sky_color: override_color("sky_color")?.unwrap_or(defaults.sky_color),
            foliage_color_override: override_color("foliage_color")?,
            dry_foliage_color_override: override_color("dry_foliage_color")?,
            grass_color_override: override_color("grass_color")?,
            grass_color_modifier,
        })
    }
    /// Horizon's `getGrassColor(x, z)`: override, else the colormap color
    /// run through the grass color modifier.
    pub fn grass_color(self, colormap_color: i32, swamp_noise: f64) -> i32 {
        match self.grass_color_override {
            Some(color) => color,
            None => self.grass_color_modifier.modify(colormap_color, swamp_noise),
        }
    }
    /// Horizon's `getFoliageColor()`: override, else the colormap color.
    pub fn foliage_color(self, colormap_color: i32) -> i32 {
        self.foliage_color_override.unwrap_or(colormap_color)
    }
    /// Dry-foliage counterpart of [`Self::foliage_color`]: the
    /// `dry_foliage_color` override, else the caller's colormap color.
    pub fn dry_foliage_color(self, colormap_color: i32) -> i32 {
        self.dry_foliage_color_override.unwrap_or(colormap_color)
    }
}
fn decode_color(
    raw: &serde_json::value::RawValue,
    name: &'static str,
) -> Result<i32, DecodeError> {
    let text = raw.get().trim();
    if text.starts_with('"') {
        // `ExtraCodecs.hexColor(6)`: `#` plus exactly six UTF-16 units,
        // then `Integer.parseUnsignedInt(rest, 16)` — the single owner in
        // `horizon_core::text`, as in `environment_attributes`. Decoding
        // the JSON string first (instead of stripping quotes off the raw
        // text) and delegating the digit parse means the spellings Java
        // accepts load here too: a `+`-signed rest (`#+c0d8f`), fullwidth
        // digits, and `\uXXXX` escapes. The eight-digit ARGB form belongs
        // to `STRING_ARGB_VEC4_COLOR`, which biome effects do not use;
        // masking its alpha off would silently accept a color the
        // Horizon codec rejects, so the unit count stays exact.
        let hex: String =
            serde_json::from_str(text).map_err(|_| DecodeError::Field(name))?;
        let digits = hex.strip_prefix('#').ok_or(DecodeError::Field(name))?;
        if digits.encode_utf16().count() != 6 {
            return Err(DecodeError::Field(name));
        }
        return horizon_core::text::parse_java_unsigned_integer_radix(digits, 16)
            .map(|value| value as i32)
            .ok_or(DecodeError::Field(name));
    }
    if text.starts_with('[') {
        // The `[r, g, b]` arm: exactly three float channels, each through
        // `ARGB.as8BitChannel` (floor of `channel * 255`, masked to a byte,
        // not clamped), packed as RGB with no alpha byte, matching the
        // integer/string arms and the builder defaults.
        let channels: Vec<f32> =
            serde_json::from_str(text).map_err(|_| DecodeError::Field(name))?;
        let [red, green, blue] = match channels.as_slice() {
            [red, green, blue] => [*red, *green, *blue],
            _ => return Err(DecodeError::Field(name)),
        };
        // Single owner: horizon_core::color::as_8bit_channel, now
        // ungated and production-safe, so the array arm decodes in
        // production exactly as in tests (no local copy).
        let byte = horizon_core::color::as_8bit_channel;
        return Ok((byte(red) << 16) | (byte(green) << 8) | byte(blue));
    }
    integer(raw).map(|value| value & 0xFF_FFFF)
}

#[cfg(test)]
mod biome_color_tests {
    use super::BiomeColors;

    fn effects(fog: &str) -> String {
        format!(
            r#"{{"effects":{{"fog_color":{fog},"water_color":4159204,"water_fog_color":329011,"sky_color":7907327}}}}"#
        )
    }

    #[test]
    fn string_rgb_vec3_color_forms_agree() {
        // Integer, `#RRGGBB`, and `[r, g, b]` are one codec: the same
        // color in any form decodes to the same packed RGB.
        let int = BiomeColors::from_json(&effects("12638463")).unwrap();
        let hex = BiomeColors::from_json(&effects(r##""#c0d8ff""##)).unwrap();
        let vec = BiomeColors::from_json(&effects("[0.7529412,0.84705883,1.0]")).unwrap();
        assert_eq!(int.fog_color, 0xC0_D8FF);
        assert_eq!(hex.fog_color, int.fog_color);
        assert_eq!(vec.fog_color, int.fog_color);
        // The builder default fog is that same color.
        assert_eq!(BiomeColors::default().fog_color, int.fog_color);
    }

    #[test]
    fn array_rgb_color_masks_out_of_range_channels() {
        // Regression: the `[r, g, b]` arm must decode through the
        // ungated `horizon_core::color::as_8bit_channel` in production
        // too, not refuse outside `cfg(test)`. Channels floor-and-mask
        // (`2.0 -> 254`, `-0.001 -> 255`, `0.5 -> 127`), never clamp.
        let vec = BiomeColors::from_json(&effects("[2.0,-0.001,0.5]")).unwrap();
        assert_eq!(vec.fog_color, 0xFE_FF7F);
    }

    #[test]
    fn argb_string_and_wrong_channel_counts_are_rejected() {
        // Eight digits is the ARGB codec, not biome effects' RGB one:
        // reject instead of masking the alpha byte away.
        assert!(BiomeColors::from_json(&effects(r##""#ffc0d8ff""##)).is_err());
        // Java `hexColor` spellings the old ASCII duplicate rejected:
        // `+`-signed rest, fullwidth digits, and a `\uXXXX`-escaped `#`
        // all decode through the single `horizon_core::text` owner.
        let signed = BiomeColors::from_json(&effects(r##""#+c0d8f""##)).unwrap();
        assert_eq!(signed.fog_color, 0x0C_0D8F);
        let fullwidth =
            BiomeColors::from_json(&effects("\"#\u{ff43}\u{ff10}\u{ff44}\u{ff18}\u{ff46}\u{ff46}\""))
                .unwrap();
        assert_eq!(fullwidth.fog_color, 0xC0_D8FF);
        let escaped = BiomeColors::from_json(&effects(r##""\u0023c0d8ff""##)).unwrap();
        assert_eq!(escaped.fog_color, 0xC0_D8FF);
        // A `-` sign is never an unsigned spelling.
        assert!(BiomeColors::from_json(&effects(r##""#-c0d8f""##)).is_err());
        assert!(BiomeColors::from_json(&effects("[1.0,0.0]")).is_err());
        assert!(BiomeColors::from_json(&effects("[1.0,0.0,0.0,1.0]")).is_err());
        assert!(BiomeColors::from_json(&effects(r#""c0d8ff""#)).is_err());
    }

    #[test]
    fn current_bundle_effects_shape_decodes() {
        // The shipped bundle's effects carry water/foliage/dry-foliage/
        // grass/modifier only (fog/water-fog/sky are environment
        // attributes now); that shape must decode, with the moved
        // colors at their builder defaults, not fail as missing fields.
        // Fixture is mangrove_swamp's shipped effects object verbatim.
        let colors = BiomeColors::from_json(
            r##"{"effects":{"dry_foliage_color":"#7b5334","foliage_color":"#8db127","grass_color_modifier":"swamp","water_color":"#3a7a6a"}}"##,
        )
        .unwrap();
        assert_eq!(colors.water_color, 0x3A_7A6A);
        assert_eq!(colors.foliage_color_override, Some(0x8D_B127));
        assert_eq!(colors.dry_foliage_color_override, Some(0x7B_5334));
        assert_eq!(colors.dry_foliage_color(123), 0x7B_5334);
        assert_eq!(colors.grass_color_override, None);
        let defaults = BiomeColors::default();
        assert_eq!(colors.fog_color, defaults.fog_color);
        assert_eq!(colors.water_fog_color, defaults.water_fog_color);
        assert_eq!(colors.sky_color, defaults.sky_color);
        // Water stays required, and no dry-foliage override falls back.
        assert!(BiomeColors::from_json(r#"{"effects":{}}"#).is_err());
        assert_eq!(defaults.dry_foliage_color(123), 123);
    }

    #[test]
    fn explicit_null_effects_fields_are_rejected_not_defaulted() {
        // Absent optional fields default; explicit nulls are present
        // values Horizon's codec rejects, never a silent default.
        assert_eq!(
            BiomeColors::from_json("{}").unwrap(),
            BiomeColors::default()
        );
        assert!(BiomeColors::from_json(r#"{"effects":null}"#).is_err());
        assert!(
            BiomeColors::from_json(r#"{"effects":{"water_color":null}}"#).is_err()
        );
        for field in [
            "fog_color",
            "water_fog_color",
            "sky_color",
            "foliage_color",
            "dry_foliage_color",
            "grass_color",
            "grass_color_modifier",
        ] {
            let json =
                format!(r#"{{"effects":{{"water_color":4159204,"{field}":null}}}}"#);
            assert!(BiomeColors::from_json(&json).is_err(), "{field}");
        }
    }

    #[test]
    fn bedrock_table_is_sorted_unique_and_round_trips() {
        use super::{BEDROCK_BIOME_IDS, bedrock_biome_id, bedrock_biome_name};
        assert_eq!(BEDROCK_BIOME_IDS.len(), 63);
        for pair in BEDROCK_BIOME_IDS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "ids strictly sorted");
        }
        for (id, name) in BEDROCK_BIOME_IDS {
            assert_eq!(bedrock_biome_id(name), Some(*id), "{name}");
            assert_eq!(
                bedrock_biome_id(&format!("minecraft:{name}")),
                Some(*id),
                "{name}"
            );
            assert_eq!(bedrock_biome_name(*id), Some(*name));
            assert_eq!(
                BEDROCK_BIOME_IDS.iter().filter(|(_, n)| n == name).count(),
                1,
                "duplicate name {name}"
            );
        }
        // Java-only End names and Bedrock-only variants never collapse.
        for absent in ["end_highlands", "the_void", "extreme_hills_edge"] {
            assert_eq!(bedrock_biome_id(absent), None, "{absent}");
        }
        assert_eq!(bedrock_biome_id("windswept_gravelly_hills"), Some(131));
        // Bundle-produced overworld biomes past the 1.21.50 id run.
        assert_eq!(bedrock_biome_id("minecraft:sulfur_caves"), Some(194));
        assert_eq!(bedrock_biome_id("minecraft:dappled_forest"), Some(195));
        assert_eq!(bedrock_biome_name(194), Some("sulfur_caves"));
        assert_eq!(bedrock_biome_name(195), Some("dappled_forest"));
        // `ice_caves` (196) is in the 1.26.70 substitute
        // table (curated downgrade to 188) but the bundle
        // has no definition/climate for it, so this owner
        // table deliberately has no row: never resolve it
        // to a fabricated or substituted id. If the bundle
        // gains `ice_caves`, this pin fails and the row
        // (plus derived subset sizes) must land for real.
        assert_eq!(bedrock_biome_id("ice_caves"), None);
        assert_eq!(bedrock_biome_id("minecraft:ice_caves"), None);
        assert_eq!(bedrock_biome_name(196), None);
        assert_eq!(bedrock_biome_id("other:plains"), None);
        assert_eq!(bedrock_biome_id("minecraft:minecraft:plains"), None);
        assert_eq!(bedrock_biome_name(20), None);
    }

    #[test]
    fn bedrock_lookups_binary_search_boundaries() {
        use super::{
            BEDROCK_BIOME_IDS, BEDROCK_BIOME_NAME_ORDER, bedrock_biome_id, bedrock_biome_name,
        };
        // The compile-time name index is a strictly name-sorted
        // permutation of the table rows: no row dropped, duplicated,
        // or left out of order for the binary search to miss.
        let mut seen = BEDROCK_BIOME_NAME_ORDER;
        seen.sort_unstable();
        assert_eq!(seen, std::array::from_fn(|index| index));
        for pair in BEDROCK_BIOME_NAME_ORDER.windows(2) {
            assert!(
                BEDROCK_BIOME_IDS[pair[0]].1 < BEDROCK_BIOME_IDS[pair[1]].1,
                "name index strictly sorted"
            );
        }
        // Alphabetical ends of the table resolve, bare and prefixed.
        assert_eq!(bedrock_biome_id("badlands"), Some(37));
        assert_eq!(bedrock_biome_id("minecraft:wooded_badlands"), Some(38));
        // Absent names sorting before, between, and after real rows
        // (plus empty / prefix-only) stay `None`, never a neighbour.
        for absent in ["", "minecraft:", "aardvark", "plains2", "zzzz"] {
            assert_eq!(bedrock_biome_id(absent), None, "{absent:?}");
        }
        // Id ends resolve; gaps and extremes stay `None`.
        assert_eq!(bedrock_biome_name(0), Some("ocean"));
        assert_eq!(bedrock_biome_name(195), Some("dappled_forest"));
        for absent in [i32::MIN, -1, 10, 15, 49, 128, 196, 197, i32::MAX] {
            assert_eq!(bedrock_biome_name(absent), None, "{absent}");
        }
    }

    #[test]
    fn settings_precipitation_matches_horizon_edges() {
        use super::{BiomeTemperatureSettings, Precipitation, TemperatureModifier};
        use horizon_core::position::BlockPos;
        let settings = |base_temperature, has_precipitation| BiomeTemperatureSettings {
            base_temperature,
            modifier: TemperatureModifier::None,
            has_precipitation,
            downfall: 0.5,
        };
        let pos = BlockPos::new(0, 64, 0);
        assert_eq!(settings(0.8, true).precipitation_at(pos, 63), Precipitation::Rain);
        assert_eq!(settings(0.0, true).precipitation_at(pos, 63), Precipitation::Snow);
        assert_eq!(settings(0.8, false).precipitation_at(pos, 63), Precipitation::None);
        // NaN is not warm, so it snows rather than rains.
        assert!(!settings(f32::NAN, true).warm_enough_to_rain_at(pos, 63));
        assert_eq!(
            settings(f32::NAN, true).precipitation_at(pos, 63),
            Precipitation::Snow
        );
    }

    #[test]
    fn grass_modifier_and_overrides_match_horizon() {
        use super::{BiomeColors, GrassColorModifier};
        assert_eq!(GrassColorModifier::None.modify(0x91_BD59, 0.0), 0x91_BD59);
        assert_eq!(
            GrassColorModifier::DarkForest.modify(0x91_BD59, 0.0),
            ((0x91_BD59 & 0xFE_FEFE) + 0x28_340A) / 2
        );
        assert_eq!(GrassColorModifier::Swamp.modify(0, -0.2), 5_011_004);
        assert_eq!(GrassColorModifier::Swamp.modify(0, 0.0), 6_975_545);
        let mut colors = BiomeColors::default();
        colors.grass_color_override = Some(7);
        colors.foliage_color_override = Some(9);
        assert_eq!(colors.grass_color(123, -1.0), 7);
        assert_eq!(colors.foliage_color(123), 9);
    }
}

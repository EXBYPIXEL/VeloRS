//! Bedrock boundary for vendored Horizon `material_extensions`
//! (eroded-badlands hoodoo pillars + frozen-ocean icebergs).
//!
//! LIVE (G4 wave, 2026-12-16; no cargo this lane, NOT
//! phone-verified): production surface is exactly
//! [`root_positional`], [`vanilla_noises`] and
//! [`melts_frozen_ocean`]. `worldgen::Gen::with_options`
//! feeds root+noises into `live48::material_stage::
//! extensions`, stored as `Gen::surface_extensions` and run
//! inside the `material_stage::build_surface` walk in
//! `Gen::generate`, which runs both hooks internally per
//! column; `root_positional(seed)` is also the walk root
//! and the carving root. `WalkQueries::melts_frozen_ocean`
//! in worldgen delegates to [`melts_frozen_ocean`] (the
//! duplicated settings literal there is deleted; settings
//! single-owner here, thread-local cached temperature).
//! Local decorate_chunk iceberg disc is deleted, so
//! pillars/icebergs stamp once, via the walk.
//!
//! The name-column wrapper (`BedrockMaterialExtensions`,
//! `BedrockColumn`/`MapColumn`/`FnColumn`,
//! `minimum_surface_y`, `applies_*`, sentinel table) is
//! test-only (`g4-tests`): wiring its per-column hooks on
//! top of the walk would double-stamp, and its sentinel
//! ids differ from material_stage's table. Kept as tested
//! reference seam, not production surface.
//!
//! Vendored real API (crates/horizon-world/src/worldgen/
//! material_extensions.rs, 229 lines): `MaterialExtensions::
//! new(random: P: PositionalRandom, blocks: ExtensionBlocks
//! {default,water,packed_ice,snow}, noises: ExtensionNoises
//! {badlands_surface,badlands_pillar,badlands_roof,
//! iceberg_surface,iceberg_pillar,iceberg_roof}, sea_level)`,
//! `.eroded_badlands(column,x,z,surface_y,min_y)`,
//! `.frozen_ocean(column,&mut BiomeTemperature,[x,z],
//! surface_y,minimum_surface_y)` and the deferred-melt form
//! `.frozen_ocean_with_melt(column,[x,z],surface_y,
//! minimum_surface_y, melt: FnOnce(BlockPos,i32)->Result<bool>)`.
//! `MaterialColumn` is the read/write seam (block/set_block/
//! is_air/same_block, provider order preserved). In the walk
//! (vendored `material_stage::build_columns` order, mirrored
//! by live48 material_stage): per column, biome at
//! `original_top` (= WorldSurfaceWg first-available, top
//! block y + 1); eroded_badlands hook BEFORE the
//! surface-rule walk (surface_y=original_top, min_y=chunk
//! min), then the walk, then frozen_ocean/
//! deep_frozen_ocean hook AFTER the walk with
//! surface_y=original_top (pre-walk top) and
//! minimum_surface_y = floor(preliminary_surface_level)
//! + surface_depth - 8. Pillar writes are the default block
//! (stone) pre-surface, so the walk skins them; iceberg
//! writes are packed_ice/snow with the biome melt predicate.
//!
//! This file's live contribution is exactly the binding
//! vendored `generator.rs` makes: root = Xoroshiro(seed)
//! .splitter() (same root worldgen's MaterialSurface/
//! MaterialConditions already use), blocks default=stone
//! (settings.default_block), water, packed_ice, snow_block
//! (bound in material_stage::extensions, Bedrock name
//! `minecraft:snow`), noises minecraft:{badlands_surface,
//! badlands_pillar,badlands_pillar_roof,iceberg_surface,
//! iceberg_pillar,iceberg_pillar_roof} from named streams
//! split_string("minecraft:<name>"), firstOctave surface/
//! roof -4, pillar -3, amplitudes [1,1,1,1] — re-checked
//! pass3/pass4 against vendored generator.rs noise binding +
//! its noise_def table (same names/octaves). All pillar/
//! iceberg shape, height, snow-cap and melt math is
//! Horizon's; the only local code is this binding plus the
//! unused name<->sentinel classification below.
//!
//! Remaining honest gaps: amplitudes/datapack values not
//! BDS-diffed in this lane (golden hashes move by design,
//! re-pin from actuals); no cargo run in this lane
//! (bh-test-full2.log showed the then-14 tests ok; pass6
//! added sea-level-clamp + settings single-source tests,
//! pass7 the melt-helper cache test, 17 total, unrun
//! here); phone check by EXBY still owed before any
//! vanilla claim.

#[cfg(all(test, feature = "g4-tests"))]
use std::collections::BTreeMap;
#[cfg(all(test, feature = "g4-tests"))]
use std::convert::Infallible;
use std::sync::Arc;

use horizon_core::noise::Noise;
use horizon_core::position::BlockPos;
use horizon_core::random::XoroshiroPositionalRandom;
#[cfg(all(test, feature = "g4-tests"))]
use horizon_world::registry::BlockStateId;
use horizon_world::worldgen::biome_temperature::{
    BiomeTemperature, BiomeTemperatureSettings, TemperatureModifier,
};
use horizon_world::worldgen::material_extensions::ExtensionNoises;
#[cfg(all(test, feature = "g4-tests"))]
use horizon_world::worldgen::material_extensions::{
    ExtensionBlocks, MaterialColumn, MaterialExtensions,
};

#[cfg(all(test, feature = "g4-tests"))]
pub use horizon_world::worldgen::material_extensions::ExtensionError;

/// Writes one hook made, in vendored provider order:
/// `(y, bedrock block name)`. Already applied to the column
/// passed in; returned so the caller can re-skin (eroded)
/// or count/log without re-reading the column.
#[cfg(all(test, feature = "g4-tests"))]
pub type ExtensionWrites = Vec<(i32, &'static str)>;
#[cfg(all(test, feature = "g4-tests"))]
pub type ExtensionResult = Result<ExtensionWrites, ExtensionError<Infallible>>;

/// Bedrock column seam: names in, names out. Reads must see
/// earlier writes from the same hook (vendored semantics:
/// the frozen hook re-reads each cell, the eroded hook
/// scans then fills). Out-of-height reads are the caller's
/// vanilla choice (air above, whatever below min_y); writes
/// outside the generation height must be clipped by the
/// caller, as the vendored chunk adapter does.
#[cfg(all(test, feature = "g4-tests"))]
pub trait BedrockColumn {
    fn block_name(&mut self, y: i32) -> &str;
    fn set_block_name(&mut self, y: i32, name: &'static str);
}

/// Closure adapter for chunk/overlay-backed columns.
#[cfg(all(test, feature = "g4-tests"))]
pub struct FnColumn<R, W> {
    pub read: R,
    pub write: W,
}
#[cfg(all(test, feature = "g4-tests"))]
impl<R, W> BedrockColumn for FnColumn<R, W>
where
    R: FnMut(i32) -> &'static str,
    W: FnMut(i32, &'static str),
{
    fn block_name(&mut self, y: i32) -> &str {
        (self.read)(y)
    }
    fn set_block_name(&mut self, y: i32, name: &'static str) {
        (self.write)(y, name)
    }
}

/// Sparse name column (air where unset); tests and any
/// overlay-first integration.
#[derive(Clone, Debug, Default)]
#[cfg(all(test, feature = "g4-tests"))]
pub struct MapColumn {
    pub blocks: BTreeMap<i32, &'static str>,
}
#[cfg(all(test, feature = "g4-tests"))]
impl MapColumn {
    pub fn new() -> Self {
        Self::default()
    }
    /// Fill `lo..=hi` inclusive. A reversed range
    /// (`lo > hi`) is a no-op; the caller sizes the range
    /// (one map entry per y), so keep it generation-height
    /// bounded.
    pub fn fill(&mut self, lo: i32, hi: i32, name: &'static str) {
        for y in lo..=hi {
            self.blocks.insert(y, name);
        }
    }
    pub fn get(&self, y: i32) -> &'static str {
        self.blocks.get(&y).copied().unwrap_or("minecraft:air")
    }
}
#[cfg(all(test, feature = "g4-tests"))]
impl BedrockColumn for MapColumn {
    fn block_name(&mut self, y: i32) -> &str {
        self.get(y)
    }
    fn set_block_name(&mut self, y: i32, name: &'static str) {
        self.blocks.insert(y, name);
    }
}

// Sentinel ids, boundary only (cf. worldgen clay-band 0..=6).
#[cfg(all(test, feature = "g4-tests"))]
const AIR: BlockStateId = BlockStateId(0);
#[cfg(all(test, feature = "g4-tests"))]
const DEFAULT: BlockStateId = BlockStateId(1); // stone
#[cfg(all(test, feature = "g4-tests"))]
const WATER: BlockStateId = BlockStateId(2);
#[cfg(all(test, feature = "g4-tests"))]
const PACKED_ICE: BlockStateId = BlockStateId(3);
#[cfg(all(test, feature = "g4-tests"))]
const SNOW: BlockStateId = BlockStateId(4);
#[cfg(all(test, feature = "g4-tests"))]
const OTHER: BlockStateId = BlockStateId(5);

#[cfg(all(test, feature = "g4-tests"))]
fn classify(name: &str) -> BlockStateId {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "air" | "cave_air" | "void_air" => AIR,
        "stone" => DEFAULT,
        "water" | "flowing_water" => WATER,
        "packed_ice" => PACKED_ICE,
        "snow" | "snow_block" => SNOW,
        _ => OTHER,
    }
}
#[cfg(all(test, feature = "g4-tests"))]
fn sentinel_name(state: BlockStateId) -> &'static str {
    // The donor hooks only ever write default/packed_ice/
    // snow; AIR/OTHER reaching here means the donor grew a
    // new write the sentinel table cannot name. Fail loud
    // in debug/test builds instead of silently stamping
    // air over a column in release.
    debug_assert!(
        matches!(state, DEFAULT | WATER | PACKED_ICE | SNOW | AIR),
        "donor wrote unnameable sentinel {state:?}"
    );
    match state {
        DEFAULT => "minecraft:stone",
        WATER => "minecraft:water",
        PACKED_ICE => "minecraft:packed_ice",
        SNOW => "minecraft:snow",
        _ => "minecraft:air",
    }
}

#[cfg(all(test, feature = "g4-tests"))]
struct SentinelColumn<'a> {
    inner: &'a mut dyn BedrockColumn,
    writes: ExtensionWrites,
}
#[cfg(all(test, feature = "g4-tests"))]
impl MaterialColumn for SentinelColumn<'_> {
    type Error = Infallible;
    fn block(&mut self, y: i32) -> Result<BlockStateId, Infallible> {
        Ok(classify(self.inner.block_name(y)))
    }
    fn set_block(&mut self, y: i32, state: BlockStateId) -> Result<(), Infallible> {
        let name = sentinel_name(state);
        self.inner.set_block_name(y, name);
        self.writes.push((y, name));
        Ok(())
    }
    fn is_air(&self, state: BlockStateId) -> bool {
        state == AIR
    }
    fn same_block(&self, left: BlockStateId, right: BlockStateId) -> bool {
        left == right
    }
}

/// Vanilla datapack noise params: (name, firstOctave).
/// Amplitudes are [1,1,1,1] for all six.
const NOISE_PARAMS: [(&str, i32); 6] = [
    ("badlands_surface", -4),
    ("badlands_pillar", -3),
    ("badlands_pillar_roof", -4),
    ("iceberg_surface", -4),
    ("iceberg_pillar", -3),
    ("iceberg_pillar_roof", -4),
];

/// The six extension noises on the vanilla root positional
/// factory for `seed`, bound exactly as vendored
/// `generator.rs` binds them (named streams, parity stacks
/// via `vanilla_noise::NormalNoise`). PRODUCTION-LIVE:
/// `worldgen::Gen::with_options` -> `material_stage::
/// extensions` -> the `build_surface` walk (see header).
pub fn vanilla_noises(seed: i64) -> ExtensionNoises {
    let splitter = crate::vanilla_noise::Xoroshiro::from_seed(seed).splitter();
    let make = |i: usize| -> Arc<dyn Noise> {
        let (name, first_octave) = NOISE_PARAMS[i];
        Arc::new(
            crate::vanilla_noise::NormalNoise::new(
                &mut splitter.split_string(&format!("minecraft:{name}")),
                first_octave,
                &[1.0, 1.0, 1.0, 1.0],
            )
            .horizon()
            .clone(),
        )
    };
    ExtensionNoises {
        badlands_surface: make(0),
        badlands_pillar: make(1),
        badlands_roof: make(2),
        iceberg_surface: make(3),
        iceberg_pillar: make(4),
        iceberg_roof: make(5),
    }
}

/// Root positional factory for `seed` (vanilla RandomState
/// root; same root worldgen's material worker already uses).
/// PRODUCTION-LIVE: extension root + walk root in worldgen.
pub fn root_positional(seed: i64) -> XoroshiroPositionalRandom {
    *crate::vanilla_noise::Xoroshiro::from_seed(seed)
        .splitter()
        .horizon()
}

/// Frozen-ocean climate settings (base 0.0, Frozen modifier,
/// precipitation, downfall 0.5): the single source for the
/// melt predicate; worldgen's `WalkQueries::
/// melts_frozen_ocean` delegates to [`melts_frozen_ocean`],
/// so this literal has exactly one owner.
const fn frozen_ocean_settings() -> BiomeTemperatureSettings {
    BiomeTemperatureSettings {
        base_temperature: 0.0,
        modifier: TemperatureModifier::Frozen,
        has_precipitation: true,
        downfall: 0.5,
    }
}

/// Frozen-ocean biome temperature over
/// [`frozen_ocean_settings`] (melt predicate is vendored
/// `should_melt_frozen_ocean_iceberg_slightly`, temperature
/// > 0.1 at sea level). Keep one per generation worker;
/// its cache is the point.
fn frozen_ocean_temperature() -> BiomeTemperature {
    BiomeTemperature::for_generation(frozen_ocean_settings())
}

/// Production melt predicate for the walk's
/// `WalkQueries::melts_frozen_ocean`: vendored
/// `should_melt_frozen_ocean_iceberg_slightly` over
/// [`frozen_ocean_settings`], with the temperature cache
/// kept in a thread-local instead of rebuilt (and thrown
/// away) on every call. Pure function of
/// `(position, sea_level)` — the settings are fixed and
/// seed-independent — so a per-thread cache cannot change
/// answers, only save the recompute. The vendored cache
/// keys on position alone while the value depends on
/// `sea_level`, so the cached instance is dropped and
/// rebuilt whenever `sea_level` changes; production
/// passes a constant 63, so that never fires there.

pub fn melts_frozen_ocean(position: BlockPos, sea_level: i32) -> bool {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(i32, BiomeTemperature)>> =
            const { std::cell::RefCell::new(None) };
    }
    CACHE.with(|cache| {
        let mut slot = cache.borrow_mut();
        let stale = !matches!(&*slot, Some((cached_sea, _)) if *cached_sea == sea_level);
        if stale {
            *slot = Some((sea_level, frozen_ocean_temperature()));
        }
        slot.as_mut()
            .expect("cache just filled")
            .1
            .should_melt_frozen_ocean_iceberg_slightly(position, sea_level)
    })
}

/// Vendored minimum surface level for the frozen hook:
/// floor(preliminary) + surface_depth - 8. Bedrock's
/// preliminary level is already the scanned integer level
/// (`density::DensityEngine::preliminary_surface_level`).
/// Wrapping arithmetic mirrors the donor/Java int
/// overflow; real levels/depths never approach it.
#[cfg(all(test, feature = "g4-tests"))]
pub fn minimum_surface_y(preliminary_surface_level: i32, surface_depth: i32) -> i32 {
    preliminary_surface_level
        .wrapping_add(surface_depth)
        .wrapping_sub(8)
}

/// Exact canonical-id match only (optional `minecraft:`
/// prefix): no case folding or trimming, matching how
/// biome ids are stored everywhere else in the walk.
#[cfg(all(test, feature = "g4-tests"))]
pub fn applies_eroded_badlands(biome_name: &str) -> bool {
    matches!(biome_name, "eroded_badlands" | "minecraft:eroded_badlands")
}
#[cfg(all(test, feature = "g4-tests"))]
pub fn applies_frozen_ocean(biome_name: &str) -> bool {
    matches!(
        biome_name,
        "frozen_ocean" | "minecraft:frozen_ocean"
            | "deep_frozen_ocean" | "minecraft:deep_frozen_ocean"
    )
}

/// Bedrock-facing `MaterialExtensions`: vendored hooks over
/// name columns. Stateless per call besides the bound
/// noises/root, so one instance serves every column/chunk
/// of a seed (positional random is derived per column).
/// Test-only reference seam (see header): the live hooks
/// run inside the material_stage walk; wiring this too
/// would double-stamp.
#[cfg(all(test, feature = "g4-tests"))]
pub struct BedrockMaterialExtensions {
    inner: MaterialExtensions<XoroshiroPositionalRandom>,
    sea_level: i32,
}

#[cfg(all(test, feature = "g4-tests"))]
impl BedrockMaterialExtensions {
    pub fn new(seed: i64, sea_level: i32) -> Self {
        Self::with_noises(root_positional(seed), vanilla_noises(seed), sea_level)
    }

    /// Custom root/noises (tests, datapack overrides). Block
    /// binding is fixed to the Bedrock sentinel table.
    /// `sea_level` is clamped to the heightmap-representable
    /// -2032..=2032, exactly as the production binding
    /// `material_stage::extensions` clamps it, so a bogus
    /// caller value cannot wrap the vendored iceberg
    /// snow-height arithmetic (`sea_level + 18 + [0,10)`).
    pub fn with_noises(
        root: XoroshiroPositionalRandom,
        noises: ExtensionNoises,
        sea_level: i32,
    ) -> Self {
        let sea_level = sea_level.clamp(-2032, 2032);
        Self {
            inner: MaterialExtensions::new(
                root,
                ExtensionBlocks {
                    default: DEFAULT,
                    water: WATER,
                    packed_ice: PACKED_ICE,
                    snow: SNOW,
                },
                noises,
                sea_level,
            ),
            sea_level,
        }
    }

    pub fn sea_level(&self) -> i32 {
        self.sea_level
    }

    /// Eroded-badlands hoodoo for one column. `surface_y` is
    /// the pre-hook first-available top (top block y + 1),
    /// `min_y` the generation minimum. Writes are stone;
    /// caller re-skins with the surface-rule walk.
    pub fn eroded_badlands(
        &self,
        column: &mut dyn BedrockColumn,
        x: i32,
        z: i32,
        surface_y: i32,
        min_y: i32,
    ) -> ExtensionResult {
        let mut col = SentinelColumn { inner: column, writes: Vec::new() };
        self.inner.eroded_badlands(&mut col, x, z, surface_y, min_y)?;
        Ok(col.writes)
    }

    /// Frozen-ocean iceberg with the vendored biome melt
    /// predicate. `surface_y` is the pre-surface-walk
    /// first-available top, `minimum_surface_y` from
    /// [`minimum_surface_y`]. Writes are packed_ice/snow.
    pub fn frozen_ocean_biome(
        &self,
        column: &mut dyn BedrockColumn,
        biome: &mut BiomeTemperature,
        x: i32,
        z: i32,
        surface_y: i32,
        minimum_surface_y: i32,
    ) -> ExtensionResult {
        let mut col = SentinelColumn { inner: column, writes: Vec::new() };
        self.inner
            .frozen_ocean(&mut col, biome, [x, z], surface_y, minimum_surface_y)?;
        Ok(col.writes)
    }

    /// Frozen-ocean iceberg with a caller melt predicate,
    /// evaluated lazily only if the noise/height gates pass
    /// (vendored `frozen_ocean_with_melt` deferral).
    pub fn frozen_ocean_melt(
        &self,
        column: &mut dyn BedrockColumn,
        x: i32,
        z: i32,
        surface_y: i32,
        minimum_surface_y: i32,
        melt: impl FnOnce(BlockPos, i32) -> bool,
    ) -> ExtensionResult {
        let mut col = SentinelColumn { inner: column, writes: Vec::new() };
        self.inner.frozen_ocean_with_melt(
            &mut col,
            [x, z],
            surface_y,
            minimum_surface_y,
            |pos, sea| Ok(melt(pos, sea)),
        )?;
        Ok(col.writes)
    }
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;
    use horizon_core::noise::NanRange;
    use std::cell::Cell;

    #[derive(Debug)]
    struct ConstNoise(f32);
    impl Noise for ConstNoise {
        fn range(&self) -> Result<[f32; 2], NanRange> {
            Ok([-1.0, 1.0])
        }
        fn get2(&self, _x: f64, _z: f64) -> f32 {
            self.0
        }
        fn get3(&self, _x: f64, _y: f64, _z: f64) -> f32 {
            self.0
        }
    }

    fn const_extensions(value: f32, sea_level: i32) -> BedrockMaterialExtensions {
        field_extensions([value; 6], sea_level)
    }

    /// Per-field constants in ExtensionNoises order:
    /// [badlands_surface, badlands_pillar, badlands_roof,
    /// iceberg_surface, iceberg_pillar, iceberg_roof].
    fn field_extensions(values: [f32; 6], sea_level: i32) -> BedrockMaterialExtensions {
        let noise = |i: usize| -> Arc<dyn Noise> { Arc::new(ConstNoise(values[i])) };
        BedrockMaterialExtensions::with_noises(
            root_positional(42),
            ExtensionNoises {
                badlands_surface: noise(0),
                badlands_pillar: noise(1),
                badlands_roof: noise(2),
                iceberg_surface: noise(3),
                iceberg_pillar: noise(4),
                iceberg_roof: noise(5),
            },
            sea_level,
        )
    }

    #[test]
    fn classify_roundtrip_and_gates() {
        assert_eq!(classify("minecraft:air"), AIR);
        assert_eq!(classify("stone"), DEFAULT);
        assert_eq!(classify("minecraft:flowing_water"), WATER);
        assert_eq!(classify("minecraft:snow"), SNOW);
        assert_eq!(classify("minecraft:hardened_clay"), OTHER);
        assert_eq!(sentinel_name(PACKED_ICE), "minecraft:packed_ice");
        assert!(applies_eroded_badlands("minecraft:eroded_badlands"));
        assert!(!applies_eroded_badlands("minecraft:badlands"));
        assert!(applies_frozen_ocean("deep_frozen_ocean"));
        assert!(!applies_frozen_ocean("minecraft:cold_ocean"));
        assert_eq!(minimum_surface_y(62, 3), 57);
    }

    #[test]
    fn eroded_pillar_fills_air_above_stone() {
        // Const 1.0: amplitude min(8.25, 15) = 8.25, roof 1.5,
        // top = 64 + min(8.25^2*2.5, ceil(75)+24) = 163.
        let ext = const_extensions(1.0, 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        let writes = ext.eroded_badlands(&mut col, 10, -20, 71, -64).unwrap();
        assert_eq!(writes.len(), 163 - 71 + 1);
        assert_eq!(writes.first(), Some(&(163, "minecraft:stone")));
        assert!(writes.iter().all(|&(_, n)| n == "minecraft:stone"));
        assert_eq!(col.get(163), "minecraft:stone");
        assert_eq!(col.get(164), "minecraft:air");
    }

    #[test]
    fn eroded_aborts_on_water_and_zero_amplitude() {
        let ext = const_extensions(1.0, 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        col.fill(71, 100, "minecraft:water");
        let writes = ext.eroded_badlands(&mut col, 0, 0, 101, -64).unwrap();
        assert!(writes.is_empty());

        let ext = const_extensions(0.0, 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        let writes = ext.eroded_badlands(&mut col, 0, 0, 71, -64).unwrap();
        assert!(writes.is_empty());
    }

    #[test]
    fn frozen_iceberg_writes_packed_ice_and_snow_deterministically() {
        // Const 1.0: amplitude 8.25, height capped at
        // ceil(1.5*40)+14 = 74, top = 63+74 = 137.
        let run = || {
            let ext = const_extensions(1.0, 63);
            let mut col = MapColumn::new();
            col.fill(40, 62, "minecraft:water");
            col.fill(0, 39, "minecraft:stone");
            let writes = ext
                .frozen_ocean_melt(&mut col, 100, 200, 63, 0, |_, sea| {
                    assert_eq!(sea, 63);
                    false
                })
                .unwrap();
            (col, writes)
        };
        let (col, writes) = run();
        assert!(!writes.is_empty());
        assert!(writes.iter().all(|&(_, n)| {
            n == "minecraft:packed_ice" || n == "minecraft:snow"
        }));
        assert!(writes.iter().any(|&(y, _)| y > 63), "iceberg above sea");
        assert!(writes.iter().all(|&(y, _)| y < 137));
        assert_eq!(col.get(39), "minecraft:stone", "floor untouched");
        // Positional random: same seed/column, identical writes.
        assert_eq!(run().1, writes);
    }

    #[test]
    fn frozen_gate_defers_melt() {
        // Const 0.1: amplitude min(0.825, 1.5) <= 1.8, no hook,
        // and the melt predicate must not be evaluated.
        let ext = const_extensions(0.1, 63);
        let mut col = MapColumn::new();
        col.fill(40, 62, "minecraft:water");
        let called = Cell::new(false);
        let writes = ext
            .frozen_ocean_melt(&mut col, 0, 0, 63, 0, |_, _| {
                called.set(true);
                true
            })
            .unwrap();
        assert!(writes.is_empty());
        assert!(!called.get());
    }

    #[test]
    fn production_binding_deterministic_and_seed_sensitive() {
        // The only production-live surface of this file is
        // root_positional + vanilla_noises (worldgen ->
        // material_stage::extensions -> build_surface walk);
        // pin its table, determinism and seed sensitivity.
        assert_eq!(
            NOISE_PARAMS,
            [
                ("badlands_surface", -4),
                ("badlands_pillar", -3),
                ("badlands_pillar_roof", -4),
                ("iceberg_surface", -4),
                ("iceberg_pillar", -3),
                ("iceberg_pillar_roof", -4),
            ]
        );
        let fields = |n: &ExtensionNoises| {
            [
                Arc::clone(&n.badlands_surface),
                Arc::clone(&n.badlands_pillar),
                Arc::clone(&n.badlands_roof),
                Arc::clone(&n.iceberg_surface),
                Arc::clone(&n.iceberg_pillar),
                Arc::clone(&n.iceberg_roof),
            ]
        };
        let a = fields(&vanilla_noises(42));
        let b = fields(&vanilla_noises(42));
        let c = fields(&vanilla_noises(43));
        let points = [(0.0, 0.0), (10.0, -20.0), (123.5, -987.25), (-4096.0, 8192.0)];
        let mut seed_differs = false;
        for i in 0..6 {
            for &(x, z) in &points {
                assert_eq!(a[i].get3(x, 0.0, z).to_bits(), b[i].get3(x, 0.0, z).to_bits());
                seed_differs |= a[i].get3(x, 0.0, z).to_bits() != c[i].get3(x, 0.0, z).to_bits();
            }
        }
        assert!(seed_differs, "extension noises must depend on the seed");

        use horizon_core::random::{PositionalRandom, RandomSource};
        let draws = |seed: i64| {
            let mut r = root_positional(seed).at(BlockPos::new(10, 0, -20));
            [r.next_long(), r.next_long(), r.next_long()]
        };
        assert_eq!(draws(42), draws(42));
        assert_ne!(draws(42), draws(43));
    }

    #[test]
    fn classify_and_gates_are_exact() {
        for name in ["air", "minecraft:cave_air", "minecraft:void_air"] {
            assert_eq!(classify(name), AIR, "{name}");
        }
        assert_eq!(classify("minecraft:water"), WATER);
        assert_eq!(classify("minecraft:packed_ice"), PACKED_ICE);
        assert_eq!(classify("minecraft:snow_block"), SNOW);
        // Near-misses stay OTHER: snow layer is not the snow
        // block, ids are case-sensitive, empty is unknown.
        for name in ["minecraft:snow_layer", "minecraft:ice", "MINECRAFT:stone", ""] {
            assert_eq!(classify(name), OTHER, "{name}");
        }
        assert_eq!(sentinel_name(DEFAULT), "minecraft:stone");
        assert_eq!(sentinel_name(WATER), "minecraft:water");
        assert_eq!(sentinel_name(SNOW), "minecraft:snow");
        assert_eq!(sentinel_name(AIR), "minecraft:air");
        // Biome gates: exact ids only, no trim/case folding.
        assert!(applies_eroded_badlands("eroded_badlands"));
        assert!(!applies_eroded_badlands("minecraft:eroded_badlands "));
        assert!(!applies_eroded_badlands("Eroded_Badlands"));
        assert!(applies_frozen_ocean("minecraft:frozen_ocean"));
        assert!(applies_frozen_ocean("minecraft:deep_frozen_ocean"));
        assert!(!applies_frozen_ocean("frozen_ocean2"));
        // Wrapping parity at the extremes (donor int math).
        assert_eq!(minimum_surface_y(i32::MAX, 1), i32::MAX - 7);
        assert_eq!(minimum_surface_y(i32::MIN, -1), i32::MAX - 8);
        // MapColumn: reversed fill no-ops, overwrite wins.
        let mut col = MapColumn::new();
        col.fill(10, 5, "minecraft:stone");
        assert!(col.blocks.is_empty());
        col.fill(0, 2, "minecraft:stone");
        col.fill(1, 1, "minecraft:water");
        assert_eq!(col.get(1), "minecraft:water");
        assert_eq!(col.get(99), "minecraft:air");
    }

    #[test]
    fn eroded_donor_gates() {
        // surface_y above the pillar top (163): the donor
        // returns before touching the column at all.
        let ext = const_extensions(1.0, 63);
        let reads = Cell::new(0usize);
        let applied = Cell::new(0usize);
        let mut col = FnColumn {
            read: |_| {
                reads.set(reads.get() + 1);
                "minecraft:stone"
            },
            write: |_, _| applied.set(applied.get() + 1),
        };
        assert!(ext.eroded_badlands(&mut col, 0, 0, 164, -64).unwrap().is_empty());
        assert_eq!((reads.get(), applied.get()), (0, 0));

        // Negative pillar noise: amplitude = min(8.25, -15)
        // <= 0 aborts even with a maximal surface noise.
        let ext = field_extensions([1.0, -1.0, 1.0, 0.0, 0.0, 0.0], 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        assert!(ext.eroded_badlands(&mut col, 0, 0, 71, -64).unwrap().is_empty());

        // NaN surface noise propagates through java_min to a
        // NaN top, cast to 0; any real surface_y aborts with
        // the column untouched.
        let ext = field_extensions([f32::NAN, 1.0, 1.0, 0.0, 0.0, 0.0], 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        assert!(ext.eroded_badlands(&mut col, 0, 0, 71, -64).unwrap().is_empty());
        assert_eq!(col.get(71), "minecraft:air");

        // Zero roof noise caps the top at 64 + 24 = 88.
        let ext = field_extensions([1.0, 1.0, 0.0, 0.0, 0.0, 0.0], 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        let writes = ext.eroded_badlands(&mut col, 0, 0, 71, -64).unwrap();
        assert_eq!(writes.first(), Some(&(88, "minecraft:stone")));
        assert_eq!(writes.len(), 88 - 71 + 1);
        // Provider order: strictly descending, contiguous.
        assert!(writes.windows(2).all(|w| w[0].0 == w[1].0 + 1));
    }

    #[test]
    fn eroded_scan_and_fill_stops() {
        let ext = const_extensions(1.0, 63);
        // Water found during the downward scan aborts the
        // whole pillar, even with air above it.
        let mut col = MapColumn::new();
        col.fill(-64, 50, "minecraft:stone");
        col.fill(51, 60, "minecraft:water");
        assert!(ext.eroded_badlands(&mut col, 0, 0, 61, -64).unwrap().is_empty());
        assert_eq!(col.get(61), "minecraft:air");

        // A non-air, non-default, non-water cap stops the
        // fill from above and is itself left untouched.
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        col.fill(71, 80, "minecraft:hardened_clay");
        let writes = ext.eroded_badlands(&mut col, 0, 0, 81, -64).unwrap();
        assert_eq!(writes.len(), 163 - 81 + 1);
        assert_eq!(writes.last(), Some(&(81, "minecraft:stone")));
        assert_eq!(col.get(80), "minecraft:hardened_clay");
    }

    #[test]
    fn frozen_donor_gates_and_snow_cap() {
        // Negative pillar noise aborts before the melt call.
        let ext = field_extensions([0.0, 0.0, 0.0, 1.0, -1.0, 1.0], 63);
        let mut col = MapColumn::new();
        col.fill(40, 62, "minecraft:water");
        let called = Cell::new(false);
        let writes = ext
            .frozen_ocean_melt(&mut col, 0, 0, 63, 0, |_, _| {
                called.set(true);
                false
            })
            .unwrap();
        assert!(writes.is_empty() && !called.get());

        // Amplitude just over the 1.8 gate (0.22*8.25 =
        // 1.815): height 1.815^2*1.2 ~= 3.95, so the melt
        // -2 drops it to <= 2 and aborts — but only after
        // evaluating melt exactly once at (x, sea, z).
        let ext = field_extensions([0.0, 0.0, 0.0, 0.22, 1.0, 0.0], 63);
        let mut col = MapColumn::new();
        col.fill(40, 62, "minecraft:water");
        let calls = Cell::new(0usize);
        let writes = ext
            .frozen_ocean_melt(&mut col, 7, -9, 63, 0, |pos, sea| {
                calls.set(calls.get() + 1);
                assert_eq!(pos, BlockPos::new(7, 63, -9));
                assert_eq!(sea, 63);
                true
            })
            .unwrap();
        assert!(writes.is_empty());
        assert_eq!(calls.get(), 1);
        // Same column without melt does stamp.
        let mut col = MapColumn::new();
        col.fill(40, 62, "minecraft:water");
        assert!(!ext
            .frozen_ocean_melt(&mut col, 7, -9, 63, 0, |_, _| false)
            .unwrap()
            .is_empty());

        // Full iceberg with melt: height 74-2, top 135.
        // Snow is capped by the donor snow_limit (<= 6
        // writes) and only above sea+18; writes descend.
        let ext = const_extensions(1.0, 63);
        let mut col = MapColumn::new();
        col.fill(40, 62, "minecraft:water");
        col.fill(0, 39, "minecraft:stone");
        let writes = ext
            .frozen_ocean_melt(&mut col, 100, 200, 63, 0, |_, _| true)
            .unwrap();
        assert!(!writes.is_empty());
        assert!(writes.iter().all(|&(y, _)| y < 135));
        assert!(writes.windows(2).all(|w| w[0].0 > w[1].0));
        let snow: Vec<i32> = writes
            .iter()
            .filter(|&&(_, n)| n == "minecraft:snow")
            .map(|&(y, _)| y)
            .collect();
        assert!(snow.len() <= 6, "snow cap: {snow:?}");
        assert!(snow.iter().all(|&y| y > 63 + 18), "snow height: {snow:?}");
    }

    #[test]
    fn donor_iteration_budget_is_enforced() {
        // A column that never satisfies the scan stop must
        // hit the donor 1<<20 budget, not loop to min_y.
        let ext = const_extensions(1.0, 63);
        let reads = Cell::new(0usize);
        let applied = Cell::new(0usize);
        let mut col = FnColumn {
            read: |_| {
                reads.set(reads.get() + 1);
                "minecraft:hardened_clay"
            },
            write: |_, _| applied.set(applied.get() + 1),
        };
        let result = ext.eroded_badlands(&mut col, 0, 0, 71, i32::MIN);
        assert!(matches!(result, Err(ExtensionError::IterationLimit)));
        assert_eq!(reads.get(), 1 << 20);
        assert_eq!(applied.get(), 0);

        // Frozen loop likewise: two reads per y (the donor
        // re-reads for the water branch), no writes on stone.
        let reads = Cell::new(0usize);
        let applied = Cell::new(0usize);
        let mut col = FnColumn {
            read: |_| {
                reads.set(reads.get() + 1);
                "minecraft:stone"
            },
            write: |_, _| applied.set(applied.get() + 1),
        };
        let result = ext.frozen_ocean_melt(&mut col, 0, 0, 63, i32::MIN, |_, _| false);
        assert!(matches!(result, Err(ExtensionError::IterationLimit)));
        assert_eq!(reads.get(), 2 << 20);
        assert_eq!(applied.get(), 0);
    }

    #[test]
    fn fn_column_adapter_roundtrip() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let backing = Rc::new(RefCell::new(MapColumn::new()));
        backing.borrow_mut().fill(-64, 70, "minecraft:stone");
        let read_side = Rc::clone(&backing);
        let write_side = Rc::clone(&backing);
        let mut col = FnColumn {
            read: move |y| read_side.borrow().get(y),
            write: move |y, name| {
                write_side.borrow_mut().blocks.insert(y, name);
            },
        };
        let ext = const_extensions(1.0, 63);
        let writes = ext.eroded_badlands(&mut col, 10, -20, 71, -64).unwrap();
        assert_eq!(writes.len(), 163 - 71 + 1);
        assert_eq!(backing.borrow().get(163), "minecraft:stone");
    }

    #[test]
    fn root_positional_extreme_seeds() {
        use horizon_core::random::{PositionalRandom, RandomSource};
        for seed in [i64::MIN, -1, 0, i64::MAX] {
            let draws = |seed: i64| {
                let mut r = root_positional(seed).at(BlockPos::new(-3, 0, 5));
                [r.next_long(), r.next_long()]
            };
            assert_eq!(draws(seed), draws(seed), "seed {seed}");
        }
    }

    #[test]
    fn vanilla_constructor_smoke() {
        let ext = BedrockMaterialExtensions::new(42, 63);
        assert_eq!(ext.sea_level(), 63);
        let mut col = MapColumn::new();
        col.fill(-64, 70, "minecraft:stone");
        // Any write set is valid here; the hook must not error.
        ext.eroded_badlands(&mut col, 0, 0, 71, -64).unwrap();
        let mut biome = frozen_ocean_temperature();
        let mut ocean = MapColumn::new();
        ocean.fill(40, 62, "minecraft:water");
        ext.frozen_ocean_biome(&mut ocean, &mut biome, 0, 0, 63, 50)
            .unwrap();
    }

    #[test]
    fn sea_level_clamped_like_production_binding() {
        // Same -2032..=2032 clamp as material_stage::extensions;
        // in-range values (production 63) pass through.
        for (given, want) in [(63, 63), (-64, -64), (2032, 2032), (2033, 2032),
            (i32::MAX, 2032), (-2033, -2032), (i32::MIN, -2032)] {
            assert_eq!(const_extensions(0.0, given).sea_level(), want, "{given}");
        }
        // A clamped extreme still runs the frozen hook without
        // wrapping snow_height into the column.
        let ext = const_extensions(1.0, i32::MAX);
        let mut col = MapColumn::new();
        col.fill(40, 62, "minecraft:water");
        let writes = ext
            .frozen_ocean_melt(&mut col, 0, 0, 63, 0, |_, sea| {
                assert_eq!(sea, 2032);
                false
            })
            .unwrap();
        assert!(!writes.is_empty());
        assert!(writes.iter().all(|&(y, n)| {
            n == "minecraft:packed_ice" || (n == "minecraft:snow" && y > 2032 + 18)
        }));
    }

    #[test]
    fn frozen_ocean_settings_single_source() {
        let settings = frozen_ocean_settings();
        assert_eq!(settings.base_temperature, 0.0);
        assert_eq!(settings.modifier, TemperatureModifier::Frozen);
        assert!(settings.has_precipitation);
        assert_eq!(settings.downfall, 0.5);
        // The temperature built from the settings is the one
        // frozen_ocean_temperature hands out: same melt answers.
        let mut a = frozen_ocean_temperature();
        let mut b = BiomeTemperature::for_generation(settings);
        for (x, z) in [(0, 0), (100, -200), (-4096, 8192), (17, 31)] {
            let pos = BlockPos::new(x, 63, z);
            assert_eq!(
                a.should_melt_frozen_ocean_iceberg_slightly(pos, 63),
                b.should_melt_frozen_ocean_iceberg_slightly(pos, 63),
                "{x},{z}"
            );
        }
    }

    #[test]
    fn melts_frozen_ocean_cached_helper_matches_fresh() {
        // The thread-local cached helper must answer exactly
        // like a fresh frozen_ocean_temperature() every time:
        // first call, cached repeat, and after sea_level
        // switches away and back (the vendored cache keys on
        // position only, so a sea_level change must rebuild
        // it, never serve the other level's value). Heights
        // straddle the height-cooling start so sea_level
        // actually moves some answers.
        let points = [
            (0, 63, 0),
            (100, 90, -200),
            (-4096, 120, 8192),
            (17, 200, 31),
            (-33, 64, 777),
        ];
        for sea_level in [63, 0, 63, -64, 63] {
            for &(x, y, z) in &points {
                let pos = BlockPos::new(x, y, z);
                let want = frozen_ocean_temperature()
                    .should_melt_frozen_ocean_iceberg_slightly(pos, sea_level);
                assert_eq!(melts_frozen_ocean(pos, sea_level), want, "{pos:?} sea {sea_level}");
                assert_eq!(melts_frozen_ocean(pos, sea_level), want, "cached {pos:?}");
            }
        }
    }
}

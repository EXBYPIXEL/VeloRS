//! live48 lane: dripstone worldgen (`minecraft:speleothem_cluster`
//! + `minecraft:large_dripstone`) — WIRED to production,
//! NOT phone-verified (audit re-verified 2026-12-17).
//!
//! # Production caller (real, output-affecting)
//!
//! `src/lib.rs:227` declares `pub mod live48;`,
//! `src/live48/mod.rs:62` declares `pub mod dripstone;`, and
//! `src/worldgen.rs` `place_dripstone_attempts` (:5284) is the
//! production caller, itself called for every chunk from the
//! cave-decoration block (:6558, outside the sparse
//! `any_cave_biome` probe gate; attempts self-gate on the
//! dripstone-caves biome at each exact origin) before the
//! per-position loop, so
//! small speleothems stamp over cluster bases. It runs the
//! vanilla placed-feature attempts — large first (count
//! uniform 10..=48), then cluster (48..=96), both in_square +
//! height uniform MIN_Y..=256 + dripstone-caves biome gate at
//! the origin — on a dedicated `LegacyRandom` stream
//! (`dripstone_horizon` seed mix), over a cave-aware snapshot
//! box (large radius 20/search 34, cluster 10/14; overlay by
//! real name, carved/density voids air, replaceable six and
//! common solids by real name, other solids obsidian,
//! outside-box obsidian),
//! and stamps `outcome.final_cells()` through
//! [`bedrock_block_name`]/[`bedrock_states`] via
//! `put`/`put_states` (worldgen.rs:5499-5519: entries
//! :5480/:5484, name/states :5501/:5505). The local
//! 0.22/0.15 `dripstone_block` patches are deleted. Errors
//! from either entry are `eprintln!`-logged and that attempt
//! stamps nothing. Sibling `live48/speleothem.rs:178`
//! re-exports [`REPLACEABLE_BLOCKS`] so the two lanes share
//! one replaceable set.
//!
//! # Wire gaps / limits (not hidden, none fixed in this lane)
//!
//! * Radius: vanilla uniform 3..=19 rolls in full. The
//!   vendored decode bound was harmonised 16 -> 60 (the
//!   vanilla codec bound; the copied 1..=16 rejected the
//!   vanilla configured feature itself), so the exact
//!   [`large_dripstone_json`] is what production sends.
//!   [`sent_column_radius`] remains as the machine-readable
//!   configured-vs-sent contract (clamped only above 60,
//!   which validation already rejects).
//! * Caller-side, outside this file: the cheap origin gate
//!   skips a non-overlay, non-carved origin at
//!   `height-2..=height` even if it is air (worldgen.rs
//!   `origin_ok`), where Horizon itself would have tried.
//!   The snapshot reads the replaceable six and common
//!   solids by real name (no stone/obsidian collapse for
//!   them); remaining limits: aquifer fluid in voids reads
//!   air, and deep solid below the surface profile reads
//!   replaceable stone-family (ore/dirt pockets there are
//!   only exact when already in the overlay). Stamps use a
//!   two-chunk-margin bounds and `chunk_overlay` merges
//!   underground overlays over 5x5 chunks, so cells across
//!   the chunk border (radius up to 19 + wind) defer to
//!   their own chunk instead of clipping at one margin.
//! * The config/JSON surface ([`ClusterConfig`],
//!   [`LargeConfig`], the `_json`/`_with` entries) is the
//!   internal construction path of the two vanilla-default
//!   production entries; [`large_dripstone_json`] (exact
//!   vanilla form) is the production-sent form (below).
//! * Level behaviour (growth, cauldron/mud fluid transfer)
//!   is wired in the sibling speleothem lane (below); the
//!   local `dripstone_tick` second owner is deleted.
//! * Owed, not done here: cargo (not run for this lane),
//!   BDS dripstone counts / golden re-pin, phone test. Do
//!   not claim vanilla counts or phone behaviour yet.
//!
//! # Vendored source read (not copied)
//!
//! `crates/horizon-world/src/worldgen/dripstone.rs` (893 lines):
//! `SpeleothemClusterFeature` (decode :266, place :315) and
//! `LargeDripstoneFeature` (decode :602, place :670), both
//! `pub(crate)`, reached from this crate only through Horizon's
//! configured-feature dispatcher
//! (`crates/horizon-world/src/worldgen/feature_graph.rs:757,764`,
//! `"minecraft:speleothem_cluster"` / `"minecraft:large_dripstone"`).
//! Horizon's own code makes every decision: the cluster's
//! floor/ceiling column scan, pool placement, layer-thickness
//! base replacement, density/wetness/height-bias rolls, merged
//! tip pairs; the large column's radius-from-cave-height clamp,
//! bluntness/scale height curve, wind offset and embedded-circle
//! root search. None of that logic is reimplemented here; this
//! file only names the two configured features with the vanilla
//! values, forwards to the real dispatcher, and converts the
//! written cells to Bedrock state encoding.
//!
//! Small speleothems (`minecraft:speleothem`) are the sibling
//! `live48/speleothem.rs` lane, not this file. Level behaviour
//! (growth, fluid transfer into cauldrons/mud, cauldron drip)
//! lives there too as the harmonised Horizon copy
//! (`speleothem_level_random_tick` /
//! `speleothem_level_cauldron_tick`, single owner, wired from
//! `block_tick.rs` random tick + `TickKind::CauldronDrip`);
//! vendored `level/speleothem.rs` is `pub(crate)` in a private
//! module and needs the absent Java registry bundle, so it is
//! copied/harmonised, not called through `Sim`.
//!
//! # Real API used (read, not guessed)
//!
//! `crate::features::horizon_configured_feature_cells` decodes
//! the configured-feature JSON through Horizon's dispatcher over
//! the features.rs veg-palette world adapter. The palette already
//! carries `dripstone_block` (full) and `pointed_dripstone`
//! (`thickness` tip/tip_merge/frustum/middle/base,
//! `vertical_direction` up/down, `waterlogged`) rows, plus
//! `water`/`lava`, so both features decode against it. The
//! `block` closure answers short or `minecraft:`-prefixed names,
//! `None` = air, and must answer real terrain + overlay (the
//! cluster reads columns up to `floor_to_ceiling_search_range`
//! from every cell in its radius; the large column reads a disc
//! of its radius and scans 30 up/down), not just an overlay —
//! the production snapshot above satisfies this. Returned cells
//! carry Java properties; stamp pointed cells with
//! [`bedrock_states`] (`tip_merge` -> Bedrock `merge`,
//! `vertical_direction=down` -> `hanging=1`; Bedrock has no
//! waterlogged state for pointed dripstone, so `waterlogged`
//! is dropped at stamp time and a pointed cell stamped into
//! water replaces the water cell). Attempt selection is the
//! caller's and is wired (above).
//!
//! Vanilla values (1.21 configured features, the ones the
//! vendored field names mirror): cluster search range 12,
//! height uniform 3..=6, radius uniform 2..=8, max height diff
//! 1, height deviation 3, layer thickness uniform 2..=4,
//! density uniform 0.3..0.7, wetness clamped-normal
//! mean 0.1 / deviation 0.3 / 0.1..=0.9, chance at max distance
//! 0.1, edge distance 3, centre distance 8. Large: search range
//! 30, column radius uniform 3..=19, height scale uniform
//! 0.4..2.0, radius ratio 0.33, stalactite bluntness uniform
//! 0.3..0.9, stalagmite bluntness uniform 0.4..1.0, wind speed
//! uniform 0.0..0.3, min radius for wind 4, min bluntness for
//! wind 0.6. `replaceable_blocks` is the vanilla
//! `#minecraft:dripstone_replaceable_blocks` set spelled out
//! (stone, granite, diorite, andesite, tuff, deepslate — the
//! base-stone-overworld six), because that tag is not bound in
//! the features.rs palette and naming it would fail decode with
//! Horizon's unknown-tag error.
//!
//! # Blocked parts — grep proof (2026-12-17, this tree)
//!
//! ```text
//! $ grep -n "pub(crate) fn decode\|pub(crate) fn place" \
//!     crates/horizon-world/src/worldgen/dripstone.rs
//! 266:    pub(crate) fn decode(
//! 315:    pub(crate) fn place<...>(
//! 602:    pub(crate) fn decode(
//! 670:    pub(crate) fn place<...>(
//! $ grep -rn "dripstone_replaceable_blocks" src/features.rs
//! (no matches, exit 1 — tag unbound in the veg palette)
//! $ grep -n "column_radius.*int_provider" \
//!     crates/horizon-world/src/worldgen/dripstone.rs
//! 637:            column_radius: decoder.int_provider(required(&object, "column_radius")?, 1, 60)?,
//! ```
//!
//! The vendored decode bound once bit here:
//! `LargeDripstoneFeature::decode` read `column_radius`
//! with `int_provider(..., 1, 16)`, but the vanilla
//! provider is uniform 3..=19, so the exact vanilla JSON
//! failed decode and production sent a clamped 3..=16
//! (radii 17..=19 never rolled, the rest renormalised).
//! The bound is now harmonised to the vanilla codec bound
//! 1..=60 in the vendored decode, [`large_dripstone_json`]
//! (exact vanilla config) decodes and is what
//! [`horizon_large_dripstone_cells`] sends;
//! [`large_dripstone_sent_json`] is the same form.
//! [`sent_column_radius`] stays as the machine-readable
//! configured-vs-sent contract: `clamped` can now only be
//! true above the 60 cap, which config validation already
//! rejects, so no radius is lost or renormalised.
//!
//! Keep the features.rs palette rows for `dripstone_block` /
//! `pointed_dripstone` — both features decode against them.
//! Do NOT route outcomes through the generic
//! `stamp_feature_outcome`/`stamp_feature_cells`: it forwards
//! Java property names verbatim, whereas [`bedrock_states`]
//! is this lane's explicit Bedrock encoding, incl. dropping
//! `waterlogged`.

use crate::features::{
    horizon_configured_feature_cells, HorizonFeatureOutcome,
    HorizonPlacedCell, LegacyRandom,
};
use crate::registry::StateValue;

/// Vanilla `column_radius` max (uniform 3..=19).
pub const VANILLA_COLUMN_RADIUS_MAX: i32 = 19;
/// Widest `column_radius` max the vendored decode accepts
/// (`int_provider(..., 1, 60)` — the vanilla codec bound,
/// harmonised from the copied 1..=16 that rejected the
/// vanilla configured radius 3..=19).
pub const VENDORED_COLUMN_RADIUS_MAX: i32 = 60;

/// The vanilla `#minecraft:dripstone_replaceable_blocks` set,
/// spelled out because the tag is unbound in the features.rs
/// palette (see module doc).
pub const REPLACEABLE_BLOCKS: [&str; 6] = [
    "stone", "granite", "diorite", "andesite", "tuff", "deepslate",
];

fn replaceable_json() -> String {
    let names: Vec<String> = REPLACEABLE_BLOCKS
        .iter()
        .map(|n| format!("\"minecraft:{n}\""))
        .collect();
    format!("[{}]", names.join(","))
}

fn uniform_int(lo: i32, hi: i32) -> String {
    format!(
        "{{\"type\":\"minecraft:uniform\",\"min_inclusive\":{lo},\
         \"max_inclusive\":{hi}}}"
    )
}

fn uniform_float(lo: f32, hi: f32) -> String {
    format!(
        "{{\"type\":\"minecraft:uniform\",\"min_inclusive\":{lo:?},\
         \"max_exclusive\":{hi:?}}}"
    )
}

/// `minecraft:speleothem_cluster` config, field names as the
/// vendored decode reads them. [`Default`] is the vanilla
/// `dripstone_cluster` configured feature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterConfig {
    pub floor_to_ceiling_search_range: i32,
    pub height: (i32, i32),
    pub radius: (i32, i32),
    pub max_stalagmite_stalactite_height_diff: i32,
    pub height_deviation: i32,
    pub speleothem_block_layer_thickness: (i32, i32),
    pub density: (f32, f32),
    /// Clamped-normal wetness: (mean, deviation, min, max).
    pub wetness: (f32, f32, f32, f32),
    pub chance_of_speleothem_at_max_distance_from_center: f32,
    pub max_distance_from_edge_affecting_chance_of_speleothem: i32,
    pub max_distance_from_center_affecting_height_bias: i32,
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            floor_to_ceiling_search_range: 12,
            height: (3, 6),
            radius: (2, 8),
            max_stalagmite_stalactite_height_diff: 1,
            height_deviation: 3,
            speleothem_block_layer_thickness: (2, 4),
            density: (0.3, 0.7),
            wetness: (0.1, 0.3, 0.1, 0.9),
            chance_of_speleothem_at_max_distance_from_center: 0.1,
            max_distance_from_edge_affecting_chance_of_speleothem: 3,
            max_distance_from_center_affecting_height_bias: 8,
        }
    }
}

impl ClusterConfig {
    /// Vendored decode bounds (dripstone.rs:266-314); invalid
    /// values error before any JSON is built or RNG touched.
    fn validate(&self) -> Result<(), String> {
        let int = |name: &str, v: i32, lo: i32, hi: i32| {
            if (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("invalid {name} {v} (want {lo}..={hi})"))
            }
        };
        let range = |name: &str, r: (i32, i32), lo: i32, hi: i32| {
            int(name, r.0, lo, hi)?;
            int(name, r.1, lo, hi)?;
            if r.0 > r.1 {
                return Err(format!("invalid {name} range {r:?}"));
            }
            Ok(())
        };
        int("floor_to_ceiling_search_range",
            self.floor_to_ceiling_search_range, 1, 512)?;
        range("height", self.height, 1, 128)?;
        range("radius", self.radius, 1, 128)?;
        int("max_stalagmite_stalactite_height_diff",
            self.max_stalagmite_stalactite_height_diff, 0, 64)?;
        int("height_deviation", self.height_deviation, 1, 64)?;
        range("speleothem_block_layer_thickness",
              self.speleothem_block_layer_thickness, 0, 128)?;
        let (dlo, dhi) = self.density;
        if !dlo.is_finite() || !dhi.is_finite()
            || dlo < 0.0 || dhi > 2.0 || dhi <= dlo {
            return Err(format!("invalid density {:?}", self.density));
        }
        let (mean, deviation, wlo, whi) = self.wetness;
        if ![mean, deviation, wlo, whi].iter().all(|v| v.is_finite())
            || wlo < 0.0 || whi > 2.0 || whi < wlo || deviation < 0.0 {
            return Err(format!("invalid wetness {:?}", self.wetness));
        }
        let chance =
            self.chance_of_speleothem_at_max_distance_from_center;
        if !(0.0..=1.0).contains(&chance) {
            return Err(format!("invalid chance {chance}"));
        }
        int("max_distance_from_edge_affecting_chance_of_speleothem",
            self.max_distance_from_edge_affecting_chance_of_speleothem,
            1, 64)?;
        int("max_distance_from_center_affecting_height_bias",
            self.max_distance_from_center_affecting_height_bias, 1, 64)?;
        Ok(())
    }
}

/// Configured-feature JSON for one speleothem cluster (flat
/// form, as Horizon's dispatcher decodes it).
pub fn dripstone_cluster_json(
    config: &ClusterConfig,
) -> Result<String, String> {
    config.validate()?;
    let (mean, deviation, wlo, whi) = config.wetness;
    Ok(format!(
        "{{\"type\":\"minecraft:speleothem_cluster\",\
         \"base_block\":{{\"id\":\"minecraft:dripstone_block\"}},\
         \"pointed_block\":{{\"id\":\"minecraft:pointed_dripstone\"}},\
         \"replaceable_blocks\":{},\
         \"floor_to_ceiling_search_range\":{},\
         \"height\":{},\"radius\":{},\
         \"max_stalagmite_stalactite_height_diff\":{},\
         \"height_deviation\":{},\
         \"speleothem_block_layer_thickness\":{},\
         \"density\":{},\
         \"wetness\":{{\"type\":\"minecraft:clamped_normal\",\
         \"mean\":{mean:?},\"deviation\":{deviation:?},\
         \"min\":{wlo:?},\"max\":{whi:?}}},\
         \"chance_of_speleothem_at_max_distance_from_center\":{:?},\
         \"max_distance_from_edge_affecting_chance_of_speleothem\":{},\
         \"max_distance_from_center_affecting_height_bias\":{}}}",
        replaceable_json(),
        config.floor_to_ceiling_search_range,
        uniform_int(config.height.0, config.height.1),
        uniform_int(config.radius.0, config.radius.1),
        config.max_stalagmite_stalactite_height_diff,
        config.height_deviation,
        uniform_int(config.speleothem_block_layer_thickness.0,
                    config.speleothem_block_layer_thickness.1),
        uniform_float(config.density.0, config.density.1),
        config.chance_of_speleothem_at_max_distance_from_center,
        config.max_distance_from_edge_affecting_chance_of_speleothem,
        config.max_distance_from_center_affecting_height_bias,
    ))
}

/// Run Horizon's speleothem cluster at `origin` (must be air or
/// water, else Horizon places nothing and draws no RNG) through
/// the features wrapper, overworld bounds, vanilla config.
pub fn horizon_dripstone_cluster_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_dripstone_cluster_cells_with(
        &ClusterConfig::default(), origin, rng, block)
}

/// [`horizon_dripstone_cluster_cells`] with an explicit config.
pub fn horizon_dripstone_cluster_cells_with(
    config: &ClusterConfig,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json = dripstone_cluster_json(config)?;
    horizon_configured_feature_cells(&json, origin, rng, block)
}

/// `minecraft:large_dripstone` config, field names as the
/// vendored decode reads them. [`Default`] is the vanilla
/// configured feature (column radius uniform 3..=19, sent
/// exact; see the module doc for the harmonised bound).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LargeConfig {
    pub floor_to_ceiling_search_range: i32,
    pub column_radius: (i32, i32),
    pub height_scale: (f32, f32),
    pub max_column_radius_to_cave_height_ratio: f32,
    pub stalactite_bluntness: (f32, f32),
    pub stalagmite_bluntness: (f32, f32),
    pub wind_speed: (f32, f32),
    pub min_radius_for_wind: i32,
    pub min_bluntness_for_wind: f32,
}

impl Default for LargeConfig {
    fn default() -> Self {
        Self {
            floor_to_ceiling_search_range: 30,
            column_radius: (3, VANILLA_COLUMN_RADIUS_MAX),
            height_scale: (0.4, 2.0),
            max_column_radius_to_cave_height_ratio: 0.33,
            stalactite_bluntness: (0.3, 0.9),
            stalagmite_bluntness: (0.4, 1.0),
            wind_speed: (0.0, 0.3),
            min_radius_for_wind: 4,
            min_bluntness_for_wind: 0.6,
        }
    }
}

impl LargeConfig {
    /// Vendored decode bounds (dripstone.rs:602-669);
    /// `column_radius` validates to the vanilla 1..=60
    /// provider bound, which is also the vendored decode
    /// cap now (module doc), so nothing is clamped.
    fn validate(&self) -> Result<(), String> {
        if !(1..=512).contains(&self.floor_to_ceiling_search_range) {
            return Err(format!(
                "invalid floor_to_ceiling_search_range {}",
                self.floor_to_ceiling_search_range));
        }
        let (rlo, rhi) = self.column_radius;
        if rlo < 1 || rhi > 60 || rlo > rhi {
            return Err(format!(
                "invalid column_radius {:?}", self.column_radius));
        }
        let float_range = |name: &str, r: (f32, f32),
                           lo: f32, hi: f32| {
            if r.0.is_finite() && r.1.is_finite()
                && r.0 >= lo && r.1 <= hi && r.1 > r.0 {
                Ok(())
            } else {
                Err(format!("invalid {name} {r:?}"))
            }
        };
        float_range("height_scale", self.height_scale, 0.0, 20.0)?;
        float_range("stalactite_bluntness",
                    self.stalactite_bluntness, 0.1, 10.0)?;
        float_range("stalagmite_bluntness",
                    self.stalagmite_bluntness, 0.1, 10.0)?;
        float_range("wind_speed", self.wind_speed, 0.0, 2.0)?;
        if !(0.1..=1.0)
            .contains(&self.max_column_radius_to_cave_height_ratio) {
            return Err(format!(
                "invalid max_column_radius_to_cave_height_ratio {}",
                self.max_column_radius_to_cave_height_ratio));
        }
        if !(0..=100).contains(&self.min_radius_for_wind) {
            return Err(format!(
                "invalid min_radius_for_wind {}",
                self.min_radius_for_wind));
        }
        if !(0.0..=5.0).contains(&self.min_bluntness_for_wind) {
            return Err(format!(
                "invalid min_bluntness_for_wind {}",
                self.min_bluntness_for_wind));
        }
        Ok(())
    }

    fn json_with_radius_max(&self, radius_max: i32) -> String {
        format!(
            "{{\"type\":\"minecraft:large_dripstone\",\
             \"replaceable_blocks\":{},\
             \"floor_to_ceiling_search_range\":{},\
             \"column_radius\":{},\
             \"height_scale\":{},\
             \"max_column_radius_to_cave_height_ratio\":{:?},\
             \"stalactite_bluntness\":{},\
             \"stalagmite_bluntness\":{},\
             \"wind_speed\":{},\
             \"min_radius_for_wind\":{},\
             \"min_bluntness_for_wind\":{:?}}}",
            replaceable_json(),
            self.floor_to_ceiling_search_range,
            uniform_int(self.column_radius.0, radius_max),
            uniform_float(self.height_scale.0, self.height_scale.1),
            self.max_column_radius_to_cave_height_ratio,
            uniform_float(self.stalactite_bluntness.0,
                          self.stalactite_bluntness.1),
            uniform_float(self.stalagmite_bluntness.0,
                          self.stalagmite_bluntness.1),
            uniform_float(self.wind_speed.0, self.wind_speed.1),
            self.min_radius_for_wind,
            self.min_bluntness_for_wind,
        )
    }
}

/// Configured-feature JSON for one large dripstone, exact
/// vanilla values. This is the form production sends:
/// [`horizon_large_dripstone_cells_with`] calls it whenever
/// the radius is unclamped (always, under the harmonised
/// 1..=60 decode bound).
pub fn large_dripstone_json(
    config: &LargeConfig,
) -> Result<String, String> {
    config.validate()?;
    Ok(config.json_with_radius_max(config.column_radius.1))
}

/// Machine-readable radius-cap contract: the configured
/// `column_radius` range vs the range actually sent to the
/// vendored dispatcher. `clamped` is true exactly when the
/// configured max exceeded [`VENDORED_COLUMN_RADIUS_MAX`]
/// (60, the vanilla codec bound — validation rejects
/// anything above it, so in practice sent == configured
/// and no radius is lost; module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SentColumnRadius {
    pub configured: (i32, i32),
    pub sent: (i32, i32),
    pub clamped: bool,
    /// The vendored decode cap the sent range was clamped to
    /// ([`VENDORED_COLUMN_RADIUS_MAX`] today); carried in the
    /// value so a logged contract stays self-describing if
    /// the vendored bound ever widens.
    pub cap: i32,
}

impl SentColumnRadius {
    /// Inclusive count of configured radii (vanilla: 17).
    pub fn configured_count(&self) -> i32 {
        // Saturating: fields are pub, so a hand-built value
        // with extreme ranges must not overflow-panic; values
        // from `sent_column_radius` are validated 1..=60.
        self.configured.1
            .saturating_sub(self.configured.0)
            .saturating_add(1)
            .max(0)
    }

    /// Inclusive count of radii that can actually roll
    /// (vanilla sent 3..=19: all 17, none renormalised).
    pub fn sent_count(&self) -> i32 {
        self.sent.1
            .saturating_sub(self.sent.0)
            .saturating_add(1)
            .max(0)
    }

    /// Radii that never roll because of the cap: pure
    /// configured-minus-sent range arithmetic, so 0 for
    /// every unclamped value `sent_column_radius` returns
    /// (the vanilla case). Hand-built values can disagree
    /// with their own `clamped` flag (pub fields); the
    /// count follows the ranges, not the flag.
    pub fn lost_count(&self) -> i32 {
        self.configured_count()
            .saturating_sub(self.sent_count())
            .max(0)
    }
}

/// See [`SentColumnRadius`]. Validates the whole config
/// first, so an invalid config errors here too, before RNG.
pub fn sent_column_radius(
    config: &LargeConfig,
) -> Result<SentColumnRadius, String> {
    config.validate()?;
    if config.column_radius.0 > VENDORED_COLUMN_RADIUS_MAX {
        return Err(format!(
            "column_radius {:?} cannot be sent: min exceeds \
             vendored decode cap {VENDORED_COLUMN_RADIUS_MAX} \
             (int_provider 1..=60); only the max can be clamped",
            config.column_radius));
    }
    let sent_max =
        config.column_radius.1.min(VENDORED_COLUMN_RADIUS_MAX);
    Ok(SentColumnRadius {
        configured: config.column_radius,
        sent: (config.column_radius.0, sent_max),
        clamped: sent_max != config.column_radius.1,
        cap: VENDORED_COLUMN_RADIUS_MAX,
    })
}

/// The JSON [`horizon_large_dripstone_cells`] actually sends:
/// the exact config (the harmonised 1..=60 decode bound
/// accepts the vanilla radius whole; module doc). Kept as
/// the sent-form builder so the cap contract has one home.
pub fn large_dripstone_sent_json(
    config: &LargeConfig,
) -> Result<String, String> {
    let radius = sent_column_radius(config)?;
    Ok(config.json_with_radius_max(radius.sent.1))
}

/// Run Horizon's large dripstone at `origin` (must be air or
/// water with a floor and ceiling inside the search range and
/// at least 4 blocks of cave height, else Horizon places
/// nothing) through the features wrapper, overworld bounds,
/// exact vanilla config (module doc).
pub fn horizon_large_dripstone_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_large_dripstone_cells_with(
        &LargeConfig::default(), origin, rng, block)
}

/// [`horizon_large_dripstone_cells`] with an explicit config.
pub fn horizon_large_dripstone_cells_with(
    config: &LargeConfig,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let radius = sent_column_radius(config)?;
    if radius.clamped {
        static LOGGED: std::sync::Once = std::sync::Once::new();
        LOGGED.call_once(|| eprintln!(
            "dripstone: column_radius configured {:?} sent {:?}              (vendored decode cap {}); radii above the cap              never roll, sent range renormalised",
            radius.configured, radius.sent, radius.cap));
    }
    // Exact vanilla JSON is the production-sent form; the
    // sent builder only differs if a future cap ever
    // clamps again.
    let json = if radius.clamped {
        large_dripstone_sent_json(config)?
    } else {
        large_dripstone_json(config)?
    };
    horizon_configured_feature_cells(&json, origin, rng, block)
}

/// Bedrock block name for one written cell, for
/// `Gen::put`/`put_states` (both take `&'static str`).
/// Only the three cells either feature can write map:
/// `dripstone_block`, `pointed_dripstone`, pool `water`
/// (short or `minecraft:`-prefixed). Anything else —
/// including `air` — returns `None`: skip it, never stamp
/// a default block. Pair with [`bedrock_states`], whose
/// empty vec alone cannot distinguish stateless-known
/// from unknown.
pub fn bedrock_block_name(
    cell: &HorizonPlacedCell,
) -> Option<&'static str> {
    match cell.name.strip_prefix("minecraft:")
        .unwrap_or(cell.name) {
        "dripstone_block" => Some("minecraft:dripstone_block"),
        "pointed_dripstone" => {
            Some("minecraft:pointed_dripstone")
        }
        "water" => Some("minecraft:water"),
        _ => None,
    }
}

/// Bedrock states for one written cell, for
/// `Gen::put_states`: pointed dripstone maps
/// `thickness` -> `dripstone_thickness` (`tip_merge` ->
/// `merge`) and `vertical_direction=down` -> `hanging=1`
/// (the registry.rs translation); `waterlogged` has no
/// Bedrock twin and is dropped. Every other cell these
/// features write (`dripstone_block`, pool `water`) is
/// stateless and returns an empty vec. Only the five Java
/// thickness values the palette can carry are mapped
/// (`tip`/`frustum`/`middle`/`base` verbatim, `tip_merge`
/// -> `merge`); a missing or unrecognised thickness falls
/// back to `tip` rather than stamping an invalid Bedrock
/// state the registry would reject or mis-encode. That
/// fallback is defensive only — Horizon writes through the
/// palette, so it should never trigger on real cells.
pub fn bedrock_states(
    cell: &HorizonPlacedCell,
) -> Vec<(String, StateValue)> {
    if bedrock_block_name(cell)
        != Some("minecraft:pointed_dripstone") {
        return Vec::new();
    }
    let prop = |key: &str| {
        cell.properties.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
    };
    let thickness = match prop("thickness") {
        Some("tip_merge") => "merge",
        Some(t @ ("tip" | "frustum" | "middle" | "base")) => t,
        _ => "tip",
    };
    vec![
        ("dripstone_thickness".to_string(),
         StateValue::Str(thickness.to_string())),
        ("hanging".to_string(), StateValue::Int(
            i64::from(prop("vertical_direction") == Some("down")))),
    ]
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;

    /// Stone floor at y<=40, stone ceiling at y>=50, air
    /// between: a 9-high cave the cluster scan (range 12)
    /// finds both edges of from y=45.
    fn cave(_x: i32, y: i32, _z: i32) -> Option<&'static str> {
        if y <= 40 || y >= 50 {
            Some("stone")
        } else {
            None
        }
    }

    /// Taller cave for the large column: floor y<=30,
    /// ceiling y>=60, origin mid-air at y=45.
    fn tall_cave(_x: i32, y: i32, _z: i32) -> Option<&'static str> {
        if y <= 30 || y >= 60 {
            Some("stone")
        } else {
            None
        }
    }

    #[test]
    fn cluster_json_carries_vanilla_values() {
        let json = dripstone_cluster_json(&ClusterConfig::default())
            .unwrap();
        for needle in [
            "\"type\":\"minecraft:speleothem_cluster\"",
            "\"floor_to_ceiling_search_range\":12",
            "\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":3,\"max_inclusive\":6}",
            "\"radius\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":2,\"max_inclusive\":8}",
            "\"speleothem_block_layer_thickness\":\
             {\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":2,\"max_inclusive\":4}",
            "\"wetness\":{\"type\":\"minecraft:clamped_normal\"",
            "\"minecraft:deepslate\"",
        ] {
            assert!(json.contains(needle), "missing {needle} in {json}");
        }
        // The unbound tag must not be named (module doc).
        assert!(!json.contains("dripstone_replaceable_blocks"));
    }

    #[test]
    fn large_json_exact_vanilla_radius_sent_whole() {
        // Harmonised decode bound 1..=60: the exact vanilla
        // radius 3..=19 is the sent form, nothing clamped.
        let exact = large_dripstone_json(&LargeConfig::default())
            .unwrap();
        assert!(exact.contains(
            "\"column_radius\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":3,\"max_inclusive\":19}"),
            "{exact}");
        assert!(exact.contains(
            "\"floor_to_ceiling_search_range\":30"));
        assert!(exact.contains("\"min_radius_for_wind\":4"));
        assert_eq!(large_dripstone_sent_json(
            &LargeConfig::default()).unwrap(), exact);
        let r = sent_column_radius(&LargeConfig::default())
            .unwrap();
        assert_eq!(r.sent, (3, VANILLA_COLUMN_RADIUS_MAX));
        assert!(!r.clamped);
        assert_eq!(
            (r.configured_count(), r.sent_count(),
             r.lost_count()),
            (17, 17, 0));
    }

    #[test]
    fn large_radius_at_codec_cap_sends_exact() {
        // Widest valid config 1..=60 sends whole; above the
        // cap validation rejects before RNG.
        let mut large = LargeConfig::default();
        large.column_radius = (17, 19);
        assert!(large_dripstone_sent_json(&large).unwrap()
            .contains("\"min_inclusive\":17,\"max_inclusive\":19"));
        large.column_radius = (1, 60);
        let r = sent_column_radius(&large).unwrap();
        assert_eq!(r.sent, (1, 60));
        assert!(!r.clamped);
        large.column_radius = (61, 62);
        assert!(large_dripstone_json(&large).is_err());
        let mut rng = LegacyRandom::new(7);
        assert!(horizon_large_dripstone_cells_with(
            &large, (0, 45, 0), &mut rng, tall_cave).is_err());
        assert_eq!(rng.next_long(), LegacyRandom::new(7).next_long());
    }

    #[test]
    fn invalid_configs_error_before_rng() {
        let mut cluster = ClusterConfig::default();
        cluster.radius = (8, 2);
        assert!(dripstone_cluster_json(&cluster).is_err());
        cluster = ClusterConfig::default();
        cluster.density = (0.7, 0.3);
        assert!(dripstone_cluster_json(&cluster).is_err());
        let mut large = LargeConfig::default();
        large.column_radius = (0, 19);
        assert!(large_dripstone_json(&large).is_err());
        large = LargeConfig::default();
        large.wind_speed = (0.0, 3.0);
        assert!(large_dripstone_json(&large).is_err());
    }

    #[test]
    fn cluster_places_pointed_and_base_in_cave() {
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_dripstone_cluster_cells(
            (0, 45, 0), &mut rng, cave).unwrap();
        assert!(outcome.placed);
        assert!(outcome.count("pointed_dripstone") > 0,
                "cells: {:?}", outcome.final_cells());
        assert!(outcome.count("dripstone_block") > 0);
        // Every pointed cell carries thickness + direction.
        for cell in outcome.final_cells() {
            if cell.name == "pointed_dripstone" {
                let keys: Vec<&str> = cell.properties.iter()
                    .map(|(k, _)| *k).collect();
                assert!(keys.contains(&"thickness"), "{cell:?}");
                assert!(keys.contains(&"vertical_direction"),
                        "{cell:?}");
            }
        }
    }

    #[test]
    fn cluster_in_solid_places_nothing() {
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_dripstone_cluster_cells(
            (0, 45, 0), &mut rng, |_, _, _| Some("stone")).unwrap();
        assert!(!outcome.placed);
        assert!(outcome.cells.is_empty());
    }

    #[test]
    fn large_places_dripstone_block_column() {
        let mut rng = LegacyRandom::new(7);
        let outcome = horizon_large_dripstone_cells(
            (0, 45, 0), &mut rng, tall_cave).unwrap();
        assert!(outcome.placed);
        assert!(outcome.count("dripstone_block") > 0,
                "cells: {:?}", outcome.final_cells());
        // Large dripstone writes only the base block.
        assert_eq!(outcome.count("pointed_dripstone"), 0);
    }

    #[test]
    fn large_in_solid_places_nothing() {
        let mut rng = LegacyRandom::new(7);
        let outcome = horizon_large_dripstone_cells(
            (0, 45, 0), &mut rng, |_, _, _| Some("stone")).unwrap();
        assert!(!outcome.placed);
        assert!(outcome.cells.is_empty());
    }

    #[test]
    fn solid_origin_draws_no_rng_either_feature() {
        // Documented contract the production caller relies
        // on for stream neutrality: Horizon checks the
        // origin before any sample, so a solid origin
        // places nothing AND leaves the dedicated stream
        // untouched (unlike a placed attempt).
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_dripstone_cluster_cells(
            (0, 45, 0), &mut rng, |_, _, _| Some("stone"))
            .unwrap();
        assert!(!outcome.placed);
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(42).next_long());
        let mut rng = LegacyRandom::new(7);
        let outcome = horizon_large_dripstone_cells(
            (0, 45, 0), &mut rng, |_, _, _| Some("stone"))
            .unwrap();
        assert!(!outcome.placed);
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(7).next_long());
    }

    #[test]
    fn bedrock_states_map_merge_and_hanging() {
        let cell = HorizonPlacedCell {
            pos: (1, 2, 3),
            name: "pointed_dripstone",
            properties: vec![
                ("thickness", "tip_merge"),
                ("vertical_direction", "down"),
                ("waterlogged", "true"),
            ],
        };
        assert_eq!(bedrock_states(&cell), vec![
            ("dripstone_thickness".to_string(),
             StateValue::Str("merge".to_string())),
            ("hanging".to_string(), StateValue::Int(1)),
        ]);
        let up = HorizonPlacedCell {
            pos: (1, 2, 3),
            name: "pointed_dripstone",
            properties: vec![
                ("thickness", "frustum"),
                ("vertical_direction", "up"),
                ("waterlogged", "false"),
            ],
        };
        assert_eq!(bedrock_states(&up), vec![
            ("dripstone_thickness".to_string(),
             StateValue::Str("frustum".to_string())),
            ("hanging".to_string(), StateValue::Int(0)),
        ]);
        let base = HorizonPlacedCell {
            pos: (1, 2, 3),
            name: "dripstone_block",
            properties: Vec::new(),
        };
        assert!(bedrock_states(&base).is_empty());
    }

    #[test]
    fn sent_radius_contract_is_machine_readable() {
        // Vanilla default: configured 3..=19, sent 3..=19.
        let r = sent_column_radius(&LargeConfig::default())
            .unwrap();
        assert_eq!(r.configured, (3, VANILLA_COLUMN_RADIUS_MAX));
        assert_eq!(r.sent, (3, VANILLA_COLUMN_RADIUS_MAX));
        assert!(!r.clamped);
        assert_eq!(r.cap, VENDORED_COLUMN_RADIUS_MAX);
        // Sent JSON is the exact JSON (no clamp anywhere in
        // the valid range, boundaries included).
        for configured in [(3, 16), (3, 17), (16, 19), (1, 60)] {
            let mut config = LargeConfig::default();
            config.column_radius = configured;
            let r = sent_column_radius(&config).unwrap();
            assert_eq!(r.sent, configured);
            assert!(!r.clamped);
            assert_eq!(r.lost_count(), 0);
            assert_eq!(
                large_dripstone_sent_json(&config).unwrap(),
                large_dripstone_json(&config).unwrap());
        }
    }

    #[test]
    fn nan_configs_error_before_rng() {
        // NaN must not slip past range checks into JSON
        // (`{:?}` would emit `NaN`, undecodable) on either
        // feature, and the rejected placement call must not
        // draw RNG.
        let mut cluster = ClusterConfig::default();
        cluster.chance_of_speleothem_at_max_distance_from_center
            = f32::NAN;
        assert!(dripstone_cluster_json(&cluster).is_err());
        cluster = ClusterConfig::default();
        cluster.density = (f32::NAN, 0.7);
        assert!(dripstone_cluster_json(&cluster).is_err());
        let mut large = LargeConfig::default();
        large.wind_speed = (0.0, f32::NAN);
        assert!(sent_column_radius(&large).is_err());
        assert!(large_dripstone_sent_json(&large).is_err());
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_large_dripstone_cells_with(
            &large, (0, 45, 0), &mut rng, tall_cave).is_err());
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
    }

    #[test]
    fn invalid_cluster_config_errors_before_rng() {
        let mut cluster = ClusterConfig::default();
        cluster.radius = (8, 2);
        let mut rng = LegacyRandom::new(11);
        assert!(horizon_dripstone_cluster_cells_with(
            &cluster, (0, 45, 0), &mut rng, cave).is_err());
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(11).next_long());
    }

    #[test]
    fn outcome_cells_stamp_to_valid_bedrock_states() {
        // Every cell either feature writes is one of the
        // three documented names, and pointed cells always
        // map to a real Bedrock thickness + hanging bit.
        let mut rng = LegacyRandom::new(42);
        let cluster = horizon_dripstone_cluster_cells(
            (0, 45, 0), &mut rng, cave).unwrap();
        let mut rng = LegacyRandom::new(7);
        let large = horizon_large_dripstone_cells(
            (0, 45, 0), &mut rng, tall_cave).unwrap();
        for cell in cluster.final_cells().iter()
            .chain(large.final_cells().iter()) {
            assert!(matches!(cell.name,
                "dripstone_block" | "pointed_dripstone"
                | "water"), "{cell:?}");
            let states = bedrock_states(cell);
            if cell.name == "pointed_dripstone" {
                assert!(matches!(&states[0].1,
                    StateValue::Str(t) if matches!(t.as_str(),
                        "tip" | "merge" | "frustum"
                        | "middle" | "base")), "{cell:?}");
                assert!(matches!(states[1].1,
                    StateValue::Int(0 | 1)), "{cell:?}");
            } else {
                assert!(states.is_empty(), "{cell:?}");
            }
        }
    }

    #[test]
    fn bedrock_states_never_emit_unknown_thickness() {
        for thickness in [None, Some("bogus"), Some("")] {
            let mut properties = vec![
                ("vertical_direction", "up")];
            if let Some(t) = thickness {
                properties.push(("thickness", t));
            }
            let cell = HorizonPlacedCell {
                pos: (0, 0, 0),
                name: "pointed_dripstone",
                properties,
            };
            assert_eq!(bedrock_states(&cell)[0].1,
                StateValue::Str("tip".to_string()));
        }
    }

    #[test]
    fn bedrock_block_name_maps_only_known_cells() {
        for (name, want) in [
            ("dripstone_block",
             Some("minecraft:dripstone_block")),
            ("minecraft:dripstone_block",
             Some("minecraft:dripstone_block")),
            ("pointed_dripstone",
             Some("minecraft:pointed_dripstone")),
            ("minecraft:pointed_dripstone",
             Some("minecraft:pointed_dripstone")),
            ("water", Some("minecraft:water")),
            ("minecraft:water", Some("minecraft:water")),
            ("air", None),
            ("minecraft:air", None),
            ("stone", None),
            ("", None),
            ("minecraft:", None),
        ] {
            let cell = HorizonPlacedCell {
                pos: (0, 0, 0), name, properties: Vec::new(),
            };
            assert_eq!(bedrock_block_name(&cell), want, "{name}");
        }
        // Prefixed pointed cells still get Bedrock states;
        // unknown cells get none AND no name (skip, not stone).
        let cell = HorizonPlacedCell {
            pos: (0, 0, 0),
            name: "minecraft:pointed_dripstone",
            properties: vec![
                ("thickness", "tip_merge"),
                ("vertical_direction", "down"),
            ],
        };
        assert_eq!(bedrock_states(&cell)[0].1,
            StateValue::Str("merge".to_string()));
        assert_eq!(bedrock_states(&cell)[1].1,
            StateValue::Int(1));
    }

    #[test]
    fn json_carries_every_vendored_decode_field() {
        // Field names exactly as vendored decode reads them
        // (dripstone.rs:266-314 cluster, :602-669 large); a
        // renamed/dropped field would fail Horizon decode
        // opaquely at placement time instead of here.
        let cluster =
            dripstone_cluster_json(&ClusterConfig::default())
                .unwrap();
        for field in [
            "base_block", "pointed_block",
            "replaceable_blocks",
            "floor_to_ceiling_search_range", "height",
            "radius",
            "max_stalagmite_stalactite_height_diff",
            "height_deviation",
            "speleothem_block_layer_thickness", "density",
            "wetness",
            "chance_of_speleothem_at_max_distance_from_center",
            "max_distance_from_edge_affecting_chance_of_speleothem",
            "max_distance_from_center_affecting_height_bias",
        ] {
            assert!(cluster.contains(&format!("\"{field}\"")),
                    "cluster missing {field}: {cluster}");
        }
        let large = large_dripstone_sent_json(
            &LargeConfig::default()).unwrap();
        for field in [
            "replaceable_blocks",
            "floor_to_ceiling_search_range", "column_radius",
            "height_scale",
            "max_column_radius_to_cave_height_ratio",
            "stalactite_bluntness", "stalagmite_bluntness",
            "wind_speed", "min_radius_for_wind",
            "min_bluntness_for_wind",
        ] {
            assert!(large.contains(&format!("\"{field}\"")),
                    "large missing {field}: {large}");
        }
        // Vanilla large values ride along, not just names.
        for needle in [
            "\"max_column_radius_to_cave_height_ratio\":0.33",
            "\"min_bluntness_for_wind\":0.6",
            "\"height_scale\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0.4,\"max_exclusive\":2.0}",
        ] {
            assert!(large.contains(needle),
                    "missing {needle} in {large}");
        }
    }

    #[test]
    fn vanilla_float_values_ride_in_both_jsons() {
        // Every vanilla float, not just field names: a
        // typo'd default would otherwise ship silently.
        let cluster =
            dripstone_cluster_json(&ClusterConfig::default())
                .unwrap();
        for needle in [
            "\"density\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0.3,\"max_exclusive\":0.7}",
            "\"wetness\":{\"type\":\
             \"minecraft:clamped_normal\",\"mean\":0.1,\
             \"deviation\":0.3,\"min\":0.1,\"max\":0.9}",
            "\"chance_of_speleothem_at_max_distance_\
             from_center\":0.1",
            "\"max_stalagmite_stalactite_height_diff\":1",
            "\"height_deviation\":3",
            "\"max_distance_from_edge_affecting_chance_\
             of_speleothem\":3",
            "\"max_distance_from_center_affecting_\
             height_bias\":8",
        ] {
            assert!(cluster.contains(needle),
                    "missing {needle} in {cluster}");
        }
        let large = large_dripstone_sent_json(
            &LargeConfig::default()).unwrap();
        for needle in [
            "\"stalactite_bluntness\":{\"type\":\
             \"minecraft:uniform\",\"min_inclusive\":0.3,\
             \"max_exclusive\":0.9}",
            "\"stalagmite_bluntness\":{\"type\":\
             \"minecraft:uniform\",\"min_inclusive\":0.4,\
             \"max_exclusive\":1.0}",
            "\"wind_speed\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0.0,\"max_exclusive\":0.3}",
        ] {
            assert!(large.contains(needle),
                    "missing {needle} in {large}");
        }
    }

    #[test]
    fn equal_float_ranges_and_nonfinite_rejected() {
        // Vendored uniform float decode rejects
        // max_exclusive <= min_inclusive (value_provider.rs);
        // validate must reject here, before JSON/RNG, not
        // emit undecodable JSON.
        let mut cluster = ClusterConfig::default();
        cluster.density = (0.5, 0.5);
        assert!(dripstone_cluster_json(&cluster).is_err());
        cluster = ClusterConfig::default();
        cluster.wetness = (f32::INFINITY, 0.3, 0.1, 0.9);
        assert!(dripstone_cluster_json(&cluster).is_err());
        cluster = ClusterConfig::default();
        cluster.wetness = (0.1, -0.3, 0.1, 0.9);
        assert!(dripstone_cluster_json(&cluster).is_err());
        cluster = ClusterConfig::default();
        cluster.wetness = (0.1, 0.3, 0.9, 0.1);
        assert!(dripstone_cluster_json(&cluster).is_err());
        cluster = ClusterConfig::default();
        cluster
            .chance_of_speleothem_at_max_distance_from_center
            = 1.1;
        assert!(dripstone_cluster_json(&cluster).is_err());
        let mut large = LargeConfig::default();
        large.wind_speed = (0.0, 0.0);
        assert!(large_dripstone_sent_json(&large).is_err());
        large = LargeConfig::default();
        large.height_scale = (1.0, 1.0);
        assert!(large_dripstone_sent_json(&large).is_err());
        large = LargeConfig::default();
        large.max_column_radius_to_cave_height_ratio
            = f32::NAN;
        assert!(large_dripstone_sent_json(&large).is_err());
        large = LargeConfig::default();
        large.min_bluntness_for_wind = f32::INFINITY;
        assert!(large_dripstone_sent_json(&large).is_err());
        // Below the vendored bluntness floor (0.1).
        large = LargeConfig::default();
        large.stalactite_bluntness = (0.05, 0.9);
        assert!(large_dripstone_sent_json(&large).is_err());
        large = LargeConfig::default();
        large.floor_to_ceiling_search_range = 513;
        assert!(large_dripstone_sent_json(&large).is_err());
    }

    #[test]
    fn boundary_configs_still_build() {
        // Validate bounds are inclusive where vendored
        // decode is: tightening past these would reject
        // decodable configs.
        let mut cluster = ClusterConfig::default();
        cluster.density = (0.0, 2.0);
        cluster.wetness = (0.5, 0.0, 0.0, 2.0);
        cluster
            .chance_of_speleothem_at_max_distance_from_center
            = 0.0;
        assert!(dripstone_cluster_json(&cluster).is_ok());
        cluster
            .chance_of_speleothem_at_max_distance_from_center
            = 1.0;
        assert!(dripstone_cluster_json(&cluster).is_ok());
        let mut large = LargeConfig::default();
        large.height_scale = (0.0, 20.0);
        large.wind_speed = (0.0, 2.0);
        large.max_column_radius_to_cave_height_ratio = 0.1;
        large.min_bluntness_for_wind = 0.0;
        assert!(large_dripstone_sent_json(&large).is_ok());
        large.max_column_radius_to_cave_height_ratio = 1.0;
        large.min_bluntness_for_wind = 5.0;
        assert!(large_dripstone_sent_json(&large).is_ok());
    }

    #[test]
    fn same_seed_same_outcome_cells() {
        // Dedicated-stream determinism the caller relies
        // on: identical seed + snapshot, identical writes.
        let run = || {
            let mut rng = LegacyRandom::new(42);
            horizon_dripstone_cluster_cells(
                (0, 45, 0), &mut rng, cave).unwrap()
        };
        assert_eq!(run(), run());
        let run = || {
            let mut rng = LegacyRandom::new(7);
            horizon_large_dripstone_cells(
                (0, 45, 0), &mut rng, tall_cave).unwrap()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn replaceable_set_is_exact_and_shared() {
        assert_eq!(REPLACEABLE_BLOCKS, [
            "stone", "granite", "diorite", "andesite",
            "tuff", "deepslate",
        ]);
        // Sibling lane re-exports this set (speleothem.rs:178);
        // the two lanes must not drift apart.
        assert_eq!(
            crate::live48::speleothem::REPLACEABLE_BLOCKS,
            REPLACEABLE_BLOCKS);
        let json = dripstone_cluster_json(
            &ClusterConfig::default()).unwrap();
        for name in REPLACEABLE_BLOCKS {
            assert!(json.contains(
                &format!("\"minecraft:{name}\"")), "{json}");
        }
    }

    #[test]
    fn sent_radius_counts_saturate_on_hand_built_extremes() {
        // Pub fields: extreme hand-built ranges must not
        // overflow-panic in debug builds.
        let r = SentColumnRadius {
            configured: (i32::MIN, i32::MAX),
            sent: (i32::MIN, i32::MAX),
            clamped: false,
            cap: VENDORED_COLUMN_RADIUS_MAX,
        };
        assert_eq!(r.configured_count(), i32::MAX);
        assert_eq!(r.sent_count(), i32::MAX);
        assert_eq!(r.lost_count(), 0);
        // Inverted hand-built ranges count as empty, never
        // negative (doc: lost is 0 when nothing was lost).
        let r = SentColumnRadius {
            configured: (10, 3),
            sent: (3, 10),
            clamped: false,
            cap: VENDORED_COLUMN_RADIUS_MAX,
        };
        assert_eq!(r.configured_count(), 0);
        assert_eq!(r.sent_count(), 8);
        assert_eq!(r.lost_count(), 0);
        // Hand-built flag/range disagreement: the count
        // follows the ranges, not `clamped` (doc above).
        let r = SentColumnRadius {
            configured: (3, 19),
            sent: (3, 16),
            clamped: false,
            cap: VENDORED_COLUMN_RADIUS_MAX,
        };
        assert_eq!(r.lost_count(), 3);
    }

    #[test]
    fn pool_water_cell_stamps_stateless() {
        // Cluster pool water is the third writable cell:
        // named, but no Bedrock states (caller uses `put`).
        for name in ["water", "minecraft:water"] {
            let cell = HorizonPlacedCell {
                pos: (0, 41, 0), name, properties: Vec::new(),
            };
            assert_eq!(bedrock_block_name(&cell),
                       Some("minecraft:water"));
            assert!(bedrock_states(&cell).is_empty());
        }
    }
}

//! Measured BDS black-box evidence for the biome-climate flip.
//!
//! EXBY decision 2026-12-18 04:55 Tehran: build density from our own
//! BDS black-box discoveries/measurements, invent no numbers, and do
//! not sit idle waiting for a fresh harvest; flip climate on measured
//! evidence. This module is that evidence, encoded once, plus the
//! evaluator the integrator runs before replacing
//! `worldgen::Gen::climate_at` with router climate sampling (that
//! caller lives outside `density/`, so the flip itself is not taken
//! here and no vanilla/phone claim is made).
//!
//! Every number below is a stored measurement, with its source:
//! - Origin biomes/thresholds: BDS black-box origin biomes pinned in
//!   `src/vanilla_noise.rs::climate_matches_bds_origin_biomes`
//!   (20261214 snowy taiga, temperature < -0.45; 42 dark forest,
//!   humidity > 0.3; 12345 ocean, continentalness < -0.19).
//! - Harvest baselines: `docs/GENERATION.md`, "Metrics (BDS
//!   black-box, stored harvests)" — BDS 1.21.50.10 LevelDB harvests
//!   from 2026-12-14, velors dumps 2026-12-15 after the audit fixes.
//!   Seed 20261214 biome-exact is `None`: the stored BDS biome ids
//!   there are a known parser artifact and the doc says not to quote
//!   a biome % for it; corrected origin biomes are snowy
//!   taiga/snowy plains/frozen river/snowy beach.
//! - Quantization/tolerance: vanilla `Climate.quantizeCoord`
//!   (x10000, f32 multiply then saturating cast, as
//!   `horizon-world`'s `quantize` does) and the one-quantized-unit
//!   agreement bound already pinned by
//!   `src/density.rs::wave5_router_climate_sampler_quantized_agreement`.
//!
//! Nothing here is a fresh harvest: a `Ready` verdict means the
//! supplied router samples agree with the live path at quantization
//! AND reproduce every measured BDS origin biome. It does not prove
//! zero biome-id flips over a full harvest, and EXBY's phone test
//! still gates any vanilla claim.

/// Vanilla `Climate.quantizeCoord` scale.
pub const QUANTIZE_SCALE: f32 = 10_000.0;
/// Agreement bound in quantized units (wave5 pin, see header).
pub const MAX_QUANTIZED_DELTA: i64 = 1;
/// Climate axis order of the five-field live sample
/// (`Climate::sample` / `Gen::climate_at`): temperature, humidity,
/// continentalness, erosion, weirdness. The six-field router order
/// inserts depth between erosion and weirdness.
pub const LIVE_AXIS_TEMPERATURE: usize = 0;
pub const LIVE_AXIS_HUMIDITY: usize = 1;
pub const LIVE_AXIS_CONTINENTALNESS: usize = 2;

/// One measured BDS origin biome and the climate sign that proves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BdsOriginBiome {
    pub seed: i64,
    pub biome: &'static str,
    /// Index into the five-field live climate sample.
    pub axis: usize,
    pub threshold: f64,
    /// `true`: measured value sits below `threshold`; else above.
    pub below: bool,
}

pub const BDS_ORIGIN_BIOMES: [BdsOriginBiome; 3] = [
    BdsOriginBiome {
        seed: 20261214,
        biome: "snowy taiga",
        axis: LIVE_AXIS_TEMPERATURE,
        threshold: -0.45,
        below: true,
    },
    BdsOriginBiome {
        seed: 42,
        biome: "dark forest",
        axis: LIVE_AXIS_HUMIDITY,
        threshold: 0.3,
        below: false,
    },
    BdsOriginBiome {
        seed: 12345,
        biome: "ocean",
        axis: LIVE_AXIS_CONTINENTALNESS,
        threshold: -0.19,
        below: true,
    },
];

impl BdsOriginBiome {
    /// Does a five-field climate sample at this seed's origin
    /// reproduce the measured BDS biome sign?
    pub fn holds(&self, climate: [f64; 5]) -> bool {
        // `axis` is a public field: an out-of-range axis is failed
        // evidence, not a panic in the flip evaluator.
        let Some(&value) = climate.get(self.axis) else {
            return false;
        };
        // Every axis, not only the measured one: a router sample
        // with NaN humidity still "passes" a temperature sign check,
        // yet flipping to it feeds NaN into biome selection.
        // Finite is not enough: a 1e300 axis passes a sign check
        // yet saturates vanilla quantization (see
        // `quantize_checked`), so every axis must survive the
        // same checked quantization the quart samples face.
        // The threshold faces it too: it is a public field, and
        // a finite-but-huge threshold (1e300 below / -1e300
        // above) makes the sign check trivially true for any
        // sample, which is invalid evidence, not a measurement.
        climate
            .iter()
            .all(|axis_value| quantize_checked(*axis_value).is_some())
            && quantize_checked(self.threshold).is_some()
            && if self.below {
                value < self.threshold
            } else {
                value > self.threshold
            }
    }
}

/// One stored BDS-harvest baseline row (see header for provenance).
/// Percentages/MAE are the post-audit-fix velors-vs-BDS numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BdsHarvestBaseline {
    pub seed: i64,
    pub common_chunks: u32,
    pub height_exact_percent: f64,
    pub height_mae: f64,
    pub top_exact_percent: f64,
    /// `None` where the stored BDS biome ids are a parser artifact
    /// (seed 20261214); never quote a biome % there.
    pub biome_exact_percent: Option<f64>,
    pub histogram_overlap_percent: f64,
}

pub const BDS_HARVEST_BASELINES: [BdsHarvestBaseline; 3] = [
    BdsHarvestBaseline {
        seed: 20261214,
        common_chunks: 32,
        height_exact_percent: 53.4,
        height_mae: 2.11,
        top_exact_percent: 44.3,
        biome_exact_percent: None,
        histogram_overlap_percent: 91.4,
    },
    BdsHarvestBaseline {
        seed: 42,
        common_chunks: 60,
        height_exact_percent: 37.1,
        height_mae: 3.35,
        top_exact_percent: 50.0,
        biome_exact_percent: Some(96.3),
        histogram_overlap_percent: 82.0,
    },
    BdsHarvestBaseline {
        seed: 12345,
        common_chunks: 34,
        height_exact_percent: 96.7,
        height_mae: 0.35,
        top_exact_percent: 97.6,
        biome_exact_percent: Some(94.9),
        histogram_overlap_percent: 82.7,
    },
];

impl BdsHarvestBaseline {
    pub fn for_seed(seed: i64) -> Option<&'static Self> {
        BDS_HARVEST_BASELINES.iter().find(|row| row.seed == seed)
    }

    /// Regression check for a fresh harvest diff against this stored
    /// baseline: `true` if any measured metric got worse. A fresh
    /// biome % missing where a measured baseline exists is lost
    /// evidence and counts as regressed; only the baseline-`None`
    /// parser-artifact seed is exempt either way (and no biome %
    /// may be invented to fill that gap). Non-finite fresh numbers
    /// are regressed too, and so is an invalid baseline row itself:
    /// the fields are public, and a NaN baseline makes every
    /// comparison below `false`, which would report even a 0% /
    /// MAE-999 fresh harvest as not regressed.
    pub fn regressed(
        &self,
        height_exact_percent: f64,
        height_mae: f64,
        biome_exact_percent: Option<f64>,
    ) -> bool {
        // Invalid baseline evidence fails closed (see doc): no
        // common chunks, a percent outside 0..=100, or a negative /
        // non-finite MAE in the stored row is not a measurement a
        // fresh harvest can be cleared against.
        let baseline_valid = self.common_chunks > 0
            && (0.0..=100.0).contains(&self.height_exact_percent)
            && self.height_mae.is_finite()
            && self.height_mae >= 0.0
            && (0.0..=100.0).contains(&self.top_exact_percent)
            && self
                .biome_exact_percent
                .is_none_or(|percent| (0.0..=100.0).contains(&percent))
            && (0.0..=100.0).contains(&self.histogram_overlap_percent);
        if !baseline_valid {
            return true;
        }
        // Impossible fresh measurements (percent outside 0..=100,
        // negative MAE) are invalid evidence, not an improvement:
        // e.g. 200% / -1.0 MAE must not pass as "not regressed".
        if !(0.0..=100.0).contains(&height_exact_percent)
            || !height_mae.is_finite()
            || height_mae < 0.0
        {
            return true;
        }
        if height_exact_percent < self.height_exact_percent || height_mae > self.height_mae {
            return true;
        }
        match (self.biome_exact_percent, biome_exact_percent) {
            (_, Some(fresh)) if !(0.0..=100.0).contains(&fresh) => true,
            (Some(base), Some(fresh)) => fresh < base,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }
}

/// Vanilla quantization: f32 multiply, then saturating cast.
pub fn quantize(value: f64) -> i64 {
    (value as f32 * QUANTIZE_SCALE) as i64
}

/// [`quantize`] without saturation masking: `None` when the scaled
/// value is non-finite or outside the i64 range. A finite-but-huge
/// live value (1e300) overflows f32 to infinity and saturates to
/// `i64::MAX`, so plain [`quantize`] would report perfect agreement
/// against a router value of `i64::MAX` for two wildly different
/// inputs. The bound is i64 representability, not a measured
/// climate number.
pub fn quantize_checked(value: f64) -> Option<i64> {
    let scaled = value as f32 * QUANTIZE_SCALE;
    if scaled.is_finite() && scaled.abs() < i64::MAX as f32 {
        Some(scaled as i64)
    } else {
        None
    }
}

/// One quart cell sampled both ways: router six-field quantized
/// target (temperature, humidity, continentalness, erosion, depth,
/// weirdness) vs the live five fields plus the engine depth root,
/// assembled in the same six-field order by the caller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuartClimateSample {
    pub quart: [i32; 3],
    pub router_quantized: [i64; 6],
    pub live: [f64; 6],
}

impl QuartClimateSample {
    /// The one assembly site for a flip sample, so the integrator
    /// never restates the axis order or the quantization outside
    /// this module: both paths arrive as five-field climates
    /// (temperature, humidity, continentalness, erosion,
    /// weirdness) plus their cave depth, and leave in the
    /// six-field router order (depth inserted between erosion
    /// and weirdness), router side quantized with vanilla
    /// `quantizeCoord`. `quart` is the quart cell both paths
    /// sampled (quart coordinates, not block coordinates: the
    /// evaluator reads surface vs cave off `quart[1]`'s sign,
    /// which quart and block y share, and dedupes on the cell).
    /// Hand-assembling the six-field arrays at the call site is
    /// exactly how depth/weirdness get swapped and manufacture
    /// axis flips the harvest never measured.
    pub fn from_paths(
        quart: [i32; 3],
        router_climate: [f64; 5],
        router_depth: f64,
        live_climate: [f64; 5],
        live_depth: f64,
    ) -> Self {
        let six = |climate: [f64; 5], depth: f64| {
            [
                climate[0], climate[1], climate[2], climate[3], depth, climate[4],
            ]
        };
        Self {
            quart,
            router_quantized: six(router_climate, router_depth).map(quantize),
            live: six(live_climate, live_depth),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimateFlipDecision {
    /// Measured evidence supports the flip (see header limits).
    Ready,
    /// At least one measured-evidence condition failed; the report
    /// fields say which. Never average a flip away.
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClimateFlipReport {
    pub samples: usize,
    /// Quart cells with quart y >= 0.
    pub surface_cells: usize,
    /// Quart cells with quart y < 0 (depth axis matters here;
    /// surface-only evidence cannot flip cave biomes).
    pub cave_cells: usize,
    /// Largest axis delta, capped at `i64::MAX`; also `i64::MAX`
    /// when a live axis is non-finite/saturating (unbounded
    /// delta), so the field never reports 0 beside a flip.
    pub max_quantized_delta: i64,
    /// Axis samples disagreeing by more than one quantized unit,
    /// plus any non-finite or saturating live axis, plus any axis
    /// where a duplicated quart cell contradicts its first sample
    /// by more than one quantized unit.
    pub axis_flips: usize,
    pub origin_checks_passed: usize,
    pub origin_checks_total: usize,
    pub decision: ClimateFlipDecision,
}

/// Evaluate the climate flip on measured evidence only.
///
/// `origin_climates` are five-field samples at block (0, 0) for the
/// BDS origin seeds, taken through the *router* path being flipped
/// to — flipping to a path that cannot reproduce the measured BDS
/// origin biomes is blocked even if it agrees with the live path.
/// `Ready` requires: at least one surface and one cave quart cell,
/// zero axis flips beyond [`MAX_QUANTIZED_DELTA`], and every
/// measured origin biome reproduced (all three seeds supplied).
pub fn evaluate_climate_flip(
    samples: &[QuartClimateSample],
    origin_climates: &[(i64, [f64; 5])],
) -> ClimateFlipReport {
    let mut surface_cells = 0usize;
    let mut cave_cells = 0usize;
    let mut max_quantized_delta = 0i64;
    let mut axis_flips = 0usize;
    // First sample per quart cell, for coverage dedupe and the
    // contradiction check below. A harvest is thousands of cells;
    // rescanning all earlier samples per cell made the evaluator
    // quadratic in exactly the input size it exists for.
    let mut first_of_quart: crate::fast_hash::FxHashMap<[i32; 3], usize> =
        crate::fast_hash::FxHashMap::default();
    for (index, sample) in samples.iter().enumerate() {
        // Cell counts are evidence breadth: a duplicated quart cell
        // must not inflate surface/cave coverage.
        let earlier_same_quart = first_of_quart
            .get(&sample.quart)
            .map(|&first| &samples[first]);
        first_of_quart.entry(sample.quart).or_insert(index);
        if earlier_same_quart.is_none() {
            if sample.quart[1] < 0 {
                cave_cells += 1;
            } else {
                surface_cells += 1;
            }
        }
        // A duplicated cell whose two samples each agree internally
        // yet contradict each other is inconsistent evidence for
        // that cell, not extra coverage: deduping the count alone
        // let it reach `Ready`. Materiality is the same one
        // quantized unit as the router/live agreement bound, so a
        // sub-unit resample difference still passes.
        if let Some(earlier) = earlier_same_quart {
            for axis in 0..6 {
                let router_delta = (i128::from(sample.router_quantized[axis])
                    - i128::from(earlier.router_quantized[axis]))
                .abs();
                let live_delta = match (
                    quantize_checked(sample.live[axis]),
                    quantize_checked(earlier.live[axis]),
                ) {
                    (Some(current), Some(first)) => {
                        (i128::from(current) - i128::from(first)).abs()
                    }
                    // A non-finite/saturating live axis already
                    // counts as a flip in the agreement loop below.
                    _ => 0,
                };
                if router_delta > i128::from(MAX_QUANTIZED_DELTA)
                    || live_delta > i128::from(MAX_QUANTIZED_DELTA)
                {
                    axis_flips += 1;
                }
            }
        }
        for axis in 0..6 {
            let Some(live_quantized) = quantize_checked(sample.live[axis]) else {
                axis_flips += 1;
                max_quantized_delta = i64::MAX;
                continue;
            };
            // i128: router values are caller-supplied and quantize()
            // saturates, so i64 subtraction/abs can overflow (panic
            // in debug, wrap to a small delta in release) exactly on
            // the wildest disagreement this gate exists to block.
            let delta =
                (i128::from(sample.router_quantized[axis]) - i128::from(live_quantized)).abs();
            max_quantized_delta =
                max_quantized_delta.max(delta.min(i128::from(i64::MAX)) as i64);
            if delta > i128::from(MAX_QUANTIZED_DELTA) {
                axis_flips += 1;
            }
        }
    }
    // Exactly one sample per measured seed: first-match lookup let a
    // duplicated seed hide a contradictory second sample.
    let origin_checks_passed = BDS_ORIGIN_BIOMES
        .iter()
        .filter(|evidence| {
            let mut matching = origin_climates
                .iter()
                .filter(|(seed, _)| *seed == evidence.seed);
            matches!(
                (matching.next(), matching.next()),
                (Some((_, climate)), None) if evidence.holds(*climate)
            )
        })
        .count();
    let decision = if surface_cells > 0
        && cave_cells > 0
        && axis_flips == 0
        && origin_checks_passed == BDS_ORIGIN_BIOMES.len()
    {
        ClimateFlipDecision::Ready
    } else {
        ClimateFlipDecision::Blocked
    };
    ClimateFlipReport {
        samples: samples.len(),
        surface_cells,
        cave_cells,
        max_quantized_delta,
        axis_flips,
        origin_checks_passed,
        origin_checks_total: BDS_ORIGIN_BIOMES.len(),
        decision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic router/live inputs for the evaluator only; the
    // measured facts under test are the thresholds/baselines above.
    fn agreeing(quart: [i32; 3]) -> QuartClimateSample {
        let live = [-0.5, 0.4, -0.3, 0.1, 0.0, 0.2];
        QuartClimateSample {
            quart,
            router_quantized: live.map(quantize),
            live,
        }
    }

    fn origins() -> [(i64, [f64; 5]); 3] {
        [
            (20261214, [-0.5, 0.0, 0.0, 0.0, 0.0]),
            (42, [0.0, 0.4, 0.0, 0.0, 0.0]),
            (12345, [0.0, 0.0, -0.3, 0.0, 0.0]),
        ]
    }

    #[test]
    fn measured_evidence_is_internally_consistent() {
        // Every origin seed has a harvest baseline row, and the
        // parser-artifact seed carries no invented biome %.
        for evidence in BDS_ORIGIN_BIOMES {
            assert!(BdsHarvestBaseline::for_seed(evidence.seed).is_some());
        }
        assert_eq!(
            BdsHarvestBaseline::for_seed(20261214)
                .unwrap()
                .biome_exact_percent,
            None
        );
        assert!(BdsHarvestBaseline::for_seed(7).is_none());
        // Exact measured rows (docs/GENERATION.md post-audit-fix
        // column; src/vanilla_noise.rs origin thresholds), pinned
        // so a later edit cannot drift a number silently.
        assert_eq!(
            BDS_ORIGIN_BIOMES.map(|e| (e.seed, e.biome, e.axis, e.threshold, e.below)),
            [
                (20261214, "snowy taiga", 0, -0.45, true),
                (42, "dark forest", 1, 0.3, false),
                (12345, "ocean", 2, -0.19, true),
            ]
        );
        assert_eq!(
            BDS_HARVEST_BASELINES.map(|r| (
                r.seed,
                r.common_chunks,
                r.height_exact_percent,
                r.height_mae,
                r.top_exact_percent,
                r.biome_exact_percent,
                r.histogram_overlap_percent,
            )),
            [
                (20261214, 32, 53.4, 2.11, 44.3, None, 91.4),
                (42, 60, 37.1, 3.35, 50.0, Some(96.3), 82.0),
                (12345, 34, 96.7, 0.35, 97.6, Some(94.9), 82.7),
            ]
        );
    }

    #[test]
    fn flip_ready_only_with_surface_cave_agreement_and_bds_origins() {
        let samples = [agreeing([0, 16, 0]), agreeing([9, -8, -23])];
        let report = evaluate_climate_flip(&samples, &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Ready);
        assert_eq!((report.surface_cells, report.cave_cells), (1, 1));
        assert_eq!(report.axis_flips, 0);
        assert_eq!(report.origin_checks_passed, 3);

        // Surface-only evidence cannot flip cave biomes.
        let report = evaluate_climate_flip(&samples[..1], &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);

        // One axis beyond one quantized unit blocks, unaveraged.
        let mut flipped = samples;
        flipped[1].router_quantized[4] += MAX_QUANTIZED_DELTA + 1;
        let report = evaluate_climate_flip(&flipped, &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.axis_flips, 1);

        // Agreement with live is not enough if the router path
        // misses a measured BDS origin biome.
        let mut bad_origins = origins();
        bad_origins[0].1[LIVE_AXIS_TEMPERATURE] = 0.0;
        let report = evaluate_climate_flip(&samples, &bad_origins);
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.origin_checks_passed, 2);

        // Missing origin seed blocks; non-finite live axis flips.
        let report = evaluate_climate_flip(&samples, &origins()[..2]);
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        let mut nan = samples;
        nan[0].live[0] = f64::NAN;
        let report = evaluate_climate_flip(&nan, &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.axis_flips, 1);
        // Unbounded delta is reported capped, never as 0.
        assert_eq!(report.max_quantized_delta, i64::MAX);

        // Wild router values block instead of overflowing the delta;
        // the saturating live axis counts as a flip, not a delta.
        let mut wild = samples;
        wild[0].router_quantized[0] = i64::MIN;
        wild[0].live[0] = 1.0e30;
        let report = evaluate_climate_flip(&wild, &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.axis_flips, 1);

        // Saturation must not masquerade as agreement: finite 1e300
        // quantizes (saturating) to i64::MAX, matching a router
        // i64::MAX exactly under plain quantize().
        assert_eq!(quantize(1.0e300), i64::MAX);
        assert_eq!(quantize_checked(1.0e300), None);
        assert_eq!(quantize_checked(-1.0e300), None);
        assert_eq!(quantize_checked(f64::NAN), None);
        assert_eq!(quantize_checked(-0.5), Some(-5000));
        let mut saturated = samples;
        saturated[0].router_quantized[0] = i64::MAX;
        saturated[0].live[0] = 1.0e300;
        let report = evaluate_climate_flip(&saturated, &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.axis_flips, 1);

        // A non-finite axis the origin sign check does not measure
        // still blocks: humidity passes for seed 42, temperature
        // is NaN, and the flip must not feed NaN to biome choice.
        let mut nan_origin = origins();
        nan_origin[1].1[LIVE_AXIS_TEMPERATURE] = f64::NAN;
        let report = evaluate_climate_flip(&samples, &nan_origin);
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.origin_checks_passed, 2);

        // A duplicated origin seed cannot hide a contradictory sample.
        let mut dup_origins = origins().to_vec();
        dup_origins.push((42, [0.0, -1.0, 0.0, 0.0, 0.0]));
        let report = evaluate_climate_flip(&samples, &dup_origins);
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.origin_checks_passed, 2);

        // Duplicated quart cells do not inflate coverage counts.
        let dup_cells = [samples[0], samples[0], samples[1]];
        let report = evaluate_climate_flip(&dup_cells, &origins());
        assert_eq!((report.surface_cells, report.cave_cells), (1, 1));
        assert_eq!(report.decision, ClimateFlipDecision::Ready);

        // A duplicated cell contradicting its first sample blocks,
        // even when each copy agrees router-vs-live internally:
        // same quart, temperature shifted by 100 quantized units.
        let mut contradictory = samples[0];
        contradictory.live[0] += 0.01;
        contradictory.router_quantized = contradictory.live.map(quantize);
        let report =
            evaluate_climate_flip(&[samples[0], contradictory, samples[1]], &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!((report.surface_cells, report.cave_cells), (1, 1));
        assert!(report.axis_flips >= 1);

        // A sub-unit resample difference on a duplicated cell is
        // within the same one-unit bound and does not block.
        let mut resampled = samples[0];
        resampled.live[0] += 0.00005;
        let report =
            evaluate_climate_flip(&[samples[0], resampled, samples[1]], &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Ready);

        // A finite-but-astronomical origin axis passes the sign
        // check yet saturates quantization: blocked, not Ready.
        let mut huge_origin = origins();
        huge_origin[0].1[LIVE_AXIS_TEMPERATURE] = -1.0e300;
        let report = evaluate_climate_flip(&samples, &huge_origin);
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(report.origin_checks_passed, 2);
        assert!(!BDS_ORIGIN_BIOMES[1].holds([1.0e300, 0.4, 0.0, 0.0, 0.0]));

        // Out-of-range evidence axis fails closed, never panics.
        let bad_axis = BdsOriginBiome {
            axis: 5,
            ..BDS_ORIGIN_BIOMES[0]
        };
        assert!(!bad_axis.holds([0.0; 5]));

        // A finite-but-huge threshold makes the sign check
        // trivially true either way: invalid evidence, blocked.
        let huge_below = BdsOriginBiome {
            threshold: 1.0e300,
            below: true,
            ..BDS_ORIGIN_BIOMES[0]
        };
        assert!(!huge_below.holds([0.0; 5]));
        let huge_above = BdsOriginBiome {
            threshold: -1.0e300,
            below: false,
            ..BDS_ORIGIN_BIOMES[1]
        };
        assert!(!huge_above.holds([0.0; 5]));
    }

    #[test]
    fn from_paths_inserts_depth_between_erosion_and_weirdness() {
        // Distinct value per axis, so any swap is visible: router
        // depth 0.55 must land at index 4 and weirdness 0.66 at
        // index 5 on both sides, router side quantized x10000.
        let sample = QuartClimateSample::from_paths(
            [3, -2, 7],
            [0.11, 0.22, 0.33, 0.44, 0.66],
            0.55,
            [-0.11, -0.22, -0.33, -0.44, -0.66],
            -0.55,
        );
        assert_eq!(sample.quart, [3, -2, 7]);
        assert_eq!(
            sample.router_quantized,
            [1100, 2200, 3300, 4400, 5500, 6600]
        );
        assert_eq!(sample.live, [-0.11, -0.22, -0.33, -0.44, -0.55, -0.66]);
        // A from_paths sample whose paths agree evaluates Ready
        // beside a surface cell, cave sign read off quart y.
        let surface = QuartClimateSample::from_paths(
            [0, 16, 0],
            [-0.5, 0.4, -0.3, 0.1, 0.2],
            0.0,
            [-0.5, 0.4, -0.3, 0.1, 0.2],
            0.0,
        );
        let cave = QuartClimateSample::from_paths(
            [9, -8, -23],
            [-0.5, 0.4, -0.3, 0.1, 0.2],
            0.7,
            [-0.5, 0.4, -0.3, 0.1, 0.2],
            0.7,
        );
        let report = evaluate_climate_flip(&[surface, cave], &origins());
        assert_eq!(report.decision, ClimateFlipDecision::Ready);
        assert_eq!((report.surface_cells, report.cave_cells), (1, 1));

        // Third copy of a cell is checked against the FIRST
        // sample, not the second: copy 2 drifts sub-unit from
        // copy 1, copy 3 matches copy 2 but contradicts copy 1
        // beyond one unit, so it blocks.
        let first = agreeing([0, 16, 0]);
        let mut second = first;
        second.live[0] += 0.00009;
        second.router_quantized = second.live.map(quantize);
        let mut third = second;
        third.live[0] += 0.00009;
        third.router_quantized = third.live.map(quantize);
        let report = evaluate_climate_flip(
            &[first, second, third, agreeing([9, -8, -23])],
            &origins(),
        );
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!((report.surface_cells, report.cave_cells), (1, 1));
    }

    #[test]
    fn harvest_baseline_regression_uses_measured_numbers_only() {
        let ocean = BdsHarvestBaseline::for_seed(12345).unwrap();
        assert!(!ocean.regressed(96.7, 0.35, Some(94.9)));
        assert!(ocean.regressed(96.6, 0.35, Some(94.9)));
        assert!(ocean.regressed(96.7, 0.36, Some(94.9)));
        assert!(ocean.regressed(96.7, 0.35, Some(94.8)));
        assert!(ocean.regressed(f64::NAN, 0.35, None));
        // Impossible measurements are invalid, not improvements.
        assert!(ocean.regressed(200.0, 0.35, Some(94.9)));
        assert!(ocean.regressed(96.7, -1.0, Some(94.9)));
        assert!(ocean.regressed(96.7, 0.35, Some(101.0)));
        // Parser-artifact seed: no biome % either way, no invention.
        // Fresh biome % lost where a baseline exists: regressed.
        assert!(ocean.regressed(96.7, 0.35, None));
        let snowy = BdsHarvestBaseline::for_seed(20261214).unwrap();
        assert!(!snowy.regressed(53.4, 2.11, None));
        assert!(!snowy.regressed(53.4, 2.11, Some(10.0)));
        // An invalid baseline row fails closed: with NaN fields every
        // comparison is false, so without this guard a 0% / MAE-999
        // fresh harvest would clear as "not regressed".
        let nan_baseline = BdsHarvestBaseline {
            height_exact_percent: f64::NAN,
            height_mae: f64::NAN,
            biome_exact_percent: Some(f64::NAN),
            ..*ocean
        };
        assert!(nan_baseline.regressed(0.0, 999.0, Some(0.0)));
        assert!(nan_baseline.regressed(100.0, 0.0, Some(100.0)));
        let empty_baseline = BdsHarvestBaseline {
            common_chunks: 0,
            ..*ocean
        };
        assert!(empty_baseline.regressed(96.7, 0.35, Some(94.9)));
    }
}

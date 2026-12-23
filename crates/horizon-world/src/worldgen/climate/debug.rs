//! F3's `Biome builder` line: `MultiNoiseBiomeSource.addDebugInfo` and the
//! `OverworldBiomeBuilder.getDebugStringFor*` bands it names.
//!
//! Bedrock harmonization: this file is the Horizon copy (band maxima,
//! band naming, the f32 `peaks_and_valleys` fold) plus one Bedrock
//! boundary below it — `peaks_and_valleys_f64`, the same fold evaluated
//! in f64 for the Bedrock server's spline coordinates, whose callers
//! must not narrow to f32 (that would move band boundaries). The fold
//! constants live here once, as f32, and the f64 form widens them; the
//! server's former local copy of the formula delegates here. The F3
//! line itself has no Bedrock production caller (Bedrock has no F3
//! screen); it stays the copied debug surface, not claimed live.
use super::{TargetPoint, quantize, unquantize};

/// The upper ends of `OverworldBiomeBuilder.temperatures`' five bands.
const TEMPERATURES: [f32; 5] = [-0.45, -0.15, 0.2, 0.55, 1.0];
/// The upper ends of `OverworldBiomeBuilder.humidities`' five bands.
const HUMIDITIES: [f32; 5] = [-0.35, -0.1, 0.1, 0.3, 1.0];
/// The upper ends of `OverworldBiomeBuilder.erosions`' seven bands.
const EROSIONS: [f32; 7] = [-0.78, -0.375, -0.2225, 0.05, 0.45, 0.55, 1.0];
/// The upper ends of the builder's continentalness ranges, from mushroom
/// fields to mid inland; anything past them is far inland.
const CONTINENTALNESS: [(f32, &str); 6] = [
    (-1.05, "Mushroom fields"),
    (-0.455, "Deep ocean"),
    (-0.19, "Ocean"),
    (-0.11, "Coast"),
    (0.03, "Near inland"),
    (0.3, "Mid inland"),
];

/// The fold point of `NoiseRouterData.peaksAndValleys`: weirdness is
/// folded around `|w| = 2/3`, in f32 exactly as Horizon carries it.
/// The exact-fraction form `1 - |3|w| - 2|` is deliberately not used:
/// it differs by ~1e-7 at the band edges (PV(0) is -1.00000003).
const PV_FOLD: f32 = 0.666_666_7;
/// The fold's offset: peaks read ~1 at the fold, valleys ~-1 at 0.
const PV_OFFSET: f32 = 0.333_333_34;

/// `NoiseRouterData.peaksAndValleys` (`TerrainProvider.peaksAndValleys`):
/// weirdness folded into peaks and valleys.
pub fn peaks_and_valleys(weirdness: f32) -> f32 {
    -((weirdness.abs() - PV_FOLD).abs() - PV_OFFSET) * 3.0
}

/// The same fold in f64, for Bedrock spline coordinates that must not
/// be narrowed to f32. The constants are widened from the f32 owners
/// above, never written as f64 literals: `0.6666667` as f64 is a
/// different number from `0.6666667f32 as f64` (by ~1.3e-8, tripled
/// by the -3) and silently moves every band-edge value. Not clamped
/// to [-1, 1]: past `|w| = 1` the value keeps falling linearly
/// (PV(1.5) ~ -1.5, PV(2) ~ -3), and non-finite input propagates —
/// NaN stays NaN and either infinity (or a finite magnitude whose
/// triple overflows) reads as -inf, never a saturated peak/valley.
pub fn peaks_and_valleys_f64(weirdness: f64) -> f64 {
    -3.0 * ((weirdness.abs() - PV_FOLD as f64).abs() - PV_OFFSET as f64)
}

/// `OverworldBiomeBuilder.getDebugStringForPeaksAndValleys`.
pub fn peaks_and_valleys_name(pv: f32) -> &'static str {
    if pv < peaks_and_valleys(0.05) {
        "Valley"
    } else if pv < peaks_and_valleys(0.266_666_68) {
        "Low"
    } else if pv < peaks_and_valleys(0.4) {
        "Mid"
    } else if pv < peaks_and_valleys(0.566_666_66) {
        "High"
    } else {
        "Peak"
    }
}

/// `OverworldBiomeBuilder.getDebugStringForContinentalness`: the first range
/// whose `Climate.Parameter.max` lies above the quantized value.
pub fn continentalness_name(continentalness: f32) -> &'static str {
    let value = quantize(continentalness);
    CONTINENTALNESS
        .iter()
        .find(|(max, _)| value < quantize(*max))
        .map_or("Far inland", |(_, name)| name)
}

/// `OverworldBiomeBuilder.getDebugStringForNoiseValue`: the index of the
/// first band whose maximum lies above the quantized value, or `?`.
fn band_name(value: f32, maxima: &[f32]) -> String {
    let value = quantize(value);
    maxima
        .iter()
        .position(|max| value < quantize(*max))
        .map_or_else(|| "?".to_owned(), |index| index.to_string())
}

/// `MultiNoiseBiomeSource.addDebugInfo`: the climate sampled at the feet's
/// quart, unquantized and named by the Overworld biome builder's bands.
pub fn biome_builder_line(target: TargetPoint) -> String {
    let pv = peaks_and_valleys(unquantize(target.weirdness));
    format!(
        "Biome builder PV: {} C: {} E: {} T: {} H: {}",
        peaks_and_valleys_name(pv),
        continentalness_name(unquantize(target.continentalness)),
        band_name(unquantize(target.erosion), &EROSIONS),
        band_name(unquantize(target.temperature), &TEMPERATURES),
        band_name(unquantize(target.humidity), &HUMIDITIES),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_each_climate_band_like_the_biome_builder() {
        // Quantized climate values, picked inside known bands of
        // OverworldBiomeBuilder's parameter arrays.
        let target = TargetPoint {
            temperature: 1500,      // 0.15: band 2 (-0.15..0.2)
            humidity: -2000,        // -0.2: band 1 (-0.35..-0.1)
            continentalness: -1500, // -0.15: coast (-0.19..-0.11)
            erosion: 5000,          // 0.5: band 5 (0.45..0.55)
            depth: 0,
            weirdness: 0, // PV -1: valley
        };
        assert_eq!(
            biome_builder_line(target),
            "Biome builder PV: Valley C: Coast E: 5 T: 2 H: 1"
        );
        // A band's maximum belongs to the next band; past the last one is far
        // inland, and a value at or past every band's top is `?`.
        let edge = TargetPoint {
            temperature: 10_000,
            humidity: -3500,
            continentalness: 3000,
            erosion: -10_000,
            depth: 0,
            weirdness: 6667, // PV ≈ 1: peak
        };
        assert_eq!(
            biome_builder_line(edge),
            "Biome builder PV: Peak C: Far inland E: 0 T: ? H: 1"
        );
    }

    #[test]
    fn the_f64_fold_widens_the_f32_constants_and_propagates_non_finite() {
        // Band-edge values of the widened-constant form; f64 literals
        // in place of the widened f32 constants would move these.
        assert!((peaks_and_valleys_f64(0.0) + 1.00000003).abs() < 1e-9);
        assert!((peaks_and_valleys_f64(0.05) + 0.85000003).abs() < 1e-9);
        assert!((peaks_and_valleys_f64(0.6666667) - 0.99999999).abs() < 1e-9);
        assert_eq!(peaks_and_valleys_f64(-0.4), peaks_and_valleys_f64(0.4));
        // Unclamped past |w| = 1, and non-finite input propagates.
        assert!((peaks_and_valleys_f64(1.5) + 1.5).abs() < 1e-6);
        assert!((peaks_and_valleys_f64(2.0) + 3.0).abs() < 1e-6);
        assert!(peaks_and_valleys_f64(f64::NAN).is_nan());
        assert_eq!(peaks_and_valleys_f64(f64::INFINITY), f64::NEG_INFINITY);
        assert_eq!(peaks_and_valleys_f64(f64::NEG_INFINITY), f64::NEG_INFINITY);
        assert_eq!(peaks_and_valleys_f64(1e308), f64::NEG_INFINITY);
        // The f32 copy and the f64 form agree at the fold's landmarks.
        for w in [0.0f32, 0.05, 0.4, 0.6666667, 1.0] {
            let wide = peaks_and_valleys_f64(w as f64);
            assert!((wide - peaks_and_valleys(w) as f64).abs() < 1e-6, "w={w}");
        }
    }
}

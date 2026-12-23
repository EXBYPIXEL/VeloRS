//! Fixed, checkerboard, End and multi-noise biome-source queries. Registry codecs are separate.
mod codec;
pub mod region_selector;
#[cfg(test)]
mod region_selector_tests;
pub mod regions;
mod runtime;
pub use codec::{BiomeSet, BiomeSourceCatalog, BiomeSourceDefinition, MappedBiomeSource};
use horizon_core::density::{DensitySampler, SampleError, SamplerContext};
pub use runtime::{BiomeSourceError, BiomeSourceResolver, ResolvedBiomeSource};

#[derive(Clone, Debug)]
pub struct FixedBiomeSource<T> {
    pub biome: T,
}
impl<T> FixedBiomeSource<T> {
    pub fn noise_biome(&self, _quart: [i32; 3]) -> &T {
        &self.biome
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckerboardError {
    EmptyBiomes,
}
impl std::fmt::Display for CheckerboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for CheckerboardError {}
#[derive(Clone, Debug)]
pub struct CheckerboardBiomeSource<T> {
    biomes: Vec<T>,
    /// Java's masked shift distance, `(scale + 2) & 31`, resolved once
    /// at construction instead of on every quart query.
    shift: u32,
    /// `len - 1` when the biome count is a power of two (the common
    /// two-biome board included), else `None`. Precomputed so sampling
    /// those boards indexes with a bitwise AND instead of paying an
    /// i32 division (`rem_euclid`) on every quart query.
    mask: Option<usize>,
}
impl<T> CheckerboardBiomeSource<T> {
    /// Runtime scale is unrestricted, including Java's masked shift distances.
    /// The vanilla JSON codec separately limits scale to 0..=62.
    ///
    /// An empty board is refused here, at construction: it can never
    /// answer a query (Horizon defers that failure to sampling, where
    /// every quart errors), so resolving one only postpones a config
    /// error into chunk generation. Callers already propagate this
    /// error (`BiomeSourceDefinition::resolve`, the Bedrock checkerboard
    /// constructor), and the non-empty invariant lets sampling skip
    /// re-checking it per quart.
    pub fn new(biomes: Vec<T>, scale: i32) -> Result<Self, CheckerboardError> {
        if biomes.is_empty() {
            return Err(CheckerboardError::EmptyBiomes);
        }
        // Mask exactly like a Java int shift: only the low five bits of
        // the (wrapping) distance count, for any scale, extremes included.
        let shift = (scale.wrapping_add(2) as u32) & 31;
        let len = biomes.len();
        let mask = len.is_power_of_two().then_some(len - 1);
        Ok(Self { biomes, shift, mask })
    }
    #[inline]
    pub fn noise_biome(&self, quart: [i32; 3]) -> Result<&T, CheckerboardError> {
        let cell = (quart[0] >> self.shift).wrapping_add(quart[2] >> self.shift);
        // This runs per quart. A power-of-two length floor-mods by
        // masking the low bits of the two's-complement cell (negative
        // cells included: -1 & 3 == 3 == (-1).rem_euclid(4)), so those
        // boards never divide. Other lengths keep the modulus in
        // hardware i32 division whenever the length fits; only a direct
        // list longer than i32::MAX (where narrowing could yield a zero
        // or negative divisor) widens to i128. Identical either way.
        let index = if let Some(mask) = self.mask {
            (cell as usize) & mask
        } else {
            let len = self.biomes.len();
            if len <= i32::MAX as usize {
                cell.rem_euclid(len as i32) as usize
            } else {
                i128::from(cell).rem_euclid(len as i128) as usize
            }
        };
        Ok(&self.biomes[index])
    }
}
/// Outer-End biome selected by Horizon's erosion thresholds. The
/// centre biome is positional (the 64-chunk circle), never a value
/// threshold, so it is not represented here. This enum is the single
/// owner of the threshold classification: `EndBiomeSource` sampling
/// and Bedrock-side diagnostics both route through
/// [`classify_end_erosion`] instead of mirroring the comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndErosionBiome {
    Highlands,
    Midlands,
    Islands,
    Barrens,
}

/// Horizon's `TheEndBiomeSource` erosion classification, verbatim:
/// highlands strictly above 0.25, midlands at or above -0.0625,
/// islands strictly below -0.21875, otherwise barrens. NaN fails
/// every comparison and lands in barrens, exactly as in Horizon.
#[inline]
pub fn classify_end_erosion(value: f32) -> EndErosionBiome {
    if value > 0.25 {
        EndErosionBiome::Highlands
    } else if value >= -0.0625 {
        EndErosionBiome::Midlands
    } else if value < -0.21875 {
        EndErosionBiome::Islands
    } else {
        EndErosionBiome::Barrens
    }
}

/// The one position Horizon samples erosion at for quart cell `quart`
/// outside the central circle: the containing chunk's centre block
/// (`sectionToBlockCoord(chunk, 8)`), at the input's wrapped block Y
/// (`quart[1] << 2`). Single owner for both `EndBiomeSource` sampling
/// and Bedrock callers hoisting one sample per chunk.
#[inline]
pub fn end_erosion_sample_position(quart: [i32; 3]) -> [i32; 3] {
    let block = horizon_core::biome::block_from_quart(quart);
    end_erosion_sample_position_from_chunk(block[0] >> 4, block[1], block[2] >> 4)
}

/// Same position from already-derived chunk coords and wrapped block Y,
/// so sampling (which has them for the centre-circle test) does not
/// re-derive the block position a second time per quart.
#[inline]
fn end_erosion_sample_position_from_chunk(chunk_x: i32, block_y: i32, chunk_z: i32) -> [i32; 3] {
    // Java `sectionToBlockCoord(chunk, 8)` is `(chunk << 4) + 8`. The
    // previous `(chunk * 2 + 1) * 8` is the same value modulo 2^32 for
    // every chunk coordinate, extremes included, but paid two wrapping
    // multiplies per axis on every outer-End quart; a shift and an add
    // compute it directly.
    [
        chunk_x.wrapping_shl(4).wrapping_add(8),
        block_y,
        chunk_z.wrapping_shl(4).wrapping_add(8),
    ]
}

#[derive(Clone, Debug)]
pub struct EndBiomeSource<T> {
    pub center: T,
    pub highlands: T,
    pub midlands: T,
    pub islands: T,
    pub barrens: T,
}
impl<T> EndBiomeSource<T> {
    /// The central 64-chunk circle bypasses erosion. Outside it, sample erosion
    /// at the containing chunk's center with the original wrapped block Y.
    pub fn noise_biome(
        &self,
        quart: [i32; 3],
        erosion: &dyn DensitySampler,
        context: &mut SamplerContext,
    ) -> Result<&T, SampleError> {
        let block = horizon_core::biome::block_from_quart(quart);
        let x = block[0] >> 4;
        let z = block[2] >> 4;
        if i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z) <= 4096 {
            return Ok(&self.center);
        }
        let position = end_erosion_sample_position_from_chunk(x, block[1], z);
        let value = erosion.sample_value(context, position)?;
        Ok(match classify_end_erosion(value) {
            EndErosionBiome::Highlands => &self.highlands,
            EndErosionBiome::Midlands => &self.midlands,
            EndErosionBiome::Islands => &self.islands,
            EndErosionBiome::Barrens => &self.barrens,
        })
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::density::ConstantSampler;

    #[test]
    fn fixed_and_checkerboard_follow_horizon_quart_math() {
        assert_eq!(FixedBiomeSource { biome: 7 }.noise_biome([9, 9, 9]), &7);
        let board = CheckerboardBiomeSource::new(vec!["a", "b", "c"], 0).unwrap();
        // Scale 0 shifts quart by 2: cell = (qx>>2)+(qz>>2), floor-mod 3.
        assert_eq!(board.noise_biome([0, 99, 0]).unwrap(), &"a");
        assert_eq!(board.noise_biome([4, 0, 0]).unwrap(), &"b");
        assert_eq!(board.noise_biome([-4, 0, 0]).unwrap(), &"c");
        // Java masked shift: scale 30 shifts by (30+2)&31 = 0.
        let masked = CheckerboardBiomeSource::new(vec!["a", "b"], 30).unwrap();
        assert_eq!(masked.noise_biome([1, 0, 0]).unwrap(), &"b");
        // An empty board is refused at construction, not per sample:
        // resolving one would otherwise hand generation a source
        // whose every quart query errors.
        assert_eq!(
            CheckerboardBiomeSource::<i32>::new(vec![], 0).unwrap_err(),
            CheckerboardError::EmptyBiomes
        );
    }

    #[test]
    fn checkerboard_fast_path_matches_java_reference_for_extreme_scales() {
        // Reference: Java `(qx >> (scale + 2)) + (qz >> (scale + 2))`
        // with masked shift distance, then floor-mod in i128. The
        // precomputed shift and i32 modulus must agree for every scale,
        // including ones whose `scale + 2` wraps or goes negative.
        let scales = [i32::MIN, -34, -3, -2, -1, 0, 1, 29, 30, 31, 62, i32::MAX];
        let quarts = [
            [0, 0, 0],
            [1, 0, -1],
            [-4, 7, 5],
            [i32::MAX, 0, i32::MIN],
            [i32::MIN, 0, i32::MIN],
            [123_456, 0, -987_654],
        ];
        for len in [1usize, 2, 3, 7, 64] {
            let biomes: Vec<usize> = (0..len).collect();
            for scale in scales {
                let board = CheckerboardBiomeSource::new(biomes.clone(), scale).unwrap();
                let shift = (scale.wrapping_add(2) as u32) & 31;
                for quart in quarts {
                    let cell = (quart[0] >> shift).wrapping_add(quart[2] >> shift);
                    let expected = i128::from(cell).rem_euclid(len as i128) as usize;
                    assert_eq!(
                        board.noise_biome(quart).unwrap(),
                        &expected,
                        "len={len} scale={scale} quart={quart:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn checkerboard_power_of_two_lengths_mask_like_floor_mod() {
        // Regression for the division-free mask path: for power-of-two
        // lengths the masked index must equal the i128 floor-mod
        // reference across negative and boundary cells, not just the
        // few quarts above. Scale -2 shifts by 0, so the cell is
        // exactly qx + qz and the sweep walks it through every residue.
        for len in [1usize, 2, 4, 8, 16, 32] {
            let biomes: Vec<usize> = (0..len).collect();
            let board = CheckerboardBiomeSource::new(biomes, -2).unwrap();
            for qx in -257..=257 {
                for qz in [-130, -65, -1, 0, 1, 64, 129] {
                    let expected = i128::from(qx + qz).rem_euclid(len as i128) as usize;
                    assert_eq!(
                        board.noise_biome([qx, 0, qz]).unwrap(),
                        &expected,
                        "len={len} quart=[{qx}, 0, {qz}]"
                    );
                }
            }
            // Extreme cells wrap the addition before masking; the
            // reference must wrap identically.
            for quart in [[i32::MAX, 0, 1], [i32::MIN, 0, -1], [i32::MIN, 0, i32::MIN]] {
                let cell = quart[0].wrapping_add(quart[2]);
                let expected = i128::from(cell).rem_euclid(len as i128) as usize;
                assert_eq!(board.noise_biome(quart).unwrap(), &expected);
            }
        }
    }

    #[test]
    fn end_thresholds_and_sample_position_are_exact() {
        assert_eq!(classify_end_erosion(0.25), EndErosionBiome::Midlands);
        assert_eq!(classify_end_erosion(-0.0625), EndErosionBiome::Midlands);
        assert_eq!(classify_end_erosion(-0.21875), EndErosionBiome::Barrens);
        assert_eq!(classify_end_erosion(f32::NAN), EndErosionBiome::Barrens);
        // Quart (256, 16, -4) -> block (1024, 64, -16) -> chunk (64, -1)
        // -> centre block (64*16+8, 64, -1*16+8).
        assert_eq!(end_erosion_sample_position([256, 16, -4]), [1032, 64, -8]);
    }

    #[test]
    fn end_sample_position_shift_matches_multiply_reference_at_extremes() {
        // Regression for replacing `(chunk * 2 + 1) * 8` with
        // `(chunk << 4) + 8`: identical modulo 2^32, including chunk
        // coordinates whose centre block wraps past i32 range (the
        // shift drops the high bits the multiplies also wrapped away).
        let reference = |chunk: i32| chunk.wrapping_mul(2).wrapping_add(1).wrapping_mul(8);
        let chunks = [
            i32::MIN,
            i32::MIN + 1,
            -134_217_729,
            -134_217_728,
            -65,
            -1,
            0,
            1,
            64,
            65,
            134_217_727,
            134_217_728,
            i32::MAX - 1,
            i32::MAX,
        ];
        for chunk_x in chunks {
            for chunk_z in chunks {
                assert_eq!(
                    end_erosion_sample_position_from_chunk(chunk_x, -7, chunk_z),
                    [reference(chunk_x), -7, reference(chunk_z)],
                    "chunk=({chunk_x}, {chunk_z})"
                );
            }
        }
        // Dense sweep across the ordinary range, both signs.
        for chunk in -4096..=4096 {
            assert_eq!(
                end_erosion_sample_position_from_chunk(chunk, 0, -chunk),
                [reference(chunk), 0, reference(-chunk)]
            );
        }
    }

    #[test]
    fn end_centre_bypasses_erosion_and_outer_uses_it() {
        let source = EndBiomeSource {
            center: "center",
            highlands: "highlands",
            midlands: "midlands",
            islands: "islands",
            barrens: "barrens",
        };
        let mut context = SamplerContext::default();
        // Chunk (64, 0): 64^2 = 4096, still inside the central circle.
        let centre = source
            .noise_biome([256, 0, 0], &ConstantSampler(-1.0), &mut context)
            .unwrap();
        assert_eq!(centre, &"center");
        // Chunk (65, 0) is outside; erosion -1.0 selects islands.
        let outer = source
            .noise_biome([260, 0, 0], &ConstantSampler(-1.0), &mut context)
            .unwrap();
        assert_eq!(outer, &"islands");
    }
}

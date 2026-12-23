//! Seeded terracotta bands and the material system's surface-noise queries.
use crate::registry::{BlockRegistry, BlockStateId};
use horizon_core::{
    noise::{DensityVolume, Noise},
    position::ChunkPos,
    random::{PositionalRandom, RandomSource},
};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy, Debug)]
pub struct ClayBandBlocks {
    pub terracotta: BlockStateId,
    pub orange: BlockStateId,
    pub yellow: BlockStateId,
    pub brown: BlockStateId,
    pub red: BlockStateId,
    pub white: BlockStateId,
    pub light_gray: BlockStateId,
}
impl ClayBandBlocks {
    pub fn from_registry(registry: &BlockRegistry) -> Option<Self> {
        Some(Self {
            terracotta: registry.default_state("minecraft:terracotta")?,
            orange: registry.default_state("minecraft:orange_terracotta")?,
            yellow: registry.default_state("minecraft:yellow_terracotta")?,
            brown: registry.default_state("minecraft:brown_terracotta")?,
            red: registry.default_state("minecraft:red_terracotta")?,
            white: registry.default_state("minecraft:white_terracotta")?,
            light_gray: registry.default_state("minecraft:light_gray_terracotta")?,
        })
    }
}
#[derive(Clone, Debug)]
pub struct ClayBands([BlockStateId; 192]);
impl ClayBands {
    /// The input is MaterialSystem's clay_bands child stream. Every conditional
    /// random draw and overwrite retains vanilla order.
    pub fn generate(random: &mut impl RandomSource, blocks: ClayBandBlocks) -> Self {
        let mut bands = [blocks.terracotta; 192];
        let mut i = 0;
        while i < bands.len() {
            i += random.next_int_bound(5).unwrap() as usize + 1;
            if i < bands.len() {
                bands[i] = blocks.orange;
            }
            i += 1;
        }
        Self::make_bands(random, &mut bands, 1, blocks.yellow);
        Self::make_bands(random, &mut bands, 2, blocks.brown);
        Self::make_bands(random, &mut bands, 1, blocks.red);
        let count = random.next_int_between_inclusive(9, 15).unwrap();
        let mut position = 0;
        for _ in 0..count {
            if position >= bands.len() {
                break;
            }
            bands[position] = blocks.white;
            if position > 1 && random.next_boolean() {
                bands[position - 1] = blocks.light_gray;
            }
            if position + 1 < bands.len() && random.next_boolean() {
                bands[position + 1] = blocks.light_gray;
            }
            position += random.next_int_bound(16).unwrap() as usize + 4;
        }
        Self(bands)
    }
    fn make_bands(
        random: &mut impl RandomSource,
        bands: &mut [BlockStateId; 192],
        base_width: usize,
        state: BlockStateId,
    ) {
        let count = random.next_int_between_inclusive(6, 15).unwrap();
        for _ in 0..count {
            let width = base_width + random.next_int_bound(3).unwrap() as usize;
            let start = random.next_int_bound(192).unwrap() as usize;
            let end = (start + width).min(bands.len());
            bands[start..end].fill(state);
        }
    }
    pub fn states(&self) -> &[BlockStateId; 192] {
        &self.0
    }
    /// Preserve Java's signed remainder. Extreme or unsupported negative heights
    /// can produce an invalid index, which returns None instead of an exception.
    pub fn at_noise(&self, y: i32, noise: f32) -> Option<BlockStateId> {
        let offset = round_float(noise * 4.);
        let index = y.wrapping_add(offset).wrapping_add(192) % 192;
        self.0.get(index as usize).copied()
    }
}
fn round_float(value: f32) -> i32 {
    // f64 retains every relevant half-integer boundary of a float that fits an
    // int. Rust's cast supplies Java's NaN-to-zero and saturating endpoints.
    (f64::from(value) + 0.5).floor() as i32
}
#[derive(Debug)]
pub struct MaterialSurface<P> {
    bands: ClayBands,
    random: P,
    clay_offset: Arc<dyn Noise>,
    surface: Arc<dyn Noise>,
    secondary: Arc<dyn Noise>,
}
impl<P: PositionalRandom> MaterialSurface<P> {
    /// `random` is the world's root positional factory, not a surface child.
    pub fn new(
        random: P,
        blocks: ClayBandBlocks,
        clay_offset: Arc<dyn Noise>,
        surface: Arc<dyn Noise>,
        secondary: Arc<dyn Noise>,
    ) -> Self {
        let bands = ClayBands::generate(&mut random.from_hash_of("minecraft:clay_bands"), blocks);
        Self {
            bands,
            random,
            clay_offset,
            surface,
            secondary,
        }
    }
    pub fn bands(&self) -> &ClayBands {
        &self.bands
    }
    pub fn band(&self, [x, y, z]: [i32; 3]) -> Option<BlockStateId> {
        // The clay offset depends only on the column, but the bandlands rule
        // asks once per solid block while a column scan descends, so the same
        // noise was resampled for every y. Cache the last column per thread:
        // scans stay on one column for many consecutive calls, and a miss
        // costs one comparison. The cache holds a clone of the noise Arc, so
        // its address cannot be recycled by a different noise while cached
        // and `ptr_eq` can never alias another surface's offset.
        thread_local! {
            static LAST_COLUMN: RefCell<Option<(Arc<dyn Noise>, i32, i32, f32)>> =
                const { RefCell::new(None) };
        }
        let cached = LAST_COLUMN.with(|cache| match &*cache.borrow() {
            Some((noise, cached_x, cached_z, value))
                if Arc::ptr_eq(noise, &self.clay_offset) && *cached_x == x && *cached_z == z =>
            {
                Some(*value)
            }
            _ => None,
        });
        // Sample outside the borrow so a noise that re-enters `band` on this
        // thread cannot panic on the cache.
        let noise = cached.unwrap_or_else(|| {
            let value = self.clay_offset.get3(f64::from(x), 0., f64::from(z));
            LAST_COLUMN.with(|cache| {
                *cache.borrow_mut() = Some((Arc::clone(&self.clay_offset), x, z, value));
            });
            value
        });
        self.bands.at_noise(y, noise)
    }
    pub fn surface_depth(&self, x: i32, z: i32) -> i32 {
        self.depth_from_noise(x, z, self.surface.get3(f64::from(x), 0., f64::from(z)))
    }
    fn depth_from_noise(&self, x: i32, z: i32, noise: f32) -> i32 {
        let noise = f64::from(noise);
        ((noise * 2.75 + 3.)
            + self
                .random
                .at(horizon_core::position::BlockPos::new(x, 0, z))
                .next_double()
                * 0.25) as i32
    }
    pub fn surface_secondary(&self, x: i32, z: i32) -> f64 {
        f64::from(self.secondary.get3(f64::from(x), 0., f64::from(z)))
    }
}

/// Only the full chunk surface pass visits all 256 columns. Keep isolated
/// carver and far terrain queries on the scalar path.
pub(super) struct SurfaceGrid {
    volume: DensityVolume,
    depth: [f32; 256],
    secondary: Option<[f32; 256]>,
}
impl SurfaceGrid {
    pub(super) fn new<P: PositionalRandom>(surface: &MaterialSurface<P>, pos: ChunkPos) -> Self {
        let volume = DensityVolume::new(
            [16, 1, 16],
            [pos.x.wrapping_shl(4), 0, pos.z.wrapping_shl(4)],
            [1; 3],
        )
        .unwrap();
        Self {
            volume,
            depth: Self::sample(&*surface.surface, volume),
            secondary: None,
        }
    }
    fn sample(noise: &dyn Noise, volume: DensityVolume) -> [f32; 256] {
        let mut values = [0.; 256];
        noise
            .add_to_volume(&mut values, volume, 1., 1., 1.)
            .expect("one noise value per surface column");
        values
    }
    pub(super) fn depth<P: PositionalRandom>(
        &self,
        surface: &MaterialSurface<P>,
        x: i32,
        z: i32,
    ) -> i32 {
        surface.depth_from_noise(x, z, self.depth[((z & 15) * 16 + (x & 15)) as usize])
    }
    pub(super) fn secondary<P: PositionalRandom>(
        &mut self,
        surface: &MaterialSurface<P>,
        x: i32,
        z: i32,
    ) -> f64 {
        let grid = self
            .secondary
            .get_or_insert_with(|| Self::sample(&*surface.secondary, self.volume));
        f64::from(grid[((z & 15) * 16 + (x & 15)) as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::{
        noise::{NanRange, NormalNoise},
        random::XoroshiroRandom,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn surface_grid_matches_individual_columns() {
        let mut random = XoroshiroRandom::new(42);
        let noise = NormalNoise::create_parity(-6, &[1., 1., 0., 0.5, 1.]).unwrap();
        let surface = MaterialSurface {
            bands: ClayBands([BlockStateId(0); 192]),
            random: random.fork_positional(),
            clay_offset: Arc::new(noise.create(&mut random).unwrap()),
            surface: Arc::new(noise.create(&mut random).unwrap()),
            secondary: Arc::new(noise.create(&mut random).unwrap()),
        };
        for pos in [
            ChunkPos::new(0, 0),
            ChunkPos::new(-37, 16),
            ChunkPos::new(1874999, -1875000),
        ] {
            let mut grid = SurfaceGrid::new(&surface, pos);
            for x in pos.x * 16..pos.x * 16 + 16 {
                for z in pos.z * 16..pos.z * 16 + 16 {
                    assert_eq!(grid.depth(&surface, x, z), surface.surface_depth(x, z));
                    assert_eq!(
                        grid.secondary(&surface, x, z).to_bits(),
                        surface.surface_secondary(x, z).to_bits()
                    );
                }
            }
        }
    }

    #[derive(Debug)]
    struct CountingNoise {
        value: f32,
        calls: Arc<AtomicUsize>,
    }
    impl Noise for CountingNoise {
        fn range(&self) -> Result<[f32; 2], NanRange> {
            Ok([self.value, self.value])
        }
        fn get2(&self, _: f64, _: f64) -> f32 {
            self.value
        }
        fn get3(&self, _: f64, _: f64, _: f64) -> f32 {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.value
        }
    }

    fn counting_surface<P: PositionalRandom>(
        random: P,
        value: f32,
        calls: Arc<AtomicUsize>,
    ) -> MaterialSurface<P> {
        let noise: Arc<dyn Noise> = Arc::new(CountingNoise { value, calls });
        MaterialSurface {
            // Band index as the state id, so the chosen band is readable.
            bands: ClayBands(std::array::from_fn(|i| BlockStateId(i as u32))),
            random,
            clay_offset: Arc::clone(&noise),
            surface: Arc::clone(&noise),
            secondary: noise,
        }
    }

    #[test]
    fn band_samples_clay_offset_once_per_column_run() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut random = XoroshiroRandom::new(7);
        // Offset 0.25 rounds to +1 band: y=64 lands on band 65.
        let surface = counting_surface(random.fork_positional(), 0.25, Arc::clone(&calls));
        for (y, band) in [(64, 65), (63, 64), (0, 1), (-64, 129)] {
            assert_eq!(surface.band([10, y, -3]), Some(BlockStateId(band)));
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1, "same column, many y");
        // A different column resamples, and returning evicts the one entry.
        assert_eq!(surface.band([11, 64, -3]), Some(BlockStateId(65)));
        assert_eq!(surface.band([10, 64, -3]), Some(BlockStateId(65)));
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        // A different surface at the cached column must not reuse the offset:
        // -0.25 rounds to -1 band, so y=64 lands on band 63.
        let other = counting_surface(random.fork_positional(), -0.25, Arc::clone(&calls));
        assert_eq!(other.band([10, 64, -3]), Some(BlockStateId(63)));
        assert_eq!(calls.load(Ordering::Relaxed), 4);
    }
}

//! Overworld world generation, ported from server.py lines 856-2528
//! (biomes/noise/climate/terrain/surface/ores/carvers/underground/trees/
//! decorate), chunk encoding 6110-6340, generated_block/overlay 4490-4560.
//!
//! Structures live in `structures.rs` and stamp through the
//! [`StructureOverlay`] hook where Python calls `_apply_structures`.
//!
//! Fidelity: originally transcribed 1:1 from server.py; climate,
//! terrain and features have since been reworked to the vanilla
//! (Horizon-studied) structure: Xoroshiro/NormalNoise climate sampled
//! at quart origins, 6-D parameter-point biome search incl. cave
//! depth, and the full `final_density` stack (sloped cheese, cave
//! entrances/spaghetti/noodle) evaluated on 4x8x4 cells for both
//! column heights and chunk fill, so caves/overhangs are density
//! terrain. Stone blobs/ores run in vanilla order with vanilla
//! attempts/y-ranges/targets and per-vein air-exposure discard
//! (ellipsoid shapes); water top block is y=62. Still
//! vanilla-*like*, not byte-exact: no aquifer system (fluid fill
//! is approximated), no beardifier, no vanilla material-rule
//! surface tree, structure/feature placement RNG is approximated.
//! See `docs/GENERATION.md` for the audited gap list and BDS
//! metrics. References
//! consulted: PumpkinMC/Pumpkin (density-function noise router,
//! quart-cell biome blending, placed-feature modifiers, surface
//! rules), PaperMC/Paper (generation stage order; vanilla code itself
//! is not in that repo), and the Minecraft Wiki (climate parameter
//! ranges, noise octave tables, offset/factor/jaggedness splines).
//! Python `random.Random` is reimplemented exactly (MT19937 +
//! init_by_array seeding + `_randbelow` rejection) for seeded feature
//! placement. Known deviations are noted at the relevant sites
//! (set-iteration order in cave decoration, and Python's own
//! subchunk-vs-`generated_block` deepslate-gradient difference).

use crate::codec::Writer;
use crate::config::{GenOptions, SEA_LEVEL};
use crate::registry::{registry, StateValue};
use dashmap::DashMap;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// FxHash-style hasher (std SipHash is the hot spot in overlay maps).
#[derive(Default)]
pub struct FxHasher { hash: u64 }
impl FxHasher {
    #[inline] fn add(&mut self, w: u64) {
        self.hash = (self.hash.rotate_left(5) ^ w)
            .wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}
impl Hasher for FxHasher {
    #[inline] fn finish(&self) -> u64 { self.hash }
    #[inline] fn write(&mut self, bytes: &[u8]) {
        for &b in bytes { self.add(b as u64); }
    }
    #[inline] fn write_u64(&mut self, n: u64) { self.add(n); }
    #[inline] fn write_u32(&mut self, n: u32) { self.add(n as u64); }
    #[inline] fn write_i32(&mut self, n: i32) { self.add(n as u32 as u64); }
    #[inline] fn write_usize(&mut self, n: usize) { self.add(n as u64); }
}
pub type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;
pub type FastSet<T> = HashSet<T, BuildHasherDefault<FxHasher>>;

pub const MIN_Y: i32 = -64;
pub const MAX_Y: i32 = 319;
pub const SUBCHUNKS: usize = 24; // sub_y -4..=19
pub const PK_LEVEL_CHUNK: u64 = 0x3A;

// Bedrock biome ids (server.py 869-899)
pub const BIOME_OCEAN: i32 = 0;
pub const BIOME_PLAINS: i32 = 1;
pub const BIOME_DESERT: i32 = 2;
pub const BIOME_MOUNTAINS: i32 = 3;
pub const BIOME_FOREST: i32 = 4;
pub const BIOME_TAIGA: i32 = 5;
pub const BIOME_SWAMP: i32 = 6;
pub const BIOME_RIVER: i32 = 7;
pub const BIOME_FROZEN_RIVER: i32 = 11;
pub const BIOME_SNOWY_PLAINS: i32 = 12;
pub const BIOME_ICE_MOUNTAINS: i32 = 13;
pub const BIOME_MUSHROOM: i32 = 14;
pub const BIOME_BEACH: i32 = 16;
pub const BIOME_DESERT_HILLS: i32 = 17;
pub const BIOME_FOREST_HILLS: i32 = 18;
pub const BIOME_TAIGA_HILLS: i32 = 19;
pub const BIOME_WINDSWEPT_HILLS: i32 = 20;
pub const BIOME_JUNGLE: i32 = 21;
pub const BIOME_JUNGLE_HILLS: i32 = 22;
pub const BIOME_SPARSE_JUNGLE: i32 = 23;
pub const BIOME_DEEP_OCEAN: i32 = 24;
pub const BIOME_STONY_SHORE: i32 = 25;
pub const BIOME_SNOWY_BEACH: i32 = 26;
pub const BIOME_BIRCH_FOREST: i32 = 27;
pub const BIOME_BIRCH_HILLS: i32 = 28;
pub const BIOME_DARK_FOREST: i32 = 29;
pub const BIOME_SNOWY_TAIGA: i32 = 30;
pub const BIOME_SNOWY_TAIGA_HILLS: i32 = 31;
pub const BIOME_OLD_GROWTH_PINE: i32 = 32;
pub const BIOME_OLD_GROWTH_PINE_HILLS: i32 = 33;
pub const BIOME_WINDSWEPT_FOREST: i32 = 34;
pub const BIOME_SAVANNA: i32 = 35;
pub const BIOME_SAVANNA_PLATEAU: i32 = 36;
pub const BIOME_BADLANDS: i32 = 37;
pub const BIOME_WOODED_BADLANDS: i32 = 38;
pub const BIOME_BADLANDS_PLATEAU: i32 = 39;
pub const BIOME_WARM_OCEAN: i32 = 40;
pub const BIOME_DEEP_WARM_OCEAN: i32 = 41;
pub const BIOME_LUKEWARM_OCEAN: i32 = 42;
pub const BIOME_DEEP_LUKEWARM_OCEAN: i32 = 43;
pub const BIOME_COLD_OCEAN: i32 = 44;
pub const BIOME_DEEP_COLD_OCEAN: i32 = 45;
pub const BIOME_FROZEN_OCEAN: i32 = 46;
pub const BIOME_DEEP_FROZEN_OCEAN: i32 = 47;
pub const BIOME_BAMBOO_JUNGLE: i32 = 48;
pub const BIOME_BAMBOO_JUNGLE_HILLS: i32 = 49;
pub const BIOME_SUNFLOWER_PLAINS: i32 = 129;
pub const BIOME_FLOWER_FOREST: i32 = 132;
pub const BIOME_ICE_SPIKES: i32 = 140;
pub const BIOME_OLD_GROWTH_SPRUCE: i32 = 160;
pub const BIOME_WINDSWEPT_SAVANNA: i32 = 163;
pub const BIOME_ERODED_BADLANDS: i32 = 165;
pub const BIOME_JAGGED_PEAKS: i32 = 182;
pub const BIOME_FROZEN_PEAKS: i32 = 183;
pub const BIOME_SNOWY_SLOPES: i32 = 184;
pub const BIOME_GROVE: i32 = 185;
pub const BIOME_MEADOW: i32 = 186;
pub const BIOME_LUSH_CAVES: i32 = 187;
pub const BIOME_DRIPSTONE_CAVES: i32 = 188;
pub const BIOME_STONY_PEAKS: i32 = 189;
pub const BIOME_DEEP_DARK: i32 = 190;
pub const BIOME_MANGROVE_SWAMP: i32 = 191;
pub const BIOME_CHERRY_GROVE: i32 = 192;
pub const BIOME_PALE_GARDEN: i32 = 193;
pub const BIOME_OLD_GROWTH_BIRCH: i32 = 155; // birch_forest_mutated

pub fn biome_name(id: i32) -> Option<&'static str> {
    Some(match id {
        0 => "ocean", 1 => "plains", 2 => "desert", 3 => "windswept_hills",
        4 => "forest", 5 => "taiga", 6 => "swamp", 7 => "river",
        11 => "frozen_river", 12 => "snowy_plains", 13 => "snowy_mountains",
        14 => "mushroom_fields", 16 => "beach", 17 => "desert_hills",
        18 => "forest_hills", 19 => "taiga_hills",
        20 => "windswept_gravelly_hills", 21 => "jungle",
        22 => "jungle_hills", 23 => "sparse_jungle", 24 => "deep_ocean",
        25 => "stony_shore", 26 => "snowy_beach", 27 => "birch_forest",
        28 => "birch_forest_hills", 29 => "dark_forest", 30 => "snowy_taiga",
        31 => "snowy_taiga_hills", 32 => "old_growth_pine_taiga",
        33 => "old_growth_pine_hills", 34 => "windswept_forest",
        35 => "savanna", 36 => "savanna_plateau", 37 => "badlands",
        38 => "wooded_badlands", 39 => "badlands_plateau",
        40 => "warm_ocean", 41 => "deep_warm_ocean", 42 => "lukewarm_ocean",
        43 => "deep_lukewarm_ocean", 44 => "cold_ocean",
        45 => "deep_cold_ocean", 46 => "frozen_ocean",
        47 => "deep_frozen_ocean", 48 => "bamboo_jungle",
        49 => "bamboo_jungle_hills", 129 => "sunflower_plains",
        132 => "flower_forest", 140 => "ice_spikes",
        160 => "old_growth_spruce_taiga", 163 => "windswept_savanna",
        165 => "eroded_badlands", 182 => "jagged_peaks",
        183 => "frozen_peaks", 184 => "snowy_slopes", 185 => "grove",
        186 => "meadow", 187 => "lush_caves", 188 => "dripstone_caves",
        189 => "stony_peaks", 190 => "deep_dark", 191 => "mangrove_swamp",
        192 => "cherry_grove", 193 => "pale_garden",
        155 => "old_growth_birch_forest",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Python-compatible RNG: random.Random(int) = MT19937, init_by_array
// seeding with little-endian 32-bit words of abs(seed) (seed 0 -> [0]).
// ---------------------------------------------------------------------------
pub struct PyRandom {
    mt: [u32; 624],
    index: usize,
}

impl PyRandom {
    pub fn new(seed: u64) -> Self {
        let mut key = Vec::new();
        let mut s = seed;
        if s == 0 { key.push(0); }
        while s > 0 { key.push((s & 0xFFFF_FFFF) as u32); s >>= 32; }
        let mut r = PyRandom { mt: [0; 624], index: 624 };
        r.init_by_array(&key);
        r
    }
    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..624 {
            self.mt[i] = 1812433253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.index = 624;
    }
    fn init_by_array(&mut self, key: &[u32]) {
        self.init_genrand(19650218);
        let mut i = 1usize;
        let mut j = 0usize;
        let mut k = 624usize.max(key.len());
        while k > 0 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1664525)))
                .wrapping_add(key[j]).wrapping_add(j as u32);
            i += 1; j += 1;
            if i >= 624 { self.mt[0] = self.mt[623]; i = 1; }
            if j >= key.len() { j = 0; }
            k -= 1;
        }
        let mut k = 623usize;
        while k > 0 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1566083941)))
                .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 { self.mt[0] = self.mt[623]; i = 1; }
            k -= 1;
        }
        self.mt[0] = 0x8000_0000;
    }
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            for i in 0..624 {
                let y = (self.mt[i] & 0x8000_0000)
                    | (self.mt[(i + 1) % 624] & 0x7FFF_FFFF);
                let mut xa = y >> 1;
                if y & 1 != 0 { xa ^= 0x9908_B0DF; }
                self.mt[i] = self.mt[(i + 397) % 624] ^ xa;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^= y >> 18;
        y
    }
    /// Python random(): 53-bit float.
    pub fn random(&mut self) -> f64 {
        let a = (self.next_u32() >> 5) as f64;
        let b = (self.next_u32() >> 6) as f64;
        (a * 67108864.0 + b) * (1.0 / 9007199254740992.0)
    }
    fn getrandbits(&mut self, k: u32) -> u64 {
        if k <= 32 {
            (self.next_u32() >> (32 - k)) as u64
        } else {
            // Python fills 32-bit words little-endian, last word shifted.
            let mut result: u64 = 0;
            let mut remaining = k;
            let mut shift = 0;
            while remaining > 0 {
                let mut r = self.next_u32() as u64;
                if remaining < 32 { r >>= 32 - remaining; }
                result |= r << shift;
                shift += 32;
                remaining = remaining.saturating_sub(32);
            }
            result
        }
    }
    /// Python _randbelow_with_getrandbits.
    pub fn randbelow(&mut self, n: u64) -> u64 {
        let k = 64 - n.leading_zeros();
        let mut r = self.getrandbits(k);
        while r >= n { r = self.getrandbits(k); }
        r
    }
    /// Python randint(a, b) inclusive.
    pub fn randint(&mut self, a: i32, b: i32) -> i32 {
        a + self.randbelow((b as i64 - a as i64 + 1) as u64) as i32
    }
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }
    pub fn choice<'a, T>(&mut self, seq: &'a [T]) -> &'a T {
        &seq[self.randbelow(seq.len() as u64) as usize]
    }
    pub fn shuffle<T>(&mut self, x: &mut [T]) {
        for i in (1..x.len()).rev() {
            let j = self.randbelow((i + 1) as u64) as usize;
            x.swap(i, j);
        }
    }
}

/// server.py `_seed_mix(*parts)` with explicit world seed.
pub enum SeedPart<'a> { Str(&'a str), Int(i64) }
pub fn seed_mix(seed: i64, parts: &[SeedPart]) -> u64 {
    let mut h: u64 = (seed as u64) & 0xFFFF_FFFF_FFFF;
    for part in parts {
        match part {
            SeedPart::Str(s) => {
                for ch in s.chars() {
                    h = (h.wrapping_mul(131).wrapping_add(ch as u64))
                        & 0xFFFF_FFFF_FFFF;
                }
            }
            SeedPart::Int(p) => {
                h = (h.wrapping_mul(1000003)
                    .wrapping_add((*p as u64) & 0xFFFF_FFFF))
                    & 0xFFFF_FFFF_FFFF;
            }
        }
    }
    h
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}
fn smoothstep(lo: f64, hi: f64, v: f64) -> f64 {
    let t = clamp((v - lo) / (hi - lo), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Python round() (half to even) to integer.
fn py_round(v: f64) -> i32 { v.round_ties_even() as i32 }

// ---------------------------------------------------------------------------
// Generation context: seed + perlin permutation + local caches. One per
// generate_chunk call, so generation is a pure, thread-safe function.
// ---------------------------------------------------------------------------
pub struct Gen {
    pub seed: i64,
    /// Modular generation toggles (server.properties); default all on.
    pub options: GenOptions,
    perm: Arc<[u16; 512]>,
    climate_cache: FastMap<(i32, i32), [f64; 5]>,
    column_cache: FastMap<(i32, i32), Column>,
    profile_cache: FastMap<(i32, i32), (&'static str, &'static str, i32)>,
    runtime_cache: FastMap<&'static str, i32>,
    carver_cache: FastMap<(i32, i32), Rc<Vec<CarverStep>>>,
    ellipsoid_cache: FastMap<(i32, i32, i32), Rc<Vec<(i32, i32, i32)>>>,
    density: Arc<crate::density::DensityEngine>,
    density_chunks: FastMap<(i32, i32), Rc<crate::density::ChunkDensity>>,
    biome_searcher: crate::biome_params::BiomeSearcher,
    biome_cache: FastMap<(i32, i32), i32>,
    cave_searcher: crate::biome_params::BiomeSearcher,
    cave_biome_cache: FastMap<(i32, i32, i32), Option<i32>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub height: i32,
    pub biome: i32,
    pub temp: f64,
    pub humid: f64,
}

fn perm_for_seed(seed: i64) -> Arc<[u16; 512]> {
    static CACHE: OnceLock<DashMap<i64, Arc<[u16; 512]>>> = OnceLock::new();
    let cache = CACHE.get_or_init(DashMap::new);
    if let Some(p) = cache.get(&seed) { return p.clone(); }
    let mut base: Vec<u16> = (0..256).collect();
    PyRandom::new(seed_mix(seed, &[SeedPart::Str("perlin")])).shuffle(&mut base);
    let mut perm = [0u16; 512];
    perm[..256].copy_from_slice(&base);
    perm[256..].copy_from_slice(&base);
    let arc = Arc::new(perm);
    cache.insert(seed, arc.clone());
    arc
}

impl Gen {
    pub fn new(seed: i64) -> Self {
        Self::with_options(seed, GenOptions::default())
    }
    pub fn with_options(seed: i64, options: GenOptions) -> Self {
        Gen {
            seed,
            options,
            perm: perm_for_seed(seed),
            climate_cache: FastMap::default(),
            column_cache: FastMap::default(),
            profile_cache: FastMap::default(),
            runtime_cache: FastMap::default(),
            carver_cache: FastMap::default(),
            ellipsoid_cache: FastMap::default(),
            density: crate::density::density_for_seed(seed),
            density_chunks: FastMap::default(),
            biome_searcher: crate::biome_params::BiomeSearcher::overworld(),
            biome_cache: FastMap::default(),
            cave_searcher: crate::biome_params::BiomeSearcher::overworld(),
            cave_biome_cache: FastMap::default(),
        }
    }

    /// Bound cache growth for a long-lived (thread-local) Gen:
    /// drop the pure-function caches when they get large. Output is
    /// unaffected; the next chunks simply recompute.
    pub fn trim_caches(&mut self) {
        if self.column_cache.len() > 65_536 {
            self.climate_cache.clear();
            self.biome_cache.clear();
            self.cave_biome_cache.clear();
            self.column_cache.clear();
            self.profile_cache.clear();
            self.carver_cache.clear();
            self.density_chunks.clear();
        }
    }

    pub fn hash2(&self, ix: i32, iz: i32, salt: i32) -> f64 {
        let mut h = (ix as u32).wrapping_mul(374761393)
            .wrapping_add((iz as u32).wrapping_mul(668265263))
            .wrapping_add((salt as u32).wrapping_mul(2246822519))
            .wrapping_add((self.seed as u32).wrapping_mul(3266489917));
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        ((h ^ (h >> 16)) & 0xFFFF) as f64 / 32767.5 - 1.0
    }
    pub fn hash3(&self, ix: i32, iy: i32, iz: i32, salt: i32) -> f64 {
        let mut h = (ix as u32).wrapping_mul(374761393)
            .wrapping_add((iy as u32).wrapping_mul(2246822519))
            .wrapping_add((iz as u32).wrapping_mul(668265263))
            .wrapping_add((salt as u32).wrapping_mul(3266489917))
            .wrapping_add((self.seed as u32).wrapping_mul(1274126177));
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        ((h ^ (h >> 16)) & 0xFFFF) as f64 / 32767.5 - 1.0
    }

    /// Bedrock floor gradient (Bedrock rule, BDS-measured
    /// ~3.5/col): full at y<=-63, then P=0.75/0.50/0.25 at
    /// -62/-61/-60, none at -59. The old gradient gave 2.75/col.
    pub fn bedrock_at(&self, x: i32, y: i32, z: i32) -> bool {
        match y {
            i32::MIN..=-63 => true,
            -62 => self.hash3(x, y, z, 149) > -0.5,
            -61 => self.hash3(x, y, z, 149) > 0.0,
            -60 => self.hash3(x, y, z, 149) > 0.5,
            _ => false,
        }
    }

    pub fn perlin2(&self, x: f64, z: f64, salt: i32) -> f64 {
        fn fade(t: f64) -> f64 { t * t * t * (t * (t * 6.0 - 15.0) + 10.0) }
        fn grad2(h: i32, x: f64, z: f64) -> f64 {
            let h = h & 7;
            let (u, v) = if h < 4 { (x, z) } else { (z, x) };
            (if h & 1 == 0 { u } else { -u })
                + (if h & 2 == 0 { v } else { -v })
        }
        let perm = &self.perm;
        let xi_f = x.floor();
        let zi_f = z.floor();
        let (xf, zf) = (x - xi_f, z - zi_f);
        let xi = (xi_f as i64 & 255) as usize;
        let zi = (zi_f as i64 & 255) as usize;
        let (u, v) = (fade(xf), fade(zf));
        let aa = perm[perm[xi] as usize + zi] as i32 + salt;
        let ab = perm[perm[xi] as usize + zi + 1] as i32 + salt;
        let ba = perm[perm[xi + 1] as usize + zi] as i32 + salt;
        let bb = perm[perm[xi + 1] as usize + zi + 1] as i32 + salt;
        let x1 = grad2(aa, xf, zf)
            + u * (grad2(ba, xf - 1.0, zf) - grad2(aa, xf, zf));
        let x2 = grad2(ab, xf, zf - 1.0)
            + u * (grad2(bb, xf - 1.0, zf - 1.0) - grad2(ab, xf, zf - 1.0));
        (x1 + v * (x2 - x1)) * 0.7071
    }

    pub fn fbm(&self, x: f64, z: f64, waves: &[(f64, f64)], salt: i32) -> f64 {
        let (mut total, mut norm) = (0.0, 0.0);
        for (i, (wavelength, amp)) in waves.iter().enumerate() {
            total += self.perlin2(x / wavelength, z / wavelength,
                                  salt + i as i32 * 57) * amp;
            norm += amp;
        }
        total / norm
    }

    fn climate_point(&mut self, qx: i32, qz: i32) -> [f64; 5] {
        if let Some(c) = self.climate_cache.get(&(qx, qz)) { return *c; }
        let (x, z) = (qx as f64 * 4.0, qz as f64 * 4.0);
        // Vanilla samples every climate noise through a shared shift
        // (domain warp); a gentle warp breaks axis-aligned Perlin
        // artefacts without folding biome borders back on themselves.
        let wx = x + self.perlin2(x / 220.0, z / 220.0, 401) * 16.0;
        let wz = z + self.perlin2(x / 220.0, z / 220.0, 409) * 16.0;
        // Octave weights follow vanilla's noise tables (temperature
        // [1.5,0,1,0,0,0] @-10, humidity [1,1,0,0,0,0] @-8,
        // continentalness [1,1,2,2,2,1,1,1,1] @-9, erosion
        // [1,1,0,1,1] @-9, weirdness [1,2,1,0,0,0] @-7, all read at
        // xz_scale 0.25): each successive octave contributes roughly
        // half the previous, so short waves only fray borders instead
        // of dominating them (the old FBM weighted 256/160-block waves
        // highest, which made coasts and biome patches speckled).
        // Multipliers keep each parameter's std close to the previous
        // calibration (~0.43-0.48), so biome shares stay comparable.
        let climate = [
            self.fbm(wx, wz, &[(2600.0, 4.0), (900.0, 1.0)], 53) * 2.57,
            self.fbm(wx, wz, &[(1024.0, 2.0), (512.0, 1.0)], 67) * 2.9,
            self.fbm(wx, wz, &[(2048.0, 8.0), (1024.0, 4.0), (512.0, 4.0),
                                (256.0, 2.0), (128.0, 1.0), (64.0, 0.25),
                                (32.0, 0.125), (16.0, 0.0625),
                                (8.0, 0.03125)], 11) * 4.2,
            self.fbm(wx, wz, &[(2048.0, 8.0), (1024.0, 4.0),
                                (256.0, 1.0), (128.0, 0.5)], 23) * 3.33,
            self.fbm(wx, wz, &[(512.0, 4.0), (256.0, 4.0),
                                (128.0, 1.0)], 37) * 3.38,
        ];
        self.climate_cache.insert((qx, qz), climate);
        climate
    }

    /// (temperature, humidity, continentalness, erosion, weirdness)
    pub fn climate_at(&mut self, x: i32, z: i32) -> [f64; 5] {
        // Vanilla climate noise stack (Xoroshiro + NormalNoise),
        // verified against BDS output; see vanilla_noise.rs.
        // Cached per quart origin: a chunk has only 16 distinct
        // quart cells but 256 columns, and the uncached sample was
        // a major join-time cost (0.6.2 black-screen regression).
        let key = (crate::biome_params::quart_origin(x),
                   crate::biome_params::quart_origin(z));
        if let Some(c) = self.climate_cache.get(&key) { return *c; }
        let climate = crate::vanilla_noise::climate_for_seed(self.seed)
            .sample(key.0, key.1);
        self.climate_cache.insert(key, climate);
        climate
    }
    fn terrain_height(&self, x: i32, z: i32, climate: [f64; 5]) -> (f64, f64) {
        // Vanilla terrain shaper: offset/factor/jaggedness splines
        // over (continents, erosion, ridges, ridges_folded), from the
        // published datapack values (terrain_splines.rs). Surface
        // approx: depth(y) = 1.5 - (y+64)*3/384 + offset = 0.
        // Detail/jagged terms approximate base_3d_noise until the
        // full density stack lands (next tuning rounds).
        use crate::terrain_splines::*;
        let (_temp, _humid, cont, erosion, weird) = (
            climate[0], climate[1], climate[2], climate[3], climate[4]);
        let pv = 1.0 - (3.0 * weird.abs() - 2.0).abs();
        let folded = -((weird.abs() - 0.6666667).abs() - 0.33333334) * 3.0;
        let coords = [cont, erosion, weird, folded];
        let offset = OFFSET_CONST
            + eval_spline(OFFSET_NODES, OFFSET_ROOT, coords);
        let factor = eval_spline(FACTOR_NODES, FACTOR_ROOT, coords);
        let jaggedness = eval_spline(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords);
        let mut height = -64.0 + (1.5 + offset) * 128.0;
        let (x, z) = (x as f64, z as f64);
        // Base 3D noise detail, amplitude inversely scaled by factor
        // (vanilla: density slope grows with factor).
        let detail_amp = (26.0 / factor.max(0.5)).min(22.0);
        let dx = x + self.perlin2(x / 140.0, z / 140.0, 103) * 10.0;
        let dz = z + self.perlin2(x / 140.0, z / 140.0, 107) * 10.0;
        height += self.fbm(dx, dz, &[(96.0, 0.55), (36.0, 0.3),
                                     (14.0, 0.15)], 71) * detail_amp;
        if jaggedness > 0.01 {
            height += (1.0 - self.fbm(dx, dz, &[(30.0, 1.0),
                                                (15.0, 0.6)], 97).abs())
                * jaggedness * 128.0;
        }
        // Rivers: vanilla carves via PV valleys in the offset spline
        // already; keep a shallow channel so river biomes have water.
        let mut river_t = clamp((-0.84 - pv) / 0.12, 0.0, 1.0);
        river_t = river_t * river_t * (3.0 - 2.0 * river_t);
        if river_t > 0.0 && cont > -0.05 && height > 58.0 && height < 92.0 {
            let bed = 59.5 + self.perlin2(x / 90.0, z / 90.0, 151) * 1.2;
            height = height.min(height + (bed - height) * river_t);
        }
        (height, pv)
    }
    /// Density grid for a chunk, cached per Gen (chunk_columns,
    /// underground solidity and the fill all share one grid).
    pub fn chunk_density(&mut self, cx: i32, cz: i32)
        -> Rc<crate::density::ChunkDensity>
    {
        if let Some(g) = self.density_chunks.get(&(cx, cz)) {
            return g.clone();
        }
        if self.density_chunks.len() > 64 {
            self.density_chunks.clear();
        }
        let grid = Rc::new(self.density.chunk(cx, cz));
        self.density_chunks.insert((cx, cz), grid.clone());
        grid
    }

    fn column_with_height(&mut self, x: i32, z: i32,
                          density_height: Option<i32>) -> Column {
        // Vanilla samples climate at the quart origin (4x4 cells);
        // biome borders therefore step in 4-block cells, as in BDS
        // Data3D biome storage.
        let qx = crate::biome_params::quart_origin(x);
        let qz = crate::biome_params::quart_origin(z);
        let climate = self.climate_at(qx, qz);
        // No 22..=248 clamp: vanilla ocean floors go below 22 and
        // jagged peaks above 248; clamping flattened both.
        let height = density_height.map(|h| h.clamp(MIN_Y, MAX_Y))
            .unwrap_or_else(|| {
                let (hf, _) = self.terrain_height(x, z, climate);
                py_round(clamp(hf, MIN_Y as f64, MAX_Y as f64))
            });
        let biome = if let Some(b) = self.biome_cache.get(&(qx, qz)) {
            *b
        } else {
            let b = self.biome_searcher.find_climate(
                crate::biome_params::climate_target(climate, 0.0));
            self.biome_cache.insert((qx, qz), b);
            b
        };
        Column { height, biome, temp: climate[0], humid: climate[1] }
    }

    pub fn column_at(&mut self, x: i32, z: i32) -> Column {
        if let Some(c) = self.column_cache.get(&(x, z)) { return *c; }
        // Grid lookup, not a per-column density scan: the scan
        // re-evaluated the whole cave stack at ~24 heights and was
        // the dominant join cost (overlay asks height_at for
        // thousands of neighbour columns).
        let grid = self.chunk_density(x.div_euclid(16), z.div_euclid(16));
        let density_height = grid.surface_height(
            x.rem_euclid(16), z.rem_euclid(16));
        let col = self.column_with_height(x, z, density_height);
        self.column_cache.insert((x, z), col);
        col
    }
    pub fn height_at(&mut self, x: i32, z: i32) -> i32 {
        self.column_at(x, z).height
    }
    pub fn biome_at(&mut self, x: i32, z: i32) -> i32 {
        self.column_at(x, z).biome
    }
    /// Columns of a chunk, index lx*16+lz. Heights come from the
    /// shared ChunkDensity grid (one corner evaluation per chunk,
    /// identical values to per-column `column_at`).
    pub fn chunk_columns(&mut self, cx: i32, cz: i32) -> [Column; 256] {
        let grid = self.chunk_density(cx, cz);
        let grid_heights = grid.surface_heights();
        let mut cols = [Column { height: 0, biome: 0, temp: 0.0, humid: 0.0 }; 256];
        for lx in 0..16 {
            for lz in 0..16 {
                let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
                cols[lx * 16 + lz] =
                    if let Some(c) = self.column_cache.get(&(x, z)) {
                        *c
                    } else {
                        let col = self.column_with_height(
                            x, z, grid_heights[lx * 16 + lz]);
                        self.column_cache.insert((x, z), col);
                        col
                    };
            }
        }
        cols
    }
    pub fn cave_biome_at(&mut self, x: i32, y: i32, z: i32) -> Option<i32> {
        // Vanilla competition at the quart origin: depth from the
        // density offset (depth_at), then the 6-D parameter search;
        // only a winning cave point counts. Replaces the old
        // single-axis humidity/continentalness thresholds.
        let qx = crate::biome_params::quart_origin(x);
        let qy = crate::biome_params::quart_origin(y);
        let qz = crate::biome_params::quart_origin(z);
        if let Some(b) = self.cave_biome_cache.get(&(qx, qy, qz)) {
            return *b;
        }
        let climate = self.climate_at(qx, qz);
        let offset = self.density
            .column_from_climate(qx, qz, climate).offset;
        let depth = crate::biome_params::depth_at(qy, offset);
        let winner = self.cave_searcher.find_climate(
            crate::biome_params::climate_target(climate, depth));
        let result = match winner {
            b @ (BIOME_LUSH_CAVES | BIOME_DRIPSTONE_CAVES
                 | BIOME_DEEP_DARK) => Some(b),
            _ => None,
        };
        self.cave_biome_cache.insert((qx, qy, qz), result);
        result
    }

    fn runtime(&mut self, name: &'static str) -> i32 {
        if let Some(r) = self.runtime_cache.get(name) { return *r; }
        let reg = registry();
        let name = if reg.blocks.contains_key(name) { name }
                   else { "minecraft:stone" };
        let rt = reg.runtime_id(name, &[]);
        self.runtime_cache.insert(name, rt);
        rt
    }
    fn runtime_states(&mut self, name: &'static str,
                      states: &[(String, StateValue)]) -> i32 {
        let reg = registry();
        let name = if reg.blocks.contains_key(name) { name }
                   else { "minecraft:stone" };
        reg.runtime_id(name, states)
    }
}

fn level(v: f64, bounds: &[f64]) -> usize {
    for (i, b) in bounds.iter().enumerate() {
        if v < *b { return i; }
    }
    bounds.len()
}

// ---------------------------------------------------------------------------
// Vanilla multi-noise biome builder (rewritten from the published
// parameter tables, Minecraft Wiki "World generation"; same structure
// Paper/Pumpkin/PowerNukkitX implement): biome choice depends only on
// the five climate parameters, never on terrain height. Continentalness
// picks mushroom/deep-ocean/ocean/coast/near/mid/far-inland, erosion
// (7 levels) and PV (5 levels) pick the inland category, and
// temperature/humidity/weirdness-sign pick inside the category.
// ---------------------------------------------------------------------------
fn pick(t: usize, h: usize, weird: f64, neg: i32, pos: i32) -> i32 {
    let _ = (t, h);
    if weird < 0.0 { neg } else { pos }
}

/// Middle biomes (standard table). `badlands` swaps the T=4 column for
/// badland biomes; `windswept_savanna` swaps W>0, T>=2, H<=3 cells.
fn middle_biome(t: usize, h: usize, weird: f64) -> i32 {
    middle_biome_ex(t, h, weird, false, false)
}

fn middle_biome_ex(t: usize, h: usize, weird: f64,
                   badlands: bool, windswept_savanna: bool) -> i32 {
    if windswept_savanna && weird > 0.0 && t >= 2 && h <= 3 {
        return BIOME_WINDSWEPT_SAVANNA;
    }
    if badlands && t == 4 {
        return badland_biome(h, weird);
    }
    // Rows H=0..4, columns T=0..4; (W<0, W>0) pairs.
    let table: [[(i32, i32); 5]; 5] = [
        [(BIOME_SNOWY_PLAINS, BIOME_ICE_SPIKES),
         (BIOME_PLAINS, BIOME_SUNFLOWER_PLAINS),
         (BIOME_FLOWER_FOREST, BIOME_SUNFLOWER_PLAINS),
         (BIOME_SAVANNA, BIOME_SAVANNA),
         (BIOME_DESERT, BIOME_DESERT)],
        [(BIOME_SNOWY_PLAINS, BIOME_SNOWY_PLAINS),
         (BIOME_PLAINS, BIOME_PLAINS),
         (BIOME_PLAINS, BIOME_PLAINS),
         (BIOME_SAVANNA, BIOME_SAVANNA),
         (BIOME_DESERT, BIOME_DESERT)],
        [(BIOME_SNOWY_PLAINS, BIOME_SNOWY_TAIGA),
         (BIOME_FOREST, BIOME_FOREST),
         (BIOME_FOREST, BIOME_FOREST),
         (BIOME_FOREST, BIOME_PLAINS),
         (BIOME_DESERT, BIOME_DESERT)],
        [(BIOME_SNOWY_TAIGA, BIOME_SNOWY_TAIGA),
         (BIOME_TAIGA, BIOME_TAIGA),
         (BIOME_BIRCH_FOREST, BIOME_OLD_GROWTH_BIRCH),
         (BIOME_JUNGLE, BIOME_SPARSE_JUNGLE),
         (BIOME_DESERT, BIOME_DESERT)],
        [(BIOME_TAIGA, BIOME_TAIGA),
         (BIOME_OLD_GROWTH_SPRUCE, BIOME_OLD_GROWTH_PINE),
         (BIOME_DARK_FOREST, BIOME_DARK_FOREST),
         (BIOME_JUNGLE, BIOME_BAMBOO_JUNGLE),
         (BIOME_DESERT, BIOME_DESERT)],
    ];
    let (neg, pos) = table[h][t];
    pick(t, h, weird, neg, pos)
}

fn badland_biome(h: usize, weird: f64) -> i32 {
    match h {
        0 | 1 => if weird < 0.0 { BIOME_BADLANDS } else { BIOME_ERODED_BADLANDS },
        2 => BIOME_BADLANDS,
        _ => BIOME_WOODED_BADLANDS,
    }
}

fn beach_biome(t: usize) -> i32 {
    match t {
        0 => BIOME_SNOWY_BEACH,
        4 => BIOME_DESERT,
        _ => BIOME_BEACH,
    }
}

/// Plateau biomes; `slope_t0` swaps the T=0 column for slope biomes.
fn plateau_biome(t: usize, h: usize, weird: f64, slope_t0: bool) -> i32 {
    if slope_t0 && t == 0 {
        return slope_biome(t, h, weird);
    }
    let table: [[(i32, i32); 5]; 5] = [
        [(BIOME_SNOWY_PLAINS, BIOME_ICE_SPIKES),
         (BIOME_MEADOW, BIOME_CHERRY_GROVE),
         (BIOME_MEADOW, BIOME_CHERRY_GROVE),
         (BIOME_SAVANNA_PLATEAU, BIOME_SAVANNA_PLATEAU),
         (BIOME_BADLANDS, BIOME_ERODED_BADLANDS)],
        [(BIOME_SNOWY_PLAINS, BIOME_SNOWY_PLAINS),
         (BIOME_MEADOW, BIOME_MEADOW),
         (BIOME_MEADOW, BIOME_MEADOW),
         (BIOME_SAVANNA_PLATEAU, BIOME_SAVANNA_PLATEAU),
         (BIOME_BADLANDS, BIOME_ERODED_BADLANDS)],
        [(BIOME_SNOWY_PLAINS, BIOME_SNOWY_TAIGA),
         (BIOME_FOREST, BIOME_MEADOW),
         (BIOME_MEADOW, BIOME_FOREST),
         (BIOME_FOREST, BIOME_FOREST),
         (BIOME_BADLANDS, BIOME_BADLANDS)],
        [(BIOME_SNOWY_TAIGA, BIOME_SNOWY_TAIGA),
         (BIOME_TAIGA, BIOME_MEADOW),
         (BIOME_MEADOW, BIOME_BIRCH_FOREST),
         (BIOME_JUNGLE, BIOME_SPARSE_JUNGLE),
         (BIOME_WOODED_BADLANDS, BIOME_WOODED_BADLANDS)],
        [(BIOME_TAIGA, BIOME_TAIGA),
         (BIOME_OLD_GROWTH_SPRUCE, BIOME_OLD_GROWTH_PINE),
         (BIOME_PALE_GARDEN, BIOME_PALE_GARDEN),
         (BIOME_JUNGLE, BIOME_JUNGLE),
         (BIOME_WOODED_BADLANDS, BIOME_WOODED_BADLANDS)],
    ];
    let (neg, pos) = table[h][t];
    pick(t, h, weird, neg, pos)
}

fn slope_biome(t: usize, h: usize, weird: f64) -> i32 {
    // Only T=0 (snowy slopes/grove), T=3 savanna plateau/forest/jungle
    // and T=4 badlands are slope cells; other columns fall back to
    // middle biomes, matching the merged vanilla table.
    match (t, h) {
        (0, 0) | (0, 1) => BIOME_SNOWY_SLOPES,
        (0, _) => BIOME_GROVE,
        (3, 0) | (3, 1) => BIOME_SAVANNA_PLATEAU,
        (3, 2) | (3, 3) => BIOME_FOREST,
        (3, _) => BIOME_JUNGLE,
        (4, _) => badland_biome(h, weird),
        _ => middle_biome_ex(t, h, weird, true, false),
    }
}

fn peak_biome(t: usize, h: usize, weird: f64) -> i32 {
    match (t, h) {
        (0, 0) | (0, 1) => if weird < 0.0 { BIOME_JAGGED_PEAKS }
                           else { BIOME_FROZEN_PEAKS },
        (0, _) => BIOME_GROVE,
        (3, 0) | (3, 1) => BIOME_STONY_PEAKS,
        (4, _) => badland_biome(h, weird),
        (1, _) | (2, _) if h <= 1 => BIOME_STONY_PEAKS,
        _ => slope_biome(t, h, weird),
    }
}

fn shattered_biome(t: usize, h: usize, weird: f64,
                   windswept_savanna: bool) -> i32 {
    if windswept_savanna && weird > 0.0 && t >= 2 && h <= 3 {
        return BIOME_WINDSWEPT_SAVANNA;
    }
    match (t, h) {
        (0, 0) | (0, 1) => BIOME_WINDSWEPT_HILLS, // gravelly variant id 20
        (0, 2) => BIOME_MOUNTAINS,                // windswept hills id 3
        (0, _) => BIOME_WINDSWEPT_FOREST,
        (2, 0) | (2, 1) => BIOME_MOUNTAINS,
        (2, _) => BIOME_WINDSWEPT_FOREST,
        (3, 0) | (3, 1) => BIOME_SAVANNA,
        (3, 2) => if weird < 0.0 { BIOME_FOREST } else { BIOME_PLAINS },
        (3, 3) => if weird < 0.0 { BIOME_JUNGLE } else { BIOME_SPARSE_JUNGLE },
        (3, _) => if weird < 0.0 { BIOME_JUNGLE } else { BIOME_BAMBOO_JUNGLE },
        (4, _) => BIOME_DESERT,
        _ => middle_biome(t, h, weird),
    }
}

fn select_biome(climate: [f64; 5], _height: i32, pv: f64) -> i32 {
    let (temp, humid, cont, erosion, weird) =
        (climate[0], climate[1], climate[2], climate[3], climate[4]);
    let t = level(temp, &[-0.45, -0.15, 0.2, 0.55]);
    let h = level(humid, &[-0.35, -0.1, 0.1, 0.3]);
    // Non-inland: mushroom / deep ocean / ocean by temperature only.
    if cont < -1.05 { return BIOME_MUSHROOM; }
    if cont < -0.19 {
        let oceans = [
            (BIOME_FROZEN_OCEAN, BIOME_DEEP_FROZEN_OCEAN),
            (BIOME_COLD_OCEAN, BIOME_DEEP_COLD_OCEAN),
            (BIOME_OCEAN, BIOME_DEEP_OCEAN),
            (BIOME_LUKEWARM_OCEAN, BIOME_DEEP_LUKEWARM_OCEAN),
            // Vanilla has no deep warm ocean; warm repeats.
            (BIOME_WARM_OCEAN, BIOME_WARM_OCEAN)];
        let (ocean, deep) = oceans[t];
        return if cont < -0.455 { deep } else { ocean };
    }
    // Inland levels.
    let c = level(cont, &[-0.11, 0.03, 0.3]); // coast/near/mid/far
    let e = level(erosion, &[-0.78, -0.375, -0.2225, 0.05, 0.45, 0.55]);
    let p = level(pv, &[-0.85, -0.2, 0.2, 0.7]); // valleys/low/mid/high/peaks
    let river = if t == 0 { BIOME_FROZEN_RIVER } else { BIOME_RIVER };
    let middle = |badlands: bool, ws: bool|
        middle_biome_ex(t, h, weird, badlands, ws);
    // Valleys are rivers on the coast at every erosion level; inland
    // valleys fall through to middle/badland (E<=1, weird>0 side) or
    // swamp (E=6 near-inland).
    if p == 0 {
        if c == 0 { return river; }
        if e == 6 && c == 1 {
            return match t {
                0 => BIOME_FROZEN_RIVER,
                1 | 2 => BIOME_SWAMP,
                _ => BIOME_MANGROVE_SWAMP,
            };
        }
        if e <= 1 {
            // Valley inland uses the weird>0 variant side.
            return middle_biome_ex(t, h, weird.abs().max(0.01), true, false);
        }
        return middle(true, false);
    }
    match (e, p) {
        // E=0,1: mountainous erosion.
        (0, 1) | (1, 1) => match c {
            0 => BIOME_STONY_SHORE,
            1 => middle(true, false),
            _ => if t == 0 { slope_biome(t, h, weird) }
                 else { middle(true, false) },
        },
        (0, 2) => slope_biome(t, h, weird),
        (1, 2) => match c {
            3 => if t == 0 { slope_biome(t, h, weird) }
                 else { plateau_biome(t, h, weird, false) },
            _ => if t == 0 { slope_biome(t, h, weird) }
                 else { middle(true, false) },
        },
        (0, 3) => match c {
            0 => middle(true, false),
            1 => slope_biome(t, h, weird),
            _ => peak_biome(t, h, weird),
        },
        (1, 3) => match c {
            0 => middle(true, false),
            3 => slope_biome(t, h, weird),
            _ => if t == 0 { slope_biome(t, h, weird) }
                 else { middle(true, false) },
        },
        (0, _) => peak_biome(t, h, weird),
        (1, _) => match c {
            0 | 1 => if t == 0 { slope_biome(t, h, weird) }
                     else { middle(true, false) },
            _ => peak_biome(t, h, weird),
        },
        // E=2,3: moderate erosion, plateau far inland.
        (2, 1) => match c {
            0 => BIOME_STONY_SHORE,
            1 => middle(false, false),
            _ => middle(true, false),
        },
        (2, 2) => match c {
            3 => plateau_biome(t, h, weird, false),
            _ => middle(true, false),
        },
        (2, _) => match c {
            0 | 1 => middle(true, false),
            _ => plateau_biome(t, h, weird, true),
        },
        (3, 1) => match c {
            0 => beach_biome(t),
            1 => middle(false, false),
            _ => middle(true, false),
        },
        (3, 2) => middle(true, false),
        (3, _) => match c {
            3 => plateau_biome(t, h, weird, false),
            _ => middle(true, false),
        },
        // E=4: flat; beach coast, middle inland.
        (4, 1) => match c {
            0 => beach_biome(t),
            _ => middle(false, false),
        },
        (4, 2) => match c {
            0 => if weird < 0.0 { beach_biome(t) }
                 else { middle(false, false) },
            _ => middle(false, false),
        },
        (4, _) => middle(false, false),
        // E=5: shattered / windswept savanna band.
        (5, 1) => match c {
            0 => if weird < 0.0 { beach_biome(t) }
                 else { middle(false, true) },
            1 => middle(false, true),
            _ => middle(false, false),
        },
        (5, 2) => match c {
            0 => if weird < 0.0 { beach_biome(t) }
                 else { middle(false, true) },
            _ => shattered_biome(t, h, weird, true),
        },
        (5, _) => match c {
            0 | 1 => middle(false, true),
            _ => shattered_biome(t, h, weird, true),
        },
        // E=6: swamps near coast, beach/middle elsewhere.
        (6, 1) => match c {
            0 => beach_biome(t),
            1 => match t {
                0 => middle(false, false),
                1 | 2 => BIOME_SWAMP,
                _ => BIOME_MANGROVE_SWAMP,
            },
            _ => middle(false, false),
        },
        (6, 2) => match c {
            0 => if weird < 0.0 { beach_biome(t) }
                 else { middle(false, false) },
            _ => middle(false, false),
        },
        _ => middle(false, false),
    }
}

// ---------------------------------------------------------------------------
// Surface rules (server.py 1320-1455)
// ---------------------------------------------------------------------------
const SAND_BIOMES: &[i32] = &[BIOME_DESERT, BIOME_DESERT_HILLS, BIOME_BEACH,
    BIOME_SNOWY_BEACH, BIOME_WARM_OCEAN, BIOME_DEEP_WARM_OCEAN];
const SNOW_BIOMES: &[i32] = &[BIOME_SNOWY_PLAINS, BIOME_SNOWY_TAIGA,
    BIOME_GROVE, BIOME_SNOWY_SLOPES, BIOME_JAGGED_PEAKS, BIOME_FROZEN_PEAKS,
    BIOME_ICE_SPIKES, BIOME_SNOWY_BEACH, BIOME_SNOWY_TAIGA_HILLS];
const BADLAND_BIOMES: &[i32] = &[BIOME_BADLANDS, BIOME_ERODED_BADLANDS,
    BIOME_WOODED_BADLANDS, BIOME_BADLANDS_PLATEAU];
const BADLAND_BANDS: &[&str] = &["minecraft:orange_terracotta",
    "minecraft:hardened_clay", "minecraft:white_terracotta",
    "minecraft:yellow_terracotta", "minecraft:brown_terracotta",
    "minecraft:red_terracotta", "minecraft:light_gray_terracotta",
    "minecraft:hardened_clay"];

impl Gen {
    /// (top, filler, depth) — Python `_surface_profile`/`_profile_at`.
    pub fn surface_profile(&mut self, x: i32, z: i32, col: Column)
        -> (&'static str, &'static str, i32)
    {
        if let Some(p) = self.profile_cache.get(&(x, z)) { return *p; }
        let (height, biome) = (col.height, col.biome);
        let surf = self.perlin2(x as f64 / 64.0, z as f64 / 64.0, 211);
        let depth = clamp(surf * 2.75 + 3.0
            + (self.hash2(x, z, 223) * 0.5 + 0.5) * 0.25, 0.0, 6.0) as i32;
        let slope = (height - self.height_at(x + 1, z)).abs()
            .max((height - self.height_at(x - 1, z)).abs())
            .max((height - self.height_at(x, z + 1)).abs())
            .max((height - self.height_at(x, z - 1)).abs());
        let steep = slope >= 3;
        let profile: (&'static str, &'static str, i32) =
        if BADLAND_BIOMES.contains(&biome) {
            if biome == BIOME_WOODED_BADLANDS && height > 96 && !steep {
                (if surf > 0.0 { "minecraft:coarse_dirt" }
                 else { "minecraft:grass_block" }, "minecraft:dirt", depth)
            } else {
                ("minecraft:red_sand", "minecraft:hardened_clay", depth)
            }
        } else if SAND_BIOMES.contains(&biome) {
            ("minecraft:sand", "minecraft:sand", depth.max(3))
        } else if biome == BIOME_MUSHROOM {
            ("minecraft:mycelium", "minecraft:dirt", depth)
        } else if biome == BIOME_MANGROVE_SWAMP {
            ("minecraft:mud", "minecraft:mud", depth)
        } else if matches!(biome, BIOME_JAGGED_PEAKS | BIOME_SNOWY_SLOPES
                           | BIOME_GROVE) {
            if steep {
                ("minecraft:stone", "minecraft:stone", 1)
            } else if biome == BIOME_GROVE && surf > 0.42 {
                ("minecraft:powder_snow", "minecraft:dirt", depth)
            } else {
                ("minecraft:snow", "minecraft:dirt", depth)
            }
        } else if biome == BIOME_FROZEN_PEAKS {
            if steep {
                ("minecraft:stone", "minecraft:stone", 1)
            } else {
                (if surf > 0.25 { "minecraft:packed_ice" }
                 else { "minecraft:snow" }, "minecraft:stone", depth)
            }
        } else if biome == BIOME_STONY_PEAKS {
            (if surf > 0.35 { "minecraft:calcite" }
             else { "minecraft:stone" }, "minecraft:stone", depth)
        } else if biome == BIOME_STONY_SHORE {
            (if surf > 0.2 { "minecraft:gravel" }
             else { "minecraft:stone" }, "minecraft:stone", depth)
        } else if matches!(biome, BIOME_MOUNTAINS | BIOME_WINDSWEPT_HILLS
                           | BIOME_WINDSWEPT_FOREST) {
            if steep || surf > 0.45 {
                (if biome == BIOME_WINDSWEPT_HILLS && surf > 0.6 {
                    "minecraft:gravel" } else { "minecraft:stone" },
                 "minecraft:stone", depth)
            } else {
                ("minecraft:grass_block", "minecraft:dirt", depth)
            }
        } else if matches!(biome, BIOME_OLD_GROWTH_PINE
                           | BIOME_OLD_GROWTH_SPRUCE
                           | BIOME_OLD_GROWTH_PINE_HILLS) {
            if surf > 0.4 {
                ("minecraft:podzol", "minecraft:dirt", depth)
            } else if surf > 0.05 {
                ("minecraft:coarse_dirt", "minecraft:dirt", depth)
            } else {
                ("minecraft:grass_block", "minecraft:dirt", depth)
            }
        } else if matches!(biome, BIOME_TAIGA | BIOME_SNOWY_TAIGA
                           | BIOME_SNOWY_TAIGA_HILLS | BIOME_TAIGA_HILLS) {
            if surf > 0.55 {
                ("minecraft:podzol", "minecraft:dirt", depth)
            } else {
                ("minecraft:grass_block", "minecraft:dirt", depth)
            }
        } else if biome == BIOME_OLD_GROWTH_BIRCH
            && height >= SEA_LEVEL {
            // Old growth birch surface is plain grass/dirt like
            // birch forest (no podzol/coarse dirt, unlike old
            // growth taiga); explicit so steep columns keep soil
            // for the tall birches instead of bare stone. Below
            // sea level the generic underwater floor rules below
            // still apply.
            ("minecraft:grass_block", "minecraft:dirt", depth)
        } else if height < SEA_LEVEL - 6 {
            ("minecraft:gravel", "minecraft:gravel", depth)
        } else if height < SEA_LEVEL {
            if surf > 0.5 {
                ("minecraft:clay", "minecraft:dirt", depth)
            } else if surf > 0.15 {
                ("minecraft:sand", "minecraft:dirt", depth)
            } else {
                ("minecraft:dirt", "minecraft:dirt", depth)
            }
        } else if steep && height > SEA_LEVEL + 8 {
            ("minecraft:stone", "minecraft:stone", 1)
        } else {
            ("minecraft:grass_block", "minecraft:dirt", depth)
        };
        self.profile_cache.insert((x, z), profile);
        profile
    }

    /// Python `_terrain_block_name` (used by `generated_block`).
    /// NOTE: Python's subchunk fast path uses a cheaper deepslate
    /// gradient; chunk filling below follows the subchunk path so
    /// payloads match Python byte-for-byte.
    pub fn terrain_block_name(&mut self, x: i32, y: i32, z: i32, col: Column)
        -> &'static str
    {
        let (height, biome) = (col.height, col.biome);
        if y > height {
            // SEA_LEVEL=63 is the vanilla datum; the top water/ice
            // block sits at y=62 (BDS column heights floor at 62).
            if y < SEA_LEVEL {
                if y == SEA_LEVEL - 1 && matches!(biome, BIOME_FROZEN_OCEAN
                    | BIOME_DEEP_FROZEN_OCEAN | BIOME_FROZEN_RIVER)
                    && self.perlin2(x as f64 / 38.0, z as f64 / 38.0, 227) > -0.55 {
                    return "minecraft:ice";
                }
                return "minecraft:water";
            }
            return "minecraft:air";
        }
        if self.bedrock_at(x, y, z) { return "minecraft:bedrock"; }
        let (top, filler, depth) = self.surface_profile(x, z, col);
        if y == height {
            if BADLAND_BIOMES.contains(&biome) && height <= SEA_LEVEL + 1 {
                return "minecraft:white_terracotta";
            }
            return top;
        }
        if y > height - depth - 1 {
            if BADLAND_BIOMES.contains(&biome) {
                let band = BADLAND_BANDS[((y.div_euclid(3)
                    + (self.perlin2(x as f64 / 90.0, z as f64 / 90.0, 229)
                       * 3.0) as i32).rem_euclid(8)) as usize];
                return if y < height - 1 { band } else { filler };
            }
            if matches!(biome, BIOME_DESERT | BIOME_DESERT_HILLS
                        | BIOME_BEACH | BIOME_SNOWY_BEACH)
                && y == height - depth {
                return "minecraft:sandstone";
            }
            return filler;
        }
        if BADLAND_BIOMES.contains(&biome) && y > 40 {
            return BADLAND_BANDS[y.div_euclid(3).rem_euclid(8) as usize];
        }
        if y < 8 && self.hash3(x, y, z, 233) < (8 - y) as f64 / 8.0 * 2.0 - 1.0 {
            return "minecraft:deepslate";
        }
        if y < 0 { return "minecraft:deepslate"; }
        "minecraft:stone"
    }
}

// ---------------------------------------------------------------------------
// Sparse overlay: (x,y,z) -> runtime id. Python `_put`.
// bounds = (x0, z0, x1, z1) exclusive upper.
// ---------------------------------------------------------------------------
pub type Overlay = FastMap<(i32, i32, i32), i32>;

/// Compact cached form of an overlay (16 B/entry vs a HashMap's
/// ~48 B). chunk_overlay reads the 3x3 neighbourhood, so without
/// caching every chunk recomputes its neighbours' underground and
/// decoration features (9x redundant work in a join burst). Both
/// are pure functions of (seed, options, cx, cz) — seeded RNGs,
/// pure column/ellipsoid caches — so a process-global cache shared
/// by all rayon workers cannot change output for a given chunk,
/// regardless of request order. Two threads may compute the same
/// overlay concurrently on a cold cache; the loser is discarded.
pub type OverlayVec = Vec<((i32, i32, i32), i32)>;
type OverlayKey = (i64, u8, i32, i32);
type OverlayCache = DashMap<OverlayKey, Arc<OverlayVec>>;

/// Hard cap per overlay cache; cleared wholesale when exceeded
/// (a join burst needs ~200 entries; 512 covers several players
/// exploring nearby without unbounded memory growth).
const OVERLAY_CACHE_CAP: usize = 512;

fn overlay_key(seed: i64, o: GenOptions, cx: i32, cz: i32)
    -> OverlayKey
{
    let bits = (o.generation as u8)
        | (o.structures as u8) << 1
        | (o.caves as u8) << 2
        | (o.ores as u8) << 3
        | (o.trees as u8) << 4
        | (o.decoration as u8) << 5
        | (o.flat as u8) << 6
        | (o.void as u8) << 7;
    (seed, bits, cx, cz)
}

fn decoration_overlay_cache() -> &'static OverlayCache {
    static CACHE: OnceLock<OverlayCache> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

fn underground_overlay_cache() -> &'static OverlayCache {
    static CACHE: OnceLock<OverlayCache> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

fn cache_overlay(cache: &OverlayCache, key: OverlayKey,
                 value: &Arc<OverlayVec>) {
    if cache.len() >= OVERLAY_CACHE_CAP {
        cache.clear();
    }
    cache.insert(key, value.clone());
}
pub type Bounds = (i32, i32, i32, i32);

impl Gen {
    fn put(&mut self, overlay: &mut Overlay, bounds: Bounds,
           x: i32, y: i32, z: i32, name: &'static str) {
        if !(bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
             && (MIN_Y..=MAX_Y).contains(&y)) {
            return;
        }
        let rt = self.runtime(name);
        overlay.insert((x, y, z), rt);
    }
    fn put_states(&mut self, overlay: &mut Overlay, bounds: Bounds,
                  x: i32, y: i32, z: i32, name: &'static str,
                  states: &[(String, StateValue)]) {
        if !(bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
             && (MIN_Y..=MAX_Y).contains(&y)) {
            return;
        }
        let rt = self.runtime_states(name, states);
        overlay.insert((x, y, z), rt);
    }
}

impl Gen {
    fn ellipsoid(&mut self, rx: f64, ry: f64, rz: f64)
        -> Rc<Vec<(i32, i32, i32)>>
    {
        let key = ((rx * 2.0).round_ties_even() as i32,
                   (ry * 2.0).round_ties_even() as i32,
                   (rz * 2.0).round_ties_even() as i32);
        if let Some(v) = self.ellipsoid_cache.get(&key) { return v.clone(); }
        // Quantize to the key (nearest 0.5) so offsets are a pure
        // function of the key. Previously offsets were computed from
        // the exact radii of whichever call first filled the rounded
        // key, making cave shapes depend on call history and
        // blocking underground-overlay caching. Boundary voxels of
        // some caves shift by design; generation is now fully
        // order-independent.
        let v = Rc::new(ellipsoid_offsets(
            key.0 as f64 / 2.0, key.1 as f64 / 2.0, key.2 as f64 / 2.0));
        self.ellipsoid_cache.insert(key, v.clone());
        v
    }
}

fn ellipsoid_offsets(rx: f64, ry: f64, rz: f64) -> Vec<(i32, i32, i32)> {
    let mut offsets = Vec::new();
    for ox in -(rx as i32) - 1..=(rx as i32) + 1 {
        for oy in -(ry as i32) - 1..=(ry as i32) + 1 {
            for oz in -(rz as i32) - 1..=(rz as i32) + 1 {
                if (ox as f64 / rx).powi(2) + (oy as f64 / ry).powi(2)
                    + (oz as f64 / rz).powi(2) <= 1.0 {
                    offsets.push((ox, oy, oz));
                }
            }
        }
    }
    offsets
}

fn triangle(rng: &mut PyRandom, lo: i32, hi: i32, peak: Option<i32>) -> i32 {
    match peak {
        None => ((rng.uniform(lo as f64, hi as f64)
                  + rng.uniform(lo as f64, hi as f64)) / 2.0) as i32,
        Some(peak) => {
            let u = rng.random();
            if u < (peak - lo) as f64 / (hi - lo) as f64 {
                (lo as f64 + (u * (hi - lo) as f64
                              * (peak - lo) as f64).sqrt()) as i32
            } else {
                (hi as f64 - ((1.0 - u) * (hi - lo) as f64
                              * (hi - peak) as f64).sqrt()) as i32
            }
        }
    }
}

// (ore, attempts, size, y_lo, y_hi, peak, air_discard, biome_gate)
const ORE_BATCHES: &[(&str, i32, i32, i32, i32, Option<i32>, f64,
                      Option<&str>)] = &[
    ("coal_ore", 20, 17, 0, 192, Some(96), 0.5, None),
    ("coal_ore", 30, 17, 136, 320, None, 0.0, None),
    ("copper_ore", 16, 10, -16, 112, Some(48), 0.0, None),
    ("iron_ore", 10, 4, -64, 72, None, 0.0, None),
    ("iron_ore", 10, 10, -24, 56, Some(16), 0.0, None), // BE size 10
    ("iron_ore", 90, 9, 80, 320, Some(232), 0.0, None),
    ("gold_ore", 4, 9, -64, 32, Some(-16), 0.5, None),
    ("gold_ore", 50, 9, 32, 256, None, 0.0, Some("badlands")),
    ("redstone_ore", 4, 8, -64, 15, None, 0.0, None),
    ("redstone_ore", 8, 8, -96, -32, Some(-64), 0.0, None),
    ("lapis_ore", 2, 7, -32, 32, Some(0), 0.0, None),
    ("lapis_ore", 4, 7, -64, 64, None, 1.0, None),
    ("diamond_ore", 7, 4, -144, 16, Some(-64), 0.5, None),
    ("diamond_ore", 4, 8, -144, 16, Some(-64), 1.0, None),
    ("diamond_ore", 2, 8, -64, -4, None, 0.5, None),
    ("emerald_ore", 100, 3, -16, 320, Some(232), 0.0, Some("mountains")),
    // gold_lower: 0.5 tries/chunk (gate rolls the half), size 9.
    ("gold_ore", 1, 9, -64, -48, None, 0.5, Some("gold_lower_half")),
    // infested stone (BE: 14 tries, size 8, mountains).
    ("infested_stone", 14, 8, 0, 64, None, 0.0, Some("mountains")),
];

/// (x, y, z, rx, ry, rz, floor_cutoff_y)
type CarverStep = (i32, i32, i32, f64, f64, f64, f64);

impl Gen {
    fn carver_tunnels(&mut self, scx: i32, scz: i32)
        -> Rc<Vec<CarverStep>>
    {
        if let Some(v) = self.carver_cache.get(&(scx, scz)) {
            return v.clone();
        }
        let steps = self.carver_tunnels_uncached(scx, scz);
        let rc = Rc::new(steps);
        self.carver_cache.insert((scx, scz), rc.clone());
        rc
    }
    fn carver_tunnels_uncached(&self, scx: i32, scz: i32)
        -> Vec<CarverStep>
    {
        let mut rng = PyRandom::new(seed_mix(self.seed, &[
            SeedPart::Str("carver"), SeedPart::Int(scx as i64),
            SeedPart::Int(scz as i64)]));
        let mut steps = Vec::new();
        for (kind, probability, y_lo, y_hi) in [
            ("cave", 0.15, -56, 180),
            ("cave_extra_underground", 0.07, -56, 47),
            ("canyon", 0.01, 10, 67)] {
            if rng.random() >= probability { continue; }
            let mut tunnels = 1;
            if kind != "canyon" && rng.random() < 0.35 { tunnels += 1; }
            for _ in 0..tunnels {
                let x = scx * 16 + rng.randint(0, 15);
                let z = scz * 16 + rng.randint(0, 15);
                let y = rng.randint(y_lo, y_hi);
                let mut yaw = rng.random() * 6.283;
                let mut pitch = rng.uniform(-0.25, 0.25);
                let y_scale = rng.uniform(0.1, 0.9);
                let horiz_mult = rng.uniform(0.7, 1.4);
                let vert_mult = rng.uniform(0.8, 1.3);
                let floor_level = rng.uniform(-1.0, -0.4);
                let length = if kind == "canyon" { rng.randint(50, 100) }
                             else { rng.randint(40, 90) };
                let (mut fx, mut fy, mut fz) =
                    (x as f64, y as f64, z as f64);
                for step in 0..length {
                    let profile = (3.14159 * (step + 1) as f64
                                   / (length + 1) as f64).sin();
                    let (rx, ry, rz, floor);
                    if kind == "canyon" {
                        rx = (2.2 + 2.0 * profile) * horiz_mult;
                        ry = rng.uniform(9.0, 15.0);
                        rz = rx;
                        floor = fy - ry;
                    } else {
                        rx = (1.1 + 1.5 * profile) * horiz_mult;
                        ry = (rx * (0.35 + y_scale) * vert_mult).max(0.7);
                        rz = rx;
                        floor = fy + floor_level * ry;
                    }
                    steps.push((py_round(fx), py_round(fy), py_round(fz),
                                rx, ry, rz, floor));
                    yaw += rng.uniform(-0.22, 0.22);
                    pitch += rng.uniform(-0.08, 0.08);
                    pitch = clamp(pitch, -0.45, 0.45);
                    fx += yaw.cos() * 1.6;
                    fz += yaw.sin() * 1.6;
                    fy += pitch * 1.6;
                    fy = clamp(fy, -58.0, 200.0);
                }
            }
        }
        steps
    }
}

impl Gen {
    fn solid_at(&mut self, heights: &mut FastMap<(i32, i32), i32>,
                x: i32, y: i32, z: i32) -> bool {
        if y <= -60 { return false; }
        let mut h = heights.get(&(x, z)).copied().unwrap_or(i32::MIN);
        if h == i32::MIN {
            h = self.height_at(x, z);
            heights.insert((x, z), h);
        }
        if y >= h - 2 { return false; }
        // Density terrain: a block below the surface height can
        // still be cave air (cheese/spaghetti/noodle). Ores, pockets
        // and carvers must only touch real solid, or they float in
        // density caves. When caves are toggled off the fill is a
        // heightfield, so solidity is the height test alone.
        if !self.options.caves { return true; }
        let grid = self.chunk_density(x.div_euclid(16),
                                      z.div_euclid(16));
        grid.is_solid(x.rem_euclid(16), y, z.rem_euclid(16))
    }

    /// Is the terrain block at (x,y,z) deepslate (below y=0, or the
    /// y=0..7 vertical gradient the chunk fill uses)?
    fn deepslate_at(&self, x: i32, y: i32, z: i32) -> bool {
        if y < 0 { return true; }
        if y >= 8 { return false; }
        ((((x as u32).wrapping_mul(374761393)
            ^ (y as u32).wrapping_mul(2246822519)
            ^ (z as u32).wrapping_mul(668265263)) >> 9) & 255)
            < ((8 - y) * 32) as u32
    }

    /// Vanilla ore/blob target test (`base_stone_overworld`):
    /// real density solid, below the surface top+filler layers,
    /// not badlands terracotta bands. The old code accepted any
    /// solid cell, so blobs/ores ate dirt filler and surface soil.
    fn base_stone_at(&mut self, heights: &mut FastMap<(i32, i32), i32>,
                     x: i32, y: i32, z: i32) -> bool {
        if !self.solid_at(heights, x, y, z) { return false; }
        let col = self.column_at(x, z);
        let depth = self.surface_profile(x, z, col).2;
        if y > col.height - depth - 1 { return false; }
        if BADLAND_BIOMES.contains(&col.biome) && y > 40 {
            return false;
        }
        true
    }

    /// True air next to a cell (carver air, above-surface air, or
    /// density-cave air) — vanilla's per-vein air-exposure test.
    fn air_adjacent(&mut self, carved: &FastSet<(i32, i32, i32)>,
                    x: i32, y: i32, z: i32) -> bool {
        for (dx, dy, dz) in [(1,0,0),(-1,0,0),(0,1,0),(0,-1,0),
                             (0,0,1),(0,0,-1)] {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if carved.contains(&(nx, ny, nz)) { return true; }
            if ny > self.height_at(nx, nz) { return true; }
            if self.options.caves && ny > -60 {
                let grid = self.chunk_density(nx.div_euclid(16),
                                              nz.div_euclid(16));
                if !grid.is_solid(nx.rem_euclid(16), ny,
                                  nz.rem_euclid(16)) {
                    return true;
                }
            }
        }
        false
    }

    /// One stone blob (granite/diorite/andesite/tuff/dirt/gravel).
    /// Vanilla shape is spheres along a random segment (`size`
    /// parameter); an ellipsoid of matched mean volume is the
    /// interim shape, with vanilla attempts/y-ranges/targets
    /// (BDS-measured: the old uniform 4-attempt small ellipsoids
    /// gave ~300/chunk of each blob vs BDS 843-1226).
    /// `target`: 0 = stone only, 1 = deepslate only, 2 = either.
    #[allow(clippy::too_many_arguments)]
    fn place_blob(&mut self, blocks: &mut Overlay, bounds: Bounds,
                  heights: &mut FastMap<(i32, i32), i32>,
                  carved: &FastSet<(i32, i32, i32)>,
                  blob_cells: &mut FastMap<(i32, i32, i32), &'static str>,
                  name: &'static str, x: i32, y: i32, z: i32,
                  rx: f64, ry: f64, rz: f64, target: u8) {
        if y as f64 - ry > self.height_at(x, z) as f64 { return; }
        for &(ox, oy, oz) in self.ellipsoid(rx, ry, rz).iter() {
            let (bx, by, bz) = (x + ox, y + oy, z + oz);
            if carved.contains(&(bx, by, bz))
                || blocks.contains_key(&(bx, by, bz)) {
                continue;
            }
            match target {
                0 if self.deepslate_at(bx, by, bz) => continue,
                1 if !self.deepslate_at(bx, by, bz) => continue,
                _ => {}
            }
            if !self.base_stone_at(heights, bx, by, bz) { continue; }
            self.put(blocks, bounds, bx, by, bz, name);
            if bounds.0 <= bx && bx < bounds.2
                && bounds.1 <= bz && bz < bounds.3 {
                blob_cells.insert((bx, by, bz), name);
            }
        }
    }

    /// One ore vein: collect cells, roll air-exposure discard
    /// once per vein (vanilla), variant from the replaced block
    /// (deepslate/tuff -> deepslate variant), targets restricted
    /// to base stone / blob cells.
    #[allow(clippy::too_many_arguments)]
    fn place_ore_vein(&mut self, blocks: &mut Overlay, bounds: Bounds,
                      heights: &mut FastMap<(i32, i32), i32>,
                      carved: &FastSet<(i32, i32, i32)>,
                      blob_cells: &FastMap<(i32, i32, i32), &'static str>,
                      rng: &mut PyRandom, ore: &str,
                      x: i32, y: i32, z: i32, size: i32, discard: f64) {
        // Coal veins were the one deficient ore vs BDS; scale up.
        let scale = if ore == "coal_ore" { 1.15 } else { 1.0 };
        let rx = (0.48 * (size as f64).powf(0.45)
                  * rng.uniform(0.85, 1.15) * scale).max(0.55);
        let ry = (rx * rng.uniform(0.55, 0.75)).max(0.45);
        let rz = (0.48 * (size as f64).powf(0.45)
                  * rng.uniform(0.85, 1.15) * scale).max(0.55);
        let mut cells: Vec<(i32, i32, i32)> = Vec::new();
        for &(ox, oy, oz) in self.ellipsoid(rx, ry, rz).iter() {
            let (bx, by, bz) = (x + ox, y + oy, z + oz);
            if carved.contains(&(bx, by, bz)) { continue; }
            if blocks.contains_key(&(bx, by, bz))
                && !blob_cells.contains_key(&(bx, by, bz)) {
                continue;
            }
            if !blob_cells.contains_key(&(bx, by, bz))
                && !self.base_stone_at(heights, bx, by, bz) {
                continue;
            }
            cells.push((bx, by, bz));
        }
        if cells.is_empty() { return; }
        if discard != 0.0 && rng.random() < discard
            && cells.iter().any(|&(bx, by, bz)|
                self.air_adjacent(carved, bx, by, bz)) {
            return;
        }
        for (bx, by, bz) in cells {
            let deep = blob_cells.get(&(bx, by, bz))
                    == Some(&"minecraft:tuff")
                || self.deepslate_at(bx, by, bz);
            self.put(blocks, bounds, bx, by, bz, ore_name(ore, deep));
        }
    }

    /// Python `_underground_features`: carvers, density caves, aquifers,
    /// ore batches, pockets, geodes, dungeons. Sparse overlay with
    /// one-chunk margin bounds.
    fn underground_features(&mut self, cx: i32, cz: i32)
        -> Arc<OverlayVec>
    {
        let key = overlay_key(self.seed, self.options, cx, cz);
        if let Some(v) = underground_overlay_cache().get(&key) {
            return v.clone();
        }
        let v = Arc::new(
            self.underground_features_uncached(cx, cz)
                .into_iter().collect::<OverlayVec>());
        cache_overlay(underground_overlay_cache(), key, &v);
        v
    }

    fn underground_features_uncached(&mut self, cx: i32, cz: i32)
        -> Overlay
    {
        let mut rng = PyRandom::new(seed_mix(self.seed, &[
            SeedPart::Str("underground"), SeedPart::Int(cx as i64),
            SeedPart::Int(cz as i64)]));
        let mut blocks: Overlay = Overlay::default();
        let bounds: Bounds = (cx * 16 - 16, cz * 16 - 16,
                              cx * 16 + 32, cz * 16 + 32);
        let cols = self.chunk_columns(cx, cz);
        let center_biome = cols[8 * 16 + 8].biome;
        let center_height = cols[8 * 16 + 8].height;
        let mut carved: FastSet<(i32, i32, i32)> = FastSet::default();
        let mut heights: FastMap<(i32, i32), i32> = FastMap::default();

        macro_rules! carve {
            ($x:expr, $y:expr, $z:expr) => {{
                let (x, y, z) = ($x, $y, $z);
                if bounds.0 <= x && x < bounds.2
                    && bounds.1 <= z && z < bounds.3
                    && self.solid_at(&mut heights, x, y, z) {
                    carved.insert((x, y, z));
                    let fluid: &'static str = if y < -54 {
                        "minecraft:lava"
                    } else if y < SEA_LEVEL && center_height < SEA_LEVEL {
                        "minecraft:water"
                    } else if y < 40
                        && self.hash3(x.div_euclid(16), y.div_euclid(24),
                                      z.div_euclid(16), 239) > 0.72
                        && (y as f64) < 20.0 + self.hash3(
                            x.div_euclid(16), 0, z.div_euclid(16), 241) * 22.0 {
                        "minecraft:water"
                    } else if y < -42
                        && self.hash3(x.div_euclid(32), y.div_euclid(24),
                                      z.div_euclid(32), 243) > 0.82 {
                        "minecraft:lava"
                    } else {
                        "minecraft:air"
                    };
                    self.put(&mut blocks, bounds, x, y, z, fluid);
                }
            }};
        }

        let cave_biome = self.cave_biome_at(cx * 16 + 8, -10, cz * 16 + 8);
        if self.options.caves {
        for dcx in -3..=3 {
            for dcz in -3..=3 {
                for &(tx, ty, tz, rx, ry, rz, floor)
                    in self.carver_tunnels(cx + dcx, cz + dcz).iter() {
                    if tx as f64 + rx < bounds.0 as f64
                        || tx as f64 - rx >= bounds.2 as f64
                        || tz as f64 + rz < bounds.1 as f64
                        || tz as f64 - rz >= bounds.3 as f64 {
                        continue;
                    }
                    for &(ox, oy, oz) in self.ellipsoid(rx, ry, rz).iter() {
                        if (ty + oy) as f64 >= floor {
                            carve!(tx + ox, ty + oy, tz + oz);
                        }
                    }
                }
            }
        }
        // Density caves (cheese/spaghetti/noodle/entrances) are
        // carved by the chunk fill from final_density; the old
        // random-walk worms + cheese ellipsoid that approximated
        // them are gone. Carvers above remain (vanilla has both).
        // Cave-biome decoration over BOTH cave systems: carver
        // tunnels and density caves (cheese/spaghetti/noodle).
        // Previously only carver cells were decorated, with one
        // biome sampled at the chunk centre, so most lush/
        // dripstone/deep-dark density caves were bare stone.
        // Biome is now per quart cell at the position's depth.
        {
            let mut any_cave_biome = cave_biome.is_some();
            if !any_cave_biome {
                'probe: for dx in [-8, 8, 24] {
                    for dz in [-8, 8, 24] {
                        for y in [-50, -20, 10, 40] {
                            if self.cave_biome_at(cx * 16 + dx, y,
                                                  cz * 16 + dz)
                                .is_some() {
                                any_cave_biome = true;
                                break 'probe;
                            }
                        }
                    }
                }
            }
            if any_cave_biome {
                let air_rt = self.runtime("minecraft:air");
                let mut positions: Vec<(i32, i32, i32)> = carved
                    .iter().copied()
                    .filter(|p| blocks.get(p) == Some(&air_rt))
                    .collect();
                // Density-cave air in this chunk (neighbours'
                // underground overlays cover their own chunks).
                let grid = self.chunk_density(cx, cz);
                for lx in 0..16i32 {
                    for lz in 0..16i32 {
                        let col = cols[(lx * 16 + lz) as usize];
                        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                        for y in -58..col.height - 1 {
                            if grid.is_solid(lx, y, lz)
                                || carved.contains(&(x, y, z))
                                || blocks.contains_key(&(x, y, z)) {
                                continue;
                            }
                            let floor = y > -58
                                && grid.is_solid(lx, y - 1, lz);
                            let ceil = grid.is_solid(lx, y + 1, lz);
                            if floor || ceil {
                                positions.push((x, y, z));
                            }
                        }
                    }
                }
                positions.sort_unstable();
                positions.dedup();
                let mut biome_cache: FastMap<(i32, i32, i32),
                                             Option<i32>> =
                    FastMap::default();
                for (x, y, z) in positions {
                    if blocks.get(&(x, y, z))
                        .map(|rt| *rt != air_rt).unwrap_or(false) {
                        continue;
                    }
                    let key = (crate::biome_params::quart_origin(x),
                               crate::biome_params::quart_origin(y),
                               crate::biome_params::quart_origin(z));
                    let cave_biome = match biome_cache.get(&key) {
                        Some(b) => *b,
                        None => {
                            let b = self.cave_biome_at(x, y, z);
                            biome_cache.insert(key, b);
                            b
                        }
                    };
                    let Some(cave_biome) = cave_biome else { continue };
                    let floor = !carved.contains(&(x, y - 1, z))
                        && self.solid_at(&mut heights, x, y - 1, z);
                    let ceil = !carved.contains(&(x, y + 1, z))
                        && self.solid_at(&mut heights, x, y + 1, z);
                    if !floor && !ceil { continue; }
                    let r = rng.random();
                    if cave_biome == BIOME_LUSH_CAVES {
                        if floor && r < 0.16 {
                            self.put(&mut blocks, bounds, x, y - 1, z,
                                     "minecraft:moss_block");
                            if r < 0.03 {
                                self.put(&mut blocks, bounds, x, y, z,
                                         "minecraft:small_dripleaf_block");
                            } else if r < 0.05 {
                                self.put(&mut blocks, bounds, x, y, z,
                                         "minecraft:azalea");
                            }
                        } else if ceil && r < 0.05 {
                            self.put(&mut blocks, bounds, x, y, z,
                                "minecraft:cave_vines_head_with_berries");
                        } else if ceil && r < 0.065 {
                            self.put(&mut blocks, bounds, x, y, z,
                                     "minecraft:spore_blossom");
                        }
                    } else if cave_biome == BIOME_DRIPSTONE_CAVES {
                        if floor && r < 0.10 {
                            self.put(&mut blocks, bounds, x, y, z,
                                     "minecraft:pointed_dripstone");
                        } else if ceil && r < 0.10 {
                            self.put(&mut blocks, bounds, x, y, z,
                                     "minecraft:pointed_dripstone");
                        } else if floor && r < 0.16 {
                            self.put(&mut blocks, bounds, x, y - 1, z,
                                     "minecraft:dripstone_block");
                        }
                    } else if cave_biome == BIOME_DEEP_DARK && y < -20 {
                        if floor && r < 0.14 {
                            self.put(&mut blocks, bounds, x, y - 1, z,
                                     "minecraft:sculk");
                            if r < 0.012 {
                                self.put(&mut blocks, bounds, x, y, z,
                                         "minecraft:sculk_sensor");
                            } else if r < 0.018 {
                                self.put(&mut blocks, bounds, x, y, z,
                                         "minecraft:sculk_catalyst");
                            }
                        }
                    }
                }
            }
        }
        } // caves
        // Stone blobs BEFORE ores (vanilla feature order; blobs
        // used to run after ores and erase them, with identical
        // small parameters for all six types). Attempts/y-ranges/
        // targets are the vanilla placed-feature table; ellipsoid
        // radii match the BDS-measured mean volume per attempt
        // (size-64 blobs ~495, size-33 ~128) until the vanilla
        // sphere-segment blob shape lands.
        let mut blob_cells: FastMap<(i32, i32, i32), &'static str> =
            FastMap::default();
        if self.options.ores {
            // (name, attempts, y_lo, y_hi, rx range, ry range, target)
            // target: 0 stone, 1 deepslate, 2 either.
            const BLOBS: &[(&str, i32, i32, i32, (f64, f64),
                            (f64, f64), u8)] = &[
                ("minecraft:granite", 2, 0, 60, (3.6, 7.2), (2.7, 5.4), 0),
                ("minecraft:diorite", 2, 0, 60, (3.6, 7.2), (2.7, 5.4), 0),
                ("minecraft:andesite", 2, 0, 60, (3.6, 7.2), (2.7, 5.4), 0),
                ("minecraft:tuff", 2, -64, 0, (3.6, 7.2), (2.7, 5.4), 1),
                ("minecraft:dirt", 7, 0, 160, (2.6, 4.2), (1.9, 3.4), 0),
                ("minecraft:gravel", 14, -64, 320, (2.6, 4.2), (1.9, 3.4), 2),
            ];
            for &(name, attempts, y_lo, y_hi, (rx_lo, rx_hi),
                  (ry_lo, ry_hi), target) in BLOBS {
                for _ in 0..attempts {
                    let x = cx * 16 + rng.randint(0, 15);
                    let z = cz * 16 + rng.randint(0, 15);
                    let y = rng.randint(y_lo, y_hi);
                    let rx = rng.uniform(rx_lo, rx_hi);
                    let ry = rng.uniform(ry_lo, ry_hi);
                    let rz = rng.uniform(rx_lo, rx_hi);
                    self.place_blob(&mut blocks, bounds, &mut heights,
                                    &carved, &mut blob_cells,
                                    name, x, y, z, rx, ry, rz, target);
                }
                // Granite/diorite/andesite upper batch: 1/6 chance
                // of one try at y 64..128 (vanilla ore_*_upper).
                if target == 0 && y_hi == 60 && rng.random() < 1.0 / 6.0 {
                    let x = cx * 16 + rng.randint(0, 15);
                    let z = cz * 16 + rng.randint(0, 15);
                    let y = rng.randint(64, 128);
                    let rx = rng.uniform(rx_lo, rx_hi);
                    let ry = rng.uniform(ry_lo, ry_hi);
                    let rz = rng.uniform(rx_lo, rx_hi);
                    self.place_blob(&mut blocks, bounds, &mut heights,
                                    &carved, &mut blob_cells,
                                    name, x, y, z, rx, ry, rz, target);
                }
            }
        }
        // ore batches
        if self.options.ores {
        for &(ore, attempts, size0, y_lo, y_hi, peak, discard, gate)
            in ORE_BATCHES {
            if gate == Some("badlands")
                && !BADLAND_BIOMES.contains(&center_biome) {
                continue;
            }
            if gate == Some("mountains") && !matches!(center_biome,
                BIOME_MOUNTAINS | BIOME_JAGGED_PEAKS | BIOME_FROZEN_PEAKS
                | BIOME_STONY_PEAKS | BIOME_SNOWY_SLOPES | BIOME_GROVE
                | BIOME_WINDSWEPT_HILLS | BIOME_WINDSWEPT_FOREST
                | BIOME_MEADOW | BIOME_CHERRY_GROVE) {
                continue;
            }
            if gate == Some("gold_lower_half") && rng.random() >= 0.5 {
                continue;
            }
            let mut size = size0;
            if ore == "copper_ore" && cave_biome == Some(BIOME_DRIPSTONE_CAVES) {
                size = 20;
            }
            for _ in 0..attempts {
                let x = cx * 16 + rng.randint(0, 15);
                let z = cz * 16 + rng.randint(0, 15);
                let y = triangle(&mut rng, y_lo, y_hi, peak);
                if y > self.height_at(x, z) - 2 || y < -63 { continue; }
                self.place_ore_vein(&mut blocks, bounds, &mut heights,
                                    &carved, &blob_cells, &mut rng,
                                    ore, x, y, z, size, discard);
            }
        }
        // Large diamond vein: rarity 1/9 chunks, size 12,
        // air-exposure discard 0.7 (was a no-discard random walk,
        // a driver of the 2x diamond excess vs BDS).
        if rng.random() < 1.0 / 9.0 {
            let x = cx * 16 + rng.randint(0, 15);
            let z = cz * 16 + rng.randint(0, 15);
            let y = triangle(&mut rng, -144, 16, Some(-64));
            if y <= self.height_at(x, z) - 2 && y >= -63 {
                self.place_ore_vein(&mut blocks, bounds, &mut heights,
                                    &carved, &blob_cells, &mut rng,
                                    "diamond_ore", x, y, z, 12, 0.7);
            }
        }
        } // ores
        // underwater disks
        if center_height < SEA_LEVEL {
            for disk in ["minecraft:clay", "minecraft:sand",
                         "minecraft:gravel"] {
                if rng.random() < 0.5 {
                    let x = cx * 16 + rng.randint(2, 13);
                    let z = cz * 16 + rng.randint(2, 13);
                    for ox in -3i32..=3 {
                        for oz in -3i32..=3 {
                            if ox * ox + oz * oz <= 9 {
                                let hy = self.height_at(x + ox, z + oz);
                                // Disks are lake/ocean floor: never
                                // repaint a column above the water
                                // (clay tops on land grew flowers).
                                if hy < SEA_LEVEL {
                                    self.put(&mut blocks, bounds,
                                             x + ox, hy, z + oz, disk);
                                }
                            }
                        }
                    }
                }
            }
        }
        // amethyst geode (rare)
        if self.options.ores && rng.random() < 1.0 / 24.0 {
            let x = cx * 16 + rng.randint(3, 12);
            let z = cz * 16 + rng.randint(3, 12);
            let y = rng.randint(-50, 30);
            let r = rng.randint(3, 4);
            for ox in -r..=r {
                for oy in -r..=r {
                    for oz in -r..=r {
                        let d = ((ox * ox + oy * oy + oz * oz) as f64).sqrt();
                        if d > r as f64 { continue; }
                        let name: &'static str = if d > r as f64 - 0.7 {
                            "minecraft:smooth_basalt"
                        } else if d > r as f64 - 1.6 {
                            "minecraft:calcite"
                        } else if d > r as f64 - 2.5 {
                            if rng.random() < 0.7 {
                                "minecraft:amethyst_block"
                            } else { "minecraft:budding_amethyst" }
                        } else { "minecraft:air" };
                        self.put(&mut blocks, bounds,
                                 x + ox, y + oy, z + oz, name);
                    }
                }
            }
        }
        // dungeon (rare cobble room + spawner + chest)
        if self.options.structures && rng.random() < 0.02 {
            let x = cx * 16 + rng.randint(3, 12);
            let z = cz * 16 + rng.randint(3, 12);
            let y = rng.randint(-45, 35);
            for ox in -3i32..=3 {
                for oz in -3i32..=3 {
                    for oy in -1..=3 {
                        let edge = ox.abs() == 3 || oz.abs() == 3
                            || oy == -1 || oy == 3;
                        let name: &'static str = if edge {
                            if rng.random() < 0.4 {
                                "minecraft:mossy_cobblestone"
                            } else { "minecraft:cobblestone" }
                        } else { "minecraft:air" };
                        self.put(&mut blocks, bounds,
                                 x + ox, y + oy, z + oz, name);
                    }
                }
            }
            self.put(&mut blocks, bounds, x, y, z, "minecraft:mob_spawner");
            self.put(&mut blocks, bounds, x + 2, y, z + 2,
                     "minecraft:chest");
        }
        blocks
    }
}

fn ore_name(ore: &str, deepslate: bool) -> &'static str {
    // Variant follows the replaced block (stone -> plain,
    // deepslate/tuff -> deepslate variant), not the vein centre y.
    match (ore, deepslate) {
        ("emerald_ore", true) => "minecraft:deepslate_emerald_ore",
        ("emerald_ore", false) => "minecraft:emerald_ore",
        ("infested_stone", true) => "minecraft:infested_deepslate",
        ("infested_stone", false) => "minecraft:infested_stone",
        ("coal_ore", true) => "minecraft:deepslate_coal_ore",
        ("coal_ore", false) => "minecraft:coal_ore",
        ("copper_ore", true) => "minecraft:deepslate_copper_ore",
        ("copper_ore", false) => "minecraft:copper_ore",
        ("iron_ore", true) => "minecraft:deepslate_iron_ore",
        ("iron_ore", false) => "minecraft:iron_ore",
        ("gold_ore", true) => "minecraft:deepslate_gold_ore",
        ("gold_ore", false) => "minecraft:gold_ore",
        ("redstone_ore", true) => "minecraft:deepslate_redstone_ore",
        ("redstone_ore", false) => "minecraft:redstone_ore",
        ("lapis_ore", true) => "minecraft:deepslate_lapis_ore",
        ("lapis_ore", false) => "minecraft:lapis_ore",
        ("diamond_ore", true) => "minecraft:deepslate_diamond_ore",
        ("diamond_ore", false) => "minecraft:diamond_ore",
        _ => "minecraft:stone",
    }
}

// ---------------------------------------------------------------------------
// Trees + decoration (server.py 1830-2528)
// ---------------------------------------------------------------------------
fn tree_kinds(biome: i32) -> Option<&'static [&'static str]> {
    Some(match biome {
        BIOME_FOREST => &["oak", "oak", "birch", "oak_fancy"],
        BIOME_FLOWER_FOREST => &["oak", "birch", "oak_fancy"],
        BIOME_BIRCH_FOREST => &["birch", "birch", "birch_tall"],
        BIOME_BIRCH_HILLS => &["birch", "birch_tall"],
        // Vanilla old growth birch: about half the birches are
        // super birches (birch_tall, trunk up to ~13), half normal.
        BIOME_OLD_GROWTH_BIRCH => &["birch", "birch_tall"],
        BIOME_DARK_FOREST => &["dark_oak", "dark_oak", "oak"],
        BIOME_PALE_GARDEN => &["pale_oak"],
        BIOME_TAIGA | BIOME_SNOWY_TAIGA | BIOME_TAIGA_HILLS =>
            &["spruce", "pine"],
        BIOME_SNOWY_TAIGA_HILLS => &["spruce"],
        BIOME_OLD_GROWTH_PINE => &["pine_big", "pine", "spruce"],
        BIOME_OLD_GROWTH_SPRUCE => &["spruce_big", "spruce", "pine"],
        BIOME_JUNGLE => &["jungle", "jungle", "jungle_big", "jungle_bush"],
        BIOME_SPARSE_JUNGLE => &["jungle", "oak"],
        BIOME_BAMBOO_JUNGLE => &["jungle", "jungle_bush"],
        BIOME_SAVANNA | BIOME_WINDSWEPT_SAVANNA => &["acacia", "oak"],
        BIOME_SAVANNA_PLATEAU => &["acacia"],
        BIOME_PLAINS => &["oak", "oak_fancy"],
        BIOME_SUNFLOWER_PLAINS => &["oak"],
        BIOME_SWAMP => &["oak_swamp"],
        BIOME_MANGROVE_SWAMP => &["mangrove", "mangrove_tall"],
        BIOME_CHERRY_GROVE => &["cherry"],
        BIOME_MEADOW => &["oak", "birch"],
        BIOME_GROVE => &["spruce", "pine"],
        BIOME_MOUNTAINS | BIOME_WINDSWEPT_FOREST => &["spruce", "oak"],
        BIOME_WOODED_BADLANDS => &["oak"],
        BIOME_FOREST_HILLS => &["oak", "birch"],
        BIOME_JUNGLE_HILLS => &["jungle"],
        BIOME_SNOWY_PLAINS => &["spruce"],
        _ => return None,
    })
}

/// Expected tree attempts per chunk if the whole chunk were this
/// biome — vanilla placed-feature counts (forest/birch/taiga 10,
/// jungle 50, dark forest 16, plains countExtra(0, 0.05, 1), ...).
/// Dense-biome counts are scaled down from vanilla attempts because
/// our tree builder almost always succeeds where vanilla's crown /
/// survival checks reject many attempts. Fractional so a chunk
/// straddling a biome border gets a density
/// proportional to its columns instead of the center biome's count
/// switching on/off at chunk boundaries.
fn tree_attempts(biome: i32) -> Option<f64> {
    Some(match biome {
        BIOME_FOREST | BIOME_BIRCH_FOREST | BIOME_BIRCH_HILLS
        | BIOME_OLD_GROWTH_BIRCH
        | BIOME_TAIGA | BIOME_SNOWY_TAIGA | BIOME_TAIGA_HILLS
        | BIOME_SNOWY_TAIGA_HILLS | BIOME_OLD_GROWTH_PINE
        | BIOME_OLD_GROWTH_SPRUCE | BIOME_CHERRY_GROVE | BIOME_GROVE
        | BIOME_FOREST_HILLS => 10.0,
        BIOME_FLOWER_FOREST => 6.0,
        BIOME_DARK_FOREST | BIOME_PALE_GARDEN => 12.0,
        BIOME_JUNGLE | BIOME_JUNGLE_HILLS => 34.0,
        BIOME_SPARSE_JUNGLE | BIOME_SWAMP | BIOME_WINDSWEPT_SAVANNA => 2.0,
        BIOME_BAMBOO_JUNGLE => 22.0,
        BIOME_SAVANNA | BIOME_SAVANNA_PLATEAU | BIOME_MOUNTAINS => 1.0,
        BIOME_PLAINS | BIOME_SUNFLOWER_PLAINS | BIOME_MEADOW
        | BIOME_SNOWY_PLAINS => 0.05,
        BIOME_MANGROVE_SWAMP => 18.0,
        BIOME_WINDSWEPT_FOREST => 3.0,
        BIOME_WOODED_BADLANDS => 5.0,
        _ => return None,
    })
}

/// Minimum trunk-to-trunk distance by canopy density: dense jungle /
/// dark forest / mangrove crowns interlock at 2, ordinary forest
/// keeps 3, lone savanna/plains trees stand clear at 4. (Vanilla has
/// no explicit spacing — crowns and the sapling-survival check do
/// this implicitly — but with attempts this high an explicit floor
/// stops trunks merging into walls.)
fn tree_spacing(biome: i32) -> i32 {
    match biome {
        BIOME_JUNGLE | BIOME_JUNGLE_HILLS | BIOME_BAMBOO_JUNGLE
        | BIOME_DARK_FOREST | BIOME_PALE_GARDEN
        | BIOME_MANGROVE_SWAMP => 2,
        BIOME_SAVANNA | BIOME_SAVANNA_PLATEAU | BIOME_PLAINS
        | BIOME_SUNFLOWER_PLAINS | BIOME_MEADOW | BIOME_SNOWY_PLAINS
        | BIOME_WINDSWEPT_SAVANNA | BIOME_MOUNTAINS => 4,
        _ => 3,
    }
}

fn veg_attempts(biome: i32) -> i32 {
    match biome {
        BIOME_JUNGLE | BIOME_BAMBOO_JUNGLE | BIOME_JUNGLE_HILLS => 60,
        BIOME_SPARSE_JUNGLE => 40,
        BIOME_SAVANNA | BIOME_SAVANNA_PLATEAU | BIOME_PLAINS
        | BIOME_SUNFLOWER_PLAINS => 45,
        BIOME_MEADOW => 70,
        BIOME_FLOWER_FOREST => 60,
        BIOME_FOREST | BIOME_BIRCH_FOREST | BIOME_OLD_GROWTH_BIRCH
        | BIOME_TAIGA | BIOME_SWAMP => 35,
        BIOME_DARK_FOREST | BIOME_SNOWY_TAIGA | BIOME_MANGROVE_SWAMP
        | BIOME_PALE_GARDEN => 30,
        BIOME_CHERRY_GROVE => 50,
        BIOME_DESERT => 25,
        _ => 90,
    }
}

const FLOWERS: &[&str] = &["minecraft:dandelion", "minecraft:poppy",
    "minecraft:azure_bluet", "minecraft:oxeye_daisy",
    "minecraft:cornflower", "minecraft:allium", "minecraft:red_tulip",
    "minecraft:orange_tulip", "minecraft:white_tulip",
    "minecraft:pink_tulip", "minecraft:lily_of_the_valley"];

struct TreeConfig {
    log_base: &'static str, leaf_base: &'static str,
    trunk: &'static str, base_h: i32, rand_a: i32, rand_b: i32,
    foliage: &'static str, fol_radius: i32, fol_height: i32,
    decorators: &'static [&'static str],
}

fn tree_config(kind: &str) -> TreeConfig {
    // (log, leaves, trunk_placer, base, rand_a, rand_b, foliage_placer,
    //  foliage_radius, foliage_height, decorators) — foliage_offset is
    // unused by Python's _tree.
    let (log_base, leaf_base, trunk, base_h, rand_a, rand_b, foliage,
         fol_radius, fol_height, decorators): (_, _, _, _, _, _, _, _, _,
         &[&str]) = match kind {
        "oak_fancy" => ("oak", "oak", "fancy", 3, 11, 0, "fancy", 2, 4, &[]),
        "oak_swamp" => ("oak", "oak", "straight", 5, 3, 0, "blob", 3, 3,
                        &["leave_vine:0.25"]),
        "birch" => ("birch", "birch", "straight", 5, 2, 0, "blob", 2, 3,
                    &["beehive:0.002"]),
        "birch_tall" => ("birch", "birch", "straight", 5, 2, 6, "blob",
                         2, 3, &[]),
        "spruce" => ("spruce", "spruce", "straight", 5, 2, 1, "spruce",
                     2, 0, &[]),
        "pine" => ("spruce", "spruce", "straight", 6, 4, 0, "pine", 1, 3,
                   &[]),
        "spruce_big" => ("spruce", "spruce", "giant", 13, 2, 14,
                         "mega_pine", 0, 7, &["alter_ground"]),
        "pine_big" => ("spruce", "spruce", "giant", 13, 2, 14, "mega_pine",
                       0, 4, &["alter_ground"]),
        "jungle" => ("jungle", "jungle", "straight", 4, 8, 0, "blob", 2, 3,
                     &["cocoa:0.2", "trunk_vine", "leave_vine:0.25"]),
        "jungle_big" => ("jungle", "jungle", "mega_jungle", 10, 2, 19,
                         "jungle", 2, 2, &["trunk_vine", "leave_vine:0.25"]),
        "jungle_bush" => ("jungle", "oak", "straight", 1, 0, 0, "bush",
                          2, 2, &[]),
        "acacia" => ("acacia", "acacia", "forking", 5, 2, 2, "acacia",
                     2, 0, &[]),
        "dark_oak" => ("dark_oak", "dark_oak", "dark_oak", 6, 2, 1,
                       "dark_oak", 0, 0, &[]),
        "pale_oak" => ("pale_oak", "pale_oak", "dark_oak", 6, 2, 1,
                       "dark_oak", 0, 0, &["pale_moss"]),
        "cherry" => ("cherry", "cherry", "cherry", 7, 1, 0, "cherry", 4, 5,
                     &["beehive:0.05", "petals"]),
        "mangrove" => ("mangrove", "mangrove", "upwards_branching", 2, 1, 4,
                       "random_spread", 3, 2,
                       &["leave_vine:0.125", "propagule:0.14",
                         "beehive:0.01", "mangrove_roots"]),
        "mangrove_tall" => ("mangrove", "mangrove", "upwards_branching",
                            4, 1, 9, "random_spread", 3, 2,
                            &["leave_vine:0.125", "propagule:0.14",
                              "beehive:0.01", "mangrove_roots"]),
        "azalea" => ("oak", "azalea", "bending", 4, 2, 0, "random_spread",
                     3, 2, &[]),
        _ => ("oak", "oak", "straight", 4, 2, 0, "blob", 2, 3,
              &["beehive:0.002"]), // "oak" and fallback
    };
    TreeConfig { log_base, leaf_base, trunk, base_h, rand_a, rand_b,
                 foliage, fol_radius, fol_height, decorators }
}

fn log_name(base: &str) -> &'static str {
    match base {
        "birch" => "minecraft:birch_log",
        "spruce" => "minecraft:spruce_log",
        "jungle" => "minecraft:jungle_log",
        "acacia" => "minecraft:acacia_log",
        "dark_oak" => "minecraft:dark_oak_log",
        "pale_oak" => "minecraft:pale_oak_log",
        "cherry" => "minecraft:cherry_log",
        "mangrove" => "minecraft:mangrove_log",
        _ => "minecraft:oak_log",
    }
}
fn leaves_name(base: &str) -> &'static str {
    match base {
        "birch" => "minecraft:birch_leaves",
        "spruce" => "minecraft:spruce_leaves",
        "jungle" => "minecraft:jungle_leaves",
        "acacia" => "minecraft:acacia_leaves",
        "dark_oak" => "minecraft:dark_oak_leaves",
        "pale_oak" => "minecraft:pale_oak_leaves",
        "cherry" => "minecraft:cherry_leaves",
        "mangrove" => "minecraft:mangrove_leaves",
        _ => "minecraft:oak_leaves",
    }
}

impl Gen {
    fn canopy(&mut self, overlay: &mut Overlay, bounds: Bounds,
              x: i32, y: i32, z: i32, leaves: &'static str,
              layers: &[(i32, i32)], rng: &mut PyRandom) {
        for &(dy, r) in layers {
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx == 0 && dz == 0 && dy < layers[layers.len() - 1].0 {
                        continue;
                    }
                    if dx.abs() == r && dz.abs() == r && rng.random() < 0.65 {
                        continue;
                    }
                    if !overlay.contains_key(&(x + dx, y + dy, z + dz)) {
                        self.put(overlay, bounds, x + dx, y + dy, z + dz,
                                 leaves);
                    }
                }
            }
        }
    }
    fn leaf(&mut self, overlay: &mut Overlay, bounds: Bounds,
            x: i32, y: i32, z: i32, leaves: &'static str) {
        if !overlay.contains_key(&(x, y, z)) {
            self.put(overlay, bounds, x, y, z, leaves);
        }
    }
    fn foliage_layer(&mut self, overlay: &mut Overlay, bounds: Bounds,
                     x: i32, y: i32, z: i32, leaves: &'static str,
                     radius: i32, rng: &mut PyRandom, corner_chance: f64) {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs() == radius && dz.abs() == radius
                    && rng.random() < corner_chance {
                    continue;
                }
                self.leaf(overlay, bounds, x + dx, y, z + dz, leaves);
            }
        }
    }

    /// Python `_tree`. y = first log position.
    fn tree(&mut self, overlay: &mut Overlay, bounds: Bounds,
            x: i32, y: i32, z: i32, wood: &str, rng: &mut PyRandom) {
        let cfg = tree_config(wood);
        let log = log_name(cfg.log_base);
        let mut leaves = if cfg.leaf_base != "azalea" {
            leaves_name(cfg.leaf_base)
        } else if rng.random() < 0.3 {
            "minecraft:azalea_leaves_flowered"
        } else {
            "minecraft:azalea_leaves"
        };
        if !registry().blocks.contains_key(leaves) {
            leaves = "minecraft:oak_leaves";
        }
        let mut height = cfg.base_h
            + if cfg.rand_a != 0 { rng.randint(0, cfg.rand_a) } else { 0 }
            + if cfg.rand_b != 0 { rng.randint(0, cfg.rand_b) } else { 0 };
        let mut logs: Vec<(i32, i32, i32)> = Vec::new();
        let mut crowns: Vec<(i32, i32, i32)> = Vec::new();
        macro_rules! add_log {
            ($lx:expr, $ly:expr, $lz:expr) => {{
                let (lx, ly, lz) = ($lx, $ly, $lz);
                logs.push((lx, ly, lz));
                self.put(overlay, bounds, lx, ly, lz, log);
            }};
            ($lx:expr, $ly:expr, $lz:expr, $axis:expr) => {{
                let (lx, ly, lz) = ($lx, $ly, $lz);
                logs.push((lx, ly, lz));
                self.put_states(overlay, bounds, lx, ly, lz, log,
                    &[("pillar_axis".to_string(),
                       StateValue::Str($axis.to_string()))]);
            }};
        }
        match cfg.trunk {
            "giant" | "mega_jungle" => {
                for dx in [0, 1] {
                    for dz in [0, 1] {
                        for dy in 0..height { add_log!(x + dx, y + dy, z + dz); }
                    }
                }
                crowns.push((x, y + height, z));
                if cfg.trunk == "mega_jungle" {
                    for _ in 0..rng.randint(2, 4) {
                        // Face-adjacent to the 2x2 trunk (a corner
                        // offset left the branch log floating).
                        let (bx, bz) = if rng.random() < 0.5 {
                            (x + *rng.choice(&[-1, 2]),
                             z + rng.randint(0, 1))
                        } else {
                            (x + rng.randint(0, 1),
                             z + *rng.choice(&[-1, 2]))
                        };
                        let by = y + height - rng.randint(2, 6);
                        add_log!(bx, by, bz);
                        crowns.push((bx, by + 1, bz));
                    }
                }
            }
            "dark_oak" => {
                for dx in [0, 1] {
                    for dz in [0, 1] {
                        for dy in 0..height { add_log!(x + dx, y + dy, z + dz); }
                    }
                }
                for _ in 0..4 {
                    let bx = x + *rng.choice(&[-1, 2]);
                    let bz = z + rng.randint(0, 1);
                    let by = y + height - rng.randint(1, 3);
                    add_log!(bx, by, bz);
                    crowns.push((bx, by + 1, bz));
                }
                crowns.push((x, y + height, z));
            }
            "forking" => {
                let fork_at = (height - rng.randint(2, 3)).max(2);
                for dy in 0..fork_at { add_log!(x, y + dy, z); }
                for _ in 0..rng.randint(1, 2) {
                    let (mut bx, mut bz) = (x, z);
                    let (lean_x, lean_z) =
                        *rng.choice(&[(1, 0), (-1, 0), (0, 1), (0, -1)]);
                    let steps = height - fork_at + rng.randint(0, 2);
                    for step in 0..steps {
                        if step != 0 { bx += lean_x; bz += lean_z; }
                        add_log!(bx, y + fork_at + step, bz);
                    }
                    crowns.push((bx, y + fork_at + steps, bz));
                }
            }
            "fancy" => {
                let trunk_top = (height * 2 / 3).max(4);
                for dy in 0..trunk_top { add_log!(x, y + dy, z); }
                crowns.push((x, y + trunk_top, z));
                for _ in 0..rng.randint(3, 6) {
                    let angle = rng.random() * 6.283;
                    let dist = rng.randint(2, 4);
                    let bx = x + py_round(angle.cos() * dist as f64);
                    let bz = z + py_round(angle.sin() * dist as f64);
                    let by = y + trunk_top
                        + rng.randint(0, (height - trunk_top).max(1));
                    // Face-connected walk trunk -> crown: the old
                    // interpolation could step diagonally in two
                    // axes at once and leave branch logs floating.
                    let (mut px, mut py, mut pz) =
                        (x, y + trunk_top - 1, z);
                    while px != bx || pz != bz || py < by {
                        let mut moved_horiz = false;
                        if px != bx
                            && (pz == bz || rng.random() < 0.6) {
                            px += (bx - px).signum();
                            moved_horiz = true;
                        } else if pz != bz {
                            pz += (bz - pz).signum();
                            moved_horiz = true;
                        } else if py < by {
                            py += 1;
                        }
                        // Rise only alongside a horizontal step
                        // (diagonal adjacency); rising twice in a
                        // vertical step left a floating log.
                        if moved_horiz && py < by
                            && rng.random() < 0.35
                        {
                            py += 1;
                        }
                        add_log!(px, py, pz);
                    }
                    crowns.push((bx, by, bz));
                }
                height = trunk_top;
            }
            "cherry" => {
                for dy in 0..height { add_log!(x, y + dy, z); }
                crowns.push((x, y + height, z));
                for _ in 0..rng.randint(1, 3) {
                    let (dx, dz) =
                        *rng.choice(&[(1, 0), (-1, 0), (0, 1), (0, -1)]);
                    let start = height - rng.randint(3, 4);
                    let length = rng.randint(2, 4);
                    for step in 1..=length {
                        let ly = y + start + (step * rng.randint(0, 1)) / 2;
                        if dx != 0 {
                            add_log!(x + dx * step, ly, z + dz * step, "x");
                        } else {
                            add_log!(x + dx * step, ly, z + dz * step, "z");
                        }
                    }
                    crowns.push((x + dx * length,
                                 y + height + rng.randint(-1, 0),
                                 z + dz * length));
                }
            }
            "upwards_branching" => {
                let root_top = y + rng.randint(2, 4);
                if cfg.decorators.contains(&"mangrove_roots") {
                    for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1),
                                     (0, 0), (-2, 0), (2, 0), (0, -2),
                                     (0, 2)] {
                        let top = root_top - rng.randint(0, 2);
                        // Roots must reach their own column's
                        // ground (or water floor), not stop at a
                        // fixed y-3 above a dip / below a rise.
                        let ground = self.height_at(x + dx, z + dz);
                        if ground >= top {
                            continue;
                        }
                        for ry in (ground + 1)..top {
                            self.put(overlay, bounds, x + dx, ry, z + dz,
                                     "minecraft:mangrove_roots");
                        }
                        if rng.random() < 0.5 && top > ground + 1 {
                            self.put(overlay, bounds, x + dx, top, z + dz,
                                     "minecraft:moss_carpet");
                        }
                    }
                }
                let trunk_base = root_top;
                for dy in 0..height { add_log!(x, trunk_base + dy, z); }
                crowns.push((x, trunk_base + height, z));
                for _ in 0..rng.randint(2, 4) {
                    let (dx, dz) = *rng.choice(&[(1, 0), (-1, 0), (0, 1),
                                                 (0, -1), (1, 1), (-1, -1)]);
                    let (mut bx, mut bz) = (x, z);
                    let mut by = trunk_base
                        + rng.randint(1, (height - 1).max(1));
                    for _ in 0..rng.randint(1, 4) {
                        bx += dx; bz += dz; by += 1;
                        add_log!(bx, by, bz);
                    }
                    crowns.push((bx, by + 1, bz));
                }
                height = trunk_base - y + height;
            }
            "bending" => {
                let (mut cx, mut cz) = (x, z);
                for dy in 0..height {
                    if dy >= height - 2 {
                        cx += *rng.choice(&[-1, 0, 1]);
                        cz += *rng.choice(&[-1, 0, 1]);
                    }
                    add_log!(cx, y + dy, cz);
                }
                crowns.push((cx, y + height, cz));
            }
            _ => { // straight
                for dy in 0..height { add_log!(x, y + dy, z); }
                crowns.push((x, y + height, z));
            }
        }
        let _ = height;
        // foliage placers
        for (crown_index, &(cx, cy, cz)) in crowns.iter().enumerate() {
            let branch_crown = crown_index + 1 < crowns.len()
                && matches!(cfg.foliage, "dark_oak" | "cherry");
            if branch_crown {
                for dy in -1..=1 {
                    self.foliage_layer(overlay, bounds, cx, cy + dy, cz,
                                       leaves, if dy < 1 { 2 } else { 1 },
                                       rng, 0.6);
                }
            } else {
                match cfg.foliage {
                    "blob" => {
                        for dy in -2..cfg.fol_height - 1 {
                            let radius = if dy < cfg.fol_height - 3 {
                                cfg.fol_radius
                            } else { (cfg.fol_radius - 1).max(1) };
                            self.foliage_layer(overlay, bounds, cx, cy + dy,
                                               cz, leaves, radius, rng,
                                               if dy < 0 { 0.5 } else { 0.75 });
                        }
                    }
                    "bush" => {
                        for dy in 0..cfg.fol_height {
                            self.foliage_layer(overlay, bounds, cx,
                                               cy + dy - 1, cz, leaves,
                                               cfg.fol_radius - dy, rng, 0.5);
                        }
                    }
                    "fancy" => {
                        for dy in -1..=1 {
                            self.foliage_layer(overlay, bounds, cx, cy + dy,
                                               cz, leaves,
                                               if dy < 1 { cfg.fol_radius }
                                               else { 1 }, rng, 0.6);
                        }
                    }
                    "spruce" => {
                        let radius = rng.randint(2, 3);
                        let trunk_h = rng.randint(1, 2);
                        let offset = rng.randint(0, 2);
                        let top = cy + offset;
                        self.leaf(overlay, bounds, cx, top, cz, leaves);
                        let mut layer = 0;
                        let mut yy = top - 1;
                        while yy > y + trunk_h {
                            let r = if layer % 2 == 0 {
                                radius.min(1 + layer / 2)
                            } else { 1 };
                            self.foliage_layer(overlay, bounds, cx, yy, cz,
                                               leaves, r, rng, 0.4);
                            layer += 1;
                            yy -= 1;
                        }
                    }
                    "pine" => {
                        let fol_h = rng.randint(3, 4);
                        for dy in 0..fol_h {
                            self.foliage_layer(overlay, bounds, cx,
                                               cy + dy - 1, cz, leaves,
                                               if dy < fol_h - 2 { 2 }
                                               else { 1 }, rng, 0.5);
                        }
                        self.leaf(overlay, bounds, cx, cy + fol_h - 1, cz,
                                  leaves);
                    }
                    "mega_pine" => {
                        let crown_h = rng.randint(
                            (cfg.fol_height - 4).max(3), cfg.fol_height);
                        for dy in 0..crown_h {
                            let mut r = if dy < crown_h - 2 { 2 } else { 1 };
                            if dy % 2 != 0 { r = (r - 1).max(1); }
                            for dx in -r..=r + 1i32 {
                                for dz in -r..=r + 1i32 {
                                    if dx.abs() > r && dz.abs() > r {
                                        continue;
                                    }
                                    self.leaf(overlay, bounds, cx + dx,
                                              cy - crown_h + dy, cz + dz,
                                              leaves);
                                }
                            }
                        }
                        self.leaf(overlay, bounds, cx, cy, cz, leaves);
                        self.leaf(overlay, bounds, cx + 1, cy, cz + 1,
                                  leaves);
                    }
                    "jungle" => {
                        for dy in -1..cfg.fol_height {
                            self.foliage_layer(overlay, bounds, cx, cy + dy,
                                               cz, leaves,
                                               if dy < cfg.fol_height - 1 {
                                                   cfg.fol_radius
                                               } else { 1 }, rng, 0.6);
                        }
                    }
                    "acacia" => {
                        self.foliage_layer(overlay, bounds, cx, cy - 1, cz,
                                           leaves, cfg.fol_radius + 1, rng,
                                           0.35);
                        self.foliage_layer(overlay, bounds, cx, cy, cz,
                                           leaves, cfg.fol_radius, rng, 0.6);
                    }
                    "dark_oak" => {
                        for (dy, r) in [(-2i32, 3i32), (-1, 3), (0, 2)] {
                            for dx in -r..=r + 1 {
                                for dz in -r..=r + 1 {
                                    if dx.abs() == r + 1 && dz.abs() == r + 1 {
                                        continue;
                                    }
                                    if dy == 0
                                        && (dx.abs() > 2 || dz.abs() > 2)
                                        && rng.random() < 0.6 {
                                        continue;
                                    }
                                    self.leaf(overlay, bounds, cx + dx,
                                              cy + dy, cz + dz, leaves);
                                }
                            }
                        }
                    }
                    "cherry" => {
                        for dy in -2i32..=2 {
                            let r = cfg.fol_radius
                                - if dy.abs() == 2 { 1 } else { 0 };
                            for dx in -r..=r {
                                for dz in -r..=r {
                                    if dx * dx + dz * dz > r * r + 2 {
                                        continue;
                                    }
                                    if dx.abs() == r && dz.abs() == r
                                        && rng.random() < 0.25 {
                                        continue;
                                    }
                                    if dy == -2 && rng.random() < 0.25 {
                                        continue;
                                    }
                                    self.leaf(overlay, bounds, cx + dx,
                                              cy + dy, cz + dz, leaves);
                                    if dy == -2
                                        && rng.random() < 0.16666667 {
                                        self.leaf(overlay, bounds, cx + dx,
                                                  cy + dy - 1, cz + dz,
                                                  leaves);
                                        if rng.random() < 0.33333334 {
                                            self.leaf(overlay, bounds,
                                                      cx + dx, cy + dy - 2,
                                                      cz + dz, leaves);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    "random_spread" => {
                        for _ in 0..70 {
                            let dx = rng.randint(-cfg.fol_radius,
                                                 cfg.fol_radius);
                            let dz = rng.randint(-cfg.fol_radius,
                                                 cfg.fol_radius);
                            let dy = rng.randint(-1, cfg.fol_height - 1);
                            if dx * dx + dz * dz
                                <= cfg.fol_radius * cfg.fol_radius + 1 {
                                self.leaf(overlay, bounds, cx + dx, cy + dy,
                                          cz + dz, leaves);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // decorators. Phase D: every decorator validates its
        // attachment/support and never overwrites an existing
        // overlay block (trunk/leaves of this or a neighbour tree).
        let overlay_short = |overlay: &Overlay, x: i32, y: i32, z: i32|
            -> Option<&'static str> {
            overlay.get(&(x, y, z)).and_then(|rt| {
                registry().by_hash.get(rt)
                    .map(|(n, _)| short_name(leak_name(n)))
            })
        };
        for decorator in cfg.decorators {
            let (kind, prob) = match decorator.split_once(':') {
                Some((k, p)) => (k, p.parse::<f64>().unwrap_or(1.0)),
                None => (*decorator, 1.0),
            };
            match kind {
                "beehive" => {
                    if rng.random() < prob && !logs.is_empty() {
                        let start = logs.len().saturating_sub(4);
                        let (bx, by, bz) = *rng.choice(&logs[start..]);
                        if !overlay.contains_key(&(bx + 1, by, bz)) {
                            self.put(overlay, bounds, bx + 1, by, bz,
                                     "minecraft:bee_nest");
                        }
                    }
                }
                "cocoa" => {
                    if rng.random() < prob && !logs.is_empty() {
                        for _ in 0..rng.randint(1, 3) {
                            let end = (logs.len() / 2).max(1);
                            let (bx, by, bz) = *rng.choice(&logs[..end]);
                            let dx = *rng.choice(&[-1, 1]);
                            if overlay.contains_key(&(bx + dx, by, bz)) {
                                continue;
                            }
                            let age = rng.randint(0, 2);
                            self.put_states(overlay, bounds, bx + dx, by, bz,
                                "minecraft:cocoa",
                                &[("age".to_string(),
                                   StateValue::Int(age as i64))]);
                        }
                    }
                }
                "trunk_vine" => {
                    for &(lx, ly, lz) in &logs {
                        if rng.random() < 0.35 {
                            let dx = *rng.choice(&[-1, 1]);
                            if overlay.contains_key(&(lx + dx, ly, lz)) {
                                continue;
                            }
                            let bits = *rng.choice(&[1i64, 2, 4, 8]);
                            self.put_states(overlay, bounds, lx + dx, ly, lz,
                                "minecraft:vine",
                                &[("vine_direction_bits".to_string(),
                                   StateValue::Int(bits))]);
                        }
                    }
                }
                "leave_vine" => {
                    for &(cx, cy, cz) in &crowns {
                        for _ in 0..10 {
                            if rng.random() < prob {
                                let vx = cx + rng.randint(-2, 2);
                                let vz = cz + rng.randint(-2, 2);
                                // Hang from an actual leaf: scan
                                // down from the crown for leaves and
                                // place the vine directly under them
                                // (random offsets floated in air).
                                for vy in (cy - 4..=cy).rev() {
                                    let above = overlay_short(
                                        overlay, vx, vy + 1, vz);
                                    if above.map(is_leaves).unwrap_or(false)
                                        && !overlay.contains_key(
                                            &(vx, vy, vz))
                                    {
                                        let bits =
                                            *rng.choice(&[1i64, 2, 4, 8]);
                                        self.put_states(
                                            overlay, bounds, vx, vy, vz,
                                            "minecraft:vine",
                                            &[("vine_direction_bits"
                                                .to_string(),
                                               StateValue::Int(bits))]);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                "propagule" => {
                    for &(cx, cy, cz) in &crowns {
                        for _ in 0..8 {
                            if rng.random() < prob {
                                let px = cx + rng.randint(-2, 2);
                                let pz = cz + rng.randint(-2, 2);
                                // Only under real leaves.
                                for py in (cy - 4..=cy).rev() {
                                    let above = overlay_short(
                                        overlay, px, py + 1, pz);
                                    if above.map(is_leaves).unwrap_or(false)
                                        && !overlay.contains_key(
                                            &(px, py, pz))
                                    {
                                        let stage = rng.randint(0, 4);
                                        self.put_states(
                                            overlay, bounds, px, py, pz,
                                            "minecraft:mangrove_propagule",
                                            &[("hanging".to_string(),
                                               StateValue::Int(1)),
                                              ("propagule_stage".to_string(),
                                               StateValue::Int(
                                                   stage as i64))]);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                "petals" => {
                    for _ in 0..10 {
                        let px = x + rng.randint(-3, 3);
                        let pz = z + rng.randint(-3, 3);
                        // On top of that column's own ground (was
                        // y-1 of the trunk: buried or floating on
                        // any slope), on valid soil, cell free.
                        let col = self.column_at(px, pz);
                        if col.height < SEA_LEVEL
                            || overlay.contains_key(
                                &(px, col.height + 1, pz))
                        {
                            continue;
                        }
                        let top = self.surface_profile(px, pz, col).0;
                        if !matches!(top, "minecraft:grass_block"
                                     | "minecraft:dirt"
                                     | "minecraft:coarse_dirt"
                                     | "minecraft:podzol"
                                     | "minecraft:moss_block") {
                            continue;
                        }
                        let growth = rng.randint(0, 3);
                        self.put_states(overlay, bounds, px,
                            col.height + 1, pz, "minecraft:pink_petals",
                            &[("growth".to_string(),
                               StateValue::Int(growth as i64))]);
                    }
                }
                "pale_moss" => {
                    for &(lx, ly, lz) in &logs {
                        if rng.random() < 0.3 {
                            let dx = *rng.choice(&[-1, 1]);
                            if !overlay.contains_key(&(lx + dx, ly, lz)) {
                                self.put(overlay, bounds, lx + dx, ly, lz,
                                         "minecraft:pale_hanging_moss");
                            }
                        }
                    }
                    for dx in -2..=2 {
                        for dz in -2..=2 {
                            if rng.random() < 0.4 {
                                // Repaint that column's own surface
                                // block, only near trunk-base level.
                                let (px, pz) = (x + dx, z + dz);
                                let h = self.height_at(px, pz);
                                if (h - (y - 1)).abs() <= 1
                                    && h >= SEA_LEVEL
                                {
                                    self.put(overlay, bounds, px, h, pz,
                                             "minecraft:pale_moss_block");
                                }
                            }
                        }
                    }
                }
                "alter_ground" => {
                    for dx in -2..=2 {
                        for dz in -2..=2 {
                            if rng.random() < 0.6 {
                                let (px, pz) = (x + dx, z + dz);
                                let h = self.height_at(px, pz);
                                if (h - (y - 1)).abs() <= 1
                                    && h >= SEA_LEVEL
                                {
                                    self.put(overlay, bounds, px, h, pz,
                                             "minecraft:podzol");
                                }
                            }
                        }
                    }
                }
                _ => {} // mangrove_roots handled in trunk placer
            }
        }
    }
}

impl Gen {
    /// Python `_decorate_chunk`.
    fn decorate_chunk(&mut self, overlay: &mut Overlay, bounds: Bounds,
                      cx: i32, cz: i32) {
        let seed = ((self.seed as i128)
            ^ (cx as i128 * 341873128712)
            ^ (cz as i128 * 132897987541)) as u64 & 0xFFFF_FFFF_FFFF;
        let mut rng = PyRandom::new(seed);
        let cols = self.chunk_columns(cx, cz);
        let mut placed: Vec<(i32, i32)> = Vec::new();
        // Placed-feature style count + biome filter: attempts run at
        // the densest biome present in the chunk, and an attempt
        // landing in a sparser biome is accepted with probability
        // density/max — so each biome keeps its own density right up
        // to the border (forest trees no longer leak into the plains
        // half of a chunk, and vice versa). Plus vanilla's
        // weighted-count +1 at 10%.
        let max_density: f64 = cols.iter()
            .map(|c| tree_attempts(c.biome).unwrap_or(0.0))
            .fold(0.0, f64::max);
        let mut attempts = if self.options.trees {
            max_density.floor() as i32
        } else {
            0
        };
        if self.options.trees && rng.random() < max_density.fract() {
            attempts += 1;
        }
        if self.options.trees && max_density >= 2.0
            && rng.random() < 0.1 {
            attempts += 1;
        }
        for _ in 0..attempts {
            let lx = rng.randint(1, 14);
            let lz = rng.randint(1, 14);
            let col = cols[(lx * 16 + lz) as usize];
            let Some(density) = tree_attempts(col.biome) else { continue };
            if max_density > 0.0 && rng.random() > density / max_density {
                continue;
            }
            if col.height <= SEA_LEVEL && col.biome != BIOME_MANGROVE_SWAMP {
                continue;
            }
            if col.height < SEA_LEVEL - 2 { continue; }
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            let spacing = tree_spacing(col.biome);
            if placed.iter().any(|&(px, pz)| {
                let (ddx, ddz) = (x - px, z - pz);
                ddx * ddx + ddz * ddz < spacing * spacing
            }) {
                continue;
            }
            // Sapling-survival check (vanilla block_predicate_filter):
            // soil-like surface and no cliff edge, so trees stop
            // sprouting from bare stone slopes and sand.
            let slope = (col.height - self.height_at(x + 1, z)).abs()
                .max((col.height - self.height_at(x - 1, z)).abs())
                .max((col.height - self.height_at(x, z + 1)).abs())
                .max((col.height - self.height_at(x, z - 1)).abs());
            if slope > 4 { continue; }
            let top = self.surface_profile(x, z, col).0;
            if !matches!(top, "minecraft:grass_block" | "minecraft:dirt"
                         | "minecraft:podzol" | "minecraft:coarse_dirt"
                         | "minecraft:mycelium" | "minecraft:mud"
                         | "minecraft:snow" | "minecraft:moss_block") {
                continue;
            }
            let kind = *rng.choice(tree_kinds(col.biome)
                                   .unwrap_or(&["oak"]));
            // 2x2 trunks (dark/pale oak, giant spruce/jungle):
            // every trunk column needs near-level soil support,
            // else half the trunk floats over a dip.
            if matches!(kind, "dark_oak" | "pale_oak" | "spruce_big"
                        | "pine_big" | "jungle_big") {
                let mut ok = true;
                for (dx, dz) in [(1, 0), (0, 1), (1, 1)] {
                    let ncol = self.column_at(x + dx, z + dz);
                    if (ncol.height - col.height).abs() > 1
                        || ncol.height < SEA_LEVEL - 2
                    {
                        ok = false;
                        break;
                    }
                    let ntop = self.surface_profile(x + dx, z + dz,
                                                    ncol).0;
                    if !matches!(ntop, "minecraft:grass_block"
                                 | "minecraft:dirt"
                                 | "minecraft:podzol"
                                 | "minecraft:coarse_dirt"
                                 | "minecraft:mycelium"
                                 | "minecraft:mud"
                                 | "minecraft:moss_block"
                                 | "minecraft:snow") {
                        ok = false;
                        break;
                    }
                }
                if !ok { continue; }
            }
            placed.push((x, z));
            self.tree(overlay, bounds, x, col.height + 1, z, kind, &mut rng);
        }
        let center_biome = cols[8 * 16 + 8].biome;
        if self.options.trees && center_biome == BIOME_MUSHROOM {
            for _ in 0..rng.randint(1, 3) {
                let lx = rng.randint(2, 13);
                let lz = rng.randint(2, 13);
                let mcol = cols[(lx * 16 + lz) as usize];
                let height = mcol.height;
                if mcol.biome != BIOME_MUSHROOM || height <= SEA_LEVEL {
                    continue;
                }
                let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                let stem_h = rng.randint(4, 6);
                for dy in 1..=stem_h {
                    self.put(overlay, bounds, x, height + dy, z,
                             "minecraft:mushroom_stem");
                }
                let cap = *rng.choice(&["minecraft:red_mushroom_block",
                                        "minecraft:brown_mushroom_block"]);
                self.canopy(overlay, bounds, x, height + stem_h, z, cap,
                            &[(0, 2), (1, 1)], &mut rng);
            }
        }
        if !self.options.decoration {
            return;
        }
        // Same max-density + proportional-acceptance biome filter
        // as trees, so vegetation density follows each column's
        // biome instead of stepping at chunk boundaries.
        let veg_max: f64 = cols.iter()
            .map(|c| veg_attempts(c.biome) as f64)
            .fold(0.0, f64::max);
        let veg_count = veg_max.ceil() as i32;
        for _ in 0..veg_count {
            let lx = rng.randint(0, 15);
            let lz = rng.randint(0, 15);
            let col = cols[(lx * 16 + lz) as usize];
            let (height, col_biome) = (col.height, col.biome);
            if veg_max > 0.0
                && rng.random() > veg_attempts(col_biome) as f64 / veg_max {
                continue;
            }
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            let r = rng.random();
            // Random-patch clustering (vanilla grass/flower patches):
            // acceptance follows a low-frequency foliage noise, so
            // vegetation grows in meadows and clearings rather than
            // uniform salt-and-pepper. Underwater plants keep the
            // old uniform scatter.
            if height >= SEA_LEVEL && !SNOW_BIOMES.contains(&col_biome) {
                let patch = self.perlin2(x as f64 / 24.0, z as f64 / 24.0,
                                         311);
                let density = clamp(0.78 + 0.62 * patch, 0.12, 1.35);
                if rng.random() > density { continue; }
                // No grass/flowers/cactus on cliff faces.
                let slope = (height - self.height_at(x + 1, z)).abs()
                    .max((height - self.height_at(x - 1, z)).abs())
                    .max((height - self.height_at(x, z + 1)).abs())
                    .max((height - self.height_at(x, z - 1)).abs());
                if slope > 3 { continue; }
            }
            if height < SEA_LEVEL {
                if overlay.contains_key(&(x, height + 1, z)) {
                    continue;
                }
                if matches!(col_biome, BIOME_WARM_OCEAN
                            | BIOME_DEEP_WARM_OCEAN) {
                    if r < 0.10 {
                        let name = *rng.choice(&[
                            "minecraft:tube_coral_block",
                            "minecraft:brain_coral_block",
                            "minecraft:fire_coral_block",
                            "minecraft:horn_coral_block",
                            "minecraft:bubble_coral_block"]);
                        self.put(overlay, bounds, x, height + 1, z, name);
                    } else if r < 0.16 {
                        self.put(overlay, bounds, x, height + 1, z,
                                 "minecraft:sea_pickle");
                    } else if r < 0.30 {
                        self.put(overlay, bounds, x, height + 1, z,
                                 "minecraft:seagrass");
                    }
                } else if matches!(col_biome, BIOME_OCEAN | BIOME_DEEP_OCEAN
                    | BIOME_LUKEWARM_OCEAN | BIOME_DEEP_LUKEWARM_OCEAN
                    | BIOME_COLD_OCEAN | BIOME_DEEP_COLD_OCEAN) {
                    if r < 0.12 {
                        for dy in 1..rng.randint(2, 7) {
                            if height + dy < SEA_LEVEL {
                                self.put(overlay, bounds, x, height + dy, z,
                                         "minecraft:kelp");
                            }
                        }
                    } else if r < 0.24 {
                        self.put(overlay, bounds, x, height + 1, z,
                                 "minecraft:seagrass");
                    }
                } else if matches!(col_biome, BIOME_RIVER)
                    && r < 0.20 {
                    // River seagrass (vanilla), never kelp/coral.
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:seagrass");
                } else if matches!(col_biome, BIOME_SWAMP
                                   | BIOME_MANGROVE_SWAMP)
                    && height == SEA_LEVEL - 1 && r < 0.18 {
                    self.put(overlay, bounds, x, SEA_LEVEL, z,
                             "minecraft:waterlily");
                }
                continue;
            }
            // Phase D survival gate: valid soil for the plant and
            // a free cell (vegetation used to replace tree trunks
            // and grow on stone/clay/snow tops).
            let top = self.surface_profile(x, z, col).0;
            let soil_ok = matches!(top, "minecraft:grass_block"
                | "minecraft:dirt" | "minecraft:coarse_dirt"
                | "minecraft:podzol" | "minecraft:mycelium"
                | "minecraft:moss_block" | "minecraft:mud"
                | "minecraft:rooted_dirt" | "minecraft:pale_moss_block");
            let sand_ok = matches!(top, "minecraft:sand"
                                   | "minecraft:red_sand");
            if overlay.contains_key(&(x, height + 1, z))
                || overlay.contains_key(&(x, height + 2, z))
            {
                continue;
            }
            let cactus_ok = sand_ok
                && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter()
                    .all(|&(dx, dz)| {
                        self.height_at(x + dx, z + dz) <= height
                            && !overlay.contains_key(
                                &(x + dx, height + 1, z + dz))
                    });
            if matches!(col_biome, BIOME_DESERT | BIOME_DESERT_HILLS) {
                if r < 0.05 && cactus_ok {
                    for dy in 1..rng.randint(2, 4) {
                        self.put(overlay, bounds, x, height + dy, z,
                                 "minecraft:cactus");
                    }
                } else if r < 0.14 && (sand_ok || soil_ok) {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:deadbush");
                }
            } else if BADLAND_BIOMES.contains(&col_biome) {
                if r < 0.04 && (sand_ok || soil_ok
                               || top == "minecraft:hardened_clay") {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:deadbush");
                } else if r < 0.055 && cactus_ok {
                    for dy in 1..3 {
                        self.put(overlay, bounds, x, height + dy, z,
                                 "minecraft:cactus");
                    }
                }
            } else if matches!(col_biome, BIOME_JUNGLE | BIOME_SPARSE_JUNGLE
                | BIOME_BAMBOO_JUNGLE | BIOME_JUNGLE_HILLS
                | BIOME_BAMBOO_JUNGLE_HILLS) {
                if col_biome == BIOME_BAMBOO_JUNGLE && r < 0.22 && soil_ok {
                    for dy in 1..rng.randint(4, 11) {
                        self.put(overlay, bounds, x, height + dy, z,
                                 "minecraft:bamboo");
                    }
                } else if r < 0.35 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:fern");
                } else if r < 0.42 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:short_grass");
                } else if r < 0.44 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:melon_block");
                }
            } else if matches!(col_biome, BIOME_TAIGA | BIOME_SNOWY_TAIGA
                | BIOME_OLD_GROWTH_PINE | BIOME_OLD_GROWTH_SPRUCE
                | BIOME_TAIGA_HILLS | BIOME_SNOWY_TAIGA_HILLS | BIOME_GROVE) {
                if r < 0.20 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:fern");
                } else if r < 0.26 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:sweet_berry_bush");
                } else if r < 0.30 && soil_ok {
                    let name = *rng.choice(&["minecraft:brown_mushroom",
                                             "minecraft:red_mushroom"]);
                    self.put(overlay, bounds, x, height + 1, z, name);
                }
            } else if col_biome == BIOME_MEADOW {
                if r < 0.30 && soil_ok {
                    let name = *rng.choice(FLOWERS);
                    self.put(overlay, bounds, x, height + 1, z, name);
                } else if r < 0.55 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:short_grass");
                }
            } else if col_biome == BIOME_FLOWER_FOREST {
                if r < 0.28 && soil_ok {
                    let name = *rng.choice(FLOWERS);
                    self.put(overlay, bounds, x, height + 1, z, name);
                } else if r < 0.45 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:short_grass");
                }
            } else if col_biome == BIOME_SUNFLOWER_PLAINS {
                if r < 0.18 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:sunflower");
                    self.put_states(overlay, bounds, x, height + 2, z,
                        "minecraft:sunflower",
                        &[("upper_block_bit".to_string(),
                           StateValue::Int(1))]);
                } else if r < 0.45 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:short_grass");
                }
            } else if matches!(col_biome, BIOME_PLAINS | BIOME_FOREST
                | BIOME_BIRCH_FOREST | BIOME_SAVANNA | BIOME_DARK_FOREST
                | BIOME_SWAMP | BIOME_CHERRY_GROVE | BIOME_MANGROVE_SWAMP
                | BIOME_PALE_GARDEN | BIOME_FOREST_HILLS | BIOME_BIRCH_HILLS
                | BIOME_OLD_GROWTH_BIRCH
                | BIOME_SAVANNA_PLATEAU | BIOME_WINDSWEPT_SAVANNA
                | BIOME_WOODED_BADLANDS) {
                if r < 0.32 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:short_grass");
                } else if r < 0.38 && soil_ok {
                    let name = *rng.choice(FLOWERS);
                    self.put(overlay, bounds, x, height + 1, z, name);
                } else if r < 0.40 && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:tall_grass");
                    self.put_states(overlay, bounds, x, height + 2, z,
                        "minecraft:tall_grass",
                        &[("upper_block_bit".to_string(),
                           StateValue::Int(1))]);
                } else if r < 0.41 && col_biome == BIOME_PLAINS && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:pumpkin");
                } else if r < 0.43 && col_biome == BIOME_SWAMP && soil_ok {
                    self.put(overlay, bounds, x, height + 1, z,
                             "minecraft:blue_orchid");
                }
            }
        }
        // Snow layer: vanilla full cover in snow biomes (was a
        // sparse random sprinkle, and never at height == sea
        // level). Only on a solid top that is not already snow,
        // and only into a free cell (no snow inside trunks/plants).
        for lx in 0..16i32 {
            for lz in 0..16i32 {
                let col = cols[(lx * 16 + lz) as usize];
                if !SNOW_BIOMES.contains(&col.biome)
                    || col.height < SEA_LEVEL
                {
                    continue;
                }
                let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                if overlay.contains_key(&(x, col.height + 1, z)) {
                    continue;
                }
                let top = self.surface_profile(x, z, col).0;
                if matches!(top, "minecraft:snow"
                            | "minecraft:powder_snow"
                            | "minecraft:water" | "minecraft:ice") {
                    continue;
                }
                self.put(overlay, bounds, x, col.height + 1, z,
                         "minecraft:snow_layer");
            }
        }
        // Sugar cane along water edges: vanilla survival needs
        // water horizontally adjacent to the soil block, so the
        // soil sits at sea level (63) beside a water column and
        // the cane grows at 64+ (was soil at 64 with the water a
        // diagonal block below, which cannot survive).
        for lx in 0..16 {
            for lz in 0..16 {
                let col = cols[lx * 16 + lz];
                let height = col.height;
                if height != SEA_LEVEL || rng.random() >= 0.06 {
                    continue;
                }
                let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
                if overlay.contains_key(&(x, height + 1, z)) {
                    continue;
                }
                let top = self.surface_profile(x, z, col).0;
                if !matches!(top, "minecraft:grass_block"
                             | "minecraft:dirt" | "minecraft:sand"
                             | "minecraft:red_sand" | "minecraft:mud"
                             | "minecraft:clay") {
                    continue;
                }
                let water_adj = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter().any(|&(dx, dz)| {
                        self.height_at(x + dx, z + dz) < SEA_LEVEL
                    });
                if !water_adj {
                    continue;
                }
                for dy in 1..rng.randint(2, 4) {
                    self.put(overlay, bounds, x, height + dy, z,
                             "minecraft:reeds");
                }
            }
        }
        // icebergs in frozen ocean
        if matches!(center_biome, BIOME_FROZEN_OCEAN
                    | BIOME_DEEP_FROZEN_OCEAN) && rng.random() < 0.10 {
            let bx = cx * 16 + rng.randint(3, 12);
            let bz = cz * 16 + rng.randint(3, 12);
            for ox in -3i32..=3 {
                for oz in -3i32..=3 {
                    let d = ox * ox + oz * oz;
                    if d > 10 { continue; }
                    let top = SEA_LEVEL + rng.randint(1, 4) - d / 4;
                    for yy in SEA_LEVEL - 3..=top {
                        let name = if rng.random() < 0.25 {
                            "minecraft:blue_ice"
                        } else { "minecraft:packed_ice" };
                        self.put(overlay, bounds, bx + ox, yy, bz + oz, name);
                    }
                }
            }
        }
    }

    fn cached_decoration(&mut self, cx: i32, cz: i32)
        -> Arc<OverlayVec>
    {
        let key = overlay_key(self.seed, self.options, cx, cz);
        if let Some(v) = decoration_overlay_cache().get(&key) {
            return v.clone();
        }
        let mut blocks = Overlay::default();
        self.decorate_chunk(&mut blocks,
                            (cx * 16 - 4, cz * 16 - 4,
                             cx * 16 + 20, cz * 16 + 20), cx, cz);
        let v = Arc::new(blocks.into_iter().collect::<OverlayVec>());
        cache_overlay(decoration_overlay_cache(), key, &v);
        v
    }

    /// Python `_chunk_overlay`: 3x3 underground+decoration, then the
    /// structure hook (Python `_apply_structures`, not yet ported).
    pub fn chunk_overlay(&mut self, cx: i32, cz: i32,
                         structures: Option<&dyn StructureOverlay>)
        -> Overlay
    {
        let mut overlay = Overlay::default();
        let bounds: Bounds = (cx * 16, cz * 16, cx * 16 + 16, cz * 16 + 16);
        for dcx in [-1, 0, 1] {
            for dcz in [-1, 0, 1] {
                if self.options.caves || self.options.ores
                    || self.options.structures {
                for &(pos, block) in self
                    .underground_features(cx + dcx, cz + dcz).iter() {
                    if bounds.0 <= pos.0 && pos.0 < bounds.2
                        && bounds.1 <= pos.2 && pos.2 < bounds.3 {
                        overlay.insert(pos, block);
                    }
                }
                }
                if self.options.trees || self.options.decoration {
                for &(pos, block) in self
                    .cached_decoration(cx + dcx, cz + dcz).iter() {
                    if bounds.0 <= pos.0 && pos.0 < bounds.2
                        && bounds.1 <= pos.2 && pos.2 < bounds.3 {
                        overlay.insert(pos, block);
                    }
                }
                }
            }
        }
        if self.options.structures {
            if let Some(hook) = structures {
                hook.apply(&mut overlay, bounds, cx, cz, self.seed);
            }
        }
        self.validate_falling_support(&mut overlay);
        overlay
    }

    /// Phase D ground-support validation for falling blocks
    /// (sand/red sand/gravel) in the final merged overlay.
    /// Pockets/disks from one chunk could end up over a cave or
    /// aquifer carved by a neighbour chunk, and structure paths
    /// over a dip: nothing may spawn in air. Underground
    /// unsupported falling blocks become stone (keeps the cave
    /// shape); surface ones above the terrain are removed.
    /// Bottom-up so a stack resolves against its new support.
    fn validate_falling_support(&mut self, overlay: &mut Overlay) {
        let falling: Vec<(i32, i32, i32)> = overlay.iter()
            .filter(|(_, rt)| {
                registry().by_hash.get(rt).map(|(n, _)| {
                    matches!(short_name(n),
                             "sand" | "red_sand" | "gravel")
                }).unwrap_or(false)
            })
            .map(|(pos, _)| *pos)
            .collect();
        if falling.is_empty() {
            return;
        }
        let mut falling = falling;
        falling.sort_by_key(|pos| pos.1);
        let air_rt = self.runtime("minecraft:air");
        let water_rt = self.runtime("minecraft:water");
        let stone_rt = self.runtime("minecraft:stone");
        for (x, y, z) in falling {
            // Support below: overlay block if present, else the
            // terrain column (solid up to height, water above it
            // up to sea level, air above that).
            let below_unsupported = match overlay.get(&(x, y - 1, z)) {
                Some(rt) => *rt == air_rt || *rt == water_rt
                    || registry().by_hash.get(rt).map(|(n, _)| {
                        matches!(short_name(n),
                                 "flowing_water" | "flowing_lava"
                                 | "lava")
                    }).unwrap_or(false),
                None => {
                    let h = self.height_at(x, z);
                    y - 1 > h
                }
            };
            if below_unsupported {
                let h = self.height_at(x, z);
                if y > h {
                    overlay.remove(&(x, y, z));
                } else {
                    overlay.insert((x, y, z), stone_rt);
                }
            }
        }
    }
}

/// Hook for the structures stage (server.py 2529-4653, not ported yet).
/// Called exactly where Python calls `_apply_structures(overlay,
/// bounds, cx, cz)`: after underground+decoration of the 3x3
/// neighbourhood, before terrain fill / payload encoding.
pub trait StructureOverlay: Send + Sync {
    fn apply(&self, overlay: &mut Overlay, bounds: Bounds,
             cx: i32, cz: i32, seed: i64);
}

// ---------------------------------------------------------------------------
// Chunk data + generation
// ---------------------------------------------------------------------------

/// One generated overworld chunk: runtime ids for y in [-64, 319],
/// surface heights/biomes and cave biomes per column (index lx*16+lz).
#[derive(Clone, Debug, PartialEq)]
pub struct ChunkData {
    pub cx: i32,
    pub cz: i32,
    pub seed: i64,
    /// Runtime ids, index sub*4096 | lx<<8 | lz<<4 | ly,
    /// sub = (y+64)/16, ly = (y+64)%16. Same order as paletted
    /// storage. Truncated to the subchunks up to top_y (see
    /// `truncate`): a typical surface chunk stores ~10 of 24
    /// subchunks (~160 KB instead of 393 KB); reads above the
    /// stored range are air, writes grow the array.
    pub blocks: Vec<i32>,
    pub heights: [i32; 256],
    pub biomes: [i32; 256],
    /// Cave biome per column (Python `cave_biome_at(x, -40, z)`).
    pub cave_biomes: [Option<i32>; 256],
    /// Highest y considered for payload subchunk count (Python top_y:
    /// max column height / overlay y / sea level / edit y).
    pub top_y: i32,
}

impl ChunkData {
    pub fn block_at(&self, lx: i32, y: i32, lz: i32) -> i32 {
        if !(0..16).contains(&lx) || !(0..16).contains(&lz)
            || !(MIN_Y..=MAX_Y).contains(&y) {
            return crate::registry::air_hash();
        }
        let sub = ((y - MIN_Y) / 16) as usize;
        let ly = ((y - MIN_Y) % 16) as usize;
        self.blocks
            .get(sub * 4096 | (lx as usize) << 8 | (lz as usize) << 4 | ly)
            .copied()
            .unwrap_or_else(crate::registry::air_hash)
    }
    pub fn set_block(&mut self, lx: i32, y: i32, lz: i32, runtime: i32) {
        if !(0..16).contains(&lx) || !(0..16).contains(&lz)
            || !(MIN_Y..=MAX_Y).contains(&y) {
            return;
        }
        let sub = ((y - MIN_Y) / 16) as usize;
        let ly = ((y - MIN_Y) % 16) as usize;
        let need = (sub + 1) * 4096;
        if self.blocks.len() < need {
            self.blocks.resize(need, crate::registry::air_hash());
        }
        self.blocks[sub * 4096 | (lx as usize) << 8 | (lz as usize) << 4 | ly]
            = runtime;
        if y > self.top_y { self.top_y = y; }
    }
    /// Drop all-air subchunks above top_y and release the memory.
    pub fn truncate(&mut self) {
        let subs = (((self.top_y - MIN_Y) / 16 + 1).max(1) as usize)
            .min(SUBCHUNKS);
        self.blocks.truncate(subs * 4096);
        self.blocks.shrink_to_fit();
    }
    /// Apply player edits (world coords -> runtime id) over generation.
    pub fn apply_edits(&mut self, edits: &HashMap<(i32, i32, i32), i32>) {
        for (&(x, y, z), &runtime) in edits {
            if x.div_euclid(16) == self.cx && z.div_euclid(16) == self.cz {
                self.set_block(x.rem_euclid(16), y, z.rem_euclid(16),
                               runtime);
            }
        }
    }
    pub fn surface_block(&self, lx: i32, lz: i32) -> i32 {
        let h = self.heights[(lx * 16 + lz) as usize];
        self.block_at(lx, h, lz)
    }
}

impl Gen {
    /// Fill a chunk: terrain (subchunk fast-path rules) + overlay.
    pub fn generate(&mut self, cx: i32, cz: i32,
                    structures: Option<&dyn StructureOverlay>) -> ChunkData {
        if self.options.is_flat_or_void() {
            return self.generate_flat_or_void(cx, cz);
        }
        let cols = self.chunk_columns(cx, cz);
        let overlay = self.chunk_overlay(cx, cz, structures);
        let density_grid = self.chunk_density(cx, cz);
        let density_heights = density_grid.surface_heights();
        let rt_lava = self.runtime("minecraft:lava");
        let rt_air = self.runtime("minecraft:air");
        let rt_water = self.runtime("minecraft:water");
        let rt_ice = self.runtime("minecraft:ice");
        let rt_stone = self.runtime("minecraft:stone");
        let rt_deep = self.runtime("minecraft:deepslate");
        let rt_bedrock = self.runtime("minecraft:bedrock");
        let rt_sandstone = self.runtime("minecraft:sandstone");
        let rt_white_terra = self.runtime("minecraft:white_terracotta");
        let band_rts: Vec<i32> = BADLAND_BANDS.iter()
            .map(|n| self.runtime(n)).collect();
        let mut blocks = vec![rt_air; SUBCHUNKS * 4096];
        let mut heights = [0i32; 256];
        let mut biomes = [0i32; 256];
        let mut cave_biomes = [None; 256];
        let mut top_y = SEA_LEVEL;
        for lx in 0..16i32 {
            for lz in 0..16i32 {
                let x = cx * 16 + lx;
                let z = cz * 16 + lz;
                let col = cols[(lx * 16 + lz) as usize];
                heights[(lx * 16 + lz) as usize] = col.height;
                biomes[(lx * 16 + lz) as usize] = col.biome;
                cave_biomes[(lx * 16 + lz) as usize] =
                    self.cave_biome_at(x, -40, z);
                top_y = top_y.max(col.height);
                let (top_name, filler_name, depth) =
                    self.surface_profile(x, z, col);
                let top_rt = if BADLAND_BIOMES.contains(&col.biome)
                    && col.height <= SEA_LEVEL + 1 {
                    rt_white_terra
                } else { self.runtime(top_name) };
                let filler_rt = self.runtime(filler_name);
                let badlands = BADLAND_BIOMES.contains(&col.biome);
                let sandy = matches!(col.biome, BIOME_DESERT
                    | BIOME_DESERT_HILLS | BIOME_BEACH | BIOME_SNOWY_BEACH);
                let frozen = matches!(col.biome, BIOME_FROZEN_OCEAN
                    | BIOME_DEEP_FROZEN_OCEAN | BIOME_FROZEN_RIVER);
                // Per-column noise, hoisted out of the y loop.
                let ice_top = frozen && self.perlin2(
                    x as f64 / 38.0, z as f64 / 38.0, 227) > -0.55;
                let band_offset = if badlands {
                    (self.perlin2(x as f64 / 90.0,
                                  z as f64 / 90.0, 229) * 3.0) as i32
                } else { 0 };
                // Above max(height, sea level) everything is air,
                // which `blocks` is already filled with — skip the
                // ~65% of the column that used to be written as air.
                let y_top = col.height.max(SEA_LEVEL - 1).min(MAX_Y);
                // Density carving applies only where the grid's own
                // surface is this column height (not clamped /
                // fallback columns, whose grid may be all air).
                let carve_density = self.options.caves
                    && density_heights[(lx * 16 + lz) as usize]
                        == Some(col.height);
                for y in MIN_Y..=y_top {
                    let runtime = if carve_density && y < col.height
                        && y > -59
                        && !density_grid.is_solid(lx, y, lz) {
                        // Density cave air; fluid approximation of
                        // aquifers: lava in the deep, water under
                        // oceans / below sea level in wet columns.
                        if y < -54 {
                            rt_lava
                        } else if y < SEA_LEVEL
                            && col.height < SEA_LEVEL {
                            rt_water
                        } else {
                            rt_air
                        }
                    } else if y > col.height {
                        if y == SEA_LEVEL - 1 && ice_top {
                            rt_ice
                        } else { rt_water }
                    } else if self.bedrock_at(x, y, z) {
                        rt_bedrock
                    } else if y == col.height {
                        top_rt
                    } else if y > col.height - depth - 1 {
                        if badlands && y < col.height - 1 {
                            band_rts[(y.div_euclid(3) + band_offset)
                                .rem_euclid(8) as usize]
                        } else if sandy && y == col.height - depth {
                            rt_sandstone
                        } else { filler_rt }
                    } else if badlands && y > 40 {
                        band_rts[y.div_euclid(3).rem_euclid(8) as usize]
                    } else if y < 0 {
                        rt_deep
                    } else if y < 8 && ((((x as u32).wrapping_mul(374761393)
                        ^ (y as u32).wrapping_mul(2246822519)
                        ^ (z as u32).wrapping_mul(668265263)) >> 9) & 255)
                        < ((8 - y) * 32) as u32 {
                        // Python subchunk fast-path gradient (differs
                        // from _terrain_block_name's hash3 version).
                        rt_deep
                    } else {
                        rt_stone
                    };
                    let sub = ((y - MIN_Y) / 16) as usize;
                    let ly = ((y - MIN_Y) % 16) as usize;
                    blocks[sub * 4096 | (lx as usize) << 8
                           | (lz as usize) << 4 | ly] = runtime;
                }
            }
        }
        for (&(x, y, z), &rt) in &overlay {
            let lx = (x - cx * 16) as usize;
            let lz = (z - cz * 16) as usize;
            let sub = ((y - MIN_Y) / 16) as usize;
            let ly = ((y - MIN_Y) % 16) as usize;
            blocks[sub * 4096 | lx << 8 | lz << 4 | ly] = rt;
            top_y = top_y.max(y);
        }
        let mut chunk = ChunkData { cx, cz, seed: self.seed, blocks,
                    heights, biomes, cave_biomes, top_y };
        self.validate_chunk_features(&mut chunk);
        // Final pass (features worker): stricter superset of the
        // validation above — floating logs/leaves, dry underwater
        // plants, unsupported hanging/adjacent features left by
        // decoration + structures are removed before encoding.
        crate::features::fix_chunk(&mut chunk);
        chunk.truncate();
        chunk
    }

    /// Phase D final survival validation on the assembled chunk
    /// (terrain + underground + decoration + structures merged).
    /// Cross-chunk features can still invalidate each other (a
    /// neighbour cave under terrain sand/gravel filler, a structure
    /// clearing a plant's soil), so generation ends with the same
    /// survival rules vanilla applies on block update:
    ///  - falling blocks over air/water/lava become their solid
    ///    form (sand->sandstone, red sand->red sandstone,
    ///    gravel->stone) at/below terrain height, or are removed
    ///    above it (structure path over a dip);
    ///  - ground plants / cactus / cane / bamboo / aquatic plants
    ///    / snow layer / attached decorators that lost their
    ///    support or environment are removed.
    /// Horizontal-neighbour checks skip chunk-border columns (the
    /// generator already validated those against global heights);
    /// support-from-below checks apply everywhere. Bottom-up so
    /// stacks resolve against their new support.
    fn validate_chunk_features(&mut self, chunk: &mut ChunkData) {
        let reg = registry();
        let air_rt = self.runtime("minecraft:air");
        let mut name_of: HashMap<i32, &'static str> = HashMap::new();
        for &rt in chunk.blocks.iter() {
            name_of.entry(rt).or_insert_with(|| {
                reg.by_hash.get(&rt)
                    .map(|(n, _)| short_name(leak_name(n)))
                    .unwrap_or("air")
            });
        }
        let solid_form: HashMap<&str, i32> = [
            ("sand", self.runtime("minecraft:sandstone")),
            ("red_sand", self.runtime("minecraft:red_sandstone")),
            ("gravel", self.runtime("minecraft:stone")),
        ].into_iter().collect();
        let get = |chunk: &ChunkData, lx: i32, y: i32, lz: i32,
                   name_of: &HashMap<i32, &'static str>| -> &'static str {
            if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
                return "air";
            }
            name_of.get(&chunk.block_at(lx, y, lz)).copied()
                .unwrap_or("air")
        };
        for y in MIN_Y + 1..=chunk.top_y {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    let s = get(chunk, lx, y, lz, &name_of);
                    if is_air(s) {
                        continue;
                    }
                    let below = get(chunk, lx, y - 1, lz, &name_of);
                    let border = lx == 0 || lx == 15 || lz == 0 || lz == 15;
                    let horiz = [get(chunk, lx + 1, y, lz, &name_of),
                                 get(chunk, lx - 1, y, lz, &name_of),
                                 get(chunk, lx, y, lz + 1, &name_of),
                                 get(chunk, lx, y, lz - 1, &name_of)];
                    let remove = if let Some(&solid_rt) =
                        solid_form.get(s)
                    {
                        if is_air(below) || is_water(below)
                            || matches!(below, "lava" | "flowing_lava")
                        {
                            let h = chunk.heights
                                [(lx * 16 + lz) as usize];
                            if y > h {
                                chunk.set_block(lx, y, lz, air_rt);
                            } else {
                                chunk.set_block(lx, y, lz, solid_rt);
                            }
                        }
                        false
                    } else if matches!(s,
                        "short_grass" | "fern" | "deadbush"
                        | "sweet_berry_bush" | "brown_mushroom"
                        | "red_mushroom" | "pink_petals" | "azalea"
                        | "flowering_azalea" | "small_dripleaf_block"
                        | "moss_carpet" | "pale_moss_carpet")
                        || FLOWER_NAMES.contains(&s)
                        || s.ends_with("_sapling")
                    {
                        let ok = if s == "deadbush" {
                            matches!(below, "sand" | "red_sand"
                                     | "terracotta" | "hardened_clay")
                                || SOIL.contains(&below)
                        } else if matches!(s, "moss_carpet"
                                           | "pale_moss_carpet") {
                            !is_air(below) && !is_water(below)
                        } else if matches!(s, "brown_mushroom"
                                           | "red_mushroom") {
                            SOIL.contains(&below)
                                || matches!(below, "stone" | "deepslate"
                                            | "netherrack" | "sculk")
                        } else {
                            SOIL.contains(&below)
                        };
                        !ok
                    } else if matches!(s, "tall_grass" | "large_fern"
                        | "sunflower" | "lilac" | "rose_bush"
                        | "peony" | "pitcher_plant")
                    {
                        below != s && !SOIL.contains(&below)
                    } else if s == "snow_layer" {
                        is_air(below) || is_water(below)
                            || below == "snow_layer"
                    } else if s == "cactus" {
                        !matches!(below, "sand" | "red_sand" | "cactus")
                            || (!border && horiz.iter().any(|n| {
                                !is_air(n) && !is_water(n)
                            }))
                    } else if s == "reeds" {
                        below != "reeds" && (!SOIL.contains(&below)
                            && !matches!(below, "sand" | "red_sand"
                                         | "clay")
                            || (!border && ![(1, 0), (-1, 0), (0, 1),
                                              (0, -1)].iter()
                                .any(|&(dx, dz)| {
                                    is_water(get(chunk, lx + dx, y - 1,
                                                 lz + dz, &name_of))
                                })))
                    } else if s == "bamboo" {
                        below != "bamboo" && !SOIL.contains(&below)
                            && !matches!(below, "sand" | "red_sand"
                                         | "gravel")
                    } else if matches!(s, "seagrass" | "kelp"
                                       | "sea_pickle")
                        || s.ends_with("_coral_block")
                        || s.ends_with("_coral")
                        || s.ends_with("_coral_fan")
                    {
                        y >= SEA_LEVEL || is_air(below)
                    } else if s == "waterlily" {
                        !is_water(below)
                    } else if matches!(s, "vine" | "cocoa" | "bee_nest"
                                       | "pale_hanging_moss")
                    {
                        let above = get(chunk, lx, y + 1, lz, &name_of);
                        !border && horiz.iter().all(|n| {
                            is_air(n) || is_water(n)
                        }) && !is_log(above) && !is_leaves(above)
                            && above != "vine"
                    } else if s == "mangrove_propagule" {
                        let above = get(chunk, lx, y + 1, lz, &name_of);
                        !is_leaves(above)
                            && above != "mangrove_propagule"
                            && !SOIL.contains(&below)
                    } else {
                        false
                    };
                    if remove {
                        chunk.set_block(lx, y, lz, air_rt);
                    }
                }
            }
        }
    }

    /// Flat (bedrock/stone/dirt/grass, surface y=3) or void (empty,
    /// 3x3 bedrock spawn platform at y=63 in chunk 0,0) chunk. Used
    /// when generation-enabled=false or level-type=flat|void.
    pub fn generate_flat_or_void(&mut self, cx: i32, cz: i32) -> ChunkData {
        let rt_air = self.runtime("minecraft:air");
        let mut blocks = vec![rt_air; SUBCHUNKS * 4096];
        let mut heights = [MIN_Y; 256];
        let biomes = [BIOME_PLAINS; 256];
        let cave_biomes = [None; 256];
        let mut top_y = MIN_Y;
        let set = |blocks: &mut Vec<i32>, lx: i32, y: i32, lz: i32,
                       rt: i32| {
            let sub = ((y - MIN_Y) / 16) as usize;
            let ly = ((y - MIN_Y) % 16) as usize;
            blocks[sub * 4096 | (lx as usize) << 8
                   | (lz as usize) << 4 | ly] = rt;
        };
        if self.options.void {
            if cx == 0 && cz == 0 {
                let rt_bedrock = self.runtime("minecraft:bedrock");
                for lx in 7..=9 {
                    for lz in 7..=9 {
                        set(&mut blocks, lx, 63, lz, rt_bedrock);
                        heights[(lx * 16 + lz) as usize] = 63;
                    }
                }
                top_y = 63;
            }
        } else {
            let layers: [(i32, &str); 5] = [
                (MIN_Y, "minecraft:bedrock"),
                (0, "minecraft:stone"),
                (1, "minecraft:dirt"),
                (2, "minecraft:dirt"),
                (3, "minecraft:grass_block"),
            ];
            // stone fill between bedrock and dirt
            let rt_stone = self.runtime("minecraft:stone");
            for lx in 0..16 {
                for lz in 0..16 {
                    for y in (MIN_Y + 1)..0 {
                        set(&mut blocks, lx, y, lz, rt_stone);
                    }
                    for (y, name) in layers {
                        let rt = self.runtime(name);
                        set(&mut blocks, lx, y, lz, rt);
                    }
                    heights[(lx * 16 + lz) as usize] = 3;
                }
            }
            top_y = 3;
        }
        let mut chunk = ChunkData { cx, cz, seed: self.seed, blocks,
                    heights, biomes, cave_biomes, top_y };
        chunk.truncate();
        chunk
    }

    /// Python `generated_block` (name, runtime) before edits. Uses the
    /// `_terrain_block_name` deepslate gradient, like Python.
    pub fn generated_block(&mut self, x: i32, y: i32, z: i32,
                           structures: Option<&dyn StructureOverlay>)
        -> (&'static str, i32)
    {
        let overlay = self.chunk_overlay(x.div_euclid(16),
                                         z.div_euclid(16), structures);
        if let Some(&rt) = overlay.get(&(x, y, z)) {
            // Reverse name lookup for overlay blocks.
            let name = registry().by_hash.get(&rt)
                .map(|(n, _)| leak_name(n)).unwrap_or("minecraft:stone");
            return (name, rt);
        }
        let col = self.column_at(x, z);
        let name = self.terrain_block_name(x, y, z, col);
        (name, self.runtime(name))
    }

    /// Python `world_spawn_point`.
    pub fn spawn_point(&mut self) -> (f64, f64, f64) {
        if self.options.void {
            return (8.5, 64.0, 8.5);
        }
        if self.options.is_flat_or_void() {
            return (8.5, 4.0, 8.5);
        }
        let mut radius = 0;
        while radius < 2400 {
            for angle_i in 0..16 {
                let angle = angle_i as f64 * std::f64::consts::PI / 8.0;
                let x = (angle.cos() * radius as f64) as i32;
                let z = (angle.sin() * radius as f64) as i32;
                let col = self.column_at(x, z);
                if matches!(col.biome, BIOME_PLAINS | BIOME_FOREST
                            | BIOME_BIRCH_FOREST | BIOME_OLD_GROWTH_BIRCH
                            | BIOME_SAVANNA)
                    && col.height > SEA_LEVEL && col.height < 90 {
                    return (x as f64 + 0.5, (col.height + 1) as f64,
                            z as f64 + 0.5);
                }
            }
            radius += 8;
        }
        (8.5, (self.height_at(8, 8) + 1) as f64, 8.5)
    }
}

fn leak_name(name: &str) -> &'static str {
    // Registry names live for the process; leak a copy once per call is
    // wasteful, so cache by pointer-sized map.
    static CACHE: OnceLock<parking_lot::Mutex<HashMap<String, &'static str>>>
        = OnceLock::new();
    let cache = CACHE.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
    let mut guard = cache.lock();
    if let Some(s) = guard.get(name) { return s; }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    guard.insert(name.to_string(), leaked);
    leaked
}

thread_local! {
    /// One reusable Gen per thread. Its caches (climate, columns,
    /// profiles, carvers, decoration/underground overlays) are pure
    /// functions of (seed, options), so reusing them across the
    /// neighbouring chunks of a join burst removes the 3x3-overlap
    /// recomputation without changing any output. Rayon workers
    /// each get their own; no locking, no sharing.
    static CACHED_GEN: std::cell::RefCell<Option<Gen>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `f` with this thread's cached Gen for (seed, options),
/// replacing it when seed/options change. Not reentrant: `f` must
/// not call back into with_cached_gen (structure building uses its
/// own Gen for exactly this reason).
pub fn with_cached_gen<R>(seed: i64, options: GenOptions,
                          f: impl FnOnce(&mut Gen) -> R) -> R {
    CACHED_GEN.with(|cell| {
        let mut slot = cell.borrow_mut();
        let stale = slot.as_ref()
            .map(|g| g.seed != seed || g.options != options)
            .unwrap_or(true);
        if stale {
            *slot = Some(Gen::with_options(seed, options));
        }
        let gen = slot.as_mut().unwrap();
        let out = f(gen);
        gen.trim_caches();
        out
    })
}

/// Pure chunk generation (no structures, no edits).
pub fn generate_chunk(cx: i32, cz: i32, seed: i64) -> ChunkData {
    with_cached_gen(seed, GenOptions::default(),
                    |g| g.generate(cx, cz, None))
}

/// Chunk generation with modular toggles (server.properties).
pub fn generate_chunk_options(cx: i32, cz: i32, seed: i64,
                              options: GenOptions,
                              structures: Option<&dyn StructureOverlay>)
    -> ChunkData
{
    with_cached_gen(seed, options, |g| g.generate(cx, cz, structures))
}

pub fn generate_chunk_with(cx: i32, cz: i32, seed: i64,
                           structures: Option<&dyn StructureOverlay>,
                           edits: Option<&HashMap<(i32, i32, i32), i32>>)
    -> ChunkData
{
    let mut chunk = with_cached_gen(
        seed, GenOptions::default(), |g| g.generate(cx, cz, structures));
    if let Some(edits) = edits { chunk.apply_edits(edits); }
    chunk
}

/// Parallel generation over a list of chunk coords (rayon; scales with
/// available cores / RAYON_NUM_THREADS).
pub fn generate_chunks(coords: &[(i32, i32)], seed: i64) -> Vec<ChunkData> {
    // Registry load itself uses rayon; initialise it before entering
    // the pool or pool threads deadlock on its OnceLock.
    let _ = registry();
    let _ = perm_for_seed(seed);
    coords.par_iter().map(|&(cx, cz)| generate_chunk(cx, cz, seed)).collect()
}

/// DashMap-backed chunk cache (key includes seed).
#[derive(Default)]
pub struct ChunkCache {
    map: DashMap<(i32, i32, i64), Arc<ChunkData>>,
}

impl ChunkCache {
    pub fn new() -> Self { Self::default() }
    pub fn get_or_generate(&self, cx: i32, cz: i32, seed: i64)
        -> Arc<ChunkData>
    {
        if let Some(c) = self.map.get(&(cx, cz, seed)) {
            return c.clone();
        }
        let chunk = Arc::new(generate_chunk(cx, cz, seed));
        self.map.insert((cx, cz, seed), chunk.clone());
        chunk
    }
    /// Parallel-fill the cache for `coords`, returning chunks in order.
    pub fn generate_many(&self, coords: &[(i32, i32)], seed: i64)
        -> Vec<Arc<ChunkData>>
    {
        let _ = registry();
        let _ = perm_for_seed(seed);
        coords.par_iter()
            .map(|&(cx, cz)| self.get_or_generate(cx, cz, seed))
            .collect()
    }
    pub fn invalidate(&self, cx: i32, cz: i32, seed: i64) {
        self.map.remove(&(cx, cz, seed));
    }
    pub fn clear(&self) { self.map.clear(); }
    pub fn len(&self) -> usize { self.map.len() }
    pub fn is_empty(&self) -> bool { self.map.is_empty() }
}

// ---------------------------------------------------------------------------
// Chunk encoding (server.py 6110-6340): subchunk v8 paletted storage,
// 3D biome palettes, border blocks, LevelChunk packet. Byte-compatible.
// ---------------------------------------------------------------------------

/// Append a zigzag varint (Bedrock `varint`) to `out`.
#[inline]
fn push_varint(out: &mut Vec<u8>, n: i64) {
    let mut v = ((n << 1) ^ (n >> 63)) as u64;
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 { out.push(b | 0x80); } else { out.push(b); return; }
    }
}

/// Append uniform paletted storage (header 0x01 + one palette entry).
pub fn uniform_storage_into(out: &mut Vec<u8>, value: i32) {
    out.push(0x01);
    push_varint(out, value as i64);
}

/// Python `paletted_storage`, appended to `out`: 4096 values (or
/// uniform), header byte (bits<<1)|1, LE u32 words, varint palette
/// length + zigzag entries. Palette order = first occurrence, like
/// Python dict.fromkeys. Byte-identical to the original HashMap
/// version; the palette is built by linear search with a last-value
/// cache (values are column-major, so runs of one block dominate)
/// and indices live on the stack — no hashing, no allocation.
pub fn paletted_storage_into(out: &mut Vec<u8>, values: &[i32]) {
    debug_assert_eq!(values.len(), 4096);
    let mut palette: Vec<i32> = Vec::with_capacity(16);
    let mut indices = [0u16; 4096];
    let (mut last_v, mut last_i) = (i32::MIN, 0u16);
    for (n, &v) in values.iter().enumerate() {
        let i = if v == last_v {
            last_i
        } else if let Some(p) = palette.iter().position(|&p| p == v) {
            p as u16
        } else {
            palette.push(v);
            (palette.len() - 1) as u16
        };
        last_v = v;
        last_i = i;
        indices[n] = i;
    }
    if palette.len() == 1 {
        uniform_storage_into(out, palette[0]);
        return;
    }
    let mut bits = (32 - (palette.len() as u32 - 1).leading_zeros())
        .max(1);
    if !matches!(bits, 1 | 2 | 3 | 4 | 5 | 6 | 8 | 16) {
        bits = if bits <= 8 { 8 } else { 16 };
    }
    let per_word = (32 / bits) as usize;
    out.reserve(1 + 4096 / per_word * 4 + palette.len() * 5);
    out.push(((bits << 1) | 1) as u8);
    for chunk in indices.chunks(per_word) {
        let mut word: u32 = 0;
        for (j, &idx) in chunk.iter().enumerate() {
            word |= (idx as u32) << (j as u32 * bits);
        }
        out.extend_from_slice(&word.to_le_bytes());
    }
    push_varint(out, palette.len() as i64);
    for &p in &palette { push_varint(out, p as i64); }
}

pub fn paletted_storage(values: &[i32]) -> Vec<u8> {
    let mut out = Vec::new();
    paletted_storage_into(&mut out, values);
    out
}

/// Append one biome subchunk storage: `columns[lx*16+lz]` repeated
/// over the 16 y levels of the subchunk. Uniform columns (the common
/// case) emit the 2-6 byte uniform form without expanding to 4096.
pub fn biome_storage_into(out: &mut Vec<u8>, columns: &[i32; 256]) {
    let first = columns[0];
    if columns.iter().all(|&c| c == first) {
        uniform_storage_into(out, first);
        return;
    }
    let mut values = [0i32; 4096];
    for lx in 0..16usize {
        for lz in 0..16usize {
            let v = columns[lx * 16 + lz];
            let base = (lx << 8) | (lz << 4);
            values[base..base + 16].fill(v);
        }
    }
    paletted_storage_into(out, &values);
}

/// Decode paletted storage (for tests / sanity checks).
/// Returns (values, bytes_consumed).
pub fn decode_paletted_storage(data: &[u8]) -> Option<(Vec<i32>, usize)> {
    use crate::codec::Reader;
    let header = *data.first()?;
    let mut r = Reader::new(data);
    r.pos = 1;
    if header == 0x01 {
        let v = r.varint()? as i32;
        return Some((vec![v; 4096], r.pos));
    }
    let bits = (header >> 1) as u32;
    if bits == 0 || bits > 16 { return None; }
    let per_word = (32 / bits) as usize;
    let word_count = 4096usize.div_ceil(per_word);
    let mut words = Vec::with_capacity(word_count);
    for _ in 0..word_count { words.push(r.le32()?); }
    let palette_len = r.varint()? as usize;
    let mut palette = Vec::with_capacity(palette_len);
    for _ in 0..palette_len { palette.push(r.varint()? as i32); }
    let mask = (1u32 << bits) - 1;
    let mut values = Vec::with_capacity(4096);
    for word in words {
        for j in 0..per_word {
            if values.len() >= 4096 { break; }
            let idx = ((word >> (j as u32 * bits)) & mask) as usize;
            values.push(*palette.get(idx)?);
        }
    }
    Some((values, r.pos))
}

/// Python `subchunk_bytes`, appended to `out`. Subchunks above the
/// stored range (see ChunkData::truncate) encode as all-air.
pub fn subchunk_bytes_into(out: &mut Vec<u8>, chunk: &ChunkData,
                           sub_y: i32) {
    let sub = (sub_y + 4) as usize;
    let air = crate::registry::air_hash();
    let Some(values) = chunk.blocks
        .get(sub * 4096..(sub + 1) * 4096) else {
        out.extend_from_slice(&[0x08, 0x00]);
        return;
    };
    if values.iter().all(|&v| v == air) {
        out.extend_from_slice(&[0x08, 0x00]);
        return;
    }
    out.extend_from_slice(&[0x08, 0x01]);
    paletted_storage_into(out, values);
}

pub fn subchunk_bytes(chunk: &ChunkData, sub_y: i32) -> Vec<u8> {
    let mut out = Vec::new();
    subchunk_bytes_into(&mut out, chunk, sub_y);
    out
}

/// Python `build_chunk_payload`: (subchunk_count, payload).
/// `biome_overrides` mirrors Python BIOME_OVERRIDES (world pos -> biome).
/// Without overrides the 24 biome storages take only two distinct
/// forms (cave columns below y=0, surface columns above), so each is
/// encoded once and repeated — byte-identical output.
pub fn build_chunk_payload(chunk: &ChunkData,
                           biome_overrides:
                               Option<&HashMap<(i32, i32, i32), i32>>)
    -> (usize, Vec<u8>)
{
    let top = chunk.top_y.div_euclid(16);
    let mut payload = Vec::with_capacity(16 * 1024);
    let mut sub_count = 0usize;
    for sub_y in -4..=top {
        subchunk_bytes_into(&mut payload, chunk, sub_y);
        sub_count += 1;
    }
    let overrides = biome_overrides.filter(|o| !o.is_empty());
    match overrides {
        None => {
            let mut cave_cols = [0i32; 256];
            for i in 0..256 {
                cave_cols[i] = chunk.cave_biomes[i]
                    .unwrap_or(chunk.biomes[i]);
            }
            let mut cave = Vec::new();
            biome_storage_into(&mut cave, &cave_cols);
            let mut surface = Vec::new();
            biome_storage_into(&mut surface, &chunk.biomes);
            for sub in 0..24 {
                payload.extend_from_slice(
                    if sub < 4 { &cave } else { &surface });
            }
        }
        Some(overrides) => {
            for sub in 0..24i32 {
                let sub_y = sub - 4;
                let mut biome_values = [0i32; 4096];
                for lx in 0..16i32 {
                    for lz in 0..16i32 {
                        let surface =
                            chunk.biomes[(lx * 16 + lz) as usize];
                        let cave =
                            chunk.cave_biomes[(lx * 16 + lz) as usize];
                        let base_idx =
                            ((lx << 8) | (lz << 4)) as usize;
                        let v = match cave {
                            None => surface,
                            Some(_) if sub_y >= 0 => surface,
                            Some(c) => c,
                        };
                        biome_values[base_idx..base_idx + 16].fill(v);
                        for ly in 0..16i32 {
                            if let Some(&ov) = overrides.get(&(
                                chunk.cx * 16 + lx, sub_y * 16 + ly,
                                chunk.cz * 16 + lz)) {
                                biome_values[base_idx + ly as usize] = ov;
                            }
                        }
                    }
                }
                paletted_storage_into(&mut payload, &biome_values);
            }
        }
    }
    payload.push(0x00); // border blocks count
    (sub_count, payload)
}

/// Python `level_chunk_packet` (dimension 0, blob cache disabled).
pub fn level_chunk_packet(chunk: &ChunkData,
                          biome_overrides:
                              Option<&HashMap<(i32, i32, i32), i32>>)
    -> Vec<u8>
{
    let (sub_count, payload) = build_chunk_payload(chunk, biome_overrides);
    let mut w = Writer::with_capacity(payload.len() + 16);
    w.packet(PK_LEVEL_CHUNK);
    w.varint(chunk.cx as i64);
    w.varint(chunk.cz as i64);
    w.varint(0); // dimension
    w.varuint(sub_count as u64);
    w.bool(false); // blob cache disabled
    w.varuint(payload.len() as u64);
    w.bytes(&payload);
    w.finish()
}

/// Convenience: generate (+ optional edits) and encode in one call.
pub fn level_chunk_packet_for(cx: i32, cz: i32, seed: i64,
                              edits: Option<&HashMap<(i32, i32, i32), i32>>)
    -> Vec<u8>
{
    let chunk = generate_chunk_with(cx, cz, seed, None, edits);
    level_chunk_packet(&chunk, None)
}

// ---------------------------------------------------------------------------
// Feature-placement audit (Phase D): automated validation scan.
// Vanilla survival rules a generated feature must satisfy, checked
// over a grid of chunks (only the interior, inset by one chunk, is
// audited so border trees/plants whose support lives in an
// ungenerated neighbour chunk are not false positives):
//  - ground plants (grass/flowers/fern/mushroom/deadbush/berry/
//    petals/snow layer) sit on valid soil, never in/under water;
//  - cactus on sand/red-sand/cactus, no solid horizontal neighbour;
//  - sugar cane on soil/cane with water adjacent to its base soil;
//  - bamboo on bamboo/soil; tall plants' upper half on lower half;
//  - seagrass/kelp/sea pickle/coral only underwater (y <= sea
//    level, water or aquatic neighbour, supported from below);
//  - waterlily floats on water; snow layer on a solid block;
//  - logs supported from below or connected to another log;
//  - leaves within BFS distance 8 of a log (no floating canopy);
//  - vine/cocoa/bee nest/hanging moss/propagule attached to
//    log/leaves/solid; falling blocks (sand/gravel) supported.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct FeatureViolation {
    pub kind: &'static str,
    pub block: String,
    pub pos: (i32, i32, i32),
    pub detail: String,
}

fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

const SOIL: &[&str] = &[
    "grass_block", "dirt", "coarse_dirt", "podzol", "mycelium",
    "moss_block", "mud", "muddy_mangrove_roots", "rooted_dirt",
    "pale_moss_block",
];
const FLOWER_NAMES: &[&str] = &[
    "dandelion", "poppy", "azure_bluet", "oxeye_daisy", "cornflower",
    "allium", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip",
    "lily_of_the_valley", "blue_orchid", "wither_rose", "torchflower",
];

fn is_log(s: &str) -> bool {
    s.ends_with("_log") || s.ends_with("_wood") || s == "mushroom_stem"
        || s == "bamboo_block"
}
fn is_leaves(s: &str) -> bool {
    s.ends_with("_leaves") || s == "azalea_leaves_flowered"
}
fn is_water(s: &str) -> bool {
    matches!(s, "water" | "flowing_water" | "bubble_column")
}
fn is_air(s: &str) -> bool {
    matches!(s, "air" | "cave_air" | "void_air")
}

/// Audit generated chunks for floating / misplaced features.
/// `chunks` should form a rectangular grid; the outer chunk ring is
/// used as neighbour context only.
pub fn audit_features(chunks: &[ChunkData]) -> Vec<FeatureViolation> {
    let reg = registry();
    let mut map: HashMap<(i32, i32, i32), &str> = HashMap::new();
    let (mut min_x, mut min_z) = (i32::MAX, i32::MAX);
    let (mut max_x, mut max_z) = (i32::MIN, i32::MIN);
    for c in chunks {
        min_x = min_x.min(c.cx * 16);
        min_z = min_z.min(c.cz * 16);
        max_x = max_x.max(c.cx * 16 + 15);
        max_z = max_z.max(c.cz * 16 + 15);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in MIN_Y..=c.top_y.max(SEA_LEVEL + 1) {
                    let rt = c.block_at(lx, y, lz);
                    if let Some((name, _)) = reg.by_hash.get(&rt) {
                        let s = short_name(name);
                        if !is_air(s) {
                            map.insert((c.cx * 16 + lx, y, c.cz * 16 + lz), s);
                        }
                    }
                }
            }
        }
    }
    let get = |x: i32, y: i32, z: i32| -> &str {
        map.get(&(x, y, z)).copied().unwrap_or("air")
    };
    // Leaves distance-to-log BFS (through leaves only).
    let mut leaf_dist: HashMap<(i32, i32, i32), u32> = HashMap::new();
    let mut queue: std::collections::VecDeque<((i32, i32, i32), u32)> =
        std::collections::VecDeque::new();
    for (&pos, &s) in &map {
        if is_log(s) {
            queue.push_back((pos, 0));
        }
    }
    while let Some((pos, d)) = queue.pop_front() {
        if d >= 8 {
            continue;
        }
        for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0),
                              (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
            let n = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            if is_leaves(get(n.0, n.1, n.2))
                && !leaf_dist.contains_key(&n)
            {
                leaf_dist.insert(n, d + 1);
                queue.push_back((n, d + 1));
            }
        }
    }

    let mut out: Vec<FeatureViolation> = Vec::new();
    let push = |kind: &'static str, block: &str,
                    pos: (i32, i32, i32), detail: String,
                    out: &mut Vec<FeatureViolation>| {
        out.push(FeatureViolation {
            kind, block: block.to_string(), pos, detail,
        });
    };
    let (ix0, iz0, ix1, iz1) = (min_x + 16, min_z + 16, max_x - 16, max_z - 16);
    for (&(x, y, z), &s) in &map {
        if x < ix0 || x > ix1 || z < iz0 || z > iz1 {
            continue;
        }
        let below = get(x, y - 1, z);
        let above = get(x, y + 1, z);
        let horiz = [get(x + 1, y, z), get(x - 1, y, z),
                     get(x, y, z + 1), get(x, y, z - 1)];
        let pos = (x, y, z);
        let ground_plant = matches!(s,
            "short_grass" | "fern" | "deadbush" | "sweet_berry_bush"
            | "brown_mushroom" | "red_mushroom" | "pink_petals"
            | "azalea" | "flowering_azalea" | "small_dripleaf_block"
            | "snow_layer" | "moss_carpet" | "pale_moss_carpet")
            || FLOWER_NAMES.contains(&s)
            || s.ends_with("_sapling");
        if ground_plant {
            let ok_soil = if s == "deadbush" {
                matches!(below, "sand" | "red_sand" | "terracotta"
                         | "hardened_clay")
                    || SOIL.contains(&below)
            } else if s == "snow_layer" || s == "moss_carpet"
                || s == "pale_moss_carpet" {
                // Snow layer also survives on ice (frozen lakes).
                !is_air(below) && !is_water(below)
                    && below != "snow_layer"
            } else if matches!(s, "brown_mushroom" | "red_mushroom") {
                SOIL.contains(&below)
                    || matches!(below, "stone" | "deepslate"
                                | "netherrack" | "sculk")
            } else {
                SOIL.contains(&below)
            };
            if !ok_soil {
                push("floating_or_bad_soil", s, pos,
                     format!("below={below}"), &mut out);
            }
            // Lush-cave plants (dripleaf/azalea) legitimately grow
            // beside aquifer water; surface grass/flowers do not.
            if y <= SEA_LEVEL && y > SEA_LEVEL - 8
                && !matches!(s, "small_dripleaf_block" | "azalea"
                             | "flowering_azalea")
                && (is_water(above)
                || horiz.iter().any(|n| is_water(n))) {
                push("dry_plant_in_water", s, pos,
                     format!("y={y} above={above}"), &mut out);
            }
            continue;
        }
        match s {
            "tall_grass" | "large_fern" | "sunflower" | "lilac"
            | "rose_bush" | "peony" | "pitcher_plant" => {
                if below != s && !SOIL.contains(&below) {
                    push("floating_or_bad_soil", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            "cactus" => {
                if !matches!(below, "sand" | "red_sand" | "cactus") {
                    push("floating_or_bad_soil", s, pos,
                         format!("below={below}"), &mut out);
                }
                if horiz.iter().any(|n| !is_air(n) && !is_water(n)) {
                    push("cactus_adjacent_solid", s, pos,
                         format!("neighbours={horiz:?}"), &mut out);
                }
            }
            "reeds" => {
                if below != "reeds" {
                    if !SOIL.contains(&below)
                        && !matches!(below, "sand" | "red_sand" | "clay")
                    {
                        push("floating_or_bad_soil", s, pos,
                             format!("below={below}"), &mut out);
                    }
                    let water_adj = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter().any(|&(dx, dz)| {
                            is_water(get(x + dx, y - 1, z + dz))
                                || get(x + dx, y - 1, z + dz)
                                    == "frosted_ice"
                        });
                    if !water_adj {
                        push("sugarcane_no_water", s, pos,
                             "no water beside base soil".into(),
                             &mut out);
                    }
                }
            }
            "bamboo" => {
                if below != "bamboo" && !SOIL.contains(&below)
                    && !matches!(below, "sand" | "red_sand" | "gravel")
                {
                    push("floating_or_bad_soil", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            "seagrass" | "kelp" | "sea_pickle" => {
                let aquatic = |n: &str| is_water(n)
                    || matches!(n, "seagrass" | "kelp" | "sea_pickle");
                if y >= SEA_LEVEL || (!aquatic(above)
                    && !horiz.iter().any(|n| aquatic(n)))
                {
                    push("aquatic_out_of_water", s, pos,
                         format!("y={y} above={above}"), &mut out);
                }
                if is_air(below) || (below != s && s == "kelp"
                    && is_water(below))
                {
                    push("floating_aquatic", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            _ if s.ends_with("_coral_block") || s.ends_with("_coral")
                || s.ends_with("_coral_fan") => {
                if y >= SEA_LEVEL {
                    push("aquatic_out_of_water", s, pos,
                         format!("y={y}"), &mut out);
                }
                if is_air(below) && !s.ends_with("_coral_fan") {
                    push("floating_aquatic", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            "waterlily" => {
                if !is_water(below) {
                    push("floating_or_bad_soil", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            "vine" | "cocoa" | "bee_nest" | "pale_hanging_moss"
            | "glow_lichen" | "sculk_vein" => {
                let attached = horiz.iter().any(|n| !is_air(n)
                    && !is_water(n))
                    || is_log(above) || is_leaves(above)
                    || (s == "vine" && get(x, y + 1, z) == "vine");
                if !attached {
                    push("unattached", s, pos,
                         format!("neighbours={horiz:?} above={above}"),
                         &mut out);
                }
            }
            "mangrove_propagule" => {
                if !is_leaves(above) && above != "mangrove_propagule"
                    && !SOIL.contains(&below)
                {
                    push("unattached", s, pos,
                         format!("above={above} below={below}"),
                         &mut out);
                }
            }
            "mangrove_roots" | "muddy_mangrove_roots" => {
                if is_air(below) && above != "mangrove_roots"
                    && !is_log(above)
                {
                    push("floating_or_bad_soil", s, pos,
                         format!("below={below} above={above}"),
                         &mut out);
                }
            }
            "sand" | "red_sand" | "gravel" => {
                // Falling blocks: only flag surface-exposed ones
                // (underground pockets are encased in stone).
                if is_air(below) || is_water(below) {
                    push("floating_falling_block", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            _ if is_log(s) => {
                let supported = !is_air(below) && !is_water(below)
                    || horiz.iter().any(|n| is_log(n))
                    || [(1, 1, 0), (-1, 1, 0), (0, 1, 1), (0, 1, -1),
                        (1, -1, 0), (-1, -1, 0), (0, -1, 1),
                        (0, -1, -1), (1, 0, 1), (1, 0, -1),
                        (-1, 0, 1), (-1, 0, -1), (1, 1, 1), (1, 1, -1),
                        (-1, 1, 1), (-1, 1, -1), (1, -1, 1),
                        (1, -1, -1), (-1, -1, 1), (-1, -1, -1)]
                        .iter().any(|&(dx, dy, dz)| {
                            is_log(get(x + dx, y + dy, z + dz))
                        });
                if !supported {
                    push("floating_log", s, pos,
                         format!("below={below}"), &mut out);
                }
            }
            _ if is_leaves(s) => {
                if !leaf_dist.contains_key(&pos) {
                    push("floating_leaves", s, pos,
                         "no log within BFS 8".into(), &mut out);
                }
            }
            _ => {}
        }
    }
    out.sort_by_key(|v| (v.kind, v.pos));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WORLD_SEED;
    use std::collections::HashSet;
    use std::time::Instant;


    #[test]
    fn module_toggles_change_generation() {
        use crate::config::GenOptions;
        fn count_named(chunk: &ChunkData, needle: &str) -> usize {
            let reg = registry();
            chunk.blocks.iter().filter(|rt| {
                reg.by_hash.get(rt)
                    .map(|(n, _)| n.contains(needle))
                    .unwrap_or(false)
            }).count()
        }
        fn aggregate(opts: GenOptions, needle: &str) -> usize {
            [(-2, -1), (-1, 0), (0, 0), (1, 1), (2, -2), (5, 5)]
                .iter()
                .map(|&(cx, cz)| count_named(
                    &generate_chunk_options(cx, cz, WORLD_SEED, opts, None),
                    needle))
                .sum()
        }
        let all = GenOptions::default();
        // ores off -> no ore blocks; on -> some exist
        assert!(aggregate(all, "_ore") > 0);
        assert_eq!(aggregate(GenOptions { ores: false, ..all }, "_ore"), 0);
        // trees off -> no logs; on -> some exist
        assert!(aggregate(all, "_log") > 0);
        assert_eq!(aggregate(GenOptions { trees: false, ..all }, "_log"), 0);
        // caves off -> far less underground air than caves on
        fn underground_air(opts: GenOptions) -> usize {
            let reg = registry();
            let air = reg.runtime_id("minecraft:air", &[]);
            [(-1, 0), (0, 0), (1, 1)].iter().map(|&(cx, cz)| {
                let chunk = generate_chunk_options(
                    cx, cz, WORLD_SEED, opts, None);
                let mut n = 0;
                for lx in 0..16 { for lz in 0..16 {
                    for y in -60..0 {
                        if chunk.block_at(lx, y, lz) == air { n += 1; }
                    }
                }}
                n
            }).sum()
        }
        assert!(underground_air(GenOptions { caves: false, ..all })
            < underground_air(all));
        // generation off -> flat; level-type void -> void + platform
        let flat = generate_chunk_options(
            3, 3, WORLD_SEED,
            GenOptions { generation: false, ..all }, None);
        assert!(flat.heights.iter().all(|&h| h == 3));
        let reg = registry();
        let grass = reg.runtime_id("minecraft:grass_block", &[]);
        assert_eq!(flat.block_at(0, 3, 0), grass);
        let void = generate_chunk_options(
            3, 3, WORLD_SEED,
            GenOptions { void: true, ..all }, None);
        let air = reg.runtime_id("minecraft:air", &[]);
        assert!(void.blocks.iter().all(|&b| b == air));
        let platform = generate_chunk_options(
            0, 0, WORLD_SEED,
            GenOptions { void: true, ..all }, None);
        assert_eq!(count_named(&platform, "bedrock"), 9);
    }

    #[test]
    fn pyrandom_matches_python() {
        // Values produced by CPython random.Random(seed).
        let cases: &[(u64, [f64; 2], i32, i32, f64)] = &[
            (0, [0.8444218515250481, 0.7579544029403025], 13, -54,
             -0.4821664994140733),
            (1, [0.13436424411240122, 0.8474337369372327], 2, 1,
             -0.7641625926578779),
            (12345, [0.41661987254534116, 0.010169169457068361], 9, 30,
             0.8635693817386232),
            (20261214, [0.09202870953605446, 0.34215568059891466], 1, -3,
             -0.6699936246991169),
            (281474976710655, [0.8445103947447617, 0.54157912811277], 11,
             60, 0.318700698505467),
        ];
        for &(seed, randoms, r15, r_range, uniform) in cases {
            let mut rng = PyRandom::new(seed);
            assert_eq!(rng.random(), randoms[0], "seed {seed}");
            assert_eq!(rng.random(), randoms[1], "seed {seed}");
            assert_eq!(rng.randint(0, 15), r15, "seed {seed}");
            assert_eq!(rng.randint(-64, 72), r_range, "seed {seed}");
            assert_eq!(rng.uniform(-1.0, 1.0), uniform, "seed {seed}");
        }
        let mut rng = PyRandom::new(42);
        let mut a: Vec<i32> = (0..10).collect();
        rng.shuffle(&mut a);
        assert_eq!(a, vec![7, 3, 2, 8, 5, 6, 9, 4, 0, 1]);
    }

    #[test]
    fn determinism_same_chunk_twice() {
        let a = generate_chunk(3, -2, WORLD_SEED);
        let b = generate_chunk(3, -2, WORLD_SEED);
        assert_eq!(a, b);
        let c = generate_chunk(3, -2, WORLD_SEED + 1);
        assert_ne!(a.blocks, c.blocks);
    }

    #[test]
    fn biome_variety_over_sample() {
        let mut gen = Gen::new(WORLD_SEED);
        let mut biomes = HashSet::new();
        let mut heights = HashSet::new();
        for x in (-4000..4000).step_by(37) {
            for z in (-4000..4000).step_by(41) {
                let col = gen.column_at(x, z);
                biomes.insert(col.biome);
                heights.insert(col.height);
            }
        }
        println!("biomes seen: {} {:?}", biomes.len(),
                 biomes.iter().filter_map(|b| biome_name(*b))
                     .collect::<Vec<_>>());
        assert!(biomes.len() >= 12, "only {} biomes", biomes.len());
        assert!(heights.len() > 50);
    }

    #[test]
    fn chunk_columns_match_column_at_and_quart_biomes() {
        // The ChunkDensity grid path and the per-column path must
        // agree exactly (same heights/biomes), and biomes are
        // constant inside each 4x4 quart cell.
        let mut gen = Gen::new(WORLD_SEED);
        let cols = gen.chunk_columns(2, -3);
        let mut fresh = Gen::new(WORLD_SEED);
        for lx in 0..16 {
            for lz in 0..16 {
                let col = fresh.column_at(2 * 16 + lx, -3 * 16 + lz);
                assert_eq!(cols[(lx * 16 + lz) as usize], col,
                           "at {lx},{lz}");
                if lx % 4 != 0 {
                    assert_eq!(col.biome,
                        cols[((lx - lx % 4) * 16 + lz) as usize].biome);
                }
            }
        }
    }

    #[test]
    fn density_caves_are_real_terrain_air() {
        // Below-surface air from final_density (not just carver
        // overlay): across a few chunks some columns must contain
        // cave air with solid above it, and the surface block stays
        // solid. Caves toggled off removes density air.
        let air = crate::registry::air_hash();
        let mut cave_air = 0usize;
        for cx in -1..=1 {
            for cz in -1..=1 {
                let chunk = generate_chunk(cx, cz, WORLD_SEED);
                for lx in 0..16 {
                    for lz in 0..16 {
                        let h = chunk.heights[(lx * 16 + lz) as usize];
                        assert_ne!(chunk.block_at(lx, h, lz), air,
                                   "surface air at {cx},{cz} {lx},{lz}");
                        for y in -50..h - 4 {
                            if chunk.block_at(lx, y, lz) == air {
                                cave_air += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(cave_air > 50, "only {cave_air} cave-air blocks");
    }

    #[test]
    fn sea_level_bedrock_and_blob_counts() {
        // Water top block is y=62 (SEA_LEVEL=63 is the datum);
        // BDS column heights floor at 62, velors used to floor
        // at 63 on every ocean column.
        let air = crate::registry::air_hash();
        let chunk = generate_chunk(0, 0, 12345);
        let mut ocean_cols = 0;
        for lx in 0..16 {
            for lz in 0..16 {
                let h = chunk.heights[(lx * 16 + lz) as usize];
                if h < 55 {
                    ocean_cols += 1;
                    assert_ne!(chunk.block_at(lx, 62, lz), air,
                               "no water at y=62 {lx},{lz}");
                    assert_eq!(chunk.block_at(lx, 63, lz), air,
                               "water/ice above y=62 {lx},{lz}");
                }
            }
        }
        assert!(ocean_cols > 0, "seed 12345 origin should be ocean");
        // Bedrock floor: full at -64/-63, gradient to -60, none
        // at -59; ~3.5 per column (BDS), not the old 2.75.
        let bedrock = registry().runtime_id("minecraft:bedrock", &[]);
        let mut bedrock_total = 0usize;
        for lx in 0..16 {
            for lz in 0..16 {
                assert_eq!(chunk.block_at(lx, -64, lz), bedrock);
                assert_eq!(chunk.block_at(lx, -63, lz), bedrock);
                assert_ne!(chunk.block_at(lx, -59, lz), bedrock);
                for y in -64..=-59 {
                    if chunk.block_at(lx, y, lz) == bedrock {
                        bedrock_total += 1;
                    }
                }
            }
        }
        let per_col = bedrock_total as f64 / 256.0;
        assert!((3.2..3.8).contains(&per_col),
                "bedrock/col {per_col}");
        // Stone blobs at vanilla attempts/y-ranges: granite +
        // diorite + andesite + tuff together were ~1100/chunk
        // with the old uniform pockets, BDS is ~3600/chunk
        // (incl. large ore-vein filler velors lacks); require
        // the new placement to clear 1800/chunk on seed 42.
        let blob_ids: Vec<i32> = ["minecraft:granite",
            "minecraft:diorite", "minecraft:andesite",
            "minecraft:tuff"].iter()
            .map(|n| registry().runtime_id(n, &[])).collect();
        let mut blob_total = 0usize;
        for cx in -1..=1 {
            for cz in -1..=1 {
                let c = generate_chunk(cx, cz, 42);
                blob_total += c.blocks.iter()
                    .filter(|b| blob_ids.contains(b)).count();
            }
        }
        assert!(blob_total / 9 > 1800,
                "blob blocks/chunk {}", blob_total / 9);
    }

    #[test]
    fn cave_biome_uses_depth_competition() {
        // At the surface depth no cave biome may win; deep down a
        // cave biome, when present, is one of the three.
        let mut gen = Gen::new(WORLD_SEED);
        let mut deep_cave = 0;
        for x in (-4096..4096).step_by(64) {
            for z in (-4096..4096).step_by(64) {
                // Depth is offset-relative: inside a tall mountain
                // y=120 can legitimately be cave depth, but far
                // above any terrain no cave point may win.
                assert_eq!(gen.cave_biome_at(x, 300, z), None,
                           "cave biome at y=300 {x},{z}");
                if let Some(b) = gen.cave_biome_at(x, -52, z) {
                    assert!(matches!(b, BIOME_LUSH_CAVES
                        | BIOME_DRIPSTONE_CAVES | BIOME_DEEP_DARK));
                    deep_cave += 1;
                }
            }
        }
        assert!(deep_cave > 0, "no cave biomes deep underground");
    }

    #[test]
    fn chunk_payload_and_palette_sanity() {
        let chunk = generate_chunk(0, 0, WORLD_SEED);
        let (sub_count, payload) = build_chunk_payload(&chunk, None);
        assert!(sub_count >= 8 && sub_count <= 24);
        assert!(payload.len() > 1000);
        assert_eq!(*payload.last().unwrap(), 0); // border blocks
        // Walk subchunks, decode palettes, compare with chunk blocks.
        let mut pos = 0usize;
        for sub in 0..sub_count {
            assert_eq!(payload[pos], 0x08, "subchunk version");
            let layers = payload[pos + 1];
            pos += 2;
            if layers == 0 { continue; }
            assert_eq!(layers, 1);
            let (values, used) =
                decode_paletted_storage(&payload[pos..]).unwrap();
            assert_eq!(values.len(), 4096);
            assert_eq!(&values[..],
                       &chunk.blocks[sub * 4096..(sub + 1) * 4096]);
            pos += used;
        }
        // 24 biome storages.
        for _ in 0..24 {
            let (values, used) =
                decode_paletted_storage(&payload[pos..]).unwrap();
            assert!(values.iter().all(|b| biome_name(*b).is_some()));
            pos += used;
        }
        assert_eq!(pos, payload.len() - 1);
        // Full packet: id 0x3A varuint first.
        let packet = level_chunk_packet(&chunk, None);
        assert_eq!(packet[0], 0x3A);
        assert!(packet.len() > payload.len());
    }

    #[test]
    fn spawn_column_surface_block() {
        let mut gen = Gen::new(WORLD_SEED);
        let (sx, sy, sz) = gen.spawn_point();
        let (x, z) = (sx.floor() as i32, sz.floor() as i32);
        let col = gen.column_at(x, z);
        assert_eq!(sy as i32, col.height + 1);
        assert!(col.height > SEA_LEVEL && col.height < 90);
        let chunk = generate_chunk(x.div_euclid(16), z.div_euclid(16),
                                   WORLD_SEED);
        let surface = chunk.surface_block(x.rem_euclid(16),
                                          z.rem_euclid(16));
        let air = crate::registry::air_hash();
        let water = registry().runtime_id("minecraft:water", &[]);
        assert_ne!(surface, air);
        assert_ne!(surface, water);
        // Block above surface may be decoration, but must not be stone.
        let above = chunk.block_at(x.rem_euclid(16), col.height + 1,
                                   z.rem_euclid(16));
        assert_ne!(above,
                   registry().runtime_id("minecraft:stone", &[]));
        println!("spawn {sx},{sy},{sz} biome {:?} height {}",
                 biome_name(col.biome), col.height);
    }

    #[test]
    fn edits_overlay_applied() {
        let mut chunk = generate_chunk(0, 0, WORLD_SEED);
        let diamond = registry().runtime_id("minecraft:diamond_block", &[]);
        let mut edits = HashMap::new();
        edits.insert((5, 200, 5), diamond);
        edits.insert((500, 200, 5), diamond); // other chunk: ignored
        chunk.apply_edits(&edits);
        assert_eq!(chunk.block_at(5, 200, 5), diamond);
        assert!(chunk.top_y >= 200);
        let (sub_count, _) = build_chunk_payload(&chunk, None);
        assert!(sub_count >= 17); // up to sub_y 12
    }

    #[test]
    fn cache_and_parallel_match_serial() {
        let coords: Vec<(i32, i32)> =
            (0..16).map(|i| (i - 8, i % 5 - 2)).collect();
        let parallel = generate_chunks(&coords, WORLD_SEED);
        let cache = ChunkCache::new();
        let cached = cache.generate_many(&coords, WORLD_SEED);
        assert_eq!(cache.len(), coords.len());
        for (i, &(cx, cz)) in coords.iter().enumerate() {
            assert_eq!(parallel[i].blocks, cached[i].blocks);
            assert_eq!(parallel[i].cx, cx);
            assert_eq!(parallel[i].cz, cz);
        }
    }



    #[test]
    fn feature_audit_zero_violations() {
        // Phase D: generated features must satisfy survival rules
        // (support, soil, water) — audit over spawn + desert/jungle
        // grids with structures, same path the server uses.
        for (ocx, ocz) in [(0, 0), (-60, 20)] {
            let mut chunks = Vec::new();
            for cz in ocz - 3..=ocz + 3 {
                for cx in ocx - 3..=ocx + 3 {
                    chunks.push(
                        crate::structures::generate_chunk_with_options(
                            cx, cz, WORLD_SEED,
                            crate::config::GenOptions::default()));
                }
            }
            let violations = audit_features(&chunks);
            assert!(violations.is_empty(),
                    "offset ({ocx},{ocz}): {} violations, first: {:?}",
                    violations.len(), violations.first());
        }
    }

    #[test]
    fn python_parity_payload_bytes() {
        // Golden payload hashes. Originally byte-parity with
        // fresh-process Python (structures disabled); since the
        // vanilla-fidelity rework of climate/terrain/features the
        // payloads intentionally diverge from server.py, so these
        // hashes pin the current generator against accidental drift.
        // Fresh-process Python (structures disabled):
        //   build_chunk_payload(cx, cz) -> (sub_count, payload)
        // FNV-1a64 over payload bytes. NOTE: v0.5.1 quantized cave
        // ellipsoid radii to the cache key (nearest 0.5) so offsets
        // are a pure function of the key and underground overlays can
        // be cached across chunks; cave boundary voxels shifted
        // slightly vs v0.5.0 and these hashes were re-pinned. Chunk
        // output is now independent of request order.
        // v0.5.2 (Phase D): feature survival validation (support/
        // soil/water rules, falling-block support), full snow-layer
        // cover, sugarcane/cactus placement rules and connected
        // fancy-tree branches intentionally change decoration;
        // hashes re-pinned after audit_features reported 0
        // violations across six biome regions.
        // v0.5.5 integration: vanilla multi-noise biome builder
        // (incl. old-growth birch 155 trees/surface) and
        // features::fix_chunk as the final generation pass
        // intentionally change payloads; hashes re-pinned from
        // this test's printed actuals.
        // Genlab round-1 port: vanilla climate noise + terrain-shaper
        // spline height (vanilla_noise.rs / terrain_splines.rs)
        // intentionally change terrain/biomes; hashes re-pinned.
        // 0.6.1: quart-cell biome sampling, depth-competition cave
        // biomes and real final_density chunk fill (density caves /
        // overhangs, fake worms removed) intentionally change
        // payloads; hashes re-pinned from printed actuals.
        // 0.6.5: village/jigsaw + biome-builder changes
        // intentionally change payloads; hashes re-pinned from
        // printed actuals (integrator).
        let cases: &[(i32, i32, usize, usize, u64)] = &[
            (0, 0, 8, 27553, 0x705a_e15d_0f10_52ec),
            (3, -2, 9, 15991, 0x4c19_b234_30bd_175e),
            (-5, 7, 10, 18229, 0x6709_1f78_da0d_5932),
        ];
        // Print all actuals before asserting so a re-pin needs one run.
        let actual: Vec<(usize, usize, u64)> = cases.iter()
            .map(|&(cx, cz, _, _, _)| {
                let chunk = generate_chunk(cx, cz, WORLD_SEED);
                let (n, payload) = build_chunk_payload(&chunk, None);
                let mut h: u64 = 1469598103934665603;
                for &b in &payload {
                    h = (h ^ b as u64).wrapping_mul(1099511628211);
                }
                println!("golden chunk {cx},{cz}: sub={n} len={} \
                          fnv={h:#018x}", payload.len());
                (n, payload.len(), h)
            }).collect();
        for (i, &(cx, cz, sub, len, fnv)) in cases.iter().enumerate() {
            assert_eq!(actual[i], (sub, len, fnv),
                       "chunk {cx},{cz} payload bytes differ");
        }
    }

    fn biome_color(id: i32) -> (u8, u8, u8) {
        match id {
            0 => (40, 80, 200), 24 => (20, 50, 160), 40 | 41 => (30, 160, 190),
            42 | 43 => (50, 120, 210), 44 | 45 => (60, 90, 190),
            46 | 47 => (190, 220, 240), 7 | 11 => (70, 130, 230),
            1 | 129 => (140, 200, 90), 2 | 17 => (235, 220, 150),
            3 | 13 | 20 | 34 => (130, 130, 130), 4 | 18 => (50, 140, 60),
            5 | 19 | 32 | 33 | 160 => (60, 110, 90), 6 | 191 => (70, 110, 80),
            12 | 140 => (240, 245, 245), 14 => (170, 150, 190),
            16 | 26 => (240, 230, 180), 21 | 22 | 48 | 49 => (20, 160, 70),
            23 => (90, 180, 90), 25 => (150, 150, 140),
            27 | 28 | 155 => (170, 220, 150), 29 | 193 => (35, 90, 45),
            30 | 31 => (200, 225, 215), 35 | 36 | 163 => (200, 190, 110),
            37 | 38 | 39 | 165 => (200, 120, 70), 132 => (110, 200, 110),
            182 | 183 | 184 => (235, 240, 250), 185 => (160, 200, 190),
            186 => (160, 215, 120), 189 => (170, 165, 155),
            192 => (245, 180, 210), _ => (255, 0, 255),
        }
    }

    #[test]
    fn old_growth_birch_trees_surface_and_final_fix_pass() {
        // 155: half super birch, birch-forest density/vegetation,
        // grass/dirt surface above sea level, underwater floor
        // rules below it.
        assert_eq!(tree_kinds(BIOME_OLD_GROWTH_BIRCH),
                   Some(&["birch", "birch_tall"][..]));
        assert_eq!(tree_attempts(BIOME_OLD_GROWTH_BIRCH), Some(10.0));
        assert_eq!(veg_attempts(BIOME_OLD_GROWTH_BIRCH), 35);
        let mut gen = Gen::new(WORLD_SEED);
        let land = Column { height: 80, biome: BIOME_OLD_GROWTH_BIRCH,
                            temp: 0.6, humid: 0.6 };
        assert_eq!(gen.surface_profile(12345, -54321, land),
                   ("minecraft:grass_block", "minecraft:dirt",
                    gen.surface_profile(12345, -54321, land).2));
        let floor = Column { height: 50, ..land };
        assert_eq!(gen.surface_profile(12346, -54321, floor).0,
                   "minecraft:gravel");
        // Gen::generate already ran features::fix_chunk as its
        // final pass, so a second pass removes nothing.
        for i in 0..6 {
            let mut chunk = generate_chunk(i * 7 - 10, i * 3 + 2, 42);
            assert_eq!(crate::features::fix_chunk(&mut chunk), 0,
                       "chunk {i} still had fixable features");
        }
    }

    #[test]
    fn terrain_continuity_and_biome_patchiness() {
        // Adjacent columns must not cliff-jump everywhere (detail
        // noise is warped and factor-scaled), and quart-resolution
        // biome borders must stay a small share of neighbour pairs.
        let mut gen = Gen::new(WORLD_SEED);
        let (mut pairs, mut diff, mut steep, mut max_jump) = (0u64, 0u64, 0u64, 0i32);
        let mut prev: HashMap<i32, Column> = HashMap::new();
        for z in (-512..512).step_by(4) {
            let mut left: Option<Column> = None;
            for x in (-512..512).step_by(4) {
                let col = gen.column_at(x, z);
                if let Some(l) = left {
                    pairs += 1;
                    if l.biome != col.biome { diff += 1; }
                    let jump = (l.height - col.height).abs();
                    if jump >= 4 { steep += 1; }
                    max_jump = max_jump.max(jump);
                }
                if let Some(u) = prev.get(&x) {
                    pairs += 1;
                    if u.biome != col.biome { diff += 1; }
                }
                prev.insert(x, col);
                left = Some(col);
            }
        }
        let diff_pct = 100.0 * diff as f64 / pairs as f64;
        let steep_pct = 100.0 * steep as f64 / pairs as f64;
        println!("patchiness diff={diff_pct:.2}% steep4={steep_pct:.2}% \
                  max_jump4={max_jump}");
        assert!(diff_pct < 7.5, "biome borders {diff_pct:.2}% of pairs");
        assert!(steep_pct < 5.0, // density-path mountains are steeper (vanilla-like); was 3.5 pre-density
             "4-block jumps {steep_pct:.2}% of pairs");
    }

    #[test]
    fn biome_builder_vanilla_table() {
        // Climate-only selection (height must not matter), vanilla
        // category spot checks: mushroom/deep-ocean/ocean, river
        // valleys, stony shore, peaks, plateau, shattered, swamp.
        let b = |c: [f64; 5]| select_biome(c, 64, 1.0 - (3.0 * c[4].abs() - 2.0).abs());
        assert_eq!(b([0.0, 0.0, -1.1, 0.0, 0.0]), BIOME_MUSHROOM);
        assert_eq!(b([-0.8, 0.0, -0.6, 0.0, 0.0]), BIOME_DEEP_FROZEN_OCEAN);
        assert_eq!(b([0.8, 0.0, -0.3, 0.0, 0.0]), BIOME_WARM_OCEAN);
        assert_eq!(b([0.8, 0.0, -0.6, 0.0, 0.0]), BIOME_WARM_OCEAN);
        // Coast valley (weirdness 0 -> PV -1) is a river.
        assert_eq!(b([0.0, 0.0, -0.15, 0.0, 0.0]), BIOME_RIVER);
        assert_eq!(b([-0.8, 0.0, -0.15, 0.0, 0.0]), BIOME_FROZEN_RIVER);
        // Coast, low erosion, low PV: stony shore.
        assert_eq!(b([0.0, 0.0, -0.15, -0.9, 0.17]), BIOME_STONY_SHORE);
        // Far inland, lowest erosion, peaks PV, cold/dry: jagged/frozen.
        assert_eq!(b([-0.8, -0.8, 0.5, -0.9, -0.667]), BIOME_JAGGED_PEAKS);
        assert_eq!(b([-0.8, -0.8, 0.5, -0.9, 0.667]), BIOME_FROZEN_PEAKS);
        // Far inland plateau, temperate/dry, weird<0: meadow.
        assert_eq!(b([0.0, -0.8, 0.5, -0.3, -0.4]), BIOME_MEADOW);
        // Shattered band E=5, warm/dry, weird>0: windswept savanna.
        assert_eq!(b([0.35, -0.8, 0.1, 0.5, 0.4]), BIOME_WINDSWEPT_SAVANNA);
        // E=6 near-inland valley, temperate: swamp; hot: mangrove.
        assert_eq!(b([0.0, 0.0, 0.0, 0.8, 0.0]), BIOME_SWAMP);
        assert_eq!(b([0.35, 0.0, 0.0, 0.8, 0.0]), BIOME_MANGROVE_SWAMP);
        // Middle table variants by weirdness sign.
        assert_eq!(b([0.0, 0.2, 0.1, 0.2, -0.4]), BIOME_BIRCH_FOREST);
        assert_eq!(b([0.0, 0.2, 0.1, 0.2, 0.4]), BIOME_OLD_GROWTH_BIRCH);
        // Height independence across the whole climate grid sample.
        for ti in -4..=4 { for hi in -4..=4 { for ci in -4..=4 {
            let c = [ti as f64 / 4.0, hi as f64 / 4.0, ci as f64 / 3.0,
                     0.1, 0.3];
            let pv = 1.0 - (3.0 * c[4].abs() - 2.0).abs();
            assert_eq!(select_biome(c, 30, pv), select_biome(c, 200, pv));
            assert!(biome_name(select_biome(c, 64, pv)).is_some());
        } } }
    }

    /// QA dump (ignored): top-down biome + height maps and metrics over
    /// a 2048x2048 region at quart (4-block) resolution, plus trunk
    /// counts over sampled chunks. QA_LABEL env names the outputs in
    /// qa/. Run: QA_LABEL=before cargo test --release qa_dump -- --ignored --nocapture
    #[test]
    #[ignore]
    fn qa_dump_maps() {
        let label = std::env::var("QA_LABEL").unwrap_or_else(|_| "qa".into());
        let (half, step) = (1024i32, 4i32);
        let n = (2 * half / step) as usize;
        let mut gen = Gen::new(WORLD_SEED);
        let mut heights = vec![0i32; n * n];
        let mut biomes = vec![0i32; n * n];
        for iz in 0..n {
            for ix in 0..n {
                let col = gen.column_at(-half + ix as i32 * step,
                                        -half + iz as i32 * step);
                heights[iz * n + ix] = col.height;
                biomes[iz * n + ix] = col.biome;
            }
        }
        std::fs::create_dir_all("qa").unwrap();
        let write_ppm = |name: &str, px: &dyn Fn(usize, usize) -> (u8, u8, u8)| {
            let mut buf = format!("P6\n{n} {n}\n255\n").into_bytes();
            for iz in 0..n { for ix in 0..n {
                let (r, g, b) = px(ix, iz); buf.extend_from_slice(&[r, g, b]);
            } }
            std::fs::write(format!("qa/{label}_{name}.ppm"), buf).unwrap();
        };
        write_ppm("biome", &|ix, iz| biome_color(biomes[iz * n + ix]));
        write_ppm("height", &|ix, iz| {
            let h = heights[iz * n + ix];
            let gx = heights[iz * n + (ix + 1).min(n - 1)] - h;
            let gz = heights[(iz + 1).min(n - 1) * n + ix] - h;
            let shade = (1.0 - (gx + gz) as f64 * 0.06).clamp(0.45, 1.25);
            let (r, g, b): (f64, f64, f64) = if h < SEA_LEVEL {
                let d = ((SEA_LEVEL - h) as f64 / 40.0).clamp(0.0, 1.0);
                (40.0 - 25.0 * d, 90.0 - 45.0 * d, 210.0 - 60.0 * d)
            } else if h < 75 { (120.0, 190.0, 95.0) }
            else if h < 95 { (165.0, 185.0, 100.0) }
            else if h < 120 { (190.0, 165.0, 115.0) }
            else if h < 150 { (165.0, 145.0, 130.0) }
            else if h < 185 { (200.0, 200.0, 205.0) }
            else { (250.0, 250.0, 255.0) };
            ((r * shade).min(255.0) as u8, (g * shade).min(255.0) as u8,
             (b * shade).min(255.0) as u8)
        });
        // metrics
        let (mut diff, mut pairs, mut isolated) = (0u64, 0u64, 0u64);
        let mut slopes: Vec<f64> = Vec::new();
        let (mut land, mut ocean, mut h100, mut h140, mut h180) = (0, 0, 0, 0, 0);
        let mut biome_counts: HashMap<i32, u64> = HashMap::new();
        for iz in 0..n { for ix in 0..n {
            let i = iz * n + ix;
            *biome_counts.entry(biomes[i]).or_default() += 1;
            let h = heights[i];
            if h > SEA_LEVEL { land += 1; } else { ocean += 1; }
            if h > 100 { h100 += 1; } if h > 140 { h140 += 1; }
            if h > 180 { h180 += 1; }
            let mut same = 0;
            for (dx, dz) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                let (jx, jz) = (ix as isize + dx, iz as isize + dz);
                if jx < 0 || jz < 0 || jx >= n as isize || jz >= n as isize {
                    continue;
                }
                if biomes[jz as usize * n + jx as usize] == biomes[i] {
                    same += 1;
                }
            }
            if same == 0 { isolated += 1; }
            if ix + 1 < n {
                pairs += 1;
                if biomes[i] != biomes[i + 1] { diff += 1; }
                slopes.push((heights[i + 1] - h).abs() as f64 / step as f64);
            }
            if iz + 1 < n {
                pairs += 1;
                if biomes[i] != biomes[i + n] { diff += 1; }
                slopes.push((heights[i + n] - h).abs() as f64 / step as f64);
            }
        } }
        slopes.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pct = |v: usize| 100.0 * v as f64 / (n * n) as f64;
        let slope_mean = slopes.iter().sum::<f64>() / slopes.len() as f64;
        let slope_p95 = slopes[(slopes.len() as f64 * 0.95) as usize];
        let slope_p99 = slopes[(slopes.len() as f64 * 0.99) as usize];
        let steep = slopes.iter().filter(|s| **s >= 1.0).count();
        let mut shares: Vec<_> = biome_counts.iter().collect();
        shares.sort_by_key(|(_, c)| std::cmp::Reverse(**c));
        // trunk counts over sampled chunks (log column bases)
        let reg = registry();
        let log_ids: HashSet<i32> = ["minecraft:oak_log", "minecraft:birch_log",
            "minecraft:spruce_log", "minecraft:jungle_log",
            "minecraft:acacia_log", "minecraft:dark_oak_log",
            "minecraft:cherry_log", "minecraft:mangrove_log",
            "minecraft:pale_oak_log"].iter()
            .map(|name| reg.runtime_id(name, &[])).collect();
        let mut gen2 = Gen::new(WORLD_SEED);
        let (mut chunks, mut trunks, mut veg) = (0u64, 0u64, 0u64);
        let mut by_biome: HashMap<i32, (u64, u64)> = HashMap::new();
        for cx in (-48..48).step_by(4) { for cz in (-48..48).step_by(4) {
            let chunk = generate_chunk(cx, cz, WORLD_SEED);
            let center = gen2.column_at(cx * 16 + 8, cz * 16 + 8);
            let mut t = 0u64;
            for lx in 0..16 { for lz in 0..16 {
                for y in (center.height - 4)..(center.height + 40) {
                    let b = chunk.block_at(lx, y, lz);
                    if log_ids.contains(&b)
                        && !log_ids.contains(&chunk.block_at(lx, y - 1, lz)) {
                        t += 1;
                    }
                }
            } }
            chunks += 1; trunks += t;
            let e = by_biome.entry(center.biome).or_default();
            e.0 += 1; e.1 += t;
            let _ = &mut veg;
        } }
        let mut report = format!(
            "label={label} seed={WORLD_SEED} region=2048x2048 step=4\n\
             biome_neighbor_diff_pct={:.2}\n\
             biome_isolated_cells={isolated}\n\
             biome_kinds={}\n\
             land_pct={:.1} ocean_pct={:.1} h>100_pct={:.2} h>140_pct={:.2} h>180_pct={:.2}\n\
             slope_mean={slope_mean:.3} slope_p95={slope_p95:.2} slope_p99={slope_p99:.2} slope>=1_pct={:.2}\n\
             sampled_chunks={chunks} trunks_per_chunk={:.2}\n",
            100.0 * diff as f64 / pairs as f64, biome_counts.len(),
            pct(land), pct(ocean), pct(h100), pct(h140), pct(h180),
            100.0 * steep as f64 / slopes.len() as f64,
            trunks as f64 / chunks as f64);
        for (id, c) in shares.iter().take(18) {
            report += &format!("biome {} {:.1}%\n",
                biome_name(**id).unwrap_or("?"),
                100.0 * **c as f64 / (n * n) as f64);
        }
        let mut tb: Vec<_> = by_biome.iter().collect();
        tb.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
        for (id, (c, t)) in tb.iter().take(14) {
            report += &format!("trunks {} chunks={c} per_chunk={:.1}\n",
                biome_name(**id).unwrap_or("?"), *t as f64 / *c as f64);
        }
        // climate distribution sample
        let mut samples: [Vec<f64>; 5] = Default::default();
        for x in (-1024..1024).step_by(16) {
            for z in (-1024..1024).step_by(16) {
                let c = gen.climate_at(x, z);
                for i in 0..5 { samples[i].push(c[i]); }
            }
        }
        for (i, name) in ["temp", "humid", "cont", "erosion", "weird"]
            .iter().enumerate() {
            let v = &mut samples[i];
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mean = v.iter().sum::<f64>() / v.len() as f64;
            let std = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>()
                / v.len() as f64).sqrt();
            report += &format!(
                "climate {name} mean={mean:.3} std={std:.3} p10={:.3} p50={:.3} p90={:.3}\n",
                v[v.len() / 10], v[v.len() / 2], v[v.len() * 9 / 10]);
        }
        std::fs::write(format!("qa/{label}_metrics.txt"), &report).unwrap();
        println!("{report}");
    }

    /// Benchmark: 100 chunks single-threaded vs rayon parallel.
    /// Run with `-- --nocapture` to see numbers.
    #[test]
    fn bench_100_chunks_single_vs_parallel() {
        let coords: Vec<(i32, i32)> =
            (0..100).map(|i| (i % 10 - 5, i / 10 - 5)).collect();
        // Warm up (registry load, perm cache).
        let _ = generate_chunk(0, 0, WORLD_SEED);
        let t0 = Instant::now();
        let mut checksum: i64 = 0;
        for &(cx, cz) in &coords {
            let c = generate_chunk(cx, cz, WORLD_SEED);
            checksum = checksum.wrapping_add(c.blocks[12345] as i64);
        }
        let single = t0.elapsed();
        let t1 = Instant::now();
        let chunks = generate_chunks(&coords, WORLD_SEED);
        let parallel = t1.elapsed();
        checksum = checksum.wrapping_add(chunks[0].blocks[12345] as i64);
        let threads = rayon::current_num_threads();
        println!("worldgen bench: 100 chunks, {threads} rayon threads, \
                  checksum {checksum}");
        println!("  single:   {:?} ({:.3} ms/chunk)",
                 single, single.as_secs_f64() * 10.0);
        println!("  parallel: {:?} ({:.3} ms/chunk)",
                 parallel, parallel.as_secs_f64() * 10.0);
        println!("  scaling:  {:.2}x",
                 single.as_secs_f64() / parallel.as_secs_f64());
        assert_eq!(chunks.len(), 100);
    }
}

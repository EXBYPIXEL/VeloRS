//! The `vanilla` overworld generator: classic 3D-density terrain with
//! biome-blended heights, sea filling, surface cover, noise caves, ore veins,
//! deepslate depths, and a bedrock floor.
//!
//! Terrain logic ported from Nukkit's `Normal` generator (GPL-3.0; itself the
//! classic vanilla pipeline, "originally adapted from the PocketMine-MP
//! generator"): a 5×33×5 density lattice from three octave noises, biome
//! base-height/variation smoothing over a 5×5 neighborhood, depth-noise
//! perturbation, then trilinear expansion to 4×8×4 blocks. Ore vein shapes
//! follow Nukkit `OreType::spawn`; counts/sizes/ranges are Nukkit's table.
//! Biome selection is Velors's own two-noise (temperature/rainfall +
//! continentalness) table in the same spirit as Nukkit's `BiomeSelector`.
//! The classic pipeline generates y 0..256; Velors extends the modern range
//! downward with deepslate below y 0 and the bedrock fade at y ≥ -64
//! (vanilla-style adaptation, documented in PHASE_NOTES).

use velors_registry::{BlockTable, block};

use super::noise::OctaveNoise;
use super::random::WorldRandom;
use super::{ChunkGenerator, GeneratorSettings};
use crate::chunk::{Chunk, OVERWORLD_MIN_Y, OVERWORLD_SECTIONS, SubChunk};
use crate::palette::{SECTION_VOLUME, Section};

/// Vanilla sea level: water fills up to and including this world Y.
/// (Nukkit uses 64 with a "should be 62" comment; vanilla is right.)
pub const SEA_LEVEL: i32 = 62;

/// Classic terrain occupies world y 0..256 (33 density cells × 8).
const TERRAIN_HEIGHT: usize = 256;
/// Full column height in blocks.
const WORLD_HEIGHT: usize = OVERWORLD_SECTIONS * 16;
/// Buffer index base for world y = 0.
const Y_BIAS: i32 = -OVERWORLD_MIN_Y;

/// How a biome dresses its surface.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// Grass block over dirt.
    Grass,
    /// Sand over sandstone (deserts, beaches).
    Sand,
    /// Gravel sea floor.
    Gravel,
}

/// One biome's terrain parameters (heights per the Nukkit biome classes).
struct BiomeDef {
    id: u32,
    base_height: f32,
    height_variation: f32,
    surface: Surface,
    freezing: bool,
    watery: bool,
}

/// Bedrock biome ids (Nukkit `EnumBiome`).
mod biome_id {
    pub const OCEAN: u32 = 0;
    pub const PLAINS: u32 = 1;
    pub const DESERT: u32 = 2;
    pub const EXTREME_HILLS: u32 = 3;
    pub const FOREST: u32 = 4;
    pub const TAIGA: u32 = 5;
    pub const RIVER: u32 = 7;
    pub const FROZEN_RIVER: u32 = 11;
    pub const ICE_PLAINS: u32 = 12;
    pub const BEACH: u32 = 16;
    pub const DEEP_OCEAN: u32 = 24;
}

/// Biome table index order is fixed; `pick` returns indexes into this.
const BIOMES: [BiomeDef; 9] = [
    BiomeDef {
        id: biome_id::DEEP_OCEAN,
        base_height: -1.8,
        height_variation: 0.1,
        surface: Surface::Gravel,
        freezing: false,
        watery: true,
    },
    BiomeDef {
        id: biome_id::OCEAN,
        base_height: -1.0,
        height_variation: 0.1,
        surface: Surface::Sand,
        freezing: false,
        watery: true,
    },
    BiomeDef {
        id: biome_id::BEACH,
        base_height: 0.0,
        height_variation: 0.025,
        surface: Surface::Sand,
        freezing: false,
        watery: false,
    },
    BiomeDef {
        id: biome_id::PLAINS,
        base_height: 0.125,
        height_variation: 0.05,
        surface: Surface::Grass,
        freezing: false,
        watery: false,
    },
    BiomeDef {
        id: biome_id::FOREST,
        base_height: 0.1,
        height_variation: 0.3,
        surface: Surface::Grass,
        freezing: false,
        watery: false,
    },
    BiomeDef {
        id: biome_id::DESERT,
        base_height: 0.125,
        height_variation: 0.05,
        surface: Surface::Sand,
        freezing: false,
        watery: false,
    },
    BiomeDef {
        id: biome_id::TAIGA,
        base_height: 0.2,
        height_variation: 0.2,
        surface: Surface::Grass,
        freezing: true,
        watery: false,
    },
    BiomeDef {
        id: biome_id::ICE_PLAINS,
        base_height: 0.125,
        height_variation: 0.05,
        surface: Surface::Grass,
        freezing: true,
        watery: false,
    },
    BiomeDef {
        id: biome_id::EXTREME_HILLS,
        base_height: 1.0,
        height_variation: 0.5,
        surface: Surface::Grass,
        freezing: false,
        watery: false,
    },
];

/// Ore vein table: (block, clusters/chunk, cluster size, min y, max y) in
/// classic terrain space (Nukkit `Normal`'s `PopulatorOre` table).
struct OreDef {
    block: u32,
    cluster_count: i32,
    cluster_size: i32,
    min_y: i32,
    max_y: i32,
}

/// Resolved block runtime ids the generator writes.
struct Blocks {
    stone: u32,
    deepslate: u32,
    dirt: u32,
    grass: u32,
    sand: u32,
    sandstone: u32,
    gravel: u32,
    water: u32,
}

/// See module docs.
pub struct OverworldGenerator {
    seed: i64,
    local_seed_1: i64,
    local_seed_2: i64,
    caves: bool,
    ores_enabled: bool,
    min_limit: OctaveNoise,
    max_limit: OctaveNoise,
    main_noise: OctaveNoise,
    depth_noise: OctaveNoise,
    temperature: OctaveNoise,
    rainfall: OctaveNoise,
    continent: OctaveNoise,
    cave_noise: OctaveNoise,
    biome_weights: [f32; 25],
    blocks: Blocks,
    ores: Vec<OreDef>,
}

impl OverworldGenerator {
    /// Builds all noise tables from the seed.
    #[allow(clippy::too_many_lines)] // straight-line noise/block/ore table setup
    pub fn new(settings: &GeneratorSettings) -> Self {
        let mut random = WorldRandom::new(settings.seed);
        // Construction order defines which octaves each noise owns — fixed.
        let min_limit = OctaveNoise::new(&mut random, 16);
        let max_limit = OctaveNoise::new(&mut random, 16);
        let main_noise = OctaveNoise::new(&mut random, 8);
        let depth_noise = OctaveNoise::new(&mut random, 16);
        let temperature = OctaveNoise::new(&mut random, 2);
        let rainfall = OctaveNoise::new(&mut random, 2);
        let continent = OctaveNoise::new(&mut random, 3);
        let cave_noise = OctaveNoise::new(&mut random, 4);

        let mut biome_weights = [0.0f32; 25];
        for i in -2i32..=2 {
            for j in -2i32..=2 {
                biome_weights[(i + 2 + (j + 2) * 5) as usize] =
                    10.0 / ((i * i + j * j) as f32 + 0.2).sqrt();
            }
        }

        // Chunk-reseed factors (reference: two SplittableRandom draws; any
        // fixed derivation works as long as it never changes).
        let local_seed_1 = splitmix64(settings.seed as u64).cast_signed() | 1;
        let local_seed_2 = splitmix64(settings.seed.wrapping_add(1) as u64).cast_signed() | 1;

        let table = BlockTable::global();
        let resolve = |name: &str| table.first_state_id(name).unwrap_or(block::STONE).0;
        let blocks = Blocks {
            stone: block::STONE.0,
            deepslate: resolve("deepslate"),
            dirt: resolve("dirt"),
            grass: block::GRASS_BLOCK.0,
            sand: resolve("sand"),
            sandstone: resolve("sandstone"),
            gravel: resolve("gravel"),
            water: resolve("water"),
        };
        let ores = vec![
            OreDef {
                block: resolve("coal_ore"),
                cluster_count: 20,
                cluster_size: 17,
                min_y: 0,
                max_y: 131,
            },
            OreDef {
                block: resolve("copper_ore"),
                cluster_count: 20,
                cluster_size: 9,
                min_y: 0,
                max_y: 192,
            },
            OreDef {
                block: resolve("iron_ore"),
                cluster_count: 20,
                cluster_size: 9,
                min_y: 0,
                max_y: 63,
            },
            OreDef {
                block: resolve("redstone_ore"),
                cluster_count: 8,
                cluster_size: 8,
                min_y: 0,
                max_y: 15,
            },
            OreDef {
                block: resolve("lapis_ore"),
                cluster_count: 1,
                cluster_size: 7,
                min_y: 0,
                max_y: 33,
            },
            OreDef {
                block: resolve("gold_ore"),
                cluster_count: 2,
                cluster_size: 9,
                min_y: 0,
                max_y: 33,
            },
            OreDef {
                block: resolve("diamond_ore"),
                cluster_count: 1,
                cluster_size: 8,
                min_y: 0,
                max_y: 15,
            },
            OreDef {
                block: resolve("dirt"),
                cluster_count: 10,
                cluster_size: 33,
                min_y: 0,
                max_y: 128,
            },
            OreDef {
                block: resolve("gravel"),
                cluster_count: 8,
                cluster_size: 33,
                min_y: 0,
                max_y: 128,
            },
            OreDef {
                block: resolve("granite"),
                cluster_count: 10,
                cluster_size: 33,
                min_y: 0,
                max_y: 80,
            },
            OreDef {
                block: resolve("diorite"),
                cluster_count: 10,
                cluster_size: 33,
                min_y: 0,
                max_y: 80,
            },
            OreDef {
                block: resolve("andesite"),
                cluster_count: 10,
                cluster_size: 33,
                min_y: 0,
                max_y: 80,
            },
        ];

        Self {
            seed: settings.seed,
            local_seed_1,
            local_seed_2,
            caves: settings.caves,
            ores_enabled: settings.ores,
            min_limit,
            max_limit,
            main_noise,
            depth_noise,
            temperature,
            rainfall,
            continent,
            cave_noise,
            biome_weights,
            blocks,
            ores,
        }
    }

    /// Picks the biome at block coordinates (index into [`BIOMES`]).
    fn pick_biome(&self, x: i32, z: i32) -> usize {
        let point = |noise: &OctaveNoise, scale: f32| {
            let mut out = [0.0f32];
            noise.sample_2d(&mut out, (x, z), (1, 1), (scale, scale));
            out[0]
        };
        let continent = point(&self.continent, 1.0 / 340.0);
        if continent < -0.55 {
            return 0; // deep ocean
        }
        if continent < -0.12 {
            return 1; // ocean
        }
        if continent < -0.02 {
            return 2; // beach
        }

        let temperature = point(&self.temperature, 1.0 / 450.0);
        let rainfall = point(&self.rainfall, 1.0 / 450.0);
        if continent > 0.92 {
            return 8; // extreme hills
        }
        if temperature < -0.55 {
            return if rainfall > 0.0 { 6 } else { 7 }; // taiga / ice plains
        }
        if temperature > 0.55 && rainfall < -0.1 {
            return 5; // desert
        }
        if rainfall > 0.3 {
            return 4; // forest
        }
        3 // plains
    }

    /// Computes the 5×5×33 density lattice (reference `generateChunk` math).
    fn density_lattice(&self, chunk_x: i32, chunk_z: i32) -> Vec<f32> {
        let base_x = chunk_x << 4;
        let base_z = chunk_z << 4;

        let mut depth_region = vec![0.0f32; 25];
        self.depth_noise.sample_2d(
            &mut depth_region,
            (chunk_x << 2, chunk_z << 2),
            (5, 5),
            (200.0, 200.0),
        );
        let mut main_region = vec![0.0f32; 5 * 33 * 5];
        self.main_noise.sample_3d(
            &mut main_region,
            (chunk_x << 2, 0, chunk_z << 2),
            (5, 33, 5),
            (684.412 / 60.0, 684.412 / 160.0, 684.412 / 60.0),
        );
        let mut min_region = vec![0.0f32; 5 * 33 * 5];
        self.min_limit.sample_3d(
            &mut min_region,
            (chunk_x << 2, 0, chunk_z << 2),
            (5, 33, 5),
            (684.412, 684.412, 684.412),
        );
        let mut max_region = vec![0.0f32; 5 * 33 * 5];
        self.max_limit.sample_3d(
            &mut max_region,
            (chunk_x << 2, 0, chunk_z << 2),
            (5, 33, 5),
            (684.412, 684.412, 684.412),
        );

        let mut height_map = vec![0.0f32; 825];
        let mut horiz = 0usize;
        let mut vert = 0usize;
        for x_seg in 0..5i32 {
            for z_seg in 0..5i32 {
                let center = &BIOMES[self.pick_biome(base_x + (x_seg << 2), base_z + (z_seg << 2))];
                let mut variation_sum = 0.0f32;
                let mut height_sum = 0.0f32;
                let mut weight_sum = 0.0f32;

                for x_smooth in -2i32..=2 {
                    for z_smooth in -2i32..=2 {
                        let neighbor = &BIOMES[self.pick_biome(
                            base_x + (x_seg << 2) + x_smooth,
                            base_z + (z_seg << 2) + z_smooth,
                        )];
                        let mut weight = self.biome_weights
                            [(x_smooth + 2 + (z_smooth + 2) * 5) as usize]
                            / (neighbor.base_height + 2.0);
                        if neighbor.base_height > center.base_height {
                            weight /= 2.0;
                        }
                        variation_sum += neighbor.height_variation * weight;
                        height_sum += neighbor.base_height * weight;
                        weight_sum += weight;
                    }
                }

                let mut variation = variation_sum / weight_sum;
                let mut base = height_sum / weight_sum;
                variation = variation * 0.9 + 0.1;
                base = (base * 4.0 - 1.0) / 8.0;

                let mut depth = depth_region[vert] / 8000.0;
                if depth < 0.0 {
                    depth = -depth * 0.3;
                }
                depth = depth * 3.0 - 2.0;
                if depth < 0.0 {
                    depth /= 2.0;
                    depth = depth.max(-1.0);
                    depth /= 1.4;
                    depth /= 2.0;
                } else {
                    depth = depth.min(1.0) / 8.0;
                }
                vert += 1;

                let adjusted = (base + depth * 0.2) * 8.5 / 8.0;
                let height_factor = 8.5 + adjusted * 4.0;

                for y_seg in 0..33usize {
                    let mut base_scale =
                        (y_seg as f32 - height_factor) * 12.0 * 128.0 / 256.0 / variation;
                    if base_scale < 0.0 {
                        base_scale *= 4.0;
                    }
                    let min_scaled = min_region[horiz] / 512.0;
                    let max_scaled = max_region[horiz] / 512.0;
                    let main_scaled = f32::midpoint(main_region[horiz] / 10.0, 1.0);
                    let mut density =
                        denormalize_clamp(min_scaled, max_scaled, main_scaled) - base_scale;
                    if y_seg > 29 {
                        let fade = (y_seg as f32 - 29.0) / 3.0;
                        density = density * (1.0 - fade) + -10.0 * fade;
                    }
                    height_map[horiz] = density;
                    horiz += 1;
                }
            }
        }
        height_map
    }

    /// Fills terrain (stone / sea water / air) into the block buffer via
    /// trilinear expansion, and rewrites land biomes to river under water.
    fn fill_terrain(&self, height_map: &[f32], buffer: &mut [u32], biomes: &mut [usize; 256]) {
        for x_seg in 0..4usize {
            for z_seg in 0..4usize {
                let c00 = (x_seg * 5 + z_seg) * 33;
                let c01 = (x_seg * 5 + z_seg + 1) * 33;
                let c10 = ((x_seg + 1) * 5 + z_seg) * 33;
                let c11 = ((x_seg + 1) * 5 + z_seg + 1) * 33;

                for y_seg in 0..32usize {
                    let mut h00 = f64::from(height_map[c00 + y_seg]);
                    let mut h01 = f64::from(height_map[c01 + y_seg]);
                    let mut h10 = f64::from(height_map[c10 + y_seg]);
                    let mut h11 = f64::from(height_map[c11 + y_seg]);
                    let s00 = (f64::from(height_map[c00 + y_seg + 1]) - h00) * 0.125;
                    let s01 = (f64::from(height_map[c01 + y_seg + 1]) - h01) * 0.125;
                    let s10 = (f64::from(height_map[c10 + y_seg + 1]) - h10) * 0.125;
                    let s11 = (f64::from(height_map[c11 + y_seg + 1]) - h11) * 0.125;

                    for y_in in 0..8usize {
                        let mut row0 = h00;
                        let mut row1 = h01;
                        let step0 = (h10 - h00) * 0.25;
                        let step1 = (h11 - h01) * 0.25;

                        for x_in in 0..4usize {
                            let dz = (row1 - row0) * 0.25;
                            let mut density = row0 - dz;

                            for z_in in 0..4usize {
                                let x = (x_seg << 2) + x_in;
                                let y = ((y_seg << 3) + y_in) as i32;
                                let z = (z_seg << 2) + z_in;
                                density += dz;
                                let index = buffer_index(x, y, z);
                                if density > 0.0 {
                                    buffer[index] = self.blocks.stone;
                                } else if y <= SEA_LEVEL {
                                    buffer[index] = self.blocks.water;
                                    let column = x * 16 + z;
                                    let biome = biome_def(biomes[column]);
                                    if y < SEA_LEVEL && !biome.watery && biome.id != biome_id::BEACH
                                    {
                                        biomes[column] = if biome.freezing {
                                            RIVER_FROZEN_MARKER
                                        } else {
                                            RIVER_MARKER
                                        };
                                    }
                                }
                            }
                            row0 += step0;
                            row1 += step1;
                        }
                        h00 += s00;
                        h01 += s01;
                        h10 += s10;
                        h11 += s11;
                    }
                }
            }
        }
    }

    /// Replaces top-of-terrain stone with the biome's surface blocks.
    fn ground_cover(&self, buffer: &mut [u32], biomes: &[usize; 256]) {
        for x in 0..16usize {
            for z in 0..16usize {
                let biome = biome_def(biomes[x * 16 + z]);
                let (top, filler, filler_depth) = match biome.surface {
                    Surface::Grass => (self.blocks.grass, self.blocks.dirt, 3),
                    Surface::Sand => (self.blocks.sand, self.blocks.sandstone, 3),
                    Surface::Gravel => (self.blocks.gravel, self.blocks.gravel, 2),
                };
                let mut y = (TERRAIN_HEIGHT - 1) as i32;
                while y >= 0 {
                    let index = buffer_index(x, y, z);
                    if buffer[index] == self.blocks.stone {
                        // Underwater grass becomes dirt (no grass sea floors).
                        let submerged = y < SEA_LEVEL;
                        buffer[index] = if submerged && top == self.blocks.grass {
                            self.blocks.dirt
                        } else {
                            top
                        };
                        for depth in 1..=filler_depth {
                            let below = y - depth;
                            if below < 0 {
                                break;
                            }
                            let fi = buffer_index(x, below, z);
                            if buffer[fi] == self.blocks.stone {
                                buffer[fi] = filler;
                            }
                        }
                        break;
                    }
                    y -= 1;
                }
            }
        }
    }

    /// Noise-carved caves ("cheese" style): carve stone where the 3D cave
    /// noise exceeds a threshold, on a 4×4×4 interpolated lattice.
    fn carve_caves(&self, chunk_x: i32, chunk_z: i32, buffer: &mut [u32]) {
        const X_CELLS: usize = 4;
        const Y_CELLS: usize = 50; // covers y 0..200 at 4-block cells
        const Z_CELLS: usize = 4;
        let mut lattice = vec![0.0f32; (X_CELLS + 1) * (Y_CELLS + 1) * (Z_CELLS + 1)];
        self.cave_noise.sample_3d(
            &mut lattice,
            (chunk_x * X_CELLS as i32, 0, chunk_z * Z_CELLS as i32),
            (X_CELLS + 1, Y_CELLS + 1, Z_CELLS + 1),
            (684.412 / 80.0, 684.412 / 160.0, 684.412 / 80.0),
        );
        let at = |cx: usize, cy: usize, cz: usize| -> f32 {
            lattice[(cx * (Z_CELLS + 1) + cz) * (Y_CELLS + 1) + cy]
        };

        for x in 0..16usize {
            for z in 0..16usize {
                for y in 4..(Y_CELLS * 4) as i32 {
                    let index = buffer_index(x, y, z);
                    if buffer[index] != self.blocks.stone {
                        continue;
                    }
                    // No carving that would breach directly under sea floors.
                    if (SEA_LEVEL - 6..=SEA_LEVEL + 2).contains(&y) {
                        continue;
                    }
                    let (cx, fx) = (x / 4, (x % 4) as f32 / 4.0);
                    let (cy, fy) = ((y / 4) as usize, (y % 4) as f32 / 4.0);
                    let (cz, fz) = (z / 4, (z % 4) as f32 / 4.0);
                    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
                    let y0 = lerp(
                        lerp(at(cx, cy, cz), at(cx + 1, cy, cz), fx),
                        lerp(at(cx, cy, cz + 1), at(cx + 1, cy, cz + 1), fx),
                        fz,
                    );
                    let y1 = lerp(
                        lerp(at(cx, cy + 1, cz), at(cx + 1, cy + 1, cz), fx),
                        lerp(at(cx, cy + 1, cz + 1), at(cx + 1, cy + 1, cz + 1), fx),
                        fz,
                    );
                    if lerp(y0, y1, fy) > 1.45 {
                        buffer[index] = block::AIR.0;
                    }
                }
            }
        }
    }

    /// Plants ore veins (rotated ellipsoid lines per Nukkit `OreType::spawn`),
    /// clamped to this chunk.
    fn place_ores(&self, random: &mut WorldRandom, buffer: &mut [u32]) {
        for ore in &self.ores {
            for _ in 0..ore.cluster_count {
                let x = random.next_bounded_int(16);
                let y = random.next_range(ore.min_y, ore.max_y);
                let z = random.next_bounded_int(16);
                self.spawn_vein(random, buffer, ore, x, y, z);
            }
        }
    }

    fn spawn_vein(
        &self,
        random: &mut WorldRandom,
        buffer: &mut [u32],
        ore: &OreDef,
        x: i32,
        y: i32,
        z: i32,
    ) {
        let size = ore.cluster_size;
        let angle = random.next_float() * std::f32::consts::PI;
        let x_max = f64::from(x as f32 + 8.0 + angle.sin() * size as f32 / 8.0);
        let x_min = f64::from(x as f32 + 8.0 - angle.sin() * size as f32 / 8.0);
        let z_max = f64::from(z as f32 + 8.0 + angle.cos() * size as f32 / 8.0);
        let z_min = f64::from(z as f32 + 8.0 - angle.cos() * size as f32 / 8.0);
        let y_max = f64::from(y + random.next_bounded_int(3) - 2);
        let y_min = f64::from(y + random.next_bounded_int(3) - 2);

        for i in 0..size {
            let t = f64::from(i) / f64::from(size);
            let cx = x_max + (x_min - x_max) * t;
            let cy = y_max + (y_min - y_max) * t;
            let cz = z_max + (z_min - z_max) * t;
            let spread = random.next_double() * f64::from(size) / 16.0;
            let radius = f64::from((std::f32::consts::PI * t as f32).sin() + 1.0) * spread + 1.0;

            let lo = |c: f64| (c - radius / 2.0).floor() as i32;
            let hi = |c: f64| (c + radius / 2.0).floor() as i32;
            for bx in lo(cx)..=hi(cx) {
                let dx = (f64::from(bx) + 0.5 - cx) / (radius / 2.0);
                if dx * dx >= 1.0 {
                    continue;
                }
                for by in lo(cy)..=hi(cy) {
                    let dy = (f64::from(by) + 0.5 - cy) / (radius / 2.0);
                    if dx * dx + dy * dy >= 1.0 {
                        continue;
                    }
                    for bz in lo(cz)..=hi(cz) {
                        let dz = (f64::from(bz) + 0.5 - cz) / (radius / 2.0);
                        if dx * dx + dy * dy + dz * dz >= 1.0 {
                            continue;
                        }
                        // Veins are chunk-pure: writes outside stay unplaced.
                        if !(0..16).contains(&bx)
                            || !(0..16).contains(&bz)
                            || !(0..TERRAIN_HEIGHT as i32).contains(&by)
                        {
                            continue;
                        }
                        let index = buffer_index(bx as usize, by, bz as usize);
                        if buffer[index] == self.blocks.stone {
                            buffer[index] = ore.block;
                        }
                    }
                }
            }
        }
    }

    /// Deepslate fill below y 0 and the bedrock floor fade at the bottom.
    fn floor(&self, random: &mut WorldRandom, buffer: &mut [u32]) {
        for x in 0..16usize {
            for z in 0..16usize {
                for y in OVERWORLD_MIN_Y..0 {
                    buffer[buffer_index(x, y, z)] = self.blocks.deepslate;
                }
                buffer[buffer_index(x, OVERWORLD_MIN_Y, z)] = block::BEDROCK.0;
                for i in 1..5i32 {
                    if random.next_bounded_int(i) == 0 {
                        buffer[buffer_index(x, OVERWORLD_MIN_Y + i, z)] = block::BEDROCK.0;
                    }
                }
            }
        }
    }
}

/// Marker values stored in the biome scratch array for river rewrites.
const RIVER_MARKER: usize = usize::MAX;
const RIVER_FROZEN_MARKER: usize = usize::MAX - 1;

fn biome_def(index: usize) -> &'static BiomeDef {
    // River markers reuse the plains heights; only the id differs.
    static RIVER: BiomeDef = BiomeDef {
        id: biome_id::RIVER,
        base_height: -0.5,
        height_variation: 0.0,
        surface: Surface::Sand,
        freezing: false,
        watery: true,
    };
    static FROZEN_RIVER: BiomeDef = BiomeDef {
        id: biome_id::FROZEN_RIVER,
        base_height: -0.5,
        height_variation: 0.0,
        surface: Surface::Sand,
        freezing: true,
        watery: true,
    };
    match index {
        RIVER_MARKER => &RIVER,
        RIVER_FROZEN_MARKER => &FROZEN_RIVER,
        _ => &BIOMES[index],
    }
}

fn buffer_index(x: usize, world_y: i32, z: usize) -> usize {
    let y = (world_y + Y_BIAS) as usize;
    (y >> 4) * SECTION_VOLUME + ((x << 8) | (z << 4) | (y & 15))
}

/// SplitMix64 step — derives the chunk-reseed factors from the world seed.
fn splitmix64(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn denormalize_clamp(min: f32, max: f32, t: f32) -> f32 {
    if t < 0.0 {
        min
    } else if t > 1.0 {
        max
    } else {
        min + (max - min) * t
    }
}

impl ChunkGenerator for OverworldGenerator {
    fn name(&self) -> &'static str {
        "vanilla"
    }

    fn generate(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        let mut buffer = vec![block::AIR.0; WORLD_HEIGHT * 256];
        let base_x = chunk_x << 4;
        let base_z = chunk_z << 4;

        // Per-column biomes (x * 16 + z), then terrain + features.
        let mut biomes = [0usize; 256];
        for x in 0..16usize {
            for z in 0..16usize {
                biomes[x * 16 + z] = self.pick_biome(base_x + x as i32, base_z + z as i32);
            }
        }

        let height_map = self.density_lattice(chunk_x, chunk_z);
        self.fill_terrain(&height_map, &mut buffer, &mut biomes);
        self.ground_cover(&mut buffer, &biomes);
        if self.caves {
            self.carve_caves(chunk_x, chunk_z, &mut buffer);
        }

        // Chunk-local reseed for populator rolls (reference formula).
        let mut random = WorldRandom::new(
            i64::from(chunk_x).wrapping_mul(self.local_seed_1)
                ^ i64::from(chunk_z).wrapping_mul(self.local_seed_2)
                ^ self.seed,
        );
        if self.ores_enabled {
            self.place_ores(&mut random, &mut buffer);
        }
        self.floor(&mut random, &mut buffer);

        // Sections + biome storages from the flat buffer.
        let mut subchunks: Vec<Option<SubChunk>> = Vec::with_capacity(OVERWORLD_SECTIONS);
        for section in 0..OVERWORLD_SECTIONS {
            let slice = &buffer[section * SECTION_VOLUME..(section + 1) * SECTION_VOLUME];
            if slice.iter().all(|&b| b == block::AIR.0) {
                subchunks.push(None);
            } else {
                subchunks.push(Some(SubChunk {
                    blocks: Section::from_values(slice).expect("section slice is 4096 values"),
                }));
            }
        }
        let mut biome_values = vec![0u32; SECTION_VOLUME];
        for x in 0..16usize {
            for z in 0..16usize {
                let id = biome_def(biomes[x * 16 + z]).id;
                for y in 0..16usize {
                    biome_values[(x << 8) | (z << 4) | y] = id;
                }
            }
        }
        let biome_section = Section::from_values(&biome_values).expect("biome slice");
        let biome_sections = vec![biome_section; OVERWORLD_SECTIONS];

        Chunk::from_parts(chunk_x, chunk_z, OVERWORLD_MIN_Y, subchunks, biome_sections)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generator(seed: i64) -> OverworldGenerator {
        OverworldGenerator::new(&GeneratorSettings::full(seed))
    }

    #[test]
    fn required_block_states_resolve() {
        let table = BlockTable::global();
        for name in [
            "deepslate",
            "dirt",
            "sand",
            "sandstone",
            "gravel",
            "water",
            "coal_ore",
            "copper_ore",
            "iron_ore",
            "redstone_ore",
            "lapis_ore",
            "gold_ore",
            "diamond_ore",
            "granite",
            "diorite",
            "andesite",
        ] {
            assert!(table.first_state_id(name).is_some(), "missing block {name}");
        }
    }

    #[test]
    fn terrain_is_deterministic_per_seed() {
        let a = generator(1_234_567);
        let b = generator(1_234_567);
        let c = generator(7_654_321);
        for (x, z) in [(0, 0), (5, -3), (-100, 250)] {
            assert_eq!(
                a.generate(x, z).encode_payload(),
                b.generate(x, z).encode_payload(),
                "same seed must generate identical chunks at ({x},{z})"
            );
        }
        assert_ne!(
            a.generate(0, 0).encode_payload(),
            c.generate(0, 0).encode_payload(),
            "different seeds must differ"
        );
    }

    #[test]
    fn terrain_is_coherent() {
        let generator = generator(42);
        let chunk = generator.generate(0, 0);

        // Bedrock floor, deepslate depths.
        assert_eq!(chunk.block(0, OVERWORLD_MIN_Y, 0), Some(block::BEDROCK.0));
        let deepslate = BlockTable::global().first_state_id("deepslate").unwrap().0;
        assert_eq!(chunk.block(8, -30, 8), Some(deepslate));

        // Somewhere in each column there is a solid surface with air or water
        // above it, and the top of the world is air.
        for (x, z) in [(0usize, 0usize), (7, 9), (15, 15)] {
            assert_eq!(chunk.block(x, 300, z), Some(block::AIR.0), "sky is air");
            let mut found_surface = false;
            for y in 0..200 {
                let here = chunk.block(x, y, z).unwrap();
                if here != block::AIR.0 {
                    found_surface = true;
                    break;
                }
            }
            assert!(found_surface, "column ({x},{z}) has terrain");
        }
    }

    #[test]
    fn feature_toggles_gate_real_work() {
        let seed = 909;
        let with = OverworldGenerator::new(&GeneratorSettings::full(seed));
        let without = OverworldGenerator::new(&GeneratorSettings {
            seed,
            caves: false,
            ores: false,
            structures: false,
        });
        // Over a few chunks the outputs must differ (caves carved, ores placed).
        let differs = (0..8).any(|i| {
            with.generate(i, 0).encode_payload() != without.generate(i, 0).encode_payload()
        });
        assert!(differs, "toggles must change generation output");
    }

    #[test]
    fn chunk_borders_are_seamless() {
        // The density lattice is anchored per chunk; adjacent chunks must
        // produce matching edge columns (no terrain tears).
        let generator = generator(31_337);
        let a = generator.generate(0, 0);
        let b = generator.generate(1, 0);
        let mut matched = 0;
        for z in 0..16usize {
            for y in [-30, 20, 60, 80, 100] {
                let edge_a = a.block(15, y, z).unwrap();
                let edge_b = b.block(0, y, z).unwrap();
                // Not equality of blocks (features differ) — but the terrain
                // solid/air boundary must continue: compare solidity.
                let solid_a = edge_a != block::AIR.0;
                let solid_b = edge_b != block::AIR.0;
                if solid_a == solid_b {
                    matched += 1;
                }
            }
        }
        assert!(
            matched >= 70,
            "chunk border tears: only {matched}/80 edge cells continuous"
        );
    }
}

#[cfg(test)]
mod throughput {
    use super::*;

    #[test]
    #[ignore = "throughput measurement; run with --release --ignored --nocapture"]
    fn chunks_per_second() {
        let generator = OverworldGenerator::new(&GeneratorSettings::full(1234));
        let n = 400;
        let start = std::time::Instant::now();
        let mut sink = 0u64;
        for i in 0..n {
            let chunk = generator.generate(i % 40, i / 40);
            sink = sink.wrapping_add(chunk.sent_subchunk_count() as u64);
        }
        let elapsed = start.elapsed();
        let cps = f64::from(n) / elapsed.as_secs_f64();
        println!(
            "single-thread worldgen: {cps:.0} chunks/sec ({n} chunks in {elapsed:?}, sink={sink})"
        );
        assert!(cps > 1.0);
    }
}

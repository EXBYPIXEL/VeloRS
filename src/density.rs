//! Vanilla overworld density engine: `depth`, `sloped_cheese`,
//! `base_3d_noise` (old blended noise), `final_density` including the
//! density-cave terms, and the 1.21 preliminary-surface-level scan.
//!
//! Sources, in order of authority for this file:
//! - `NOISE_RESEARCH.md` section 9 (composition, constants, scan) and
//!   sections 4-8 (NormalNoise parameters, smeared ImprovedNoise,
//!   float32 spline evaluation, shift/climate wiring).
//! - The published vanilla datapack density-function trees for
//!   `overworld/final_density`, `overworld/caves/{entrances,noodle,
//!   pillars,spaghetti_2d,spaghetti_2d_thickness_modulator,
//!   spaghetti_roughness_function}` and the matching `noise/*`
//!   parameters, translated from the newer schema names
//!   (`cache`/`upscale`/`gradient`/`noise`) to their 1.21 equivalents
//!   (`cache`/`interpolated`/`y_clamped_gradient`/unshifted noise).
//!   Caveat: the local datapack copy is a 26.x snapshot whose values
//!   were cross-checked against 1.21 where checked (see
//!   `NOISE_RESEARCH.md`); the cave trees are assumed unchanged from
//!   1.21 and still need a BDS diff to confirm.
//! - Architecture (density graph evaluated at 4x8x4 cell corners,
//!   flat-cached per-column spline values, router-style roots) follows
//!   the Horizon study in `HORIZON_RESEARCH.md`. No Horizon code was
//!   copied; this is an independent implementation of the vanilla
//!   algorithm. Horizon is LGPL-3.0-or-later, as is velors; see
//!   `THIRD_PARTY_NOTICES.md` and `LICENSE`.
//!
//! Wired into generation (0.6.1): `worldgen::Gen` holds the shared
//! per-seed engine ([`density_for_seed`]); `column_at` heights come
//! from [`DensityEngine::surface_height`], `chunk_columns` and the
//! chunk fill use one [`ChunkDensity`] grid per chunk (solid iff
//! density > 0, so cheese/spaghetti/noodle caves and overhangs are
//! real terrain, not a heightfield), and cave-biome depth uses the
//! density column offset. Beardifier is still 0: structures stamp
//! after terrain instead of feeding density (known gap).

use crate::terrain_splines::*;
use crate::vanilla_noise::{Climate, NormalNoise, Splitter, Xoroshiro};
use std::collections::HashMap;
use std::sync::Arc;

pub const MIN_Y: i32 = -64;
pub const MAX_Y: i32 = 319;
/// NoiseChunk interpolation cell size (blocks): 4 x 8 x 4.
pub const CELL_XZ: i32 = 4;
pub const CELL_Y: i32 = 8;

// ------------------------------------------------------------ helpers

#[inline]
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}

/// Vanilla `Mth.lerp(delta, start, end)`.
#[inline]
fn lerp(delta: f64, start: f64, end: f64) -> f64 {
    start + delta * (end - start)
}

#[inline]
fn quarter_negative(v: f64) -> f64 {
    if v < 0.0 { v / 4.0 } else { v }
}

#[inline]
fn half_negative(v: f64) -> f64 {
    if v < 0.0 { v / 2.0 } else { v }
}

/// Vanilla `squeeze` density function.
#[inline]
pub fn squeeze(v: f64) -> f64 {
    let c = clamp(v, -1.0, 1.0);
    c / 2.0 - c * c * c / 24.0
}

/// `y_clamped_gradient(from_y, to_y, from_value, to_value)` at `y`.
#[inline]
fn gradient_y(y: i32, from_y: i32, to_y: i32, from_value: f64, to_value: f64) -> f64 {
    let t = clamp(
        (y - from_y) as f64 / (to_y - from_y) as f64,
        0.0,
        1.0,
    );
    lerp(t, from_value, to_value)
}

/// Bottom/top density slides shared by `final_density` and
/// `initial_density_without_jaggedness`: toward 0.1171875 over
/// y -64..-40, toward -0.078125 over y 240..256.
#[inline]
pub fn slide(y: i32, core: f64) -> f64 {
    lerp(
        gradient_y(y, -64, -40, 0.0, 1.0),
        0.1171875,
        lerp(gradient_y(y, 240, 256, 1.0, 0.0), -0.078125, core),
    )
}

/// `range_choice` membership: `min_inclusive <= v < max_exclusive`.
#[inline]
fn in_range(v: f64, min_inclusive: f64, max_exclusive: f64) -> bool {
    v >= min_inclusive && v < max_exclusive
}

/// Index selected by `interval_select`: first threshold above the
/// input wins; at/above the last threshold selects the last function.
fn interval_index(input: f64, thresholds: &[f64]) -> usize {
    thresholds.iter().position(|&t| input < t).unwrap_or(thresholds.len())
}

// ------------------------------------------------- float32 splines
//
// `terrain_splines::eval_spline` evaluates the same tables in f64
// with the textbook Hermite basis. Vanilla 1.21 evaluates splines in
// float32 with the lerp form below (NOISE_RESEARCH.md section 8);
// the difference is small but feeds offset/factor/jaggedness
// everywhere, so the density engine uses the f32-exact form. The
// tables store f64 widenings of the original f32 JSON values, so
// casting back recovers them exactly.

/// Evaluate a `terrain_splines` node tree the vanilla way: all
/// arithmetic in f32, coordinate cast to f32, result widened to f64.
/// `coords` is `[continents, erosion, ridges, ridges_folded]`.
pub fn eval_spline_f32(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    node: usize,
    coords: [f64; 4],
) -> f64 {
    eval_spline_f32_inner(nodes, node, coords) as f64
}

fn eval_spline_f32_inner(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    node: usize,
    coords: [f64; 4],
) -> f32 {
    let (coord, pts) = nodes[node];
    let t = coords[coord] as f32;
    let value = |p: &(f64, f64, f64, i32)| -> f32 {
        if p.3 >= 0 {
            eval_spline_f32_inner(nodes, p.3 as usize, coords)
        } else {
            p.2 as f32
        }
    };
    // i = last index with location_i <= t
    let mut i: i32 = -1;
    for (k, p) in pts.iter().enumerate() {
        if (p.0 as f32) <= t {
            i = k as i32;
        } else {
            break;
        }
    }
    let last = pts.len() - 1;
    if i < 0 || i as usize == last {
        let p = if i < 0 { &pts[0] } else { &pts[last] };
        let v = value(p);
        if p.1 == 0.0 {
            v
        } else {
            v + (p.1 as f32) * (t - p.0 as f32)
        }
    } else {
        let (p1, p2) = (&pts[i as usize], &pts[i as usize + 1]);
        let (x1, x2) = (p1.0 as f32, p2.0 as f32);
        let (y1, y2) = (value(p1), value(p2));
        let (d1, d2) = (p1.1 as f32, p2.1 as f32);
        let u = (t - x1) / (x2 - x1);
        let a = d1 * (x2 - x1) - (y2 - y1);
        let b = -d2 * (x2 - x1) + (y2 - y1);
        let lerp32 = |d: f32, s: f32, e: f32| s + d * (e - s);
        lerp32(u, y1, y2) + u * (1.0 - u) * lerp32(u, a, b)
    }
}

// ------------------------------------------- old blended noise
//
// `vanilla_noise::ImprovedNoise` keeps its permutation/offsets
// private and only exposes the plain sample, so the smeared variant
// needed by blended noise is re-implemented here from the same
// published construction (NOISE_RESEARCH.md sections 5-6, 9). If
// `vanilla_noise` later exposes a smeared sample, delete this copy.

const GRAD: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [0.0, 1.0, -1.0], [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0], [0.0, -1.0, 1.0], [-1.0, 1.0, 0.0], [0.0, -1.0, -1.0],
];

fn wrap(x: f64) -> f64 {
    if (-16777216.0..16777216.0).contains(&x) {
        x
    } else {
        x - (x / 33554432.0 + 0.5).floor() * 33554432.0
    }
}

#[derive(Clone)]
struct LegacyOctave {
    p: [u8; 256],
    ox: f64,
    oy: f64,
    oz: f64,
}

impl LegacyOctave {
    fn new(random: &mut Xoroshiro) -> Self {
        let ox = random.next_f64() * 256.0;
        let oy = random.next_f64() * 256.0;
        let oz = random.next_f64() * 256.0;
        let mut p = [0u8; 256];
        for (i, v) in p.iter_mut().enumerate() {
            *v = i as u8;
        }
        for i in 0..256 {
            let j = random.next_bounded((256 - i) as i32) as usize + i;
            p.swap(i, j);
        }
        Self { p, ox, oy, oz }
    }

    #[inline]
    fn perm(&self, x: i32) -> i32 {
        self.p[(x & 0xFF) as usize] as i32
    }

    /// Smeared sample: corner y-offsets use `yr - fudge`, the y
    /// smoothstep weight still uses the original `yr`
    /// (NOISE_RESEARCH.md section 6).
    fn get_smeared(&self, x: f64, y: f64, z: f64, y_scale: f64, y_fudge: f64) -> f64 {
        let x = x + self.ox;
        let y = y + self.oy;
        let z = z + self.oz;
        let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
        let (rx, ry, rz) = (x - fx, y - fy, z - fz);
        let (fx, fy, fz) = (fx as i32, fy as i32, fz as i32);
        let fudge = if y_scale != 0.0 {
            let limit = if (0.0..ry).contains(&y_fudge) { y_fudge } else { ry };
            (limit / y_scale + 1.0e-7f32 as f64).floor() * y_scale
        } else {
            0.0
        };
        let ry0 = ry - fudge;
        let smooth = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (ax, ay, az) = (smooth(rx), smooth(ry), smooth(rz));
        let grad = |h: i32, dx: f64, dy: f64, dz: f64| {
            let g = &GRAD[(h & 15) as usize];
            g[0] * dx + g[1] * dy + g[2] * dz
        };
        let x0 = self.perm(fx);
        let x1 = self.perm(fx + 1);
        let xy00 = self.perm(x0 + fy);
        let xy01 = self.perm(x0 + fy + 1);
        let xy10 = self.perm(x1 + fy);
        let xy11 = self.perm(x1 + fy + 1);
        let d000 = grad(self.perm(xy00 + fz), rx, ry0, rz);
        let d100 = grad(self.perm(xy10 + fz), rx - 1.0, ry0, rz);
        let d010 = grad(self.perm(xy01 + fz), rx, ry0 - 1.0, rz);
        let d110 = grad(self.perm(xy11 + fz), rx - 1.0, ry0 - 1.0, rz);
        let d001 = grad(self.perm(xy00 + fz + 1), rx, ry0, rz - 1.0);
        let d101 = grad(self.perm(xy10 + fz + 1), rx - 1.0, ry0, rz - 1.0);
        let d011 = grad(self.perm(xy01 + fz + 1), rx, ry0 - 1.0, rz - 1.0);
        let d111 = grad(self.perm(xy11 + fz + 1), rx - 1.0, ry0 - 1.0, rz - 1.0);
        lerp(
            az,
            lerp(ay, lerp(ax, d000, d100), lerp(ax, d010, d110)),
            lerp(ay, lerp(ax, d001, d101), lerp(ax, d011, d111)),
        )
    }
}

/// One legacy Perlin stack sampled the blended-noise way: octaves
/// highest-first, `pow = 1, 1/2, 1/4, ...`, term divided by `pow`.
fn stack_sum(octaves: &[LegacyOctave], x: f64, y: f64, z: f64, smear: f64) -> f64 {
    let mut sum = 0.0;
    let mut pow = 1.0;
    for octave in octaves {
        sum += octave.get_smeared(
            wrap(x * pow),
            wrap(y * pow),
            wrap(z * pow),
            smear * pow,
            y * pow,
        ) / pow;
        pow *= 0.5;
    }
    sum
}

/// `old_blended_noise` with the overworld parameters
/// (`xz_scale=0.25, y_scale=0.125, xz_factor=80, y_factor=160,
/// smear_scale_multiplier=8`), seeded from
/// `fromHashOf("minecraft:terrain")`. Construction consumes that
/// source sequentially in legacy order: min-limit stack (octaves
/// 0, -1, ..., -15), max-limit stack (16 more), main stack
/// (0, -1, ..., -7).
pub struct BlendedNoise {
    min_limit: Vec<LegacyOctave>,
    max_limit: Vec<LegacyOctave>,
    main: Vec<LegacyOctave>,
}

impl BlendedNoise {
    pub fn new(random: &mut Xoroshiro) -> Self {
        let build = |random: &mut Xoroshiro, count: usize| {
            (0..count).map(|_| LegacyOctave::new(random)).collect()
        };
        let min_limit = build(random, 16);
        let max_limit = build(random, 16);
        let main = build(random, 8);
        Self { min_limit, max_limit, main }
    }

    /// `base_3d_noise` at a block position.
    pub fn get(&self, x: i32, y: i32, z: i32) -> f64 {
        let xz_mult = 684.412 * 0.25;
        let y_mult = 684.412 * 0.125;
        let (lx, ly, lz) = (x as f64 * xz_mult, y as f64 * y_mult, z as f64 * xz_mult);
        let (mx, my, mz) = (lx / 80.0, ly / 160.0, lz / 80.0);
        let limit_smear = y_mult * 8.0;
        let main_smear = limit_smear / 160.0;
        let main_value = stack_sum(&self.main, mx, my, mz, main_smear);
        let factor = (main_value / 10.0 + 1.0) / 2.0;
        if factor >= 1.0 {
            stack_sum(&self.max_limit, lx, ly, lz, limit_smear) / 512.0 / 128.0
        } else if factor <= 0.0 {
            stack_sum(&self.min_limit, lx, ly, lz, limit_smear) / 512.0 / 128.0
        } else {
            let min_value = stack_sum(&self.min_limit, lx, ly, lz, limit_smear) / 512.0;
            let max_value = stack_sum(&self.max_limit, lx, ly, lz, limit_smear) / 512.0;
            lerp(factor, min_value, max_value) / 128.0
        }
    }
}

// -------------------------------------------------------- column

/// Per-(x,z) flat-cached terrain-shaper values: the spline outputs
/// plus the jagged-noise term of `sloped_cheese`. Everything else in
/// the density stack varies with y or is a raw 3D noise.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub x: i32,
    pub z: i32,
    pub continents: f64,
    pub erosion: f64,
    pub ridges: f64,
    pub ridges_folded: f64,
    /// `-0.50375 + offset spline` (already includes the constant).
    pub offset: f64,
    pub factor: f64,
    pub jaggedness: f64,
    /// `jaggedness * half_negative(jagged(1500x, 0, 1500z))`.
    pub jagged_term: f64,
}

// ---------------------------------------------------- cave noises

struct CaveNoises {
    cave_layer: NormalNoise,
    cave_cheese: NormalNoise,
    cave_entrance: NormalNoise,
    spaghetti_3d_1: NormalNoise,
    spaghetti_3d_2: NormalNoise,
    spaghetti_3d_rarity: NormalNoise,
    spaghetti_3d_thickness: NormalNoise,
    spaghetti_2d: NormalNoise,
    spaghetti_2d_modulator: NormalNoise,
    spaghetti_2d_elevation: NormalNoise,
    spaghetti_2d_thickness: NormalNoise,
    spaghetti_roughness: NormalNoise,
    spaghetti_roughness_modulator: NormalNoise,
    pillar: NormalNoise,
    pillar_rareness: NormalNoise,
    pillar_thickness: NormalNoise,
    noodle: NormalNoise,
    noodle_thickness: NormalNoise,
    noodle_ridge_a: NormalNoise,
    noodle_ridge_b: NormalNoise,
}

fn normal_noise(splitter: &Splitter, name: &str, first_octave: i32, amps: &[f64]) -> NormalNoise {
    NormalNoise::new(
        &mut splitter.split_string(&format!("minecraft:{name}")),
        first_octave,
        amps,
    )
}

impl CaveNoises {
    fn new(splitter: &Splitter) -> Self {
        // (firstOctave, amplitudes) from the vanilla noise registry;
        // a bare base_octave in the newer schema is one amplitude 1.
        Self {
            cave_layer: normal_noise(splitter, "cave_layer", -8, &[1.0]),
            cave_cheese: normal_noise(
                splitter, "cave_cheese", -8,
                &[0.5, 1.0, 2.0, 1.0, 2.0, 1.0, 0.0, 2.0, 0.0]),
            cave_entrance: normal_noise(splitter, "cave_entrance", -7, &[0.4, 0.5, 1.0]),
            spaghetti_3d_1: normal_noise(splitter, "spaghetti_3d_1", -7, &[1.0]),
            spaghetti_3d_2: normal_noise(splitter, "spaghetti_3d_2", -7, &[1.0]),
            spaghetti_3d_rarity: normal_noise(splitter, "spaghetti_3d_rarity", -11, &[1.0]),
            spaghetti_3d_thickness: normal_noise(splitter, "spaghetti_3d_thickness", -8, &[1.0]),
            spaghetti_2d: normal_noise(splitter, "spaghetti_2d", -7, &[1.0]),
            spaghetti_2d_modulator: normal_noise(splitter, "spaghetti_2d_modulator", -11, &[1.0]),
            spaghetti_2d_elevation: normal_noise(splitter, "spaghetti_2d_elevation", -8, &[1.0]),
            spaghetti_2d_thickness: normal_noise(splitter, "spaghetti_2d_thickness", -11, &[1.0]),
            spaghetti_roughness: normal_noise(splitter, "spaghetti_roughness", -5, &[1.0]),
            spaghetti_roughness_modulator: normal_noise(
                splitter, "spaghetti_roughness_modulator", -8, &[1.0]),
            pillar: normal_noise(splitter, "pillar", -7, &[1.0, 1.0]),
            pillar_rareness: normal_noise(splitter, "pillar_rareness", -8, &[1.0]),
            pillar_thickness: normal_noise(splitter, "pillar_thickness", -8, &[1.0]),
            noodle: normal_noise(splitter, "noodle", -8, &[1.0]),
            noodle_thickness: normal_noise(splitter, "noodle_thickness", -8, &[1.0]),
            noodle_ridge_a: normal_noise(splitter, "noodle_ridge_a", -7, &[1.0]),
            noodle_ridge_b: normal_noise(splitter, "noodle_ridge_b", -7, &[1.0]),
        }
    }
}

// --------------------------------------------------------- engine

pub struct DensityEngine {
    seed: i64,
    climate: Climate,
    jagged: NormalNoise,
    blended: BlendedNoise,
    caves: CaveNoises,
}

impl DensityEngine {
    pub fn new(seed: i64) -> Self {
        let splitter = Xoroshiro::from_seed(seed).splitter();
        Self {
            seed,
            climate: Climate::new(seed),
            // minecraft:jagged, firstOctave -16, sixteen amplitudes 1.
            jagged: normal_noise(&splitter, "jagged", -16, &[1.0; 16]),
            blended: BlendedNoise::new(&mut splitter.split_string("minecraft:terrain")),
            caves: CaveNoises::new(&splitter),
        }
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Flat-cached column values at a block column, from the vanilla
    /// climate stack (continents/erosion/ridges at block resolution,
    /// as the density graph's `flat_cache` nodes see them).
    pub fn column(&self, x: i32, z: i32) -> Column {
        self.column_from_climate(x, z, self.climate.sample(x, z))
    }

    /// Same, reusing a climate sample the caller already has
    /// (`[temperature, humidity, continents, erosion, ridges]`, e.g.
    /// from `vanilla_noise::climate_for_seed(seed).sample(x, z)`).
    pub fn column_from_climate(&self, x: i32, z: i32, climate: [f64; 5]) -> Column {
        let (continents, erosion, ridges) = (climate[2], climate[3], climate[4]);
        // Peaks/valleys with the JSON float constants, as written.
        let ridges_folded = -3.0 * ((ridges.abs() - 0.6666667).abs() - 0.33333334);
        let coords = [continents, erosion, ridges, ridges_folded];
        let offset = OFFSET_CONST + eval_spline_f32(OFFSET_NODES, OFFSET_ROOT, coords);
        let factor = FACTOR_CONST + eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, coords);
        let jaggedness =
            JAGGEDNESS_CONST + eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords);
        // Skipping the noise when jaggedness is 0 is value-identical
        // (0 * finite) and avoids the 32-layer jagged stack on most
        // columns.
        let jagged_term = if jaggedness == 0.0 {
            0.0
        } else {
            jaggedness
                * half_negative(self.jagged.get(x as f64 * 1500.0, 0.0, z as f64 * 1500.0))
        };
        Column {
            x,
            z,
            continents,
            erosion,
            ridges,
            ridges_folded,
            offset,
            factor,
            jaggedness,
            jagged_term,
        }
    }

    /// `depth` density function: y gradient plus the offset spline
    /// (the offset is already inside `column.offset`; do not add it
    /// again).
    pub fn depth(&self, column: &Column, y: i32) -> f64 {
        gradient_y(y, -64, 320, 1.5, -1.5) + column.offset
    }

    pub fn base_3d_noise(&self, x: i32, y: i32, z: i32) -> f64 {
        self.blended.get(x, y, z)
    }

    /// `sloped_cheese`: `4 * quarter_negative((depth + jagged_term)
    /// * factor) + base_3d_noise`.
    pub fn sloped_cheese(&self, column: &Column, y: i32) -> f64 {
        4.0 * quarter_negative((self.depth(column, y) + column.jagged_term) * column.factor)
            + self.base_3d_noise(column.x, y, column.z)
    }

    /// Router slot `initial_density_without_jaggedness`.
    pub fn initial_density_without_jaggedness(&self, column: &Column, y: i32) -> f64 {
        slide(
            y,
            clamp(
                -0.703125 + 4.0 * quarter_negative(self.depth(column, y) * column.factor),
                -64.0,
                64.0,
            ),
        )
    }

    /// 1.21 `NoiseChunk.preliminarySurfaceLevel`: snap to the quart
    /// origin, scan y = 320, 312, ..., -64 for the first
    /// `initial_density_without_jaggedness > 0.390625`. Returns
    /// `i32::MAX` when nothing qualifies (vanilla
    /// `Integer.MAX_VALUE`). Sits a few blocks below the real
    /// surface by design; aquifers and surface rules consume it.
    pub fn preliminary_surface_level(&self, x: i32, z: i32) -> i32 {
        let column = self.column((x >> 2) << 2, (z >> 2) << 2);
        self.preliminary_surface_level_column(&column)
    }

    /// Scan for a column the caller already built. For vanilla
    /// semantics the column must be the quart-snapped one, as in
    /// [`Self::preliminary_surface_level`].
    pub fn preliminary_surface_level_column(&self, column: &Column) -> i32 {
        let mut y = 320;
        while y >= MIN_Y {
            if self.initial_density_without_jaggedness(column, y) > 0.390625 {
                return y;
            }
            y -= CELL_Y;
        }
        i32::MAX
    }

    // ---- cave sub-functions (datapack trees, see header) ----

    /// `caves/spaghetti_roughness_function`.
    pub fn spaghetti_roughness(&self, x: i32, y: i32, z: i32) -> f64 {
        let (x, y, z) = (x as f64, y as f64, z as f64);
        (self.caves.spaghetti_roughness_modulator.get(x, y, z) * -0.05 + -0.05)
            * (self.caves.spaghetti_roughness.get(x, y, z).abs() + -0.4)
    }

    /// `caves/entrances` (cheese-cave entrances + spaghetti 3D).
    pub fn cave_entrances(&self, x: i32, y: i32, z: i32) -> f64 {
        self.cave_entrances_with_roughness(x, y, z, self.spaghetti_roughness(x, y, z))
    }

    fn cave_entrances_with_roughness(&self, x: i32, y: i32, z: i32, roughness: f64) -> f64 {
        let (xf, yf, zf) = (x as f64, y as f64, z as f64);
        let entrance = self.caves.cave_entrance.get(xf * 0.75, yf * 0.5, zf * 0.75)
            + 0.37
            + gradient_y(y, -10, 30, 0.3, 0.0);
        // interval_select on spaghetti_3d_rarity: (scale, multiplier)
        let rarity = self.caves.spaghetti_3d_rarity.get(xf * 2.0, yf, zf * 2.0);
        let (scale, mult) = [
            (1.3333333333333333, 0.75),
            (1.0, 1.0),
            (0.6666666666666666, 1.5),
            (0.5, 2.0),
        ][interval_index(rarity, &[-0.5, 0.0, 0.5])];
        let spaghetti = self
            .caves
            .spaghetti_3d_1
            .get(xf * scale, yf * scale, zf * scale)
            * mult;
        let spaghetti2 = self
            .caves
            .spaghetti_3d_2
            .get(xf * scale, yf * scale, zf * scale)
            * mult;
        let thickness =
            self.caves.spaghetti_3d_thickness.get(xf, yf, zf) * -0.011500001 + -0.0765;
        let caves = roughness
            + clamp(spaghetti.abs().max(spaghetti2.abs()) + thickness, -1.0, 1.0);
        entrance.min(caves)
    }

    /// `caves/spaghetti_2d`.
    pub fn spaghetti_2d(&self, x: i32, y: i32, z: i32) -> f64 {
        let (xf, yf, zf) = (x as f64, y as f64, z as f64);
        // caves/spaghetti_2d_thickness_modulator (used twice, once here)
        let thickness_mod =
            self.caves.spaghetti_2d_thickness.get(xf * 2.0, yf, zf * 2.0) * -0.34999996 + -0.95;
        let modulator = self.caves.spaghetti_2d_modulator.get(xf * 2.0, yf, zf * 2.0);
        let (scale, mult) = [
            (2.0, 0.5),
            (1.3333333333333333, 0.75),
            (1.0, 1.0),
            (0.5, 2.0),
            (0.3333333333333333, 3.0),
        ][interval_index(modulator, &[-0.75, -0.5, 0.5, 0.75])];
        let ridge = (self
            .caves
            .spaghetti_2d
            .get(xf * scale, yf * scale, zf * scale)
            * mult)
            .abs()
            + thickness_mod * 0.083;
        let elevation = self.caves.spaghetti_2d_elevation.get(xf, 0.0, zf) * 8.0;
        let band = (elevation + gradient_y(y, -64, 320, 8.0, -40.0)).abs() + thickness_mod;
        clamp(ridge.max(band * band * band), -1.0, 1.0)
    }

    /// `caves/pillars`.
    pub fn cave_pillars(&self, x: i32, y: i32, z: i32) -> f64 {
        let (xf, yf, zf) = (x as f64, y as f64, z as f64);
        let base = self.caves.pillar.get(xf * 25.0, yf * 0.3, zf * 25.0) * 2.0
            + (self.caves.pillar_rareness.get(xf, yf, zf) * -1.0 + -1.0);
        let thickness = self.caves.pillar_thickness.get(xf, yf, zf) * 0.55 + 0.55;
        base * thickness * thickness * thickness
    }

    /// Inner (pre-interpolation) noodle components at a cell corner:
    /// `[gate, thickness, ridge_a, ridge_b]`. Each is interpolated
    /// separately in vanilla, then combined by [`combine_noodle`].
    fn noodle_parts_at(&self, x: i32, y: i32, z: i32) -> [f64; 4] {
        if !in_range(y as f64, -60.0, 321.0) {
            return [-1.0, 0.0, 0.0, 0.0];
        }
        let (xf, yf, zf) = (x as f64, y as f64, z as f64);
        let s = 2.6666666666666665;
        [
            self.caves.noodle.get(xf, yf, zf),
            self.caves.noodle_thickness.get(xf, yf, zf) * -0.025 + -0.075,
            self.caves.noodle_ridge_a.get(xf * s, yf * s, zf * s),
            self.caves.noodle_ridge_b.get(xf * s, yf * s, zf * s),
        ]
    }

    /// The slid core inside `final_density`, evaluated directly at a
    /// block (before the 0.64 factor, interpolation and squeeze).
    /// Vanilla only ever samples this at cell corners.
    pub fn core_density(&self, column: &Column, y: i32) -> f64 {
        let sloped = self.sloped_cheese(column, y);
        let core = if in_range(sloped, -1000000.0, 1.5625) {
            sloped.min(5.0 * self.cave_entrances(column.x, y, column.z))
        } else {
            // Underground: cheese/spaghetti/pillars.
            let (x, z) = (column.x, column.z);
            let (xf, yf, zf) = (x as f64, y as f64, z as f64);
            let roughness = self.spaghetti_roughness(x, y, z);
            let entrances = self.cave_entrances_with_roughness(x, y, z, roughness);
            let layer = self.caves.cave_layer.get(xf, yf * 8.0, zf);
            let cheese = 4.0 * layer * layer
                + clamp(
                    self.caves.cave_cheese.get(xf, yf * 0.6666666666666666, zf) + 0.27,
                    -1.0,
                    1.0,
                )
                + clamp(1.5 - 0.64 * sloped, 0.0, 0.5);
            let carved = cheese
                .min(entrances)
                .min(self.spaghetti_2d(x, y, z) + roughness);
            let pillars = self.cave_pillars(x, y, z);
            let pillars = if in_range(pillars, -1000000.0, 0.03) {
                -1000000.0
            } else {
                pillars
            };
            carved.max(pillars)
        };
        slide(y, core)
    }

    /// `final_density` with no interpolation anywhere (core and
    /// noodle sampled at the block itself). Diagnostic only: vanilla
    /// terrain comes from the interpolated form, and the two differ
    /// by design (NOISE_RESEARCH.md section 9).
    pub fn final_density_direct(&self, x: i32, y: i32, z: i32) -> f64 {
        let column = self.column(x, z);
        let main = squeeze(0.64 * self.core_density(&column, y));
        main.min(combine_noodle(self.noodle_parts_at(x, y, z)))
    }

    /// Vanilla `final_density` at one block, with 4x8x4 cell
    /// interpolation. Solid iff `> 0.0`. For bulk work use
    /// [`Self::sampler`] or [`Self::chunk`] so cell corners and
    /// columns are shared instead of recomputed per block.
    pub fn final_density(&self, x: i32, y: i32, z: i32) -> f64 {
        self.sampler().final_density(x, y, z)
    }

    /// Highest solid y in `MIN_Y..=MAX_Y` at a column, or `None` if
    /// the whole column is air. This is the density surface before
    /// aquifers, surface rules, carvers and features.
    pub fn surface_height(&self, x: i32, z: i32) -> Option<i32> {
        self.sampler().surface_height(x, z)
    }

    pub fn sampler(&self) -> DensitySampler<'_> {
        DensitySampler {
            engine: self,
            columns: HashMap::new(),
            core_corners: HashMap::new(),
            noodle_corners: HashMap::new(),
        }
    }

    /// Precomputed cell-corner grids for one chunk; the intended
    /// worldgen fill path.
    pub fn chunk(&self, cx: i32, cz: i32) -> ChunkDensity {
        ChunkDensity::new(self, cx, cz)
    }
}

/// Combine interpolated noodle components into `caves/noodle`.
fn combine_noodle(parts: [f64; 4]) -> f64 {
    let [gate, thickness, ridge_a, ridge_b] = parts;
    if in_range(gate, -1000000.0, 0.0) {
        64.0
    } else {
        thickness + ridge_a.abs().max(ridge_b.abs()) * 1.5
    }
}

/// Trilinear interpolation in vanilla `Mth.lerp3` nesting order.
/// `corner(dx, dy, dz)` returns the value at cell corner offsets
/// 0/1 per axis; fractions are in `[0, 1)`.
fn trilinear(fx: f64, fy: f64, fz: f64, corner: impl Fn(usize, usize, usize) -> f64) -> f64 {
    lerp(
        fz,
        lerp(
            fy,
            lerp(fx, corner(0, 0, 0), corner(1, 0, 0)),
            lerp(fx, corner(0, 1, 0), corner(1, 1, 0)),
        ),
        lerp(
            fy,
            lerp(fx, corner(0, 0, 1), corner(1, 0, 1)),
            lerp(fx, corner(0, 1, 1), corner(1, 1, 1)),
        ),
    )
}

// -------------------------------------------------------- sampler

/// Stateful sampler sharing flat-cached columns and cell corners
/// across queries. Create one per chunk/region/thread; caches grow
/// with the area queried, so do not keep one forever. Not `Sync`.
pub struct DensitySampler<'a> {
    engine: &'a DensityEngine,
    columns: HashMap<(i32, i32), Column>,
    /// `0.64 * core_density` at cell corners (the 0.64 multiply is
    /// inside the vanilla interpolation node).
    core_corners: HashMap<(i32, i32, i32), f64>,
    noodle_corners: HashMap<(i32, i32, i32), [f64; 4]>,
}

impl<'a> DensitySampler<'a> {
    pub fn engine(&self) -> &'a DensityEngine {
        self.engine
    }

    pub fn clear(&mut self) {
        self.columns.clear();
        self.core_corners.clear();
        self.noodle_corners.clear();
    }

    pub fn column(&mut self, x: i32, z: i32) -> Column {
        if let Some(c) = self.columns.get(&(x, z)) {
            return *c;
        }
        let c = self.engine.column(x, z);
        self.columns.insert((x, z), c);
        c
    }

    fn core_corner(&mut self, x: i32, y: i32, z: i32) -> f64 {
        if let Some(v) = self.core_corners.get(&(x, y, z)) {
            return *v;
        }
        let column = self.column(x, z);
        let v = 0.64 * self.engine.core_density(&column, y);
        self.core_corners.insert((x, y, z), v);
        v
    }

    fn noodle_corner(&mut self, x: i32, y: i32, z: i32) -> [f64; 4] {
        if let Some(v) = self.noodle_corners.get(&(x, y, z)) {
            return *v;
        }
        let v = self.engine.noodle_parts_at(x, y, z);
        self.noodle_corners.insert((x, y, z), v);
        v
    }

    /// Interpolated `caves/noodle` at a block.
    pub fn noodle(&mut self, x: i32, y: i32, z: i32) -> f64 {
        let (x0, y0, z0) = cell_origin(x, y, z);
        let (fx, fy, fz) = cell_fractions(x, y, z, x0, y0, z0);
        let mut parts = [0.0; 4];
        for (i, part) in parts.iter_mut().enumerate() {
            // Gather corners first: trilinear takes &self closure
            // while noodle_corner needs &mut self.
            let mut c = [[[0.0; 2]; 2]; 2];
            for dz in 0..2 {
                for dy in 0..2 {
                    for dx in 0..2 {
                        c[dz][dy][dx] = self.noodle_corner(
                            x0 + dx as i32 * CELL_XZ,
                            y0 + dy as i32 * CELL_Y,
                            z0 + dz as i32 * CELL_XZ,
                        )[i];
                    }
                }
            }
            *part = trilinear(fx, fy, fz, |dx, dy, dz| c[dz][dy][dx]);
        }
        combine_noodle(parts)
    }

    /// Vanilla `final_density` at a block (beardifier 0).
    pub fn final_density(&mut self, x: i32, y: i32, z: i32) -> f64 {
        self.final_density_with_beardifier(x, y, z, 0.0)
    }

    /// `final_density + beardifier`; the beardifier term sits
    /// outside the squeeze/noodle min in the datapack tree.
    pub fn final_density_with_beardifier(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        beardifier: f64,
    ) -> f64 {
        let (x0, y0, z0) = cell_origin(x, y, z);
        let (fx, fy, fz) = cell_fractions(x, y, z, x0, y0, z0);
        let mut c = [[[0.0; 2]; 2]; 2];
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    c[dz][dy][dx] = self.core_corner(
                        x0 + dx as i32 * CELL_XZ,
                        y0 + dy as i32 * CELL_Y,
                        z0 + dz as i32 * CELL_XZ,
                    );
                }
            }
        }
        let main = squeeze(trilinear(fx, fy, fz, |dx, dy, dz| c[dz][dy][dx]));
        main.min(self.noodle(x, y, z)) + beardifier
    }

    pub fn surface_height(&mut self, x: i32, z: i32) -> Option<i32> {
        // Bounded scan: the preliminary surface level sits near the
        // real surface by design, so start a margin above it instead
        // of evaluating density at every y from 319 (the old scan was
        // the column_at hot spot). Exactness is preserved: if the
        // top of the window is already solid, extend upward; if
        // nothing in the window is solid, fall back to the full scan
        // below it (deep cave-entrance columns).
        let prelim = self.preliminary_surface_level(x, z);
        // Jagged peaks rise well above the preliminary level
        // (measured: a solid shelf 47 blocks above it), so the
        // margin scales with the column's jaggedness.
        let jagged = self.column(
            crate::biome_params::quart_origin(x),
            crate::biome_params::quart_origin(z)).jaggedness;
        let margin = 48 + (jagged.abs() * 192.0) as i32;
        let top = if prelim == i32::MAX {
            MAX_Y
        } else {
            (prelim + margin).min(MAX_Y)
        };
        let mut y = top;
        while y >= MIN_Y {
            if self.final_density(x, y, z) > 0.0 {
                // Solid at the window top may not be the topmost
                // solid (jagged peaks); extend to the real top.
                let mut top_y = y;
                while top_y < MAX_Y
                    && self.final_density(x, top_y + 1, z) > 0.0
                {
                    top_y += 1;
                }
                if y == top && top < MAX_Y {
                    // There could be a separate solid shelf above a
                    // gap; only a full upward scan rules it out.
                    if let Some(h) = (top + 1..=MAX_Y).rev()
                        .find(|&yy| self.final_density(x, yy, z) > 0.0)
                    {
                        return Some(h);
                    }
                }
                return Some(top_y);
            }
            y -= 1;
        }
        None
    }

    pub fn preliminary_surface_level(&mut self, x: i32, z: i32) -> i32 {
        let column = self.column((x >> 2) << 2, (z >> 2) << 2);
        self.engine.preliminary_surface_level_column(&column)
    }
}

fn cell_origin(x: i32, y: i32, z: i32) -> (i32, i32, i32) {
    (
        x.div_euclid(CELL_XZ) * CELL_XZ,
        y.div_euclid(CELL_Y) * CELL_Y,
        z.div_euclid(CELL_XZ) * CELL_XZ,
    )
}

fn cell_fractions(x: i32, y: i32, z: i32, x0: i32, y0: i32, z0: i32) -> (f64, f64, f64) {
    (
        (x - x0) as f64 / CELL_XZ as f64,
        (y - y0) as f64 / CELL_Y as f64,
        (z - z0) as f64 / CELL_XZ as f64,
    )
}

// ---------------------------------------------------- chunk grids

/// Cell-corner grids for one chunk: 5 x 49 x 5 corners covering
/// y -64..320. This mirrors vanilla `NoiseChunk` (corner values
/// computed once, blocks trilinearly interpolated) and is the
/// intended integration point for chunk fill: solid iff
/// `density(lx, y, lz) > 0.0`.
pub struct ChunkDensity {
    pub cx: i32,
    pub cz: i32,
    /// `0.64 * core_density` per corner, index `(iy*5 + iz)*5 + ix`.
    core: Vec<f64>,
    noodle: Vec<[f64; 4]>,
}

const CORNERS_XZ: usize = 5; // 16/4 + 1
const CORNERS_Y: usize = 49; // 384/8 + 1

impl ChunkDensity {
    pub fn new(engine: &DensityEngine, cx: i32, cz: i32) -> Self {
        let mut sampler = engine.sampler();
        let mut core = vec![0.0; CORNERS_XZ * CORNERS_Y * CORNERS_XZ];
        // Default noodle parts combine to +64 (gate < 0), so
        // min(main, noodle) == main wherever we skip evaluation.
        let mut noodle = vec![[-1.0, 0.0, 0.0, 0.0];
                              CORNERS_XZ * CORNERS_Y * CORNERS_XZ];
        for iy in 0..CORNERS_Y {
            let y = MIN_Y + iy as i32 * CELL_Y;
            for iz in 0..CORNERS_XZ {
                let z = cz * 16 + iz as i32 * CELL_XZ;
                for ix in 0..CORNERS_XZ {
                    let x = cx * 16 + ix as i32 * CELL_XZ;
                    let idx = (iy * CORNERS_XZ + iz) * CORNERS_XZ + ix;
                    core[idx] = sampler.core_corner(x, y, z);
                }
            }
        }
        // Noodle caves can only carve where interpolated main
        // density is positive; evaluating the cave noise stack at
        // every corner (most of them high above terrain) was the
        // dominant chunk-generation cost. Evaluate only corners
        // adjacent to a positive core corner, which is exactly the
        // set that can influence a solid cell.
        for iy in 0..CORNERS_Y {
            let y = MIN_Y + iy as i32 * CELL_Y;
            for iz in 0..CORNERS_XZ {
                let z = cz * 16 + iz as i32 * CELL_XZ;
                for ix in 0..CORNERS_XZ {
                    let near_solid = (iy.saturating_sub(1)
                        ..=(iy + 1).min(CORNERS_Y - 1)).any(|jy| {
                        (iz.saturating_sub(1)
                            ..=(iz + 1).min(CORNERS_XZ - 1)).any(|jz| {
                            (ix.saturating_sub(1)
                                ..=(ix + 1).min(CORNERS_XZ - 1)).any(|jx| {
                                core[(jy * CORNERS_XZ + jz)
                                     * CORNERS_XZ + jx] > 0.0
                            })
                        })
                    });
                    if near_solid {
                        let x = cx * 16 + ix as i32 * CELL_XZ;
                        let idx = (iy * CORNERS_XZ + iz)
                            * CORNERS_XZ + ix;
                        noodle[idx] = sampler.noodle_corner(x, y, z);
                    }
                }
            }
        }
        Self { cx, cz, core, noodle }
    }

    #[inline]
    fn idx(ix: usize, iy: usize, iz: usize) -> usize {
        (iy * CORNERS_XZ + iz) * CORNERS_XZ + ix
    }

    /// `final_density` at chunk-local `lx, lz in 0..16`,
    /// `y in MIN_Y..=MAX_Y`.
    pub fn density(&self, lx: i32, y: i32, lz: i32) -> f64 {
        self.density_with_beardifier(lx, y, lz, 0.0)
    }

    pub fn density_with_beardifier(&self, lx: i32, y: i32, lz: i32, beardifier: f64) -> f64 {
        assert!((0..16).contains(&lx) && (0..16).contains(&lz), "lx/lz out of chunk");
        assert!((MIN_Y..=MAX_Y).contains(&y), "y out of world");
        let (ix, fx) = ((lx / CELL_XZ) as usize, (lx % CELL_XZ) as f64 / CELL_XZ as f64);
        let (iz, fz) = ((lz / CELL_XZ) as usize, (lz % CELL_XZ) as f64 / CELL_XZ as f64);
        let y_rel = y - MIN_Y;
        let (iy, fy) = (
            (y_rel / CELL_Y) as usize,
            (y_rel % CELL_Y) as f64 / CELL_Y as f64,
        );
        let main = squeeze(trilinear(fx, fy, fz, |dx, dy, dz| {
            self.core[Self::idx(ix + dx, iy + dy, iz + dz)]
        }));
        let mut parts = [0.0; 4];
        for (i, part) in parts.iter_mut().enumerate() {
            *part = trilinear(fx, fy, fz, |dx, dy, dz| {
                self.noodle[Self::idx(ix + dx, iy + dy, iz + dz)][i]
            });
        }
        main.min(combine_noodle(parts)) + beardifier
    }

    #[inline]
    pub fn is_solid(&self, lx: i32, y: i32, lz: i32) -> bool {
        self.density(lx, y, lz) > 0.0
    }

    pub fn surface_height(&self, lx: i32, lz: i32) -> Option<i32> {
        (MIN_Y..=MAX_Y).rev().find(|&y| self.is_solid(lx, y, lz))
    }

    /// All 256 column surface heights (index lx*16+lz) in one
    /// top-down pass; columns stop being evaluated once found.
    pub fn surface_heights(&self) -> [Option<i32>; 256] {
        let mut out = [None; 256];
        let mut remaining = 256usize;
        // Highest cell whose top corner can be solid: trilinear
        // interpolation is a convex combination and squeeze keeps
        // sign, so no solid exists above the topmost positive core
        // corner layer (+ its cell height).
        let mut start_y = MAX_Y;
        for iy in (0..CORNERS_Y).rev() {
            let layer = &self.core[iy * CORNERS_XZ * CORNERS_XZ
                ..(iy + 1) * CORNERS_XZ * CORNERS_XZ];
            if layer.iter().any(|&v| v > 0.0) {
                start_y = (MIN_Y + iy as i32 * CELL_Y + CELL_Y - 1)
                    .min(MAX_Y);
                break;
            }
            if iy == 0 { start_y = MIN_Y - 1; }
        }
        for y in (MIN_Y..=start_y).rev() {
            if remaining == 0 { break; }
            for lx in 0..16 {
                for lz in 0..16 {
                    let idx = (lx * 16 + lz) as usize;
                    if out[idx].is_none() && self.is_solid(lx, y, lz) {
                        out[idx] = Some(y);
                        remaining -= 1;
                    }
                }
            }
        }
        out
    }
}

/// Shared per-seed engine (construction builds ~190 Perlin noises:
/// climate + jagged + cave stack + 40 blended-noise octaves).
pub fn density_for_seed(seed: i64) -> Arc<DensityEngine> {
    use dashmap::DashMap;
    use std::sync::OnceLock;
    static CACHE: OnceLock<DashMap<i64, Arc<DensityEngine>>> = OnceLock::new();
    let cache = CACHE.get_or_init(DashMap::new);
    if let Some(e) = cache.get(&seed) {
        return e.clone();
    }
    let arc = Arc::new(DensityEngine::new(seed));
    cache.insert(seed, arc.clone());
    arc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spline_f32_ocean_and_extremes() {
        // Deep ocean: offset spline is flat -0.2222, factor 3.95,
        // jaggedness 0 (NOISE_RESEARCH.md section 8).
        let coords = [-0.8, 0.0, 0.0, 1.0];
        let offset = eval_spline_f32(OFFSET_NODES, OFFSET_ROOT, coords);
        assert!((offset - -0.2222).abs() < 1e-6, "offset {offset}");
        let factor = eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, coords);
        assert!((factor - 3.95).abs() < 1e-6, "factor {factor}");
        let jagged = eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords);
        assert_eq!(jagged, 0.0);
        // Mountain coords: jaggedness clearly positive, factor > 0.
        let coords = [0.5, -0.9, 0.0, 1.0];
        let jagged = eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords);
        assert!(jagged > 0.3, "jaggedness {jagged}");
        assert!(eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, coords) > 0.0);
    }

    #[test]
    fn spline_f32_close_to_f64_eval() {
        // The f32-exact form must track the existing f64 Hermite
        // evaluation closely everywhere; a big gap means a bug in
        // one of them, not a precision effect.
        for cont in [-1.0, -0.5, -0.16, 0.0, 0.25, 0.8] {
            for erosion in [-0.9, -0.4, 0.0, 0.45, 0.7] {
                for ridges in [-0.8f64, -0.1, 0.0, 0.3, 0.9] {
                    let folded = -3.0 * ((ridges.abs() - 0.6666667).abs() - 0.33333334);
                    let coords = [cont, erosion, ridges, folded];
                    for (nodes, root) in [
                        (OFFSET_NODES, OFFSET_ROOT),
                        (FACTOR_NODES, FACTOR_ROOT),
                        (JAGGEDNESS_NODES, JAGGEDNESS_ROOT),
                    ] {
                        let a = eval_spline_f32(nodes, root, coords);
                        let b = eval_spline(nodes, root, coords);
                        assert!((a - b).abs() < 1e-4, "{coords:?} f32 {a} f64 {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn depth_gradient_and_slides() {
        let engine = DensityEngine::new(42);
        let col = engine.column(0, 0);
        assert!((engine.depth(&col, -64) - (1.5 + col.offset)).abs() < 1e-12);
        assert!((engine.depth(&col, 320) - (-1.5 + col.offset)).abs() < 1e-12);
        let mut prev = f64::INFINITY;
        for y in (-64..=320).step_by(16) {
            let d = engine.depth(&col, y);
            assert!(d < prev, "depth not decreasing at {y}");
            prev = d;
        }
        assert_eq!(slide(-64, 10.0), 0.1171875);
        assert_eq!(slide(256, -10.0), -0.078125);
        assert_eq!(slide(100, 0.5), 0.5);
        assert_eq!(squeeze(0.0), 0.0);
        assert!(squeeze(10.0) < 0.5 && squeeze(-10.0) > -0.5);
    }

    #[test]
    fn blended_noise_deterministic_bounded_continuous() {
        let a = DensityEngine::new(12345);
        let b = DensityEngine::new(12345);
        let c = DensityEngine::new(54321);
        let mut differs = false;
        let mut mean_abs = 0.0;
        let mut n = 0;
        for x in (-64..64).step_by(7) {
            for y in [-40, 0, 63, 120] {
                for z in (-64..64).step_by(11) {
                    let v = a.base_3d_noise(x, y, z);
                    assert!(v.is_finite() && v.abs() < 1.5, "base_3d {v} at {x},{y},{z}");
                    assert_eq!(v, b.base_3d_noise(x, y, z));
                    if v != c.base_3d_noise(x, y, z) {
                        differs = true;
                    }
                    mean_abs += v.abs();
                    n += 1;
                }
            }
        }
        assert!(differs);
        mean_abs /= n as f64;
        assert!(mean_abs > 0.01, "base_3d suspiciously flat: {mean_abs}");
        // One-block steps are small relative to the value range.
        let v0 = a.base_3d_noise(10, 64, 10);
        let v1 = a.base_3d_noise(11, 64, 10);
        assert!((v0 - v1).abs() < 0.5, "{v0} -> {v1}");
    }

    #[test]
    fn sloped_cheese_sign_deep_vs_high() {
        let engine = DensityEngine::new(42);
        let col = engine.column(0, 0);
        assert!(col.factor > 0.0);
        assert!(engine.sloped_cheese(&col, -60) > 0.0);
        assert!(engine.sloped_cheese(&col, 300) < 0.0);
    }

    #[test]
    fn preliminary_surface_level_scan_properties() {
        for seed in [20261214, 42, 12345] {
            let engine = DensityEngine::new(seed);
            for (x, z) in [(0, 0), (13, -7), (-100, 55), (1000, -1000)] {
                let level = engine.preliminary_surface_level(x, z);
                assert!(level == i32::MAX || (MIN_Y..=320).contains(&level));
                if level != i32::MAX {
                    assert_eq!(level % 8, 0, "level {level} not a cell boundary");
                    let col = engine.column((x >> 2) << 2, (z >> 2) << 2);
                    assert!(
                        engine.initial_density_without_jaggedness(&col, level) > 0.390625,
                        "seed {seed} at {x},{z} level {level}"
                    );
                    if level < 320 {
                        assert!(
                            engine.initial_density_without_jaggedness(&col, level + 8)
                                <= 0.390625
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn final_density_corner_matches_direct() {
        // At a cell corner interpolation is the identity, so the
        // interpolated and direct forms must agree exactly.
        let engine = DensityEngine::new(42);
        for (x, y, z) in [(0, 64, 0), (8, 0, -12), (-16, 128, 20), (4, -64, 4)] {
            let interp = engine.final_density(x, y, z);
            let direct = engine.final_density_direct(x, y, z);
            assert!((interp - direct).abs() < 1e-12, "{x},{y},{z}: {interp} vs {direct}");
        }
    }

    #[test]
    fn chunk_density_matches_point_sampler() {
        let engine = DensityEngine::new(20261214);
        let chunk = engine.chunk(0, 0);
        let mut sampler = engine.sampler();
        for (lx, y, lz) in [(0, 64, 0), (3, 63, 5), (15, -20, 15), (7, 100, 2), (1, -64, 1)] {
            let a = chunk.density(lx, y, lz);
            let b = sampler.final_density(lx, y, lz);
            assert!((a - b).abs() < 1e-12, "{lx},{y},{lz}: chunk {a} point {b}");
        }
        // Negative chunk coordinates align to the same global cells.
        let chunk = engine.chunk(-1, 2);
        let a = chunk.density(5, 70, 9);
        let b = sampler.final_density(-16 + 5, 70, 32 + 9);
        assert!((a - b).abs() < 1e-12, "neg chunk {a} vs {b}");
    }

    #[test]
    fn surface_heights_sane_for_bds_seeds() {
        // Origin biomes per TUNING_LOG.md: 20261214 snowy taiga,
        // 42 dark forest, 12345 ocean. Heights are the density
        // surface (pre surface-rules/features); ocean must sit below
        // sea level 63. The two land origins happen to sit in
        // cave-entrance carves (entrances ~= 0 there), so their
        // single-column heights are well below the regional mean
        // checked below.
        for (seed, lo, hi) in [(20261214, 30, 160), (42, 30, 140), (12345, -40, 62)] {
            let engine = DensityEngine::new(seed);
            let h = engine.surface_height(0, 0).expect("solid column");
            let prelim = engine.preliminary_surface_level(0, 0);
            eprintln!("seed {seed}: surface_height(0,0)={h} preliminary={prelim}");
            assert!((lo..=hi).contains(&h), "seed {seed} height {h}");
            // Preliminary level is designed to sit near/below the
            // real surface, never far above it.
            assert!(prelim <= h + 16, "seed {seed} prelim {prelim} height {h}");
            assert!(prelim >= h - 80, "seed {seed} prelim {prelim} height {h}");
        }
        // Regional mean surface height guards against a systematic
        // vertical shift (wrong offset constant, depth gradient or
        // slide) that single columns cannot distinguish from a cave
        // entrance. BDS spawn-area mean heights are 66-71
        // (TUNING_LOG.md); the origin region includes valleys/coast,
        // so it sits somewhat lower, and the ocean seed far lower.
        for (seed, lo, hi) in [(42, 52.0, 78.0), (12345, 20.0, 62.0)] {
            let engine = DensityEngine::new(seed);
            let (mut sum, mut n) = (0i64, 0i64);
            for cx in -1..=1 {
                for cz in -1..=1 {
                    let chunk = engine.chunk(cx, cz);
                    for lx in 0..16 {
                        for lz in 0..16 {
                            sum += chunk.surface_height(lx, lz).unwrap_or(MIN_Y) as i64;
                            n += 1;
                        }
                    }
                }
            }
            let mean = sum as f64 / n as f64;
            eprintln!("seed {seed}: 3x3-chunk mean surface height {mean:.1}");
            assert!((lo..=hi).contains(&mean), "seed {seed} mean height {mean}");
        }
    }

    #[test]
    fn bounded_surface_height_matches_brute_force() {
        // The preliminary-level window must never change the result
        // vs scanning every y from the top, incl. mountain columns.
        for seed in [20261214, 42, 12345, -7] {
            let engine = DensityEngine::new(seed);
            let mut sampler = engine.sampler();
            for x in (-512..512).step_by(37) {
                for z in (-512..512).step_by(41) {
                    let fast = sampler.surface_height(x, z);
                    let brute = (MIN_Y..=MAX_Y).rev().find(|&y| {
                        sampler.final_density(x, y, z) > 0.0
                    });
                    assert_eq!(fast, brute, "seed {seed} at {x},{z}");
                }
            }
        }
    }

    #[test]
    fn chunk_solid_fractions_sane() {
        let engine = DensityEngine::new(42);
        let chunk = engine.chunk(0, 0);
        let fraction = |y: i32| {
            let mut solid = 0;
            for lx in 0..16 {
                for lz in 0..16 {
                    if chunk.is_solid(lx, y, lz) {
                        solid += 1;
                    }
                }
            }
            solid as f64 / 256.0
        };
        // Deep underground mostly solid (density caves carve some),
        // high sky mostly air, bedrock slide solid at the bottom.
        assert!(fraction(-60) > 0.9, "y=-60 {}", fraction(-60));
        assert!(fraction(0) > 0.5, "y=0 {}", fraction(0));
        assert!(fraction(200) < 0.1, "y=200 {}", fraction(200));
        assert!(fraction(319) == 0.0);
    }
}

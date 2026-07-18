//! Perlin "improved noise" and octave stacking for terrain generation.
//!
//! Logic ported from Nukkit's `NoiseGeneratorImprovedF` / `NoiseGeneratorOctavesF`
//! (GPL-3.0, themselves the classic vanilla noise pipeline): a seeded
//! 512-entry permutation table over 16 edge gradients with quintic fade,
//! sampled on a lattice and accumulated per octave at halving amplitude.

use super::random::WorldRandom;

/// The 16 gradient vectors of improved Perlin noise (x, y, z components).
const GRAD_X: [f32; 16] = [
    1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0,
];
const GRAD_Y: [f32; 16] = [
    1.0, 1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0,
];
const GRAD_Z: [f32; 16] = [
    0.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 0.0, 1.0, 0.0, -1.0,
];

/// One seeded improved-noise generator.
pub struct ImprovedNoise {
    permutations: [i32; 512],
    x_coord: f32,
    y_coord: f32,
    z_coord: f32,
}

impl ImprovedNoise {
    /// Builds the permutation table by consuming the shared RNG (octaves must
    /// construct their generators in order for determinism).
    pub fn new(random: &mut WorldRandom) -> Self {
        let x_coord = random.next_float() * 256.0;
        let y_coord = random.next_float() * 256.0;
        let z_coord = random.next_float() * 256.0;

        let mut permutations = [0i32; 512];
        for (i, slot) in permutations.iter_mut().take(256).enumerate() {
            *slot = i as i32;
        }
        for l in 0..256 {
            let j = (random.next_bounded_int(256 - l as i32) + l as i32) as usize;
            permutations.swap(l, j);
            permutations[l + 256] = permutations[l];
        }
        Self {
            permutations,
            x_coord,
            y_coord,
            z_coord,
        }
    }

    fn perm(&self, i: i32) -> i32 {
        self.permutations[(i & 511) as usize]
    }

    fn grad(index: i32, x: f32, y: f32, z: f32) -> f32 {
        let i = (index & 15) as usize;
        GRAD_X[i] * x + GRAD_Y[i] * y + GRAD_Z[i] * z
    }

    fn lerp(t: f32, a: f32, b: f32) -> f32 {
        a + t * (b - a)
    }

    fn fade(t: f32) -> f32 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    /// Accumulates one octave into `out` over an `x_size × y_size × z_size`
    /// lattice (y-fastest order, matching the reference), sampling at
    /// `offset + index * scale` and adding `value / noise_scale`.
    #[allow(clippy::too_many_arguments)] // the reference lattice call shape
    pub fn accumulate(
        &self,
        out: &mut [f32],
        offset: (f32, f32, f32),
        size: (usize, usize, usize),
        scale: (f32, f32, f32),
        noise_scale: f32,
    ) {
        let (x_offset, y_offset, z_offset) = offset;
        let (x_size, y_size, z_size) = size;
        let (x_scale, y_scale, z_scale) = scale;
        let inv = 1.0 / noise_scale;
        let mut index = 0;

        for x_step in 0..x_size {
            let x = x_offset + x_step as f32 * x_scale + self.x_coord;
            let x_floor = x.floor();
            let xi = x_floor as i32 & 255;
            let xf = x - x_floor;
            let x_fade = Self::fade(xf);

            for z_step in 0..z_size {
                let z = z_offset + z_step as f32 * z_scale + self.z_coord;
                let z_floor = z.floor();
                let zi = z_floor as i32 & 255;
                let zf = z - z_floor;
                let z_fade = Self::fade(zf);

                // Cell corner hashes are y-dependent; cache per distinct cell.
                let mut last_yi = -1;
                let mut corners = (0.0f32, 0.0f32, 0.0f32, 0.0f32);

                for y_step in 0..y_size {
                    let y = y_offset + y_step as f32 * y_scale + self.y_coord;
                    let y_floor = y.floor();
                    let yi = y_floor as i32 & 255;
                    let yf = y - y_floor;
                    let y_fade = Self::fade(yf);

                    if y_step == 0 || yi != last_yi {
                        last_yi = yi;
                        let a = self.perm(xi) + yi;
                        let aa = self.perm(a) + zi;
                        let ab = self.perm(a + 1) + zi;
                        let b = self.perm(xi + 1) + yi;
                        let ba = self.perm(b) + zi;
                        let bb = self.perm(b + 1) + zi;
                        corners = (
                            Self::lerp(
                                x_fade,
                                Self::grad(self.perm(aa), xf, yf, zf),
                                Self::grad(self.perm(ba), xf - 1.0, yf, zf),
                            ),
                            Self::lerp(
                                x_fade,
                                Self::grad(self.perm(ab), xf, yf - 1.0, zf),
                                Self::grad(self.perm(bb), xf - 1.0, yf - 1.0, zf),
                            ),
                            Self::lerp(
                                x_fade,
                                Self::grad(self.perm(aa + 1), xf, yf, zf - 1.0),
                                Self::grad(self.perm(ba + 1), xf - 1.0, yf, zf - 1.0),
                            ),
                            Self::lerp(
                                x_fade,
                                Self::grad(self.perm(ab + 1), xf, yf - 1.0, zf - 1.0),
                                Self::grad(self.perm(bb + 1), xf - 1.0, yf - 1.0, zf - 1.0),
                            ),
                        );
                    }

                    let y1 = Self::lerp(y_fade, corners.0, corners.1);
                    let y2 = Self::lerp(y_fade, corners.2, corners.3);
                    out[index] += Self::lerp(z_fade, y1, y2) * inv;
                    index += 1;
                }
            }
        }
    }
}

/// A stack of [`ImprovedNoise`] octaves at halving frequency contribution.
pub struct OctaveNoise {
    octaves: Vec<ImprovedNoise>,
}

impl OctaveNoise {
    /// Builds `count` octaves, consuming the RNG in construction order.
    pub fn new(random: &mut WorldRandom, count: usize) -> Self {
        Self {
            octaves: (0..count).map(|_| ImprovedNoise::new(random)).collect(),
        }
    }

    /// Fills `out` with summed octave noise over a 3D lattice anchored at the
    /// integer offset, with per-axis scales (reference `generateNoiseOctaves`).
    #[allow(clippy::too_many_arguments)] // the reference lattice call shape
    pub fn sample_3d(
        &self,
        out: &mut [f32],
        offset: (i32, i32, i32),
        size: (usize, usize, usize),
        scale: (f32, f32, f32),
    ) {
        out.fill(0.0);
        let mut amplitude = 1.0f32;
        for octave in &self.octaves {
            let mut x = offset.0 as f32 * amplitude * scale.0;
            let y = offset.1 as f32 * amplitude * scale.1;
            let mut z = offset.2 as f32 * amplitude * scale.2;
            // Wrap the integer part to keep the lattice coordinates in float
            // precision range far from the origin (reference behavior).
            let xk = x.floor() as i64;
            let zk = z.floor() as i64;
            x -= xk as f32;
            z -= zk as f32;
            let xk = xk % 16_777_216;
            let zk = zk % 16_777_216;
            x += xk as f32;
            z += zk as f32;

            octave.accumulate(
                out,
                (x, y, z),
                size,
                (
                    scale.0 * amplitude,
                    scale.1 * amplitude,
                    scale.2 * amplitude,
                ),
                amplitude,
            );
            amplitude /= 2.0;
        }
    }

    /// 2D convenience form: a flat `x_size × z_size` lattice at fixed y=10
    /// (reference bouncer signature).
    pub fn sample_2d(
        &self,
        out: &mut [f32],
        offset: (i32, i32),
        size: (usize, usize),
        scale: (f32, f32),
    ) {
        self.sample_3d(
            out,
            (offset.0, 10, offset.1),
            (size.0, 1, size.1),
            (scale.0, 1.0, scale.1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_per_seed() {
        let sample = |seed: i64| -> Vec<f32> {
            let mut random = WorldRandom::new(seed);
            let octaves = OctaveNoise::new(&mut random, 4);
            let mut out = vec![0.0; 5 * 33 * 5];
            octaves.sample_3d(
                &mut out,
                (12, 0, -7),
                (5, 33, 5),
                (684.412, 684.412, 684.412),
            );
            out
        };
        assert_eq!(sample(42), sample(42));
        assert_ne!(sample(42), sample(43));
    }

    #[test]
    fn noise_varies_over_space_and_stays_finite() {
        let mut random = WorldRandom::new(1);
        let octaves = OctaveNoise::new(&mut random, 8);
        let mut out = vec![0.0; 5 * 5];
        octaves.sample_2d(&mut out, (0, 0), (5, 5), (200.0, 200.0));
        assert!(out.iter().all(|v| v.is_finite()));
        let distinct: std::collections::HashSet<u32> = out.iter().map(|v| v.to_bits()).collect();
        assert!(distinct.len() > 1, "flat noise would flatten all terrain");
    }

    #[test]
    fn far_lattices_produce_continuous_neighbors() {
        // Adjacent lattice columns sampled in two separate calls must agree
        // (the offset wrap must not tear chunk borders).
        let mut random = WorldRandom::new(9);
        let octaves = OctaveNoise::new(&mut random, 4);
        let mut left = vec![0.0; 5 * 5];
        let mut right = vec![0.0; 5 * 5];
        octaves.sample_2d(&mut left, (1000, 0), (5, 5), (200.0, 200.0));
        octaves.sample_2d(&mut right, (1004, 0), (5, 5), (200.0, 200.0));
        // Column x=4 of the left call is column x=0 of the right call.
        for z in 0..5 {
            assert!(
                (left[4 * 5 + z] - right[z]).abs() < 1e-3,
                "seam mismatch at z={z}"
            );
        }
    }
}

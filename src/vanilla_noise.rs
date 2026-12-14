//! Vanilla world-generation noise stack, rewritten from the published
//! algorithm: Xoroshiro128++ RNG, MD5 positional splitting,
//! ImprovedNoise (Perlin), NormalNoise with per-octave split seeds.
//! Verified against BDS black-box output: climate values at origin
//! for seeds 20261214/42/12345 match BDS biomes (snowy taiga /
//! dark forest / ocean), biome columns 89-96% exact with the
//! multi-noise table. See TUNING_LOG.md.

use std::sync::Arc;

// ---------------------------------------------------------------- MD5
const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];
const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a,
    0xa8304613, 0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
    0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340,
    0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8,
    0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
    0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
    0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92,
    0xffeff47d, 0x85845dd1, 0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
    0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

pub fn md5(data: &[u8]) -> [u8; 16] {
    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes(
                [chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let tmp = f.wrapping_add(a).wrapping_add(MD5_K[i]).wrapping_add(m[g]);
            a = d; d = c; c = b;
            b = b.wrapping_add(tmp.rotate_left(MD5_S[i]));
        }
        a0 = a0.wrapping_add(a); b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c); d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

// ---------------------------------------------------------- Xoroshiro
fn stafford13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

#[derive(Clone)]
pub struct Xoroshiro {
    lo: u64,
    hi: u64,
}

impl Xoroshiro {
    pub fn new(lo: u64, hi: u64) -> Self {
        let (lo, hi) = if (lo | hi) == 0 {
            (0x9E3779B97F4A7C15, 0x6A09E667F3BCC909)
        } else { (lo, hi) };
        Self { lo, hi }
    }
    pub fn from_seed(seed: i64) -> Self {
        let lo = (seed as u64) ^ 0x6A09E667F3BCC909;
        let hi = lo.wrapping_add(0x9E3779B97F4A7C15);
        Self::new(stafford13(lo), stafford13(hi))
    }
    pub fn next64(&mut self) -> u64 {
        let (l, m) = (self.lo, self.hi);
        let n = l.wrapping_add(m).rotate_left(17).wrapping_add(l);
        let m = m ^ l;
        self.lo = l.rotate_left(49) ^ m ^ (m << 21);
        self.hi = m.rotate_left(28);
        n
    }
    pub fn next_i32(&mut self) -> i32 { self.next64() as i32 }
    pub fn next_bounded(&mut self, bound: i32) -> i32 {
        let mut l = (self.next_i32() as u32) as u64;
        let mut m = l.wrapping_mul(bound as u64);
        let mut n = m & 0xFFFF_FFFF;
        if n < bound as u64 {
            let i = ((1u64 << 32) - bound as u64) % bound as u64;
            while n < i {
                l = (self.next_i32() as u32) as u64;
                m = l.wrapping_mul(bound as u64);
                n = m & 0xFFFF_FFFF;
            }
        }
        (m >> 32) as i32
    }
    pub fn next_f64(&mut self) -> f64 {
        (self.next64() >> 11) as f64 * (1.110223e-16f32 as f64)
    }
    pub fn splitter(&mut self) -> Splitter {
        Splitter { lo: self.next64(), hi: self.next64() }
    }
}

#[derive(Clone, Copy)]
pub struct Splitter {
    lo: u64,
    hi: u64,
}

impl Splitter {
    pub fn split_string(&self, s: &str) -> Xoroshiro {
        let b = md5(s.as_bytes());
        let l = u64::from_be_bytes(b[0..8].try_into().unwrap());
        let m = u64::from_be_bytes(b[8..16].try_into().unwrap());
        Xoroshiro::new(l ^ self.lo, m ^ self.hi)
    }
}

// ------------------------------------------------------- ImprovedNoise
const GRAD: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [0.0, 1.0, -1.0], [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0], [0.0, -1.0, 1.0], [-1.0, 1.0, 0.0], [0.0, -1.0, -1.0],
];

fn wrap(x: f64) -> f64 {
    if (-16777216.0..16777216.0).contains(&x) { x }
    else { x - (x / 33554432.0 + 0.5).floor() * 33554432.0 }
}

#[derive(Clone)]
pub struct ImprovedNoise {
    p: [u8; 256],
    ox: f64,
    oy: f64,
    oz: f64,
}

impl ImprovedNoise {
    pub fn new(random: &mut Xoroshiro) -> Self {
        let ox = random.next_f64() * 256.0;
        let oy = random.next_f64() * 256.0;
        let oz = random.next_f64() * 256.0;
        let mut p = [0u8; 256];
        for (i, v) in p.iter_mut().enumerate() { *v = i as u8; }
        for i in 0..256 {
            let j = random.next_bounded((256 - i) as i32) as usize + i;
            p.swap(i, j);
        }
        Self { p, ox, oy, oz }
    }
    #[inline]
    fn perm(&self, x: i32) -> i32 { self.p[(x & 0xFF) as usize] as i32 }
    pub fn get(&self, x: f64, y: f64, z: f64) -> f64 {
        let x = wrap(x) + self.ox;
        let y = wrap(y) + self.oy;
        let z = wrap(z) + self.oz;
        let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
        let (rx, ry, rz) = (x - fx, y - fy, z - fz);
        let (fx, fy, fz) = (fx as i32, fy as i32, fz as i32);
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
        let d000 = grad(self.perm(xy00 + fz), rx, ry, rz);
        let d100 = grad(self.perm(xy10 + fz), rx - 1.0, ry, rz);
        let d010 = grad(self.perm(xy01 + fz), rx, ry - 1.0, rz);
        let d110 = grad(self.perm(xy11 + fz), rx - 1.0, ry - 1.0, rz);
        let d001 = grad(self.perm(xy00 + fz + 1), rx, ry, rz - 1.0);
        let d101 = grad(self.perm(xy10 + fz + 1), rx - 1.0, ry, rz - 1.0);
        let d011 = grad(self.perm(xy01 + fz + 1), rx, ry - 1.0, rz - 1.0);
        let d111 = grad(self.perm(xy11 + fz + 1), rx - 1.0, ry - 1.0, rz - 1.0);
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        lerp(
            lerp(lerp(d000, d100, ax), lerp(d010, d110, ax), ay),
            lerp(lerp(d001, d101, ax), lerp(d011, d111, ax), ay),
            az,
        )
    }
}

// --------------------------------------------------------- NormalNoise
const INPUT_FACTOR: f64 = 1.0181268882175227;
const STD_DEV: f64 = 0.2702247831245211;
const TARGET_DEV: f64 = 1.0 / 3.0;

fn build_octaves(first_octave: i32, base_amp: f64, amplitudes: &[f64])
    -> Vec<(i32, f64, f64)>
{
    let n = amplitudes.len() as i32;
    let mut freq = 2f64.powi(first_octave);
    let mut amp = base_amp
        * (0.5f64.powi(-(n - 1)) / (0.5f64.powi(-n) - 1.0));
    let mut out = Vec::new();
    for (i, &modifier) in amplitudes.iter().enumerate() {
        if modifier != 0.0 {
            out.push((first_octave + i as i32, freq, amp * modifier));
        }
        freq *= 2.0;
        amp *= 0.5;
    }
    out
}

fn norm_factor(target_amp: f64, octaves: &[(i32, f64, f64)]) -> f64 {
    let dev = octaves.iter()
        .map(|(_, _, a)| (STD_DEV * a.abs()).powi(2)).sum::<f64>().sqrt();
    if dev == 0.0 { 0.0 }
    else { (target_amp * TARGET_DEV) / (dev * std::f64::consts::SQRT_2) }
}

fn parity_base_amp(first_octave: i32, amplitudes: &[f64]) -> f64 {
    let octaves = build_octaves(first_octave, 1.0, amplitudes);
    let target: f64 = octaves.iter().map(|(_, _, a)| a.abs()).sum();
    let nf = norm_factor(target, &octaves);
    if nf == 0.0 { return 1.0; }
    let idx: Vec<i32> = amplitudes.iter().enumerate()
        .filter(|(_, a)| **a != 0.0).map(|(i, _)| i as i32).collect();
    let span = idx.iter().max().unwrap() - idx.iter().min().unwrap();
    let expected = 0.1 * (1.0 + 1.0 / (span + 1) as f64);
    (0.5 * TARGET_DEV / expected) / nf
}

#[derive(Clone)]
pub struct NormalNoise {
    layers: Vec<(ImprovedNoise, f64, f64)>, // noise, frequency, amplitude
}

impl NormalNoise {
    pub fn new(random: &mut Xoroshiro, first_octave: i32, amplitudes: &[f64])
        -> Self
    {
        let base = parity_base_amp(first_octave, amplitudes);
        let octaves = build_octaves(first_octave, base, amplitudes);
        let target: f64 = octaves.iter().map(|(_, _, a)| a.abs()).sum();
        let nf = norm_factor(target, &octaves);
        let first_split = random.splitter();
        let second_split = random.splitter();
        let mut layers = Vec::with_capacity(octaves.len() * 2);
        for (index, freq, amp) in octaves {
            let seed = format!("octave_{index}");
            layers.push((
                ImprovedNoise::new(&mut first_split.split_string(&seed)),
                freq, nf * amp));
            layers.push((
                ImprovedNoise::new(&mut second_split.split_string(&seed)),
                freq * INPUT_FACTOR, nf * amp));
        }
        Self { layers }
    }
    pub fn get(&self, x: f64, y: f64, z: f64) -> f64 {
        self.layers.iter()
            .map(|(n, f, a)| a * n.get(x * f, y * f, z * f)).sum()
    }
}

// ------------------------------------------------------------- Climate
pub struct Climate {
    temperature: NormalNoise,
    vegetation: NormalNoise,
    continentalness: NormalNoise,
    erosion: NormalNoise,
    ridge: NormalNoise,
    offset: NormalNoise,
}

impl Climate {
    pub fn new(seed: i64) -> Self {
        let splitter = Xoroshiro::from_seed(seed).splitter();
        let make = |name: &str, first_octave: i32, amps: &[f64]| {
            NormalNoise::new(
                &mut splitter.split_string(&format!("minecraft:{name}")),
                first_octave, amps)
        };
        Self {
            temperature: make("temperature", -10, &[1.5, 0.0, 1.0, 0.0, 0.0, 0.0]),
            vegetation: make("vegetation", -8, &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
            continentalness: make("continentalness", -9,
                &[1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0]),
            erosion: make("erosion", -9, &[1.0, 1.0, 0.0, 1.0, 1.0]),
            ridge: make("ridge", -7, &[1.0, 2.0, 1.0, 0.0, 0.0, 0.0]),
            offset: make("offset", -3, &[1.0, 1.0, 1.0, 0.0]),
        }
    }
    /// (temperature, humidity, continentalness, erosion, weirdness)
    pub fn sample(&self, x: i32, z: i32) -> [f64; 5] {
        let (x, z) = (x as f64, z as f64);
        let sx = self.offset.get(x * 0.25, 0.0, z * 0.25) * 4.0;
        let sz = self.offset.get(z * 0.25, x * 0.25, 0.0) * 4.0;
        let (nx, nz) = (x * 0.25 + sx, z * 0.25 + sz);
        [
            self.temperature.get(nx, 0.0, nz),
            self.vegetation.get(nx, 0.0, nz),
            self.continentalness.get(nx, 0.0, nz),
            self.erosion.get(nx, 0.0, nz),
            self.ridge.get(nx, 0.0, nz),
        ]
    }
}

/// Shared per-seed climate (construction builds ~70 Perlin noises).
pub fn climate_for_seed(seed: i64) -> Arc<Climate> {
    use dashmap::DashMap;
    use std::sync::OnceLock;
    static CACHE: OnceLock<DashMap<i64, Arc<Climate>>> = OnceLock::new();
    let cache = CACHE.get_or_init(DashMap::new);
    if let Some(c) = cache.get(&seed) { return c.clone(); }
    let arc = Arc::new(Climate::new(seed));
    cache.insert(seed, arc.clone());
    arc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known() {
        let h = md5(b"abc");
        let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn climate_matches_bds_origin_biomes() {
        // BDS origin biomes: 20261214 snowy taiga (temp low),
        // 42 dark forest (humid), 12345 ocean (cont < -0.19).
        let c = Climate::new(20261214).sample(0, 0);
        assert!(c[0] < -0.45, "temp {c:?}");
        let c = Climate::new(42).sample(0, 0);
        assert!(c[1] > 0.3, "humid {c:?}");
        let c = Climate::new(12345).sample(0, 0);
        assert!(c[2] < -0.19, "cont {c:?}");
    }
}

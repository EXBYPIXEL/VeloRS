//! The worldgen RNG: a port of Nukkit's `NukkitRandom` (GPL-3.0, logic
//! re-implemented), kept bit-compatible so noise tables and populator rolls
//! are deterministic for a given seed across platforms and releases.
//!
//! It is deliberately *not* a crypto or general-purpose RNG — worldgen only.

/// Deterministic worldgen RNG (`NukkitRandom`-compatible).
#[derive(Debug, Clone)]
pub struct WorldRandom {
    seed: i64,
}

impl WorldRandom {
    /// Seeds the generator. Matching the reference, the seed is truncated to
    /// 32 bits and diffused through CRC-32 of its big-endian bytes.
    pub fn new(seed: i64) -> Self {
        let mut random = Self { seed: 0 };
        random.set_seed(seed);
        random
    }

    /// Re-seeds in place (chunk-local reseeding in generators).
    pub fn set_seed(&mut self, seed: i64) {
        let bytes = (seed as i32).to_be_bytes();
        self.seed = i64::from(crc32(&bytes));
    }

    fn next_signed_int(&mut self) -> i32 {
        let t =
            ((self.seed.wrapping_mul(65_535).wrapping_add(31_337) as i32) >> 8).wrapping_add(1_337);
        self.seed ^= i64::from(t);
        t
    }

    /// A non-negative pseudo-random `i32`.
    pub fn next_int(&mut self) -> i32 {
        self.next_signed_int() & 0x7fff_ffff
    }

    /// A float in `[0, 1]`.
    pub fn next_float(&mut self) -> f32 {
        self.next_int() as f32 / 0x7fff_ffff as f32
    }

    /// A double in `[0, 1]`.
    pub fn next_double(&mut self) -> f64 {
        f64::from(self.next_int()) / f64::from(0x7fff_ffffu32 as i32)
    }

    /// An integer in `[0, bound)` (0 when `bound` is 0), reference modulo bias
    /// included — bit-compatibility beats uniformity here.
    pub fn next_bounded_int(&mut self, bound: i32) -> i32 {
        if bound == 0 {
            0
        } else {
            self.next_int() % bound
        }
    }

    /// An integer in `[start, end]` inclusive.
    pub fn next_range(&mut self, start: i32, end: i32) -> i32 {
        start + self.next_int() % (end + 1 - start)
    }
}

/// CRC-32 (IEEE, reflected) over `data` — only used for seed diffusion.
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_known_vector() {
        // Standard IEEE CRC-32 test vector.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn sequences_are_deterministic_per_seed() {
        let mut a = WorldRandom::new(12_345);
        let mut b = WorldRandom::new(12_345);
        for _ in 0..64 {
            assert_eq!(a.next_int(), b.next_int());
        }
        let mut c = WorldRandom::new(54_321);
        let a_vals: Vec<i32> = (0..16).map(|_| a.next_int()).collect();
        let c_vals: Vec<i32> = (0..16).map(|_| c.next_int()).collect();
        assert_ne!(a_vals, c_vals);
    }

    #[test]
    fn bounded_values_stay_in_range() {
        let mut random = WorldRandom::new(7);
        for _ in 0..256 {
            let v = random.next_bounded_int(16);
            assert!((0..16).contains(&v));
            let r = random.next_range(3, 9);
            assert!((3..=9).contains(&r));
            let f = random.next_float();
            assert!((0.0..=1.0).contains(&f));
        }
    }
}

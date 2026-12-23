//! Horizon's `RandomSource.PositionalRandomFactory`, harmonized to Bedrock's
//! [`BlockPos`]: `at`/`fromSeed`/`fromHashOf` keep vanilla's exact seeding
//! arithmetic for both the legacy and xoroshiro factories. The one addition
//! is `from_hash_of_utf16`, for names that arrive as Java UTF-16 units rather
//! than a Rust `&str`; it must produce the same stream as `from_hash_of` on
//! the equivalent string.
use super::{LegacyRandom, RandomSource, XoroshiroRandom, seed_from_hash, seed_from_hash_utf16};
use crate::java_hash_map::{java_string_hash, java_string_hash_utf16};
use crate::position::BlockPos;

#[allow(clippy::wrong_self_convention)] // These are seeded factories, matching Java's fromSeed/fromHashOf.
pub trait PositionalRandom {
    type Source: RandomSource;
    /// `at(x, y, z)`: a fresh source seeded from the position alone.
    fn at(&self, position: BlockPos) -> Self::Source;
    /// `fromSeed(seed)`. Note the factories differ, as in vanilla: legacy
    /// ignores the factory seed, xoroshiro xors it into both state words.
    fn from_seed(&self, seed: i64) -> Self::Source;
    /// `fromHashOf(name)`: a fresh source seeded from the name alone.
    fn from_hash_of(&self, name: &str) -> Self::Source;
    /// `fromHashOf` for a name already in Java UTF-16 units (see module docs).
    fn from_hash_of_utf16(&self, name: &[u16]) -> Self::Source;
}

/// `LegacyRandomSource.LegacyPositionalRandomFactory`. Vanilla stores the
/// full factory seed and xors it into each derived seed before the LCG's own
/// `(seed ^ MULTIPLIER) & MASK` scrambling; only the low 48 bits of that
/// result can ever affect a stream, so only that precomputed `base` is kept.
/// Equality is therefore behavioural: factory seeds differing only above
/// bit 47 compare equal, as their streams are identical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyPositionalRandom {
    base: u64,
}
impl LegacyPositionalRandom {
    pub const fn new(seed: i64) -> Self {
        Self {
            base: (seed as u64 ^ LegacyRandom::MULTIPLIER) & LegacyRandom::MASK,
        }
    }

    /// `new LegacyRandomSource(derived ^ factorySeed)`, via the precomputed
    /// base: masking each xor operand first is the same 48-bit state.
    fn derive(&self, derived: i64) -> LegacyRandom {
        LegacyRandom::from_state((derived as u64 & LegacyRandom::MASK) ^ self.base)
    }

    // The `PositionalRandom` methods in inherent form, as both generators
    // already expose their `RandomSource` methods: a concrete factory
    // (from `new`, or from the inherent `fork_positional`) held without
    // `PositionalRandom` in scope otherwise gets E0599 for every
    // derivation. Each delegates to the trait method, so the seeded
    // stream is identical whichever form a caller resolves to.
    /// Inherent form of `PositionalRandom::at`; see above.
    pub fn at(&self, position: BlockPos) -> LegacyRandom {
        <Self as PositionalRandom>::at(self, position)
    }
    /// Inherent form of `PositionalRandom::from_seed`; see above.
    pub fn from_seed(&self, seed: i64) -> LegacyRandom {
        <Self as PositionalRandom>::from_seed(self, seed)
    }
    /// Inherent form of `PositionalRandom::from_hash_of`; see above.
    pub fn from_hash_of(&self, name: &str) -> LegacyRandom {
        <Self as PositionalRandom>::from_hash_of(self, name)
    }
    /// Inherent form of `PositionalRandom::from_hash_of_utf16`; see above.
    pub fn from_hash_of_utf16(&self, name: &[u16]) -> LegacyRandom {
        <Self as PositionalRandom>::from_hash_of_utf16(self, name)
    }
}
impl PositionalRandom for LegacyPositionalRandom {
    type Source = LegacyRandom;
    fn at(&self, position: BlockPos) -> Self::Source {
        self.derive(position_seed(position))
    }
    fn from_seed(&self, seed: i64) -> Self::Source {
        // Vanilla's legacy `fromSeed` does not xor the factory seed.
        LegacyRandom::new(seed)
    }
    fn from_hash_of(&self, name: &str) -> Self::Source {
        // Java widens `String.hashCode()` to `long` sign-extended.
        self.derive(i64::from(java_string_hash(name)))
    }
    fn from_hash_of_utf16(&self, name: &[u16]) -> Self::Source {
        self.derive(i64::from(java_string_hash_utf16(name.iter().copied())))
    }
}
/// `XoroshiroRandomSource.XoroshiroPositionalRandomFactory`: vanilla's
/// `seedLo`/`seedHi`, xored into the derived state words exactly as there
/// (`at` touches only the low word; `fromSeed`/`fromHashOf` touch both).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XoroshiroPositionalRandom {
    seed_lo: u64,
    seed_hi: u64,
}
impl XoroshiroPositionalRandom {
    pub const fn new(seed_lo: u64, seed_hi: u64) -> Self {
        Self { seed_lo, seed_hi }
    }

    // Inherent forms of the `PositionalRandom` methods, for the same
    // reason as on `LegacyPositionalRandom` above: a concrete factory
    // held without the trait in scope must still derive. Each delegates
    // to the trait method, so the seeded stream is identical either way.
    /// Inherent form of `PositionalRandom::at`; see above.
    pub fn at(&self, position: BlockPos) -> XoroshiroRandom {
        <Self as PositionalRandom>::at(self, position)
    }
    /// Inherent form of `PositionalRandom::from_seed`; see above.
    pub fn from_seed(&self, seed: i64) -> XoroshiroRandom {
        <Self as PositionalRandom>::from_seed(self, seed)
    }
    /// Inherent form of `PositionalRandom::from_hash_of`; see above.
    pub fn from_hash_of(&self, name: &str) -> XoroshiroRandom {
        <Self as PositionalRandom>::from_hash_of(self, name)
    }
    /// Inherent form of `PositionalRandom::from_hash_of_utf16`; see above.
    pub fn from_hash_of_utf16(&self, name: &[u16]) -> XoroshiroRandom {
        <Self as PositionalRandom>::from_hash_of_utf16(self, name)
    }
}
impl PositionalRandom for XoroshiroPositionalRandom {
    type Source = XoroshiroRandom;
    fn at(&self, position: BlockPos) -> Self::Source {
        XoroshiroRandom::from_state(position_seed(position) as u64 ^ self.seed_lo, self.seed_hi)
    }
    fn from_seed(&self, seed: i64) -> Self::Source {
        XoroshiroRandom::from_state(seed as u64 ^ self.seed_lo, seed as u64 ^ self.seed_hi)
    }
    fn from_hash_of(&self, name: &str) -> Self::Source {
        let [lo, hi] = seed_from_hash(name);
        XoroshiroRandom::from_state(lo ^ self.seed_lo, hi ^ self.seed_hi)
    }
    fn from_hash_of_utf16(&self, name: &[u16]) -> Self::Source {
        let [lo, hi] = seed_from_hash_utf16(name);
        XoroshiroRandom::from_state(lo ^ self.seed_lo, hi ^ self.seed_hi)
    }
}
/// Mth.getSeed's signed Java arithmetic, including the initial int product.
pub const fn position_seed(position: BlockPos) -> i64 {
    let mixed = position.x.wrapping_mul(3_129_871) as i64
        ^ (position.z as i64).wrapping_mul(116_129_781)
        ^ position.y as i64;
    mixed
        .wrapping_mul(mixed)
        .wrapping_mul(42_317_861)
        .wrapping_add(mixed.wrapping_mul(11))
        >> 16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_positional_matches_direct_seeding() {
        let seeds = [0, 1, -1, 42, 123456789, -987654321, i64::MAX, i64::MIN];
        let positions = [
            BlockPos::new(0, 0, 0),
            BlockPos::new(10, 64, -20),
            BlockPos::new(-1000, 320, 5000),
            BlockPos::new(123456, -64, -654321),
        ];

        for &s in &seeds {
            let factory = LegacyPositionalRandom::new(s);
            for &pos in &positions {
                let mut direct = LegacyRandom::new(position_seed(pos) ^ s);
                let mut opt = factory.at(pos);
                for _ in 0..10 {
                    assert_eq!(direct.next_int(), opt.next_int());
                }
            }

            for name in ["minecraft:ore", "minecraft:tree", "test", ""] {
                let mut direct =
                    LegacyRandom::new(java_string_hash(name) as i64 ^ s);
                let mut opt = factory.from_hash_of(name);
                for _ in 0..10 {
                    assert_eq!(direct.next_int(), opt.next_int());
                }
            }
        }
    }

    #[test]
    fn position_seed_matches_mth_get_seed_golden_values() {
        // Independently computed from vanilla `Mth.getSeed` signed Java
        // arithmetic (int product for x, long products thereafter, `>> 16`).
        for (pos, expected) in [
            (BlockPos::new(0, 0, 0), 0),
            (BlockPos::new(1, 0, 0), 133_076_631_897_947),
            (BlockPos::new(0, 1, 0), 645),
            (BlockPos::new(0, 0, 1), -20_769_809_646_864),
            (BlockPos::new(10, 64, -20), -62_212_282_568_415),
            (BlockPos::new(-1000, 320, 5000), 9_753_314_043_152),
            (BlockPos::new(123456, -64, -654321), -27_306_016_327_327),
            (
                BlockPos::new(i32::MAX, i32::MIN, i32::MIN),
                129_069_924_205_376,
            ),
        ] {
            assert_eq!(position_seed(pos), expected, "{pos:?}");
        }
    }

    #[test]
    fn from_seed_asymmetry_and_utf16_equivalence() {
        // Legacy `fromSeed` ignores the factory seed; xoroshiro xors it
        // into both words. `fromHashOf` on UTF-16 units (including a
        // surrogate pair) must equal the `&str` form for both factories.
        for name in ["minecraft:ore", "", "héllo\u{1f600}"] {
            let units: Vec<u16> = name.encode_utf16().collect();
            for factory_seed in [0i64, 42, -1, i64::MIN] {
                let legacy = LegacyPositionalRandom::new(factory_seed);
                let mut a = legacy.from_hash_of(name);
                let mut b = legacy.from_hash_of_utf16(&units);
                let mut c = legacy.from_seed(factory_seed);
                let mut direct = LegacyRandom::new(factory_seed);
                for _ in 0..10 {
                    assert_eq!(a.next_long(), b.next_long());
                    assert_eq!(c.next_long(), direct.next_long());
                }
            }
            let xoroshiro = XoroshiroPositionalRandom::new(0x0123_4567_89ab_cdef, 42);
            let mut a = xoroshiro.from_hash_of(name);
            let mut b = xoroshiro.from_hash_of_utf16(&units);
            for _ in 0..10 {
                assert_eq!(a.next_long(), b.next_long());
            }
        }
    }

    #[test]
    fn xoroshiro_positional_matches_direct_state_xor() {
        let (lo, hi) = (0xdead_beef_cafe_f00du64, 0x0123_4567_89ab_cdefu64);
        let factory = XoroshiroPositionalRandom::new(lo, hi);
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(10, 64, -20),
            BlockPos::new(-1000, 320, 5000),
        ] {
            // `at` xors only the low word.
            let mut a = factory.at(pos);
            let mut b = XoroshiroRandom::from_state(position_seed(pos) as u64 ^ lo, hi);
            for _ in 0..10 {
                assert_eq!(a.next_long(), b.next_long());
            }
        }
        for seed in [0i64, 1, -1, i64::MAX, i64::MIN] {
            // `fromSeed` xors both words.
            let mut a = factory.from_seed(seed);
            let mut b = XoroshiroRandom::from_state(seed as u64 ^ lo, seed as u64 ^ hi);
            for _ in 0..10 {
                assert_eq!(a.next_long(), b.next_long());
            }
        }
        // All-zero derived state takes vanilla's golden/silver remap,
        // inherited from `XoroshiroRandom::from_state`.
        let zero = XoroshiroPositionalRandom::new(position_seed(BlockPos::new(0, 0, 0)) as u64, 0);
        let mut a = zero.at(BlockPos::new(0, 0, 0));
        let mut b = XoroshiroRandom::from_state(0, 0);
        for _ in 0..10 {
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    #[test]
    fn concrete_factories_inherent_surface_matches_trait() {
        // Plain calls resolve to the inherent wrappers (inherent methods
        // win over trait methods); fully-qualified calls are the trait
        // form a generic caller uses. Both must seed identical streams
        // for every derivation, on both factories.
        let pos = BlockPos::new(-1000, 320, 5000);
        let name = "héllo\u{1f600}";
        let units: Vec<u16> = name.encode_utf16().collect();

        let legacy = LegacyPositionalRandom::new(-987_654_321);
        let mut pairs = [
            (
                legacy.at(pos),
                <LegacyPositionalRandom as PositionalRandom>::at(&legacy, pos),
            ),
            (
                legacy.from_seed(i64::MIN),
                <LegacyPositionalRandom as PositionalRandom>::from_seed(&legacy, i64::MIN),
            ),
            (
                legacy.from_hash_of(name),
                <LegacyPositionalRandom as PositionalRandom>::from_hash_of(&legacy, name),
            ),
            (
                legacy.from_hash_of_utf16(&units),
                <LegacyPositionalRandom as PositionalRandom>::from_hash_of_utf16(&legacy, &units),
            ),
        ];
        for (inherent, trait_form) in &mut pairs {
            for _ in 0..10 {
                assert_eq!(inherent.next_long(), trait_form.next_long());
            }
        }

        let xoroshiro = XoroshiroPositionalRandom::new(0xdead_beef_cafe_f00d, 42);
        let mut pairs = [
            (
                xoroshiro.at(pos),
                <XoroshiroPositionalRandom as PositionalRandom>::at(&xoroshiro, pos),
            ),
            (
                xoroshiro.from_seed(i64::MAX),
                <XoroshiroPositionalRandom as PositionalRandom>::from_seed(&xoroshiro, i64::MAX),
            ),
            (
                xoroshiro.from_hash_of(name),
                <XoroshiroPositionalRandom as PositionalRandom>::from_hash_of(&xoroshiro, name),
            ),
            (
                xoroshiro.from_hash_of_utf16(&units),
                <XoroshiroPositionalRandom as PositionalRandom>::from_hash_of_utf16(
                    &xoroshiro, &units,
                ),
            ),
        ];
        for (inherent, trait_form) in &mut pairs {
            for _ in 0..10 {
                assert_eq!(inherent.next_long(), trait_form.next_long());
            }
        }
    }

    #[test]
    #[ignore = "benchmark"]
    fn benchmark_legacy_positional_at() {
        use std::time::Instant;
        let s = 123456789i64;
        let factory = LegacyPositionalRandom::new(s);
        let positions: Vec<BlockPos> = (0..10_000)
            .map(|i| BlockPos::new((i * 17) % 1000, (i * 31) % 256, (i * 47) % 1000))
            .collect();

        // Baseline (recalculating seed ^ MULTIPLIER & MASK every call):
        let start = Instant::now();
        let iters = 200;
        let mut sum_base = 0i64;
        for _ in 0..iters {
            for &pos in &positions {
                let mut r = LegacyRandom::new(position_seed(pos) ^ s);
                sum_base = sum_base.wrapping_add(r.next_int() as i64);
            }
        }
        let elapsed_base = start.elapsed();

        // Optimized (precomputed 48-bit base):
        let start = Instant::now();
        let mut sum_opt = 0i64;
        for _ in 0..iters {
            for &pos in &positions {
                let mut r = factory.at(pos);
                sum_opt = sum_opt.wrapping_add(r.next_int() as i64);
            }
        }
        let elapsed_opt = start.elapsed();

        assert_eq!(sum_base, sum_opt);
        println!(
            "benchmark_legacy_positional_at ({} queries):\n  Baseline (origin/main): {:?} ({:.2} ns/query)\n  Optimized (48-bit precomputed): {:?} ({:.2} ns/query)\n  Speedup: {:.2}x ({:.1}% faster)",
            positions.len() * iters,
            elapsed_base,
            elapsed_base.as_nanos() as f64 / (positions.len() * iters) as f64,
            elapsed_opt,
            elapsed_opt.as_nanos() as f64 / (positions.len() * iters) as f64,
            elapsed_base.as_secs_f64() / elapsed_opt.as_secs_f64(),
            (1.0 - elapsed_opt.as_secs_f64() / elapsed_base.as_secs_f64()) * 100.0
        );
    }
}

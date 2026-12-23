use crate::{Isa, Simd, private};

/// Always-available scalar reference token (1×`f32`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ScalarToken;

impl private::Sealed for ScalarToken {}

impl Simd for ScalarToken {
    const ISA: Isa = Isa::Scalar;
    const F32_LANES: usize = 1;
    const HAS_FAST_LUT16: bool = false;

    type F32 = f32;
    type Mask32 = bool;
    type Lut16F32 = [f32; 16];

    #[inline(always)]
    fn splat_f32(self, value: f32) -> f32 {
        value
    }
    #[inline(always)]
    fn load_f32(self, slice: &[f32]) -> f32 {
        slice[0]
    }
    #[inline(always)]
    fn store_f32(self, slice: &mut [f32], value: f32) {
        slice[0] = value;
    }
    #[inline(always)]
    fn add_f32(self, a: f32, b: f32) -> f32 {
        a + b
    }
    #[inline(always)]
    fn sub_f32(self, a: f32, b: f32) -> f32 {
        a - b
    }
    #[inline(always)]
    fn mul_f32(self, a: f32, b: f32) -> f32 {
        a * b
    }
    #[inline(always)]
    fn div_f32(self, a: f32, b: f32) -> f32 {
        a / b
    }
    #[inline(always)]
    fn abs_f32(self, a: f32) -> f32 {
        // Pure sign-bit clear, matching the vector backends' AND/XOR sign ops.
        // `f32::abs` does not guarantee NaN payload preservation, so it cannot
        // uphold the trait's bit-exact contract for (signaling) NaN inputs.
        f32::from_bits(a.to_bits() & 0x7fff_ffff)
    }
    #[inline(always)]
    fn neg_f32(self, a: f32) -> f32 {
        // Pure sign-bit flip; `-a` likewise leaves NaN payload unspecified.
        f32::from_bits(a.to_bits() ^ 0x8000_0000)
    }
    #[inline(always)]
    fn cmp_lt_f32(self, a: f32, b: f32) -> bool {
        a < b
    }
    #[inline(always)]
    fn cmp_le_f32(self, a: f32, b: f32) -> bool {
        a <= b
    }
    #[inline(always)]
    fn cmp_gt_f32(self, a: f32, b: f32) -> bool {
        a > b
    }
    #[inline(always)]
    fn cmp_ge_f32(self, a: f32, b: f32) -> bool {
        a >= b
    }
    #[inline(always)]
    fn cmp_eq_f32(self, a: f32, b: f32) -> bool {
        a == b
    }
    #[inline(always)]
    fn mask_and(self, a: bool, b: bool) -> bool {
        a & b
    }
    #[inline(always)]
    fn mask_or(self, a: bool, b: bool) -> bool {
        a | b
    }
    #[inline(always)]
    fn mask_not(self, a: bool) -> bool {
        !a
    }
    #[inline(always)]
    fn mask_bitmask(self, m: bool) -> u32 {
        u32::from(m)
    }
    #[inline(always)]
    fn mask_any(self, m: bool) -> bool {
        m
    }
    #[inline(always)]
    fn mask_all(self, m: bool) -> bool {
        m
    }
    #[inline(always)]
    fn select_f32(self, mask: bool, when_true: f32, when_false: f32) -> f32 {
        // Bitwise blend, mirroring the vector backends' blend ops: no
        // data-dependent branch at the source level, and the selected lane
        // is copied bit-for-bit (signaling-NaN payload, signed zero).
        let m = (mask as u32).wrapping_neg();
        f32::from_bits((when_true.to_bits() & m) | (when_false.to_bits() & !m))
    }
    #[inline(always)]
    fn prepare_lut16_f32(self, table: &[f32; 16]) -> [f32; 16] {
        *table
    }
    #[inline(always)]
    fn lookup_lut16_u8(self, lut: &[f32; 16], idx: &[u8]) -> f32 {
        lut[(idx[0] & 15) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abs_and_neg_are_pure_sign_bit_ops_preserving_nan_payloads() {
        let s = ScalarToken;
        // (input bits, abs bits, neg bits): signaling/quiet NaNs with payloads,
        // signed zeros, infinities, and an ordinary negative value.
        let cases: [(u32, u32, u32); 6] = [
            (0xff80_0001, 0x7f80_0001, 0x7f80_0001), // negative signaling NaN
            (0x7fc0_1234, 0x7fc0_1234, 0xffc0_1234), // positive quiet NaN, payload
            (0x8000_0000, 0x0000_0000, 0x0000_0000), // -0.0
            (0x0000_0000, 0x0000_0000, 0x8000_0000), // +0.0
            (0xff80_0000, 0x7f80_0000, 0x7f80_0000), // -inf
            (0xc020_0000, 0x4020_0000, 0x4020_0000), // -2.5
        ];
        for (input, abs_bits, neg_bits) in cases {
            let a = f32::from_bits(input);
            assert_eq!(s.abs_f32(a).to_bits(), abs_bits, "abs({input:#010x})");
            assert_eq!(s.neg_f32(a).to_bits(), neg_bits, "neg({input:#010x})");
            // Negation is an involution on raw bits, payload included.
            assert_eq!(s.neg_f32(s.neg_f32(a)).to_bits(), input);
        }
    }

    #[test]
    fn select_is_bit_exact_blend_for_both_masks() {
        let s = ScalarToken;
        // (when_true bits, when_false bits): signaling/quiet NaN payloads,
        // signed zeros, infinities, subnormal and max-finite extremes.
        let cases: [(u32, u32); 4] = [
            (0xff80_0001, 0x8000_0000), // negative signaling NaN vs -0.0
            (0x0000_0000, 0x7fc0_1234), // +0.0 vs quiet NaN with payload
            (0xff80_0000, 0x4020_0000), // -inf vs 2.5
            (0x8000_0001, 0x7f7f_ffff), // negative min subnormal vs max finite
        ];
        for (true_bits, false_bits) in cases {
            let when_true = f32::from_bits(true_bits);
            let when_false = f32::from_bits(false_bits);
            assert_eq!(
                s.select_f32(true, when_true, when_false).to_bits(),
                true_bits,
                "select(true, {true_bits:#010x}, {false_bits:#010x})"
            );
            assert_eq!(
                s.select_f32(false, when_true, when_false).to_bits(),
                false_bits,
                "select(false, {true_bits:#010x}, {false_bits:#010x})"
            );
        }
    }
}

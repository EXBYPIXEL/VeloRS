//! Bundle weight arithmetic: Horizon's exact `Fraction` (checked integer
//! operations retain the pinned behavior, including intermediate overflow
//! errors, except add/subtract/multiply/divide below). This is the single arithmetic
//! owner: `horizon-items`' `bundle` module computes bundle contents
//! weight (bees-first, nested `+1/16`, iterative so crafted nesting
//! cannot overflow the stack) with
//! this `Fraction`, and Bedrock bundle insert/room/fullness output flows
//! through it. No second weight computation lives here.
//! Negation is a private helper of subtract
//! (grep of the live tree shows no external caller), not part
//! of the `pub` surface; every remaining `pub` item is used by
//! `horizon-items`' `bundle` (and `numerator`/`denominator`
//! additionally by the Bedrock weight readers in
//! `src/crafting.rs`/`src/containers.rs`/`src/items.rs`).
//!
//! Like the Java `Fraction`, construction keeps the unreduced
//! numerator/denominator representation (so the checked overflow
//! points stay pinned), but equality is by value: `2/4 == 1/2`,
//! matching `compare_to` returning `Equal` for them. Apart from
//! negating via `0 - x`, add/subtract/multiply/divide return the
//! reduced form: they use `i64` intermediates, so an exact result
//! whose reduced form fits `i32` is not rejected for `i32`
//! intermediate overflow alone (e.g.
//! `1431655765/2 + -2147483647/3 == 1/6`,
//! `50021/50021 * 50029/50029 == 1/1`, and
//! `2 / (i32::MIN/3) == -3/1073741824` even though the divisor's
//! inverse alone is unrepresentable); a reduced
//! result that still does not fit remains `ExcessiveWeight`.
//! The harmonization at the `i32::MIN` edge: when reducing by a
//! common factor first makes the sign flip / negation
//! representable in `i32`, that exact result is returned instead of
//! rejecting it for the intermediate negation overflow alone (Java
//! wraps there and breaks its positive-denominator invariant).

#[derive(Clone, Copy, Debug)]
pub struct Fraction {
    numerator: i32,
    denominator: i32,
}
impl PartialEq for Fraction {
    fn eq(&self, other: &Self) -> bool {
        // Single comparison owner: equality is exactly
        // `compare_to` reporting `Equal` (value equality, not
        // representation equality).
        self.compare_to(*other) == std::cmp::Ordering::Equal
    }
}
impl Eq for Fraction {}
// Ordering and hashing follow the same value semantics as `Eq`
// (Java's `Fraction` is `Comparable`): the inherent `compare_to`
// alone left `Fraction` unusable with `sort`/`BTreeMap`/`HashMap`,
// and a derived `Hash` would have hashed the unreduced
// representation, so equal values like `2/4` and `1/2` would land
// in different buckets. `Hash` therefore hashes the reduced form
// (zero always reduces to `0/1`; `i32::MIN` over an even
// denominator reduces before any negation is needed).
impl PartialOrd for Fraction {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Fraction {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.compare_to(*other)
    }
}
impl std::hash::Hash for Fraction {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let reduced = self.reduced();
        reduced.numerator.hash(state);
        reduced.denominator.hash(state);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExcessiveWeight;
fn gcd_magnitude(a: i32, b: i32) -> i64 {
    let (mut a, mut b) = (i64::from(a).abs(), i64::from(b).abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}
fn gcd(a: i32, b: i32) -> i32 {
    // Every call passes a positive denominator as `b`, so the gcd
    // is at most `b` and fits `i32`. Magnitudes fit `u32` even
    // for `i32::MIN`, so this hot helper (hash, add/subtract
    // denominator gcd, integer-multiply cancellation) runs
    // 32-bit Euclid instead of widening to `i64` modulo.
    debug_assert!(b > 0);
    // Trivial gcds on the bundle hot path (`1/64` weights,
    // integer denominators, zero remainders): no Euclid modulo.
    if a == 0 {
        return b;
    }
    if b == 1 || a == 1 || a == -1 {
        return 1;
    }
    let (a_abs, b_abs) = (a.unsigned_abs(), b.unsigned_abs());
    // Power-of-two side (bundle denominators `16`/`64`, stack
    // capacities): the gcd is the smaller power of two dividing
    // the other side, so no Euclid modulo at all. The shift
    // fits `i32` because positive `b` has at most 30 trailing
    // zeros. Checked `b` first: it is the denominator side.
    if b_abs & (b_abs - 1) == 0 || a_abs & (a_abs - 1) == 0 {
        return 1i32 << a_abs.trailing_zeros().min(b_abs.trailing_zeros());
    }
    let (mut a, mut b) = (a_abs, b_abs);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a as i32
}
fn gcd_i64(a: i64, b: i64) -> i64 {
    // Callers pass a positive denominator bounded by `i32::MAX` squared,
    // so the gcd fits `i64`.
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a as i64
}
impl Fraction {
    pub fn numerator(self) -> i32 {
        self.numerator
    }
    pub fn denominator(self) -> i32 {
        self.denominator
    }
    pub const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };
    pub const ONE: Self = Self {
        numerator: 1,
        denominator: 1,
    };
    pub fn new(mut numerator: i32, mut denominator: i32) -> Result<Self, ExcessiveWeight> {
        if denominator == 0 {
            return Err(ExcessiveWeight);
        }
        if denominator < 0 {
            if numerator == i32::MIN || denominator == i32::MIN {
                // Reduce first: e.g. `i32::MIN / -2` is exactly
                // `1073741824 / 1` and `2 / i32::MIN` is exactly
                // `-1 / 1073741824`; only the unreduced sign flip
                // overflows. Quotients still fit `i32` (the worst
                // case is `i32::MIN / 1` itself, which the checked
                // flips below then reject as unrepresentable).
                let d = gcd_magnitude(numerator, denominator);
                numerator = (i64::from(numerator) / d) as i32;
                denominator = (i64::from(denominator) / d) as i32;
            }
            numerator = numerator.checked_neg().ok_or(ExcessiveWeight)?;
            denominator = denominator.checked_neg().ok_or(ExcessiveWeight)?;
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }
    fn reduced(self) -> Self {
        // Already-reduced forms the bundle sum and hash hit
        // constantly (`ZERO`, integers, `1/64`-style unit
        // weights): skip the gcd and both divisions. Zero
        // canonicalizes to `0/1`, as the general path returns.
        if self.numerator == 0 {
            return Self::ZERO;
        }
        if self.denominator == 1 || self.numerator == 1 || self.numerator == -1 {
            return self;
        }
        // Power-of-two denominator (bundle `16`/`64` weights):
        // the common factor is `2^shift`, so reduction is two
        // exact shifts instead of a gcd plus two `i32`
        // divisions. `shift` never exceeds the numerator's
        // trailing zeros, so the arithmetic shift loses no
        // bits even for negative numerators (and `i32::MIN`,
        // whose magnitude has 31 trailing zeros, is capped by
        // the denominator's at most 30).
        if self.denominator & (self.denominator - 1) == 0 {
            let shift = self
                .numerator
                .unsigned_abs()
                .trailing_zeros()
                .min(self.denominator.trailing_zeros());
            return Self {
                numerator: self.numerator >> shift,
                denominator: self.denominator >> shift,
            };
        }
        let d = gcd(self.numerator, self.denominator);
        Self {
            numerator: self.numerator / d,
            denominator: self.denominator / d,
        }
    }
    fn checked_negate(self) -> Result<Self, ExcessiveWeight> {
        if self.numerator == i32::MIN {
            // `-(i32::MIN / 6)` is exactly `1073741824 / 3`: reduce
            // by the common factor first. With an odd denominator
            // the reduced numerator would be `2147483648`, which
            // no `i32` representation holds, so that stays an error.
            let d = gcd(self.numerator, self.denominator);
            if d == 1 {
                return Err(ExcessiveWeight);
            }
            return Ok(Self {
                numerator: (-(i64::from(self.numerator) / i64::from(d))) as i32,
                denominator: self.denominator / d,
            });
        }
        Ok(Self {
            numerator: self.numerator.checked_neg().ok_or(ExcessiveWeight)?,
            denominator: self.denominator,
        })
    }
    fn add_sub(self, other: Self, is_add: bool) -> Result<Self, ExcessiveWeight> {
        if self.numerator == 0 && !is_add {
            // Negation keeps its pinned `i32::MIN` harmonization.
            return other.checked_negate();
        }
        // Zero and same-denominator fast paths (the bundle sum
        // starts from `ZERO` and adds weights whose reduced
        // denominators repeat): both return exactly the reduced
        // form the general `i64` path below returns, without its
        // scaled products and wide gcd. The negate case above
        // keeps precedence, so `0 - x` stays unreduced as pinned.
        if other.numerator == 0 {
            return Ok(self.reduced());
        }
        if is_add && self.numerator == 0 {
            return Ok(other.reduced());
        }
        if self.denominator == other.denominator {
            let t = if is_add {
                i64::from(self.numerator) + i64::from(other.numerator)
            } else {
                i64::from(self.numerator) - i64::from(other.numerator)
            };
            if t == 0 {
                return Ok(Self::ZERO);
            }
            // `gcd(t, denominator) == gcd(t % denominator,
            // denominator)`, and the remainder's magnitude is
            // below the denominator, so it fits `i32` even when
            // `t` itself (up to `2^32 - 1`) does not.
            let d = i64::from(gcd(
                (t % i64::from(self.denominator)) as i32,
                self.denominator,
            ));
            return Ok(Self {
                numerator: i32::try_from(t / d).map_err(|_| ExcessiveWeight)?,
                denominator: (i64::from(self.denominator) / d) as i32,
            });
        }
        // Exact `i64` path for every denominator pair (native uses
        // BigInteger when denominators share a factor; restricting the
        // wide path to that case rejected exact, representable results
        // for coprime denominators on `i32` intermediate overflow
        // alone). Each scaled numerator is at most
        // `2^31 * (2^31 - 1)` in magnitude, so their sum/difference
        // and the lcm denominator fit `i64`. Only a reduced result
        // that still exceeds `i32` is `ExcessiveWeight`.
        let d1 = i64::from(gcd(self.denominator, other.denominator));
        let self_scale = i64::from(other.denominator) / d1;
        let other_scale = i64::from(self.denominator) / d1;
        let u = i64::from(self.numerator) * self_scale;
        let v = i64::from(other.numerator) * other_scale;
        let t = if is_add { u + v } else { u - v };
        if t == 0 {
            return Ok(Self::ZERO);
        }
        // One denominator divides the other (the bundle sum's
        // usual case: denominators `1`/`16`/`64`, e.g. the nested
        // `+1/16` added to a `.../64` weight): a scale of `1`
        // means the lcm denominator is the larger denominator
        // itself, already in `i32` range, so reduction needs
        // only `gcd(t % denominator, denominator)` in `i32`
        // (the remainder's magnitude is below the denominator)
        // instead of a 64-bit Euclid over `t` (up to ~`2^62`).
        // `gcd(t, denominator)` is the same value either way,
        // so the reduced form and the `ExcessiveWeight` edge
        // are exactly the general path's.
        if self_scale == 1 || other_scale == 1 {
            let denominator = if self_scale == 1 {
                self.denominator
            } else {
                other.denominator
            };
            let d = i64::from(gcd(
                (t % i64::from(denominator)) as i32,
                denominator,
            ));
            return Ok(Self {
                numerator: i32::try_from(t / d).map_err(|_| ExcessiveWeight)?,
                denominator: (i64::from(denominator) / d) as i32,
            });
        }
        let denominator = i64::from(self.denominator) * self_scale;
        let d = gcd_i64(t, denominator);
        Ok(Self {
            numerator: i32::try_from(t / d).map_err(|_| ExcessiveWeight)?,
            denominator: i32::try_from(denominator / d).map_err(|_| ExcessiveWeight)?,
        })
    }
    pub fn checked_add(self, other: Self) -> Result<Self, ExcessiveWeight> {
        self.add_sub(other, true)
    }
    pub fn checked_subtract(self, other: Self) -> Result<Self, ExcessiveWeight> {
        self.add_sub(other, false)
    }
    pub fn checked_multiply(self, other: Self) -> Result<Self, ExcessiveWeight> {
        if self.numerator == 0 || other.numerator == 0 {
            return Ok(Self::ZERO);
        }
        // Integer fast path: the bundle weight path multiplies
        // every stack weight by `Fraction::new(count, 1)`, so one
        // denominator is 1 on the hot path. Reducing `a/b` first
        // and then cancelling `k` against the reduced denominator
        // needs only `i32` gcds instead of an `i64` gcd over a
        // numerator product of up to 62 bits. The result is the
        // same reduced form the general path returns: with
        // `a1/b1` reduced and `g2 = gcd(k, b1)`, both `a1` and
        // `k/g2` are coprime to `b1/g2`, so their product over
        // `b1/g2` is fully reduced with a positive denominator.
        let integer_multiple = if other.denominator == 1 {
            Some((self.numerator, self.denominator, other.numerator))
        } else if self.denominator == 1 {
            Some((other.numerator, other.denominator, self.numerator))
        } else {
            None
        };
        if let Some((a, b, k)) = integer_multiple {
            // `gcd(x, 1)` and `gcd(+-1, b1)` are always 1; skip
            // those Euclid runs (single-item stacks multiply by 1).
            let g1 = if b == 1 { 1 } else { gcd(a, b) };
            let (a1, b1) = (a / g1, b / g1);
            let g2 = if b1 == 1 || k == 1 || k == -1 {
                1
            } else {
                gcd(k, b1)
            };
            return Ok(Self {
                numerator: i32::try_from(i64::from(a1) * i64::from(k / g2))
                    .map_err(|_| ExcessiveWeight)?,
                denominator: b1 / g2,
            });
        }
        // Exact `i64` path, like add/subtract: cross-cancelling in
        // `i32` only removes factors shared across the two
        // fractions, not factors each unreduced fraction shares
        // within itself, so e.g. `50021/50021 * 50029/50029`
        // overflowed both `i32` products (`2502500609`) although
        // the exact reduced product is `1/1`. The numerator
        // product is at most `2^62` in magnitude and the
        // denominator product at most `(2^31 - 1)^2`, so both fit
        // `i64`; only a reduced result that still exceeds `i32`
        // is `ExcessiveWeight`.
        let numerator = i64::from(self.numerator) * i64::from(other.numerator);
        let denominator = i64::from(self.denominator) * i64::from(other.denominator);
        let d = gcd_i64(numerator, denominator);
        Ok(Self {
            numerator: i32::try_from(numerator / d).map_err(|_| ExcessiveWeight)?,
            denominator: i32::try_from(denominator / d).map_err(|_| ExcessiveWeight)?,
        })
    }
    pub fn checked_divide_by(self, other: Self) -> Result<Self, ExcessiveWeight> {
        if other.numerator == 0 {
            return Err(ExcessiveWeight);
        }
        if self.numerator == 0 {
            return Ok(Self::ZERO);
        }
        // Fast paths for the divisors the bundle path actually
        // divides by: a unit piece weight (`1/max_stack`, the
        // room quotient) and an integer capacity (the normalized
        // weight). Both reduce `self` first and cancel the one
        // remaining common factor with an `i32` gcd, instead of
        // two `i64` cross products plus a 62-bit `gcd_i64`; the
        // result is the same fully reduced form the general path
        // returns (the surviving numerator and denominator
        // factors are pairwise coprime), and only a reduced
        // result exceeding `i32` is `ExcessiveWeight`. An
        // `i32::MIN` integer divisor stays on the general path,
        // whose sign flip is already `i64`-safe.
        if other.numerator == 1 || other.numerator == -1 {
            let reduced = self.reduced();
            let g = gcd(other.denominator, reduced.denominator);
            let numerator = i64::from(reduced.numerator)
                * i64::from(other.denominator / g)
                * i64::from(other.numerator);
            return Ok(Self {
                numerator: i32::try_from(numerator).map_err(|_| ExcessiveWeight)?,
                denominator: reduced.denominator / g,
            });
        }
        if other.denominator == 1 && other.numerator != i32::MIN {
            let k = other.numerator;
            let reduced = self.reduced();
            let g = gcd(reduced.numerator, k.abs());
            return Ok(Self {
                numerator: i32::try_from(
                    i64::from(reduced.numerator / g) * i64::from(k.signum()),
                )
                .map_err(|_| ExcessiveWeight)?,
                denominator: i32::try_from(
                    i64::from(reduced.denominator) * i64::from(k.abs() / g),
                )
                .map_err(|_| ExcessiveWeight)?,
            });
        }
        // Exact `i64` path, not multiply-by-inverse: the inverse
        // alone can be unrepresentable while the quotient is not
        // (e.g. `2 / (i32::MIN / 3) == -3/1073741824` and
        // `(i32::MIN / 3) / (i32::MIN / 3) == 1/1`), and routing
        // through it rejected those. Each cross product is at
        // most `2^31 * (2^31 - 1)` in magnitude, so both fit
        // `i64` and negating either for the sign flip is safe;
        // only a reduced result that still exceeds `i32` is
        // `ExcessiveWeight`.
        let mut numerator = i64::from(self.numerator) * i64::from(other.denominator);
        let mut denominator = i64::from(self.denominator) * i64::from(other.numerator);
        if denominator < 0 {
            numerator = -numerator;
            denominator = -denominator;
        }
        let d = gcd_i64(numerator, denominator);
        Ok(Self {
            numerator: i32::try_from(numerator / d).map_err(|_| ExcessiveWeight)?,
            denominator: i32::try_from(denominator / d).map_err(|_| ExcessiveWeight)?,
        })
    }
    pub fn int_value(self) -> i32 {
        // Integer fractions are the bundle room quotient's usual
        // shape (`remaining / (1/max_stack)` reduces to a
        // denominator of 1): the numerator is already the exact
        // value, so skip the `i32` division.
        if self.denominator == 1 {
            return self.numerator;
        }
        self.numerator.wrapping_div(self.denominator)
    }
    pub fn float_value(self) -> f32 {
        self.numerator as f32 / self.denominator as f32
    }
    pub fn compare_to(self, other: Self) -> std::cmp::Ordering {
        // Same denominator (including identical representations):
        // numerator order is value order, no cross products.
        if self.denominator == other.denominator {
            return self.numerator.cmp(&other.numerator);
        }
        let first = i64::from(self.numerator) * i64::from(other.denominator);
        let second = i64::from(other.numerator) * i64::from(self.denominator);
        first.cmp(&second)
    }
}
#[cfg(test)]
mod tests {
    use super::{ExcessiveWeight, Fraction};
    use std::cmp::Ordering;

    #[test]
    fn fraction_subtract_and_overflows() {
        let half = Fraction::new(1, 2).unwrap();
        let third = Fraction::new(1, 3).unwrap();
        assert_eq!(
            half.checked_subtract(third),
            Ok(Fraction::new(1, 6).unwrap())
        );
        assert_eq!(
            Fraction::ZERO.checked_subtract(third),
            Ok(Fraction::new(-1, 3).unwrap())
        );
        // Common denominator path reduces through d2.
        let five_sixths = Fraction::new(5, 6).unwrap();
        let one_sixth = Fraction::new(1, 6).unwrap();
        assert_eq!(
            five_sixths.checked_subtract(one_sixth),
            Ok(Fraction::new(2, 3).unwrap())
        );
        // Overflow on 0 - i32::MIN and coprime denominator overflow.
        let min_int = Fraction::new(i32::MIN, 1).unwrap();
        assert_eq!(
            Fraction::ZERO.checked_subtract(min_int),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(-1, 1).unwrap().checked_subtract(min_int),
            Ok(Fraction::new(i32::MAX, 1).unwrap())
        );
        let big_den_a = Fraction::new(1, 50_000).unwrap();
        let big_den_b = Fraction::new(1, 50_001).unwrap();
        assert_eq!(big_den_a.checked_subtract(big_den_b), Err(ExcessiveWeight));
    }

    #[test]
    fn fraction_add_sub_exact_when_reduced_result_fits() {
        // Coprime denominators: the `i32` scaled numerators
        // (`4294967295` and `-4294967294`) overflow, but the exact
        // reduced sum `1/6` fits; this used to be `ExcessiveWeight`
        // while the shared-factor path already used `i64`.
        let sum = Fraction::new(1_431_655_765, 2)
            .unwrap()
            .checked_add(Fraction::new(-2_147_483_647, 3).unwrap())
            .unwrap();
        assert_eq!((sum.numerator(), sum.denominator()), (1, 6));
        // Cancellation to zero with an lcm denominator over `i32::MAX`
        // is exactly `ZERO`, not excessive weight.
        assert_eq!(
            Fraction::new(99_991, 199_982)
                .unwrap()
                .checked_add(Fraction::new(-99_989, 199_978).unwrap()),
            Ok(Fraction::ZERO)
        );
        // Reduced representation, not the unreduced `10/12`.
        let reduced = Fraction::new(2, 4)
            .unwrap()
            .checked_add(Fraction::new(1, 3).unwrap())
            .unwrap();
        assert_eq!((reduced.numerator(), reduced.denominator()), (5, 6));
        // Genuinely unrepresentable reduced results stay errors:
        // `1/2500050000` (denominator) and `2147483648/1` (numerator).
        assert_eq!(
            Fraction::new(1, 50_000)
                .unwrap()
                .checked_subtract(Fraction::new(1, 50_001).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(i32::MAX, 1).unwrap().checked_add(Fraction::ONE),
            Err(ExcessiveWeight)
        );
    }

    #[test]
    fn fraction_multiply_exact_when_reduced_result_fits() {
        // Each factor is exactly one, but the cross-cancellation
        // gcds are both 1, so the old `i32` numerator and
        // denominator products (`2502500609`) overflowed and this
        // was `ExcessiveWeight` despite the exact product `1/1`.
        let product = Fraction::new(50_021, 50_021)
            .unwrap()
            .checked_multiply(Fraction::new(50_029, 50_029).unwrap())
            .unwrap();
        assert_eq!((product.numerator(), product.denominator()), (1, 1));
        // Sign flip at the `i32::MIN` edge: the unreduced
        // numerator product `2147483648` overflows `i32`, but the
        // exact reduced product fits.
        let flipped = Fraction::new(i32::MIN, 2)
            .unwrap()
            .checked_multiply(Fraction::new(-1, 1).unwrap())
            .unwrap();
        assert_eq!(
            (flipped.numerator(), flipped.denominator()),
            (1_073_741_824, 1)
        );
        // Genuinely unrepresentable reduced results stay errors:
        // `4294967294/1` (numerator) and `1/2500050000`
        // (denominator).
        assert_eq!(
            Fraction::new(i32::MAX, 1)
                .unwrap()
                .checked_multiply(Fraction::new(2, 1).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(1, 50_000)
                .unwrap()
                .checked_multiply(Fraction::new(1, 50_001).unwrap()),
            Err(ExcessiveWeight)
        );
    }

    #[test]
    fn fraction_multiply_by_integer_fast_path_reduces_fully() {
        // The integer fast path must return the same reduced
        // representation as the general path, not merely an equal
        // value: cancelling only `k` against the unreduced
        // denominator would leave `2/2` and `90/10`-style results.
        let by_two = Fraction::new(2, 4)
            .unwrap()
            .checked_multiply(Fraction::new(2, 1).unwrap())
            .unwrap();
        assert_eq!((by_two.numerator(), by_two.denominator()), (1, 1));
        // Integer on the left takes the same path.
        let left = Fraction::new(15, 1)
            .unwrap()
            .checked_multiply(Fraction::new(6, 10).unwrap())
            .unwrap();
        assert_eq!((left.numerator(), left.denominator()), (9, 1));
        // Partial cancellation on both gcd steps, with sign.
        let partial = Fraction::new(6, 35)
            .unwrap()
            .checked_multiply(Fraction::new(-14, 1).unwrap())
            .unwrap();
        assert_eq!((partial.numerator(), partial.denominator()), (-12, 5));
        // `i32::MIN` edge: `MIN/6 * 3` reduces to `-1073741824/1`;
        // the unreduced numerator product overflows `i32`.
        let min_edge = Fraction::new(i32::MIN, 6)
            .unwrap()
            .checked_multiply(Fraction::new(3, 1).unwrap())
            .unwrap();
        assert_eq!(
            (min_edge.numerator(), min_edge.denominator()),
            (-1_073_741_824, 1)
        );
        // A product that fits only after cancellation, and one
        // that genuinely does not fit, on the fast path.
        let fits = Fraction::new(i32::MAX, 2)
            .unwrap()
            .checked_multiply(Fraction::new(2, 1).unwrap())
            .unwrap();
        assert_eq!((fits.numerator(), fits.denominator()), (i32::MAX, 1));
        assert_eq!(
            Fraction::new(i32::MAX, 1)
                .unwrap()
                .checked_multiply(Fraction::new(2, 1).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(i32::MIN, 1)
                .unwrap()
                .checked_multiply(Fraction::new(-1, 1).unwrap()),
            Err(ExcessiveWeight)
        );
    }

    #[test]
    fn fraction_divide_and_overflows() {
        let three_quarters = Fraction::new(3, 4).unwrap();
        let one_sixteenth = Fraction::new(1, 16).unwrap();
        assert_eq!(
            three_quarters.checked_divide_by(one_sixteenth),
            Ok(Fraction::new(12, 1).unwrap())
        );
        assert_eq!(
            three_quarters.checked_divide_by(Fraction::new(-1, 4).unwrap()),
            Ok(Fraction::new(-3, 1).unwrap())
        );
        // Division by zero and unrepresentable i32::MIN quotients.
        assert_eq!(
            three_quarters.checked_divide_by(Fraction::ZERO),
            Err(ExcessiveWeight)
        );
        // Zero divided by a divisor whose inverse is
        // unrepresentable (`-3 / 2147483648`) is still exactly
        // zero; only division by zero itself stays an error.
        assert_eq!(
            Fraction::ZERO.checked_divide_by(Fraction::new(i32::MIN, 3).unwrap()),
            Ok(Fraction::ZERO)
        );
        assert_eq!(
            Fraction::ZERO.checked_divide_by(Fraction::ZERO),
            Err(ExcessiveWeight)
        );
        // Quotients whose divisor inverse alone is unrepresentable
        // (`-3 / 2147483648`) but whose exact reduced quotient
        // fits; routing through the inverse rejected both.
        let two_over_min_thirds = Fraction::new(2, 1)
            .unwrap()
            .checked_divide_by(Fraction::new(i32::MIN, 3).unwrap())
            .unwrap();
        assert_eq!(
            (
                two_over_min_thirds.numerator(),
                two_over_min_thirds.denominator()
            ),
            (-3, 1_073_741_824)
        );
        let min_thirds = Fraction::new(i32::MIN, 3).unwrap();
        assert_eq!(
            min_thirds.checked_divide_by(min_thirds),
            Ok(Fraction::ONE)
        );
        assert_eq!(
            Fraction::ONE.checked_divide_by(Fraction::new(i32::MIN, 1).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(i32::MAX, 1)
                .unwrap()
                .checked_divide_by(Fraction::new(1, 2).unwrap()),
            Err(ExcessiveWeight)
        );
    }

    #[test]
    fn fraction_divide_unit_and_integer_fast_paths_reduce_fully() {
        // Unit divisor (`1/max_stack` piece weight): cancelling
        // only the divisor denominator against the unreduced
        // denominator would leave `12/5` as e.g. `84/35`.
        let by_unit = Fraction::new(6, 35)
            .unwrap()
            .checked_divide_by(Fraction::new(1, 14).unwrap())
            .unwrap();
        assert_eq!((by_unit.numerator(), by_unit.denominator()), (12, 5));
        let by_neg_unit = Fraction::new(6, 35)
            .unwrap()
            .checked_divide_by(Fraction::new(-1, 14).unwrap())
            .unwrap();
        assert_eq!(
            (by_neg_unit.numerator(), by_neg_unit.denominator()),
            (-12, 5)
        );
        // Unreduced dividend reduces first on both fast paths.
        let unreduced_unit = Fraction::new(2, 4)
            .unwrap()
            .checked_divide_by(Fraction::new(1, 2).unwrap())
            .unwrap();
        assert_eq!(
            (unreduced_unit.numerator(), unreduced_unit.denominator()),
            (1, 1)
        );
        let unreduced_int = Fraction::new(2, 4)
            .unwrap()
            .checked_divide_by(Fraction::new(2, 1).unwrap())
            .unwrap();
        assert_eq!(
            (unreduced_int.numerator(), unreduced_int.denominator()),
            (1, 4)
        );
        // Integer divisor (capacity): sign, partial cancellation,
        // and a denominator that fits only after cancelling the
        // numerator factor (`6/MAX / 3 == 2/MAX`).
        let by_int = Fraction::new(6, 35)
            .unwrap()
            .checked_divide_by(Fraction::new(-14, 1).unwrap())
            .unwrap();
        assert_eq!((by_int.numerator(), by_int.denominator()), (-3, 245));
        let fits = Fraction::new(6, i32::MAX)
            .unwrap()
            .checked_divide_by(Fraction::new(3, 1).unwrap())
            .unwrap();
        assert_eq!((fits.numerator(), fits.denominator()), (2, i32::MAX));
        // `i32::MIN` edges: representable after reduction on the
        // unit path, unrepresentable negation stays an error,
        // and an `i32::MIN` integer divisor (general path) still
        // returns the exact reduced quotient.
        let min_unit = Fraction::new(i32::MIN, 6)
            .unwrap()
            .checked_divide_by(Fraction::new(1, 3).unwrap())
            .unwrap();
        assert_eq!(
            (min_unit.numerator(), min_unit.denominator()),
            (-1_073_741_824, 1)
        );
        let min_neg_one = Fraction::new(i32::MIN, 6)
            .unwrap()
            .checked_divide_by(Fraction::new(-1, 1).unwrap())
            .unwrap();
        assert_eq!(
            (min_neg_one.numerator(), min_neg_one.denominator()),
            (1_073_741_824, 3)
        );
        assert_eq!(
            Fraction::new(i32::MIN, 3)
                .unwrap()
                .checked_divide_by(Fraction::new(-1, 1).unwrap()),
            Err(ExcessiveWeight)
        );
        let by_min_int = Fraction::new(2, 1)
            .unwrap()
            .checked_divide_by(Fraction::new(i32::MIN, 1).unwrap())
            .unwrap();
        assert_eq!(
            (by_min_int.numerator(), by_min_int.denominator()),
            (-1, 1_073_741_824)
        );
        // Genuinely unrepresentable reduced quotients stay
        // errors on both fast paths (`2*MAX/1`, `1/(2*MAX)`).
        assert_eq!(
            Fraction::new(i32::MAX, 1)
                .unwrap()
                .checked_divide_by(Fraction::new(1, 2).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(1, i32::MAX)
                .unwrap()
                .checked_divide_by(Fraction::new(2, 1).unwrap()),
            Err(ExcessiveWeight)
        );
        // Already-reduced forms through the zero-add path:
        // zero canonicalizes, unit/integer weights keep their
        // exact representation.
        for (input, expected) in [
            ((0, 5), (0, 1)),
            ((1, 64), (1, 64)),
            ((-1, 64), (-1, 64)),
            ((5, 1), (5, 1)),
            ((i32::MIN, 1), (i32::MIN, 1)),
        ] {
            let sum = Fraction::ZERO
                .checked_add(Fraction::new(input.0, input.1).unwrap())
                .unwrap();
            assert_eq!((sum.numerator(), sum.denominator()), expected);
        }
    }

    #[test]
    fn fraction_min_edge_representable_results() {
        // Reducing by the common factor first makes these exact
        // results representable; only the unreduced negation of
        // `i32::MIN` overflowed before.
        assert_eq!(
            Fraction::new(i32::MIN, -2),
            Ok(Fraction::new(1_073_741_824, 1).unwrap())
        );
        assert_eq!(
            Fraction::new(2, i32::MIN),
            Ok(Fraction::new(-1, 1_073_741_824).unwrap())
        );
        assert_eq!(Fraction::new(i32::MIN, i32::MIN), Ok(Fraction::ONE));
        assert_eq!(Fraction::new(0, i32::MIN), Ok(Fraction::ZERO));
        let min_sixths = Fraction::new(i32::MIN, 6).unwrap();
        assert_eq!(
            min_sixths.checked_negate(),
            Ok(Fraction::new(1_073_741_824, 3).unwrap())
        );
        assert_eq!(
            Fraction::ONE.checked_divide_by(min_sixths),
            Ok(Fraction::new(-3, 1_073_741_824).unwrap())
        );
        // Genuinely unrepresentable reduced forms stay errors:
        // `2147483648 / 1`, `2147483648 / 3`, and `1 / (i32::MIN / 3)`
        // (denominator `2147483648`).
        assert_eq!(Fraction::new(i32::MIN, -1), Err(ExcessiveWeight));
        assert_eq!(Fraction::new(1, i32::MIN), Err(ExcessiveWeight));
        let min_thirds = Fraction::new(i32::MIN, 3).unwrap();
        assert_eq!(min_thirds.checked_negate(), Err(ExcessiveWeight));
        assert_eq!(
            Fraction::ONE.checked_divide_by(min_thirds),
            Err(ExcessiveWeight)
        );
    }

    #[test]
    fn fraction_int_float_and_compare() {
        let seven_thirds = Fraction::new(7, 3).unwrap();
        let neg_seven_thirds = Fraction::new(-7, 3).unwrap();
        assert_eq!(seven_thirds.int_value(), 2);
        assert_eq!(neg_seven_thirds.int_value(), -2);
        // Denominator-1 fast path returns the numerator exactly,
        // including at the `i32` edges.
        assert_eq!(Fraction::new(27, 1).unwrap().int_value(), 27);
        assert_eq!(Fraction::new(-27, 1).unwrap().int_value(), -27);
        assert_eq!(Fraction::new(i32::MIN, 1).unwrap().int_value(), i32::MIN);
        assert_eq!(Fraction::new(i32::MAX, 1).unwrap().int_value(), i32::MAX);
        assert_eq!(
            Fraction::new(3, 4).unwrap().float_value().to_bits(),
            0.75_f32.to_bits()
        );
        assert_eq!(
            Fraction::new(2, 4)
                .unwrap()
                .compare_to(Fraction::new(1, 2).unwrap()),
            Ordering::Equal
        );
        // Equality is by value, not by the unreduced representation
        // construction/arithmetic preserve for overflow pinning.
        assert_eq!(Fraction::new(2, 4).unwrap(), Fraction::new(1, 2).unwrap());
        assert_eq!(Fraction::new(-2, -4).unwrap(), Fraction::new(1, 2).unwrap());
        assert_eq!(Fraction::new(0, 5).unwrap(), Fraction::ZERO);
        assert_ne!(Fraction::new(1, 3).unwrap(), Fraction::new(1, 2).unwrap());
        assert_eq!(
            Fraction::new(1, 3)
                .unwrap()
                .compare_to(Fraction::new(1, 2).unwrap()),
            Ordering::Less
        );
        assert_eq!(
            Fraction::new(i32::MAX, 1)
                .unwrap()
                .compare_to(Fraction::new(i32::MAX - 1, 1).unwrap()),
            Ordering::Greater
        );
    }

    #[test]
    fn fraction_ord_and_hash_agree_with_value_equality() {
        use std::collections::{BTreeSet, HashSet};
        use std::hash::{Hash, Hasher};
        fn hash_of(f: Fraction) -> u64 {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            f.hash(&mut h);
            h.finish()
        }
        // Equal by value => equal hash and `Equal` ordering, even
        // though construction keeps the unreduced representation.
        let two_quarters = Fraction::new(2, 4).unwrap();
        let half = Fraction::new(1, 2).unwrap();
        assert_eq!(hash_of(two_quarters), hash_of(half));
        assert_eq!(two_quarters.cmp(&half), Ordering::Equal);
        assert_eq!(hash_of(Fraction::new(0, 5).unwrap()), hash_of(Fraction::ZERO));
        assert_eq!(
            hash_of(Fraction::new(i32::MIN, 2).unwrap()),
            hash_of(Fraction::new(-1_073_741_824, 1).unwrap())
        );
        // Ordering is by value across representations and signs.
        assert!(Fraction::new(1, 3).unwrap() < two_quarters);
        assert!(Fraction::new(-1, 2).unwrap() < Fraction::ZERO);
        let mut sorted = vec![half, Fraction::new(1, 3).unwrap(), Fraction::ONE];
        sorted.sort();
        assert_eq!(
            sorted,
            vec![Fraction::new(1, 3).unwrap(), half, Fraction::ONE]
        );
        // Both set kinds dedupe by value, not representation.
        assert_eq!(HashSet::from([two_quarters, half]).len(), 1);
        assert_eq!(BTreeSet::from([two_quarters, half]).len(), 1);
    }

    #[test]
    fn fraction_zero_and_same_denominator_fast_paths() {
        // Zero fast paths return the reduced form the general
        // path returns, not the unreduced operand.
        let zero_plus = Fraction::ZERO
            .checked_add(Fraction::new(2, 4).unwrap())
            .unwrap();
        assert_eq!((zero_plus.numerator(), zero_plus.denominator()), (1, 2));
        let minus_zero = Fraction::new(2, 4)
            .unwrap()
            .checked_subtract(Fraction::new(0, 7).unwrap())
            .unwrap();
        assert_eq!((minus_zero.numerator(), minus_zero.denominator()), (1, 2));
        // But `0 - x` keeps its pinned unreduced negation.
        let negated = Fraction::new(0, 5)
            .unwrap()
            .checked_subtract(Fraction::new(2, 4).unwrap())
            .unwrap();
        assert_eq!((negated.numerator(), negated.denominator()), (-2, 4));
        // Same-denominator sums whose numerator sum exceeds
        // `i32` still reduce exactly (`4294967294/2`, `.../6`).
        let max_halves = Fraction::new(i32::MAX, 2)
            .unwrap()
            .checked_add(Fraction::new(i32::MAX, 2).unwrap())
            .unwrap();
        assert_eq!(
            (max_halves.numerator(), max_halves.denominator()),
            (i32::MAX, 1)
        );
        let max_sixths = Fraction::new(i32::MAX, 6)
            .unwrap()
            .checked_add(Fraction::new(i32::MAX, 6).unwrap())
            .unwrap();
        assert_eq!(
            (max_sixths.numerator(), max_sixths.denominator()),
            (i32::MAX, 3)
        );
        // Cancellation to zero and genuinely unrepresentable
        // same-denominator differences stay exact/errors.
        let cancelled = Fraction::new(i32::MIN, 3)
            .unwrap()
            .checked_subtract(Fraction::new(i32::MIN, 3).unwrap())
            .unwrap();
        assert_eq!((cancelled.numerator(), cancelled.denominator()), (0, 1));
        assert_eq!(
            Fraction::new(i32::MIN, 2)
                .unwrap()
                .checked_subtract(Fraction::new(i32::MAX, 2).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(i32::MAX, 2)
                .unwrap()
                .checked_subtract(Fraction::new(i32::MIN, 2).unwrap()),
            Err(ExcessiveWeight)
        );
        // Same-denominator comparison at the `i32` edges.
        assert_eq!(
            Fraction::new(i32::MIN, 7)
                .unwrap()
                .compare_to(Fraction::new(i32::MAX, 7).unwrap()),
            Ordering::Less
        );
        assert_eq!(
            Fraction::new(5, 7)
                .unwrap()
                .compare_to(Fraction::new(-5, 7).unwrap()),
            Ordering::Greater
        );
        // Multiply by `+-1` and integer-by-integer still reduce.
        let by_one = Fraction::new(2, 4)
            .unwrap()
            .checked_multiply(Fraction::ONE)
            .unwrap();
        assert_eq!((by_one.numerator(), by_one.denominator()), (1, 2));
        let by_minus_one = Fraction::new(2, 4)
            .unwrap()
            .checked_multiply(Fraction::new(-1, 1).unwrap())
            .unwrap();
        assert_eq!(
            (by_minus_one.numerator(), by_minus_one.denominator()),
            (-1, 2)
        );
        let integers = Fraction::new(6, 1)
            .unwrap()
            .checked_multiply(Fraction::new(7, 1).unwrap())
            .unwrap();
        assert_eq!((integers.numerator(), integers.denominator()), (42, 1));
    }

    #[test]
    fn fraction_add_sub_divisor_denominator_fast_path() {
        // One denominator divides the other (both directions,
        // unreduced operands): the result is the same reduced
        // representation the general `i64` path returns, e.g.
        // the nested-bundle `1/16 + 32/64 == 9/16`.
        for (a, b, is_add, expected) in [
            ((1, 16), (32, 64), true, (9, 16)),
            ((1, 6), (1, 3), true, (1, 2)),
            ((3, 4), (1, 2), false, (1, 4)),
            ((1, 2), (3, 4), false, (-1, 4)),
            ((2, 4), (1, 2), false, (0, 1)),
            // Negative `t` with a nonzero remainder:
            // `(i32::MIN + 2) / 4 == -1073741823/2`, and with a
            // zero remainder: `(i32::MIN + 2) / 6 == -357913941/1`.
            ((i32::MIN, 4), (1, 2), true, (-1_073_741_823, 2)),
            ((i32::MIN, 6), (1, 3), true, (-357_913_941, 1)),
            // `t == 3 * i32::MAX` exceeds `i32`, but the reduced
            // `i32::MAX/2` fits; reduction must not be skipped.
            ((i32::MAX, 6), (i32::MAX, 3), true, (i32::MAX, 2)),
        ] {
            let lhs = Fraction::new(a.0, a.1).unwrap();
            let rhs = Fraction::new(b.0, b.1).unwrap();
            let result = if is_add {
                lhs.checked_add(rhs)
            } else {
                lhs.checked_subtract(rhs)
            }
            .unwrap();
            assert_eq!(
                (result.numerator(), result.denominator()),
                expected,
                "{a:?} {} {b:?}",
                if is_add { "+" } else { "-" }
            );
        }
        // Genuinely unrepresentable reduced results on this
        // path stay errors: `(2 * i32::MAX + 1) / 2` and
        // `(i32::MAX + 1) / i32::MAX`.
        assert_eq!(
            Fraction::new(i32::MAX, 1)
                .unwrap()
                .checked_add(Fraction::new(1, 2).unwrap()),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(1, i32::MAX)
                .unwrap()
                .checked_add(Fraction::ONE),
            Err(ExcessiveWeight)
        );
    }

    #[test]
    fn fraction_gcd_power_of_two_fast_path() {
        // Either side a power of two (bundle denominators and
        // capacities), including signs and the `i32::MIN`
        // magnitude `2^31`, whose gcd with `2^30` is `2^30`.
        for (a, b, expected) in [
            (48, 64, 16),
            (-48, 64, 16),
            (49, 64, 1),
            (64, 48, 16),
            (-64, 36, 4),
            (64, 49, 1),
            (1 << 30, 12, 4),
            (i32::MIN, 64, 64),
            (i32::MIN, 1 << 30, 1 << 30),
            (0, 64, 64),
            // Neither side a power of two: Euclid fallthrough.
            (48, 36, 12),
        ] {
            assert_eq!(super::gcd(a, b), expected, "gcd({a}, {b})");
        }
        // The fast path feeds reduction: `48/64` reduces to `3/4`.
        let reduced = Fraction::ZERO
            .checked_add(Fraction::new(48, 64).unwrap())
            .unwrap();
        assert_eq!((reduced.numerator(), reduced.denominator()), (3, 4));
        // Power-of-two-denominator reduction by shifts, via
        // the zero-add path: signs, odd numerators (no shift),
        // reduction to an integer, the `i32::MIN` numerator,
        // and a non-power-of-two denominator still reducing
        // through the gcd path.
        for (input, expected) in [
            ((48, 64), (3, 4)),
            ((-48, 64), (-3, 4)),
            ((49, 64), (49, 64)),
            ((96, 64), (3, 2)),
            ((-96, 64), (-3, 2)),
            ((64, 64), (1, 1)),
            ((i32::MIN, 64), (-33_554_432, 1)),
            ((1 << 30, 1 << 30), (1, 1)),
            ((48, 36), (4, 3)),
        ] {
            let reduced = Fraction::ZERO
                .checked_add(Fraction::new(input.0, input.1).unwrap())
                .unwrap();
            assert_eq!(
                (reduced.numerator(), reduced.denominator()),
                expected,
                "{input:?}"
            );
        }
    }

    #[test]
    fn fraction_add_multiply_negate_divide() {
        // The operations the live bundle weight path sums with:
        // 32/64 + 8/16 fills a bundle exactly; nested +1/16 on top.
        let half = Fraction::new(1, 2).unwrap();
        assert_eq!(half.checked_add(half), Ok(Fraction::ONE));
        assert_eq!(
            Fraction::ONE.checked_add(Fraction::new(1, 16).unwrap()),
            Ok(Fraction::new(17, 16).unwrap())
        );
        assert_eq!(
            Fraction::new(1, 64).unwrap()
                .checked_multiply(Fraction::new(32, 1).unwrap()),
            Ok(half)
        );
        assert_eq!(half.checked_negate(), Ok(Fraction::new(-1, 2).unwrap()));
        assert_eq!(
            Fraction::ONE.checked_divide_by(half),
            Ok(Fraction::new(2, 1).unwrap())
        );
        assert_eq!(
            Fraction::ONE.checked_divide_by(Fraction::ZERO),
            Err(ExcessiveWeight)
        );
        assert_eq!(
            Fraction::new(i32::MAX, 1).unwrap().checked_add(Fraction::ONE),
            Err(ExcessiveWeight)
        );
    }
}

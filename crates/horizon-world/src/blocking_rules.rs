//! Blocks-attacks scalar reduction, delay/cooldown and item-damage rules.
//! Direction calculation, component codecs, equipment mutation and sounds are
//! separate services; angles here are the native caller's radians.
//!
//! Horizon arithmetic is unchanged for valid inputs. Bedrock
//! harmonization at this sole owner: corrupt inputs fail closed
//! (non-finite/non-positive damage, non-finite angle or component
//! fields block/wear/delay nothing) instead of Horizon's raw
//! comparisons letting a NaN angle block in full and NaN damage
//! propagate; a signed/reflex angle is folded to the equivalent
//! direction in `[0, PI]` (315 degrees is -45, a full turn is
//! head-on), where reading the raw magnitude blocked neither,
//! and a non-positive `horizontal_angle` blocks nothing, as the
//! vanilla codec requires it strictly positive (zero used to
//! block an exactly head-on hit). Horizon's own `acos` angle is
//! already in `[0, PI]`, so folding changes no Horizon input.
//! Wear is never negative: a negative base/factor combination
//! floors at zero instead of returning a negative (or saturated
//! `i32::MIN`) durability change a direct caller could read as
//! repair. A reduction whose finite `base + factor * damage`
//! overflows f32 is recomputed in f64 before clamping, so an
//! opposite-sign base that cancels the overflow is not read as
//! blocking the whole hit; the finite path is Horizon's f32
//! arithmetic unchanged.
//!
//! Live production callers (preset owned by
//! `inventory::items::shield_rules`, delegated to by
//! `horizon_adapter::shield_rules`): raise delay in
//! `player.rs`, blocked amount via `item_blocking`'s
//! `BedrockShieldBlock` dispatch from `player.rs` and from
//! `entities.rs` (ravager shield-stun verdict; the
//! `shield_blocked_damage` helpers have no production caller),
//! axe-disable ticks in `items::shield_disable_ticks`, and
//! shield wear via `blocking_item_damage::hurt` from
//! `inventory.rs`. This module owns only the scalar arithmetic;
//! it claims no phone/vanilla proof on its own.
pub trait TypeMatchWorld {
    type Error;
    type Set: Copy;
    fn source_in_set(&mut self, set: Self::Set) -> Result<bool, Self::Error>;
}
#[derive(Clone, Copy, Debug)]
pub struct DamageReduction<S> {
    pub horizontal_angle: f32,
    pub types: Option<S>,
    pub base: f32,
    pub factor: f32,
}
fn clamp(value: f32, damage: f32) -> f32 {
    // Branchless min/max: every caller guarantees `damage`
    // finite and positive and `value` non-NaN (a lone
    // reduction's finite branch, or a sum of contributions
    // each in `[0, damage]`, which can overflow to `+inf`
    // via typed reductions consulted after saturation but
    // never to NaN), so the NaN-propagating guard the old
    // hand-rolled `min` carried was unreachable. A `-0.0`
    // blocked amount (base `-0.0`, factor `0.0`) still
    // canonicalizes to `+0.0` (`f32::max` returns the
    // positive zero), so a lone reduction agrees with the
    // summed `BlockingRules` path, whose `0.0 + -0.0`
    // accumulator already yields `+0.0`; `+inf` caps at
    // the hit.
    value.min(damage).max(0.0)
}
// Fold a signed/reflex direction to its equivalent in
// [0, PI]: -45 degrees and 315 degrees are the same
// frontal hit, a full turn is head-on, 225 degrees is
// 135 degrees off facing. Horizon's acos angle already
// lies in [0, PI]; keep that hot path free of the f64
// rem_euclid division (bit-identical there, -0.0
// included, since the angle is only compared below)
// and fold only out-of-range directions. Callers fold
// once and share the result across every reduction
// instead of re-folding (and re-validating the shared
// damage/angle) per reduction.
fn fold_angle(angle: f64) -> f64 {
    if (0.0..=std::f64::consts::PI).contains(&angle) {
        angle
    } else {
        let angle = angle.rem_euclid(std::f64::consts::TAU);
        if angle > std::f64::consts::PI {
            std::f64::consts::TAU - angle
        } else {
            angle
        }
    }
}
impl<S: Copy> DamageReduction<S> {
    pub fn resolve<W: TypeMatchWorld<Set = S>>(
        &self,
        world: &mut W,
        damage: f32,
        angle: f64,
    ) -> Result<f32, W::Error> {
        if !damage.is_finite() || damage <= 0.0 || !angle.is_finite() {
            return Ok(0.0);
        }
        self.resolve_folded(world, damage, fold_angle(angle))
    }
    // `damage` is finite and positive and `angle` is already
    // folded to [0, PI] (both checked by the caller); only
    // this reduction's own fields still need guarding.
    fn resolve_folded<W: TypeMatchWorld<Set = S>>(
        &self,
        world: &mut W,
        damage: f32,
        angle: f64,
    ) -> Result<f32, W::Error> {
        if !self.horizontal_angle.is_finite()
            || self.horizontal_angle <= 0.0
            || !self.base.is_finite()
            || !self.factor.is_finite()
        {
            return Ok(0.0);
        }
        if angle > f64::from(0.017_453_292_f32 * self.horizontal_angle) {
            return Ok(0.0);
        }
        if let Some(set) = self.types
            && !world.source_in_set(set)?
        {
            return Ok(0.0);
        }
        let blocked = self.base + self.factor * damage;
        if blocked.is_finite() {
            Ok(clamp(blocked, damage))
        } else {
            // Every input is finite (guarded above), so a
            // non-finite result is f32 overflow, not NaN data.
            // Clamping the raw infinity would block the whole
            // hit even when an opposite-sign base cancels most
            // of the product (base -1.5*2^127, factor 2, damage
            // 2^127 truly blocks 2^126, not 2^127). Recompute
            // wide -- f32 inputs cannot overflow f64 -- and
            // clamp there; a result still past the hit clamps
            // to the hit exactly as the infinity did.
            let wide = f64::from(self.base) + f64::from(self.factor) * f64::from(damage);
            Ok(wide.clamp(0.0, f64::from(damage)) as f32)
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ItemDamageFunction {
    pub threshold: f32,
    pub base: f32,
    pub factor: f32,
}
impl ItemDamageFunction {
    pub fn apply(self, damage: f32) -> i32 {
        if !damage.is_finite()
            || damage <= 0.0
            || !self.threshold.is_finite()
            || !self.base.is_finite()
            || !self.factor.is_finite()
            || damage < self.threshold
        {
            0
        } else {
            // Never negative wear: a negative base/factor pair
            // (or one overflowing to -inf, which the cast would
            // saturate to i32::MIN) wears nothing, it does not
            // repair. Positive overflow still saturates to
            // i32::MAX, capped by the durability dispatch.
            // `floor_i32` is exactly `(x.floor() as i32)` for
            // every f32 sum (fractional, both saturating ends
            // and infinities included; the f32-to-f64 widening
            // is exact), without the libm `floorf` call a
            // baseline x86-64 build emits for `f32::floor` --
            // the same reason `round_f32` is used below.
            horizon_core::jmath::floor_i32(f64::from(self.base + self.factor * damage)).max(0)
        }
    }
}
#[derive(Clone, Debug)]
pub struct BlockingRules<S> {
    pub delay_seconds: f32,
    pub disable_scale: f32,
    pub reductions: Vec<DamageReduction<S>>,
    pub item_damage: ItemDamageFunction,
}
impl<S: Copy> BlockingRules<S> {
    pub fn delay_ticks(&self) -> i32 {
        // Guard the tick product too: a huge finite delay would
        // overflow to inf, and a merely large one (still finite,
        // past i32 range) would saturate in round_f32 to
        // i32::MAX ticks, instead of failing closed either way.
        let ticks = self.delay_seconds * 20.0;
        if ticks.is_finite() && ticks > 0.0 && ticks < 2_147_483_648.0 {
            horizon_core::jmath::round_f32(ticks)
        } else {
            0
        }
    }
    pub fn disable_ticks(&self, seconds: f32) -> i32 {
        // Guard the inputs, not just their product: two corrupt
        // negatives would otherwise multiply into a real disable.
        if !seconds.is_finite()
            || seconds <= 0.0
            || !self.disable_scale.is_finite()
            || self.disable_scale <= 0.0
        {
            return 0;
        }
        // Guard the tick product too, as in delay_ticks: a huge
        // finite duration overflowing * 20 to inf, or a merely
        // large one whose finite tick product passes i32 range,
        // must fail closed, not saturate to i32::MAX ticks
        // (while a still larger duration overflowing earlier
        // already gave 0).
        let ticks = seconds * self.disable_scale * 20.0;
        if ticks.is_finite() && ticks > 0.0 && ticks < 2_147_483_648.0 {
            horizon_core::jmath::round_f32(ticks)
        } else {
            0
        }
    }
    pub fn resolve<W: TypeMatchWorld<Set = S>>(
        &self,
        world: &mut W,
        damage: f32,
        angle: f64,
    ) -> Result<f32, W::Error> {
        // Fail closed before summing: each reduction already
        // returns 0 for corrupt damage/angle, but the final
        // clamp against the raw damage would resurrect it
        // (min(0, NaN) is NaN, min(0, -damage) is -damage), and
        // an empty reduction list reaches that clamp directly.
        if !damage.is_finite() || damage <= 0.0 || !angle.is_finite() {
            return Ok(0.0);
        }
        let angle = fold_angle(angle);
        let mut blocked = 0.0;
        for reduction in &self.reductions {
            // Once saturated, the final clamp is `damage`
            // whatever follows: every reduction returns a
            // value in `[0, damage]`, never negative or NaN,
            // so later contributions cannot lower the sum.
            // An untyped reduction touches no world state
            // and cannot error, so skipping its arithmetic
            // is unobservable; a typed one is still resolved
            // so its `source_in_set` call, side effects and
            // error propagation happen exactly as before.
            if blocked >= damage && reduction.types.is_none() {
                continue;
            }
            blocked += reduction.resolve_folded(world, damage, angle)?;
        }
        Ok(clamp(blocked, damage))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct InSet(bool);
    impl TypeMatchWorld for InSet {
        type Error = std::convert::Infallible;
        type Set = ();
        fn source_in_set(&mut self, _set: ()) -> Result<bool, Self::Error> {
            Ok(self.0)
        }
    }
    struct Failing;
    impl TypeMatchWorld for Failing {
        type Error = ();
        type Set = ();
        fn source_in_set(&mut self, _set: ()) -> Result<bool, Self::Error> {
            Err(())
        }
    }
    fn shield() -> BlockingRules<()> {
        BlockingRules {
            delay_seconds: 0.25,
            disable_scale: 1.0,
            reductions: vec![DamageReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 1.0,
            }],
            item_damage: ItemDamageFunction {
                threshold: 3.0,
                base: 1.0,
                factor: 1.0,
            },
        }
    }
    #[test]
    fn delay_and_disable_ticks_round_like_horizon() {
        let rules = shield();
        assert_eq!(rules.delay_ticks(), 5);
        assert_eq!(rules.disable_ticks(5.0), 100);
        assert_eq!(rules.disable_ticks(0.0), 0);
        assert_eq!(rules.disable_ticks(-1.0), 0);
    }
    #[test]
    fn resolve_blocks_frontal_and_side_on_but_not_behind() {
        let rules = shield();
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, 0.0), Ok(10.0));
        // Exactly side-on (pi/2) is inside the 90-degree half-angle.
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::FRAC_PI_2),
            Ok(10.0)
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::PI),
            Ok(0.0)
        );
    }
    #[test]
    fn resolve_angle_fast_path_boundaries_match_folding() {
        // Angles already in [0, PI] skip rem_euclid; every
        // boundary of that fast path must resolve exactly as
        // the folded form did, and just-outside angles must
        // still fold instead of taking the fast path.
        let rules = shield();
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, -0.0), Ok(10.0));
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::FRAC_PI_4),
            Ok(10.0)
        );
        // Just past side-on is behind the 90-degree half-angle,
        // and exactly PI (fast-path upper bound) is behind.
        assert_eq!(
            rules.resolve(
                &mut InSet(true),
                10.0,
                std::f64::consts::FRAC_PI_2 + 0.01
            ),
            Ok(0.0)
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::PI),
            Ok(0.0)
        );
        // Just past PI folds to just under PI (still behind),
        // just below zero folds to a small frontal offset, and
        // just past a full turn folds to a small frontal offset.
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::PI + 0.01),
            Ok(0.0)
        );
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, -0.01), Ok(10.0));
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::TAU + 0.01),
            Ok(10.0)
        );
    }
    #[test]
    fn resolve_honours_type_set_and_clamps_to_damage() {
        let mut rules = shield();
        rules.reductions[0].types = Some(());
        rules.reductions[0].base = 4.0;
        assert_eq!(rules.resolve(&mut InSet(false), 10.0, 0.0), Ok(0.0));
        // base + factor * damage = 14, clamped to the 10 dealt.
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, 0.0), Ok(10.0));
    }
    #[test]
    fn corrupt_inputs_fail_closed_and_angle_folds_to_equivalent_direction() {
        let rules = shield();
        // Raw Horizon: NaN angle blocked in full, NaN damage
        // propagated, -pi (behind, signed) blocked in full.
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, f64::NAN), Ok(0.0));
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, f64::NEG_INFINITY),
            Ok(0.0)
        );
        assert_eq!(rules.resolve(&mut InSet(true), f32::NAN, 0.0), Ok(0.0));
        assert_eq!(
            rules.resolve(&mut InSet(true), f32::INFINITY, 0.0),
            Ok(0.0)
        );
        assert_eq!(rules.resolve(&mut InSet(true), -10.0, 0.0), Ok(0.0));
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, -std::f64::consts::PI),
            Ok(0.0)
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, -std::f64::consts::FRAC_PI_4),
            Ok(10.0)
        );
        // Reflex/full-turn directions fold to the equivalent
        // facing offset: 315 degrees is -45 (frontal), a full
        // turn is head-on, 270 degrees is side-on, and 225
        // degrees is 135 off facing (behind the 90 half-angle).
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, 7.0 * std::f64::consts::FRAC_PI_4),
            Ok(10.0)
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, std::f64::consts::TAU),
            Ok(10.0)
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, 3.0 * std::f64::consts::FRAC_PI_2),
            Ok(10.0)
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, 5.0 * std::f64::consts::FRAC_PI_4),
            Ok(0.0)
        );
        // Vanilla's codec requires horizontal_blocking_angle
        // strictly positive: zero/negative blocks nothing, not
        // even an exactly head-on hit.
        let mut zero_angle = shield();
        zero_angle.reductions[0].horizontal_angle = 0.0;
        assert_eq!(zero_angle.resolve(&mut InSet(true), 10.0, 0.0), Ok(0.0));
        zero_angle.reductions[0].horizontal_angle = -90.0;
        assert_eq!(zero_angle.resolve(&mut InSet(true), 10.0, 0.0), Ok(0.0));
        let mut corrupt = shield();
        corrupt.reductions[0].factor = f32::NAN;
        assert_eq!(corrupt.resolve(&mut InSet(true), 10.0, 0.0), Ok(0.0));
        assert_eq!(rules.item_damage.apply(f32::NAN), 0);
        assert_eq!(rules.item_damage.apply(f32::INFINITY), 0);
        assert_eq!(rules.item_damage.apply(-10.0), 0);
        corrupt.delay_seconds = f32::NAN;
        assert_eq!(corrupt.delay_ticks(), 0);
        corrupt.delay_seconds = -0.25;
        assert_eq!(corrupt.delay_ticks(), 0);
        assert_eq!(rules.disable_ticks(f32::INFINITY), 0);
        assert_eq!(rules.disable_ticks(f32::NAN), 0);
        // Huge finite values whose tick product overflows to inf
        // fail closed, never saturate to i32::MAX ticks.
        corrupt.delay_seconds = 1.0e38;
        assert_eq!(corrupt.delay_ticks(), 0);
        assert_eq!(rules.disable_ticks(1.0e38), 0);
        // Merely large finite values whose tick product stays
        // finite but passes i32 range fail closed too, never
        // saturate to i32::MAX; a large in-range delay still
        // converts exactly.
        corrupt.delay_seconds = 2.0e8;
        assert_eq!(corrupt.delay_ticks(), 0);
        assert_eq!(rules.disable_ticks(2.0e8), 0);
        corrupt.delay_seconds = 1.0e8;
        assert_eq!(corrupt.delay_ticks(), 2_000_000_000);
        // Two corrupt negatives must not multiply into a disable.
        corrupt.disable_scale = -1.0;
        assert_eq!(corrupt.disable_ticks(-5.0), 0);
        assert_eq!(corrupt.disable_ticks(5.0), 0);
        // No reductions: corrupt damage still blocks nothing,
        // never NaN or the negative damage itself.
        corrupt.reductions.clear();
        assert_eq!(corrupt.resolve(&mut InSet(true), f32::NAN, 0.0), Ok(0.0));
        assert_eq!(corrupt.resolve(&mut InSet(true), -10.0, 0.0), Ok(0.0));
        assert_eq!(corrupt.resolve(&mut InSet(true), 10.0, 0.0), Ok(0.0));
    }
    #[test]
    fn reduction_overflow_cancellation_is_not_a_full_block() {
        // Finite inputs, f32 overflow: factor * damage is 2^128
        // (inf in f32), but the negative base cancels most of
        // it, so the true blocked amount is 2^126 -- half the
        // hit, not the whole 2^127 the raw infinity clamped to.
        let mut rules = shield();
        rules.reductions[0].base = -1.5 * 2.0f32.powi(127);
        rules.reductions[0].factor = 2.0;
        assert_eq!(
            rules.resolve(&mut InSet(true), 2.0f32.powi(127), 0.0),
            Ok(2.0f32.powi(126))
        );
        // Overflow with no cancellation still blocks the whole
        // hit, as the raw infinity's clamp did.
        rules.reductions[0].base = 0.0;
        assert_eq!(
            rules.resolve(&mut InSet(true), 2.0f32.powi(127), 0.0),
            Ok(2.0f32.powi(127))
        );
    }
    #[test]
    fn resolve_shares_one_folded_angle_across_reductions() {
        // The shared-fold path must give every reduction the
        // same folded direction the per-reduction path gave:
        // -30 degrees folds to 30, inside both half-angles;
        // the type-gated reduction counts only in set, and a
        // corrupt reduction still contributes nothing.
        let mut rules = shield();
        rules.reductions = vec![
            DamageReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 0.5,
            },
            DamageReduction {
                horizontal_angle: 45.0,
                types: Some(()),
                base: 1.0,
                factor: 0.25,
            },
            DamageReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: f32::NAN,
            },
        ];
        let frontal = -std::f64::consts::FRAC_PI_6;
        // 0.5 * 10 + (1 + 0.25 * 10) + 0 = 8.5.
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, frontal), Ok(8.5));
        assert_eq!(rules.resolve(&mut InSet(false), 10.0, frontal), Ok(5.0));
        // 225 degrees folds to 135, outside both half-angles.
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, 5.0 * std::f64::consts::FRAC_PI_4),
            Ok(0.0)
        );
        // A lone reduction still folds for itself.
        assert_eq!(
            rules.reductions[0].resolve(&mut InSet(true), 10.0, frontal),
            Ok(5.0)
        );
    }
    #[test]
    fn saturated_resolve_skips_only_untyped_and_still_propagates_typed_error() {
        // First reduction alone blocks the whole hit, so the
        // untyped second one is skippable arithmetic; the
        // typed third must still be consulted, because its
        // world call can error or have side effects even
        // though its contribution cannot change the clamp.
        let mut rules = shield();
        rules.reductions = vec![
            DamageReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 1.0,
            },
            DamageReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 1.0,
            },
            DamageReduction {
                horizontal_angle: 90.0,
                types: Some(()),
                base: 0.0,
                factor: 1.0,
            },
        ];
        assert_eq!(rules.resolve(&mut InSet(false), 10.0, 0.0), Ok(10.0));
        assert_eq!(rules.resolve(&mut InSet(true), 10.0, 0.0), Ok(10.0));
        assert_eq!(rules.resolve(&mut Failing, 10.0, 0.0), Err(()));
        // Saturation at a huge hit: contributions past the
        // first must not turn the clamped result into inf
        // or NaN (the unskipped sum of two full blocks at
        // 2^127 already overflows f32).
        rules.reductions[2].types = None;
        assert_eq!(
            rules.resolve(&mut InSet(true), 2.0f32.powi(127), 0.0),
            Ok(2.0f32.powi(127))
        );
        // Typed reductions consulted after saturation can push
        // the sum itself to +inf (two more full blocks at
        // 2^127); the final clamp must still cap at the hit,
        // never return inf or NaN, and the typed error must
        // still propagate.
        rules.reductions[1].types = Some(());
        rules.reductions[2].types = Some(());
        assert_eq!(
            rules.resolve(&mut InSet(true), 2.0f32.powi(127), 0.0),
            Ok(2.0f32.powi(127))
        );
        assert_eq!(
            rules.resolve(&mut Failing, 2.0f32.powi(127), 0.0),
            Err(())
        );
    }
    #[test]
    fn clamp_caps_at_damage_and_canonicalizes_zero() {
        assert_eq!(clamp(5.0, 10.0), 5.0);
        assert_eq!(clamp(15.0, 10.0), 10.0);
        assert_eq!(clamp(f32::INFINITY, 10.0), 10.0);
        assert_eq!(
            clamp(f32::NEG_INFINITY, 10.0).to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(clamp(-0.0, 10.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(clamp(-1.0, 10.0).to_bits(), 0.0f32.to_bits());
    }
    #[test]
    fn lone_reduction_negative_zero_blocked_canonicalizes_to_positive_zero() {
        // base -0.0 with factor 0.0 makes the raw blocked
        // amount -0.0. The summed path already returned +0.0
        // (its accumulator starts at +0.0); the lone-reduction
        // path returned -0.0, so the same reduction disagreed
        // with itself by sign bit depending on the entry point.
        let mut rules = shield();
        rules.reductions[0].base = -0.0;
        rules.reductions[0].factor = 0.0;
        assert_eq!(
            rules.reductions[0]
                .resolve(&mut InSet(true), 10.0, 0.0)
                .map(f32::to_bits),
            Ok(0.0f32.to_bits())
        );
        assert_eq!(
            rules.resolve(&mut InSet(true), 10.0, 0.0).map(f32::to_bits),
            Ok(0.0f32.to_bits())
        );
        // A genuinely negative blocked amount still floors to
        // +0.0, and a positive one is untouched by the change.
        rules.reductions[0].base = -1.0;
        assert_eq!(
            rules.reductions[0]
                .resolve(&mut InSet(true), 10.0, 0.0)
                .map(f32::to_bits),
            Ok(0.0f32.to_bits())
        );
        rules.reductions[0].base = 2.0;
        assert_eq!(rules.reductions[0].resolve(&mut InSet(true), 10.0, 0.0), Ok(2.0));
    }
    #[test]
    fn item_damage_threshold_and_floor() {
        let rule = shield().item_damage;
        assert_eq!(rule.apply(2.9), 0);
        assert_eq!(rule.apply(3.0), 4);
        assert_eq!(rule.apply(10.5), 11);
    }
    #[test]
    fn item_damage_never_wears_for_zero_or_negative_result() {
        // Zero blocked damage wears nothing even when a corrupt
        // threshold would let it through to the base term.
        let zero_threshold = ItemDamageFunction {
            threshold: 0.0,
            base: 1.0,
            factor: 1.0,
        };
        assert_eq!(zero_threshold.apply(0.0), 0);
        // Negative base/factor wears nothing, never a negative
        // durability change; overflow to -inf must not saturate
        // to i32::MIN either.
        let negative = ItemDamageFunction {
            threshold: 0.0,
            base: -10.0,
            factor: -1.0,
        };
        assert_eq!(negative.apply(10.0), 0);
        let overflowing = ItemDamageFunction {
            threshold: 0.0,
            base: -3.0e38,
            factor: -3.0e38,
        };
        assert_eq!(overflowing.apply(10.0), 0);
    }
    #[test]
    fn item_damage_floor_i32_boundaries_match_floor_cast() {
        // The floor_i32 path must reproduce `(x.floor() as i32)`
        // at every boundary: fractional positives floor down,
        // the largest f32 below 2^31 converts exactly, 2^31
        // itself and positive overflow saturate to i32::MAX.
        let at = |base: f32, factor: f32| ItemDamageFunction {
            threshold: 0.0,
            base,
            factor,
        };
        assert_eq!(at(4.9, 0.0).apply(1.0), 4);
        assert_eq!(at(2_147_483_520.0, 0.0).apply(1.0), 2_147_483_520);
        assert_eq!(at(2_147_483_648.0, 0.0).apply(1.0), i32::MAX);
        assert_eq!(at(3.0e38, 3.0e38).apply(10.0), i32::MAX);
    }
}

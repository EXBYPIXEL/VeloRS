//! Pure trading arithmetic copied from Horizon (`MerchantOffer` pricing,
//! `Villager.updateSpecialPrices`, `MerchantOffer.updateDemand`), shared by
//! engine offers and API snapshots.
//!
//! Bedrock status: single owner, live in production —
//! server `trade_peek` reprices every offer through
//! `villager::bedrock_trade_price` -> `update_special_prices`
//! (`special_price_diff` here) + `TradeOffer::modified_cost` ->
//! `horizon_adapter::modified_cost_count` (`modified_cost_count`
//! here), and that peeked price is both the UpdateTrade
//! `buy_count` shown and the inventory charge. Entities'
//! `TradeOffer::price_with_hero` (trade UI data and
//! `execute_trade`'s `paid`) delegates to the same
//! `bedrock_trade_price` bridge, and entities'
//! `VillagerState::restock` (called from the mob tick) updates
//! demand through `updated_demand` here, keeping only the
//! Bedrock `-max_uses..=2*max_uses` clamp at the caller. The
//! mod-vocab API snapshot `MerchantOffer::update_demand`
//! delegates to `updated_demand` here too. The former inline
//! price/demand duplicates in entities and mod-vocab are
//! deleted; no other production pricing formula remains.
//! Price-sensitivity sanitation likewise has its single owner
//! here (`sane_price_multiplier`): the villager lane and the
//! horizon adapter each carried a verbatim copy, both deleted
//! in favour of this one, so the demand surcharge and the
//! reputation discount can never sanitize differently. The
//! two pricing owners below apply that sanitation
//! themselves, so a direct caller that forgets it cannot
//! wrap a corrupt sensitivity into the 1 floor (infinite
//! multiplier) or invert it into a surcharge (negative
//! multiplier against negative demand/reputation); every
//! production caller already pre-sanitizes, so no live
//! price changes.

/// Bedrock harmonization of a persisted offer's price
/// sensitivity before it reaches the Horizon arithmetic below:
/// non-finite/negative is not a vanilla sensitivity (0 = no
/// adjustment); a finite positive sensitivity passes through
/// untouched, however large. Vanilla trades use 0.05/0.2, but
/// a sensitivity above 1.0 is legitimate authored/API data
/// (a stronger demand surcharge and reputation discount), and
/// capping it at 1.0 silently repriced such offers. The cap
/// is also no longer needed for safety: both pricing owners
/// below cap a huge-but-finite multiplier's term far past
/// the final clamp before combining in `i64`, so it caps at
/// the stack limit / maximum discount exactly as the Horizon
/// arithmetic does, never wrapping onto the 1 floor.
/// Single owner for the villager lane (`modified_cost`,
/// `update_special_prices`) and the horizon adapter, which
/// previously each inlined a copy of this sanitation.
/// Whether a sensitivity is a positive finite value — the
/// one shape `sane_price_multiplier` passes through, and
/// the only shape whose demand/reputation term below can
/// be nonzero. One unsigned range test instead of
/// `is_finite` plus a float compare (`trade_peek`
/// reprices every offer, and this test runs at the caller
/// and again in each pricing owner below): positive
/// finite values are exactly the bit patterns
/// `1..0x7f80_0000` (smallest subnormal through
/// `f32::MAX`), so subtracting 1 maps them onto
/// `0..0x7f7f_ffff`, while +0.0 wraps to `u32::MAX` and
/// every negative, infinite, or NaN pattern lands at or
/// past the bound. Exact, not an approximation — the
/// boundary patterns are pinned in the tests. The owners
/// branch on this directly instead of sanitizing first
/// and then re-testing the result against zero: a
/// sanitized multiplier is either this positive finite
/// value or exactly 0.0, so the bit test already decides
/// the `> 0.0` / `!= 0.0` question the second float
/// compare used to re-ask on every reprice.
#[inline]
fn positive_finite(multiplier: f32) -> bool {
    multiplier.to_bits().wrapping_sub(1) < 0x7f7f_ffff
}

#[inline]
pub fn sane_price_multiplier(multiplier: f32) -> f32 {
    if positive_finite(multiplier) {
        multiplier
    } else {
        // Also normalizes a persisted -0.0 to +0.0: `clamp`
        // passed the sign through, so the "no adjustment"
        // value was not the canonical zero this owner
        // promises (observable via `to_bits`/reciprocal,
        // and a negative-zero sensitivity is corrupt data,
        // not a vanilla 0).
        0.0
    }
}

/// `MerchantOffer.getModifiedCostCount`: demand and special prices, limited by the item.
/// `maximum` is the effective stack limit supplied by the owning item registry;
/// a zero limit is harmonized to the 1 floor instead of panicking on an
/// inverted clamp range, a zero or one limit pins the price to that
/// floor without computing the demand term (the clamp range is the
/// single value 1, so no demand, discount, or corrupt sensitivity can
/// move it), and the sum is computed in `i64` instead of
/// wrapping like Java `int` arithmetic: a corrupt `special_price` near
/// `i32::MAX` (or a huge demand term) must cap at the stack limit,
/// never wrap past it onto the 1 floor and make the trade cheapest — the
/// exact wrap-to-cheap outcome both production callers clamp their inputs
/// to avoid, so no live price changes. The full `u32` base/maximum range
/// is honoured (as in `special_price_diff` below): capping either at
/// `i32::MAX` first let a huge base plus a small negative special price
/// price below a huge stack limit it should still cap at.
/// The demand term itself is floored in `i64`, not saturated
/// at `i32::MAX` as Java's `int` cast does: saturation lost
/// the excess over `i32::MAX`, so a huge demand opposed by a
/// corrupt `i32::MIN` special price collapsed onto the 1
/// floor (base 2, demand `i32::MAX`, multiplier 1.0 priced
/// at 1 instead of capping at the stack limit) — the same
/// cheapest-trade outcome the `i64` sum exists to prevent,
/// reached by saturation instead of wrapping. Production
/// callers clamp the special price to +-1_000_000, far too
/// small to pull a huge term below the cap, so no live
/// price changes.
/// The multiplier is Bedrock-sanitized here (the
/// `positive_finite` test behind `sane_price_multiplier`),
/// not left to each caller: production callers already pass a sane
/// value, and an unsanitized infinite multiplier would otherwise
/// blow up the demand term and cap every price at the stack limit.
/// A finite multiplier above 1.0 is honoured as authored; its
/// demand term is capped far past the stack limit (see the
/// term below) before the plain `i64` sum.
/// The demand term is only computed when it can be positive
/// (positive demand, base, and sanitized multiplier):
/// `trade_peek` reprices every offer on open and on execute,
/// and a fresh offer's demand is 0 while an unused trade's
/// restocked demand is negative, so the common reprice
/// previously paid two f32 multiplies and a float-to-`i64`
/// conversion for a term the `max(0, ..)` then discarded.
/// Skipping is exact, not an approximation: with any factor
/// zero the product is zero, and with negative demand (the
/// base is `u32`, the multiplier sanitized nonnegative) the
/// product is nonpositive — down to `-inf` for a huge
/// multiplier — whose truncating cast the `max` discarded
/// either way.
#[inline]
pub fn modified_cost_count(
    base: u32,
    demand: i32,
    multiplier: f32,
    special_price: i32,
    maximum: u32,
) -> u32 {
    // A zero or one stack limit pins the price to the 1
    // floor: the final clamp range is the single value
    // `1..=1`, so the demand term, special price, and
    // multiplier cannot move the result whatever they
    // hold (corrupt extremes included). Return before
    // paying the sanitation bit test, the f32 demand
    // product, and the `i64` sum for a value
    // the clamp would discard — an unstackable buy item
    // repriced by `trade_peek` takes this path on every
    // open and execute. Exact, not an approximation:
    // `maximum.max(1)` is 1 in both shapes, and clamping
    // any total to `1..=1` yields 1.
    if maximum <= 1 {
        return 1;
    }
    // Base plus special is computed once, before the demand
    // term, and reused in the final sum below: the demand
    // term is never negative (computed only from positive
    // factors, else 0), so a base-plus-special already at
    // or past the stack limit caps at `maximum` whatever
    // demand holds. Return there instead of paying the
    // sanitation bit test and the f32 demand product for a
    // term the clamp would discard — a full-stack buy item
    // with no reputation/Hero discount repriced by
    // `trade_peek` takes this path on every open and
    // execute. Exact, not an approximation: adding a
    // nonnegative term to a total already `>= maximum`
    // clamps to `maximum`, corrupt multiplier included
    // (sanitation would only zero or keep the term).
    let base_plus_special = i64::from(base) + i64::from(special_price);
    if base_plus_special >= i64::from(maximum) {
        return maximum;
    }
    // The sanitation bit test runs only as the last
    // demand-term condition below, not unconditionally on
    // entry: the multiplier feeds nothing else, so a fresh
    // offer (demand 0), an unused restocked trade
    // (negative demand), or a zero base previously paid
    // the bit-range test for a value the skipped term
    // never read. It also subsumes the former
    // sanitize-then-`> 0.0` pair (see `positive_finite`):
    // a positive finite multiplier is exactly the shape
    // whose sanitized value is nonzero, so the product
    // below reads the multiplier itself, unchanged. Exact,
    // not an approximation: in every skipped shape the
    // term is 0 whatever the multiplier — corrupt or sane
    // — and in the computed shape the same product runs,
    // so no price changes.
    // Java order: `(float) base * demand * priceMultiplier`, all
    // f32 — an i32 `base * demand` first would wrap for large
    // inputs before the float conversion ever sees them. The
    // full `u32` base converts to f32 here, not a base capped
    // at `i32::MAX` (which halved the demand term for a huge
    // base, as in the `special_price_diff` hero term below).
    // Floored in `i64` (see doc): the excess over
    // `i32::MAX` must survive to oppose a negative special
    // price instead of saturating away. No `floor_i64`
    // call is needed for that (`trade_peek` reprices every
    // offer on open and on execute): the term is computed
    // only when every factor is positive, so the product
    // is nonnegative (or underflows to +0.0 for a subnormal
    // multiplier) and a truncating cast already equals its
    // floor, with no `max(0, ..)` left to apply, and
    // casting the f32 product directly truncates the same
    // exact value widening it to f64 first would. Every
    // skipped case (zero base/multiplier, nonpositive
    // demand) had a zero or negative product whose cast
    // the former `max(0, ..)` discarded, so the skip
    // changes no price.
    // The product is capped at 2^33 before the cast
    // instead of saturating the cast at `i64::MAX` and
    // the sum with a saturating add (`trade_peek`
    // reprices every offer, and the saturating add's
    // overflow select ran on every reprice, fresh offers
    // included; one `minss` on the already-float product
    // replaces it, and only on the positive-demand path).
    // Exact, not an approximation: at or below 2^33 the
    // cap does not engage and the term is the true floor;
    // above it (an overflowing product included — `min`
    // reads `+inf` as the cap) the capped total is still
    // at least 2^33 - 2^31, past any `u32` maximum even
    // after the most negative special price on a zero
    // base, so the clamp caps at the stack limit exactly
    // as the saturated term did. The capped term also
    // keeps the sum below plain: base plus special fits
    // `i64` (-2^31..=u32::MAX + i32::MAX) and adding at
    // most 2^33 cannot overflow it.
    if demand <= 0 || base == 0 || !positive_finite(multiplier) {
        // Skipped demand term (fresh offer, unused
        // restock, zero base, or zero/corrupt sensitivity —
        // the common `trade_peek` reprice): the total is
        // `base_plus_special` itself, already known to be
        // below `maximum` from the early return above, so
        // only the 1 floor remains. Return it directly
        // instead of materializing a zero term, adding it,
        // and re-testing the upper clamp bound that
        // cannot engage. Exact, not an approximation:
        // clamping a total below `maximum` to
        // `1..=maximum` is `max(1)`, and the cast is safe
        // because the result lies in `1..maximum`. The
        // short-circuit order is the former condition's
        // negation, so `positive_finite` still runs only
        // for positive demand on a nonzero base.
        return base_plus_special.max(1) as u32;
    }
    let demand_diff = (base as f32 * demand as f32 * multiplier)
        .min(8_589_934_592.0) as i64;
    // i64 sum, not Java wrapping (see doc): the clamp to
    // `1..=maximum` sees the true total (or a capped one
    // already past any maximum, above) and a corrupt
    // special price can neither wrap the price onto the
    // 1 floor nor pull a huge base below its stack cap.
    // `maximum` is at least 2 here (the `<= 1` early
    // return above), so the clamp needs no `max(1)` guard.
    (base_plus_special + demand_diff)
        .clamp(1, i64::from(maximum)) as u32
}

/// One offer's `special_price_diff` from `Villager.updateSpecialPrices`,
/// recomputed from scratch: the reputation adjustment plus the Hero of the
/// Village discount when `hero_amplifier` is present. Copied from
/// Horizon's `update_special_prices` (`horizon-client/src/merchant.rs`):
/// the modifier is `0.3F + 0.0625F * amplifier` computed in `float`
/// and widened to `double` for the floor — not `double` arithmetic
/// throughout, which floors one item lower for large base counts —
/// and the at-least-one reduction applies only while that modifier
/// is positive. (The Bedrock caller clamps amplifier `0..=4` and
/// base `0..=64`, where both forms agree; the widened form is kept
/// so this stays the Horizon copy, not a re-derivation.) The
/// multiplier is Bedrock-sanitized here (the
/// `positive_finite` test behind `sane_price_multiplier`)
/// as in `modified_cost_count`: the production caller already
/// passes a sane value, and an unsanitized negative/infinite
/// multiplier would otherwise invert or blow up the reputation
/// term for a direct caller. A finite multiplier above 1.0 is
/// honoured as authored; its reputation term is capped far
/// past the `i32` clamp (see the term below) before the
/// plain `i64` diff. Both terms are floored in `i64`,
/// not saturated at the `i32` ends as Java's `int` cast does,
/// for the same reason `modified_cost_count` floors its demand
/// term in `i64`: per-term saturation lost the excess past
/// `i32::MAX`/`i32::MIN`, so opposing terms mispriced — a
/// negative-reputation surcharge of 2^32 against a Hero
/// reduction of 2_684_354_560 combined to 1 instead of
/// 1_610_612_736, and a lone term past the `i32` range
/// stopped one short of the `i32::MIN`/`i32::MAX` clamp the
/// combined terms already reached. The Bedrock caller clamps
/// reputation/amplifier/base far below either term reaching
/// the `i32` range (and clamps the resulting diff before
/// pricing), so no live price changes.
#[inline]
pub fn special_price_diff(
    base_cost_count: u32,
    price_multiplier: f32,
    reputation: i32,
    hero_amplifier: Option<i32>,
) -> i32 {
    // The sanitation bit test runs only where the
    // reputation term is decided (the reputation branch
    // below, whose outcome also decides the zero-diff
    // return), not
    // unconditionally on entry, as in
    // `modified_cost_count`: the multiplier feeds only the
    // reputation term, so a zero-reputation reprice (the
    // Hero term, when present, is multiplier-independent)
    // pays one integer compare and never the bit-range
    // test for a value nothing reads. Exact: with
    // reputation 0 the term is skipped whatever the
    // multiplier — corrupt or sane — and with nonzero
    // reputation the same product runs on the multiplier
    // itself (see `positive_finite`), so no diff changes.
    // Combined in `i64`, clamped once at the end, with each
    // term floored in `i64` too (see doc): flooring a term
    // through `floor_i32` saturated it at the `i32` ends and
    // lost the excess, so opposing terms combined wrong —
    // reputation `i32::MIN` at multiplier 2.0 is a surcharge
    // of 2^32, but saturated to 2^31 before subtracting a
    // likewise saturated Hero reduction it priced the pair
    // at 1 instead of 1_610_612_736. The reputation
    // product is capped at +-2^62 before its floor
    // instead of saturating the floor at the `i64` ends
    // and both subtractions with saturating subs
    // (`trade_peek` reprices every offer; the Hero
    // subtraction's overflow select ran on every Hero
    // reprice, and one `minsd`/`maxsd` on the
    // already-float product replaces both selects).
    // Exact, not an approximation: inside +-2^62 the cap
    // does not engage and the term is the true floor;
    // past it the capped diff is still at least
    // 2^62 - 2^59 in magnitude — the largest possible
    // Hero reduction is under 2^59 (modifier at most
    // 2^27 from an `i32` amplifier, base under 2^32) —
    // so the final clamp lands on the same `i32` end
    // the saturated term reached. The cap also keeps
    // both subtractions below plain: the diff stays
    // within +-2^62 after the reputation term, and
    // subtracting a Hero reduction under 2^59 cannot
    // overflow `i64`. Production callers clamp
    // reputation/amplifier/base far below the cap (and
    // Bedrock reputation is positive-only), so no live
    // price changes.
    // The reputation branch is decided first and only
    // once, and its `else` carries the zero-diff return:
    // no reputation term and no Hero term is a zero diff
    // outright, returned before the final `i64` clamp on
    // a value both branches would leave at 0
    // (`trade_peek` reprices every offer, and a player
    // with no reputation and no Hero effect takes this
    // path for each one). The former shape tested the
    // same condition twice on the nonzero-reputation,
    // no-Hero reprice — once negated in an early return
    // ahead of `diff`, then again to enter the branch —
    // and paid the Hero discriminator test ahead of the
    // reputation term only for the `if let` below to
    // re-ask it; deciding the branch first removes both
    // re-tests from that path (zero reputation still
    // never pays the sanitation bit test, by the same
    // short-circuit). Exact, not an approximation: the
    // reputation branch enters iff reputation is nonzero
    // and the multiplier is positive finite, and the
    // Hero branch iff an amplifier is present, so the
    // shapes returned from the `else` are exactly the
    // shapes both branches skip, where the clamped diff
    // is 0, and every other shape computes the same
    // terms in the same order.
    let mut diff = 0i64;
    // The bit test subsumes the former sanitize-then-
    // `!= 0.0` pair and its `0.0` placeholder select (see
    // `positive_finite`): a zero or corrupt sensitivity
    // (authored 0, or read as no adjustment) would make
    // the reputation product exactly ±0.0, whose floor is
    // 0 either way, so skip the f64 multiply — and, for
    // negative reputation, the `floor_i64` call — instead
    // of computing a term that is then subtracted as
    // zero. The Hero term below does not depend on the
    // multiplier and still applies. Exact: every shape
    // that entered the former branch still enters, and no
    // other shape does.
    if reputation != 0 && positive_finite(price_multiplier) {
        // Java/Horizon widen both operands to `double`
        // before multiplying (`(double) reputation *
        // priceMultiplier`, the float widened exactly);
        // an f32 product rounds first and can cross an
        // integer the double product does not reach —
        // reputation 200 at multiplier 0.005F is
        // 0.999999... in double (floor 0, no discount)
        // but rounds to exactly 1.0F in f32 (a phantom
        // one-item discount). Vanilla 0.05/0.2 at the
        // caller's clamped reputation agree either way,
        // so no live vanilla price changes.
        let product =
            f64::from(reputation) * f64::from(price_multiplier);
        // The sanitized multiplier is nonnegative, so a
        // positive reputation (the only sign the Bedrock
        // caller passes) makes the product nonnegative
        // and a truncating cast is exactly its floor.
        // Skip `floor_i64`'s convert-back compare and
        // step-down on that path, as the demand term in
        // `modified_cost_count` and the Hero term below
        // already do; only a negative reputation's
        // product can sit below its truncation and still
        // needs the true floor. The +-2^62 cap (see the
        // combine comment above) is applied on the float
        // product, sign by sign, so neither floor path
        // ever saturates.
        let term = if reputation > 0 {
            product.min(4_611_686_018_427_387_904.0) as i64
        } else {
            crate::jmath::floor_i64(
                product.max(-4_611_686_018_427_387_904.0))
        };
        diff -= term;
    } else if hero_amplifier.is_none() {
        return 0;
    }
    if let Some(amplifier) = hero_amplifier {
        let hero_modifier = f64::from(0.3f32 + 0.0625f32 * amplifier as f32);
        if hero_modifier > 0.0 {
            // Horizon widens the whole `u32` count to `f64`
            // (exact below 2^53); capping it at `i32::MAX`
            // first would halve the reduction for a huge base
            // under a small positive modifier. Floored in
            // `i64` (see doc), not saturated at `i32::MAX`:
            // the excess must survive to oppose a negative
            // reputation surcharge. The product is
            // nonnegative here (positive modifier, `u32`
            // base), so a truncating cast is that floor
            // without `floor_i64`'s compare-and-step-down.
            let base = f64::from(base_cost_count);
            let reduction = (hero_modifier * base) as i64;
            // Plain sub: the capped reputation diff and
            // this reduction (under 2^59, above) cannot
            // overflow `i64` together.
            diff -= reduction.max(1);
        }
    }
    diff.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// `MerchantOffer.updateDemand` on restock. The delta is
/// computed in `i64` and clamped once to the `i32` range
/// instead of wrapping like Java `int` arithmetic, for the
/// same reason `modified_cost_count` sums in `i64`: a
/// corrupt demand near `i32::MAX` restocking at full uses
/// wrapped to a hugely negative demand, and the demand
/// surcharge in `modified_cost_count` then vanished
/// (`max(0, ..)`) — maximum demand pricing at base, the
/// wrap-to-cheap outcome the rest of this owner exists to
/// prevent (and symmetrically a near-`i32::MIN` demand
/// wrapped to maximum demand and capped the price at the
/// stack limit). Saturating keeps the sign of the true
/// demand. Production callers clamp demand/uses/max_uses
/// to ±1_000_000 first, where wrapping and saturating
/// agree; the mod-vocab snapshot passes its raw pub
/// fields here.
/// Negative `uses` is a corrupt count, harmonized to 0
/// like the zero stack limit and the negative price
/// sensitivity above: unharmonized, it banked a demand
/// drop beyond an unused trade's, offsetting future
/// surcharges. A negative `max_uses` is likewise corrupt,
/// but harmonizing it to 0 was not enough: with positive
/// uses the Java delta then manufactured a surcharge of
/// twice the uses (demand 0, uses 16, max_uses -16
/// restocked to demand +32, pricing a base-10 offer at
/// the 64 stack cap instead of 10), so the corrupt limit
/// still surcharged exactly as the unharmonized form did
/// at zero uses. The true limit is unknown, so a
/// negative `max_uses` now leaves demand unchanged —
/// the outcome the zero-uses and both-corrupt shapes
/// already had. Valid counts are untouched, including a
/// valid zero limit, and `uses > max_uses` keeps the
/// Java delta (a trade whose limit was lowered after
/// uses were recorded). Entities already clamp
/// `max_uses` to `0..=1_000_000` and the result to
/// `-max_uses..=2*max_uses`; the villager lane clamps
/// both fields only to +-1_000_000 and the mod-vocab
/// snapshot passes them raw, so corrupt offers there no
/// longer surcharge or bank demand.
#[inline]
pub fn updated_demand(demand: i32, uses: i32, max_uses: i32) -> i32 {
    if max_uses < 0 {
        return demand;
    }
    let uses = i64::from(uses.max(0));
    let max_uses = i64::from(max_uses);
    (i64::from(demand) + uses - (max_uses - uses))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sane_multiplier_keeps_vanilla_and_neutralizes_corrupt() {
        // Vanilla sensitivities pass through untouched.
        assert_eq!(sane_price_multiplier(0.05), 0.05);
        assert_eq!(sane_price_multiplier(0.2), 0.2);
        assert_eq!(sane_price_multiplier(0.0), 0.0);
        // Persisted -0.0 normalizes to canonical +0.0.
        assert_eq!(sane_price_multiplier(-0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(sane_price_multiplier(1.0), 1.0);
        // Corrupt persisted values: negative/non-finite read as
        // no adjustment. A finite sensitivity above 1.0 is
        // legitimate authored/API data and passes through
        // untouched — capping it at 1.0 repriced such offers
        // in both pricing owners below.
        assert_eq!(sane_price_multiplier(-0.2), 0.0);
        assert_eq!(sane_price_multiplier(f32::NAN), 0.0);
        assert_eq!(sane_price_multiplier(f32::INFINITY), 0.0);
        assert_eq!(sane_price_multiplier(f32::NEG_INFINITY), 0.0);
        assert_eq!(sane_price_multiplier(2.0), 2.0);
        assert_eq!(sane_price_multiplier(1e30), 1e30);
    }

    #[test]
    fn prices_respect_demand_discounts_and_stack_limits() {
        assert_eq!(modified_cost_count(10, 3, 0.2, 0, 64), 16);
        assert_eq!(modified_cost_count(10, -3, 0.2, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 3, 0.2, -30, 64), 1);
        assert_eq!(modified_cost_count(10, 3, 0.2, 50, 16), 16);
        // Java f32 demand term, not wrapping i32 `base * demand`:
        // (float)i32::MAX * 2 * 0.5 floors in i64 to 2^31, past
        // i32::MAX; the i64 sum then caps at the 64 stack
        // limit instead of wrapping onto the 1 floor (cheapest).
        // Production callers clamp far below this.
        assert_eq!(modified_cost_count(
            i32::MAX as u32, 2, 0.5, 0, 64), 64);
        // Same wrap-to-cheap guard for a corrupt special price:
        // base 64 + i32::MAX wrapped negative and clamped to 1;
        // it must cap at the stack limit. A maximum discount
        // still floors at 1.
        assert_eq!(modified_cost_count(64, 0, 0.2, i32::MAX, 64), 64);
        assert_eq!(modified_cost_count(64, 0, 0.2, i32::MIN, 64), 1);
        // Java `(int)` cast semantics at the edges the Bedrock
        // callers sanitize away before this owner: a NaN
        // multiplier floors/casts to a zero demand term, and a
        // zero stack limit harmonizes to the 1 floor rather
        // than an inverted clamp range.
        assert_eq!(modified_cost_count(10, 3, f32::NAN, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 3, 0.2, 50, 0), 1);
        // Owner-level Bedrock sanitation: a non-finite
        // multiplier reads as no adjustment here, not only at
        // the caller — +inf previously saturated the demand
        // term to i32::MAX and wrapped the sum onto the 1
        // floor (a corrupt sensitivity making the trade
        // cheapest), -inf floored to i32::MIN and was dropped
        // by the max(0, ..). Both now price at base.
        assert_eq!(modified_cost_count(10, 3, f32::NEG_INFINITY, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 3, f32::INFINITY, 0, 64), 10);
    }

    #[test]
    fn special_prices_apply_reputation_and_hero_discounts() {
        // floor(100 * 0.2) = 20 reputation discount, no hero effect.
        assert_eq!(special_price_diff(20, 0.2, 100, None), -20);
        // Java arithmetic surcharges negative reputation; the Bedrock
        // caller clamps reputation to positive-only before this call.
        // Double-width product (see owner): -100 * (double)0.2F is
        // -20.0000003, flooring to -21, so the surcharge is 21, not
        // the 20 an f32 product (rounding to exactly -20.0F) gave.
        assert_eq!(special_price_diff(20, 0.2, -100, None), 21);
        // Hero I: floor(20 * 0.3) = 6; Hero V (amplifier 4):
        // floor(20 * 0.55) = 11.
        assert_eq!(special_price_diff(20, 0.2, 0, Some(0)), -6);
        assert_eq!(special_price_diff(20, 0.2, 0, Some(4)), -11);
        // Hero reduction is at least one item even when it floors to 0.
        assert_eq!(special_price_diff(1, 0.05, 0, Some(0)), -1);
        // Reputation and hero discounts stack.
        assert_eq!(special_price_diff(20, 0.2, 100, Some(0)), -26);
        // Widened-float hero modifier, as Horizon computes it:
        // f64(0.3625f32) floors one item higher here than the
        // f64 0.3625 would. Production bases clamp to 64, where
        // the two forms agree; pinned for copy fidelity.
        assert_eq!(special_price_diff(1_048_651, 0.2, 0, Some(1)),
                   -380_136);
        // Horizon guard: a nonpositive modifier (amplifier -5:
        // 0.3F - 0.3125F < 0) grants no reduction at all, while a
        // small positive one still reduces by at least one.
        assert_eq!(special_price_diff(20, 0.2, 0, Some(-5)), 0);
        assert_eq!(special_price_diff(20, 0.2, 0, Some(-4)), -1);
        // No panic/wrap at the extremes: a NaN multiplier
        // sanitizes to a zero reputation term, reputation
        // i32::MAX at multiplier 1.0 is exactly a -i32::MAX
        // discount, and an extreme amplifier's reduction
        // (2_684_354_560 at base 20) passes the i32 range
        // and clamps at i32::MIN — floored in i64, it no
        // longer saturates one short at -i32::MAX (the
        // Bedrock caller clamps both far below this).
        assert_eq!(special_price_diff(20, f32::NAN, 100, None), 0);
        assert_eq!(special_price_diff(20, 1.0, i32::MAX, None),
                   -i32::MAX);
        assert_eq!(special_price_diff(20, 0.2, 0, Some(i32::MAX)),
                   i32::MIN);
        // The full u32 base widens to f64 as in Horizon, not
        // capped at i32::MAX first: amplifier -4 leaves a
        // ~0.05 modifier, so a u32::MAX base reduces by
        // floor(0.05000001192... * 4294967295), not half that.
        assert_eq!(special_price_diff(u32::MAX, 0.2, 0, Some(-4)),
                   -214_748_415);
        // Owner-level sanitation at the reputation end too:
        // an infinite multiplier reads as no adjustment
        // instead of flooring a -inf product to i32::MIN and
        // wrapping the subtraction there.
        assert_eq!(special_price_diff(20, f32::INFINITY, -1, None), 0);
        // Combined extremes must not wrap: the reputation
        // and hero terms together pass the i32 range, and
        // their sum clamps at i32::MIN instead of wrapping
        // to a small surcharge. Likewise reputation i32::MIN
        // alone is a maximum surcharge (2^31, clamped), not
        // a wrapped discount.
        assert_eq!(special_price_diff(20, 1.0, i32::MAX,
                                      Some(i32::MAX)),
                   i32::MIN);
        assert_eq!(special_price_diff(20, 1.0, i32::MIN, None),
                   i32::MAX);
        // Opposing terms combine exactly (i64 terms, one
        // final clamp): the `i32::MIN` reputation surcharge
        // is 2^31 and the extreme-amplifier hero reduction
        // is 2_684_354_560, leaving a -536_870_912 discount
        // — per-term i32 saturation priced this pair at 1.
        // Hero I's 6 leaves `i32::MAX - 5`.
        assert_eq!(special_price_diff(20, 1.0, i32::MIN,
                                      Some(i32::MAX)),
                   -536_870_912);
        assert_eq!(special_price_diff(20, 1.0, i32::MIN, Some(0)),
                   i32::MAX - 5);
        // Double-width reputation product (see owner):
        // 200 * 0.005F is 0.999999... widened to double,
        // flooring to no discount; the former f32 product
        // rounded to exactly 1.0F and granted one item.
        assert_eq!(special_price_diff(20, 0.005, 200, None), 0);
        // Negative reputation floors away from zero in
        // double too: -200 * 0.005F = -0.999999... -> -1,
        // a one-item surcharge (caller clamps this away).
        assert_eq!(special_price_diff(20, 0.005, -200, None), 1);
    }

    #[test]
    fn special_price_term_excess_over_i32_is_not_lost() {
        // Regression: each term floored through `floor_i32`,
        // saturating at the i32 ends before the i64 combine,
        // so the excess past i32::MAX/i32::MIN was lost when
        // the terms opposed. Reputation i32::MIN at
        // multiplier 2.0 is a surcharge of 2^32; against the
        // extreme-amplifier hero reduction of 2_684_354_560
        // the true diff is 1_610_612_736 — saturation priced
        // it at 1. Production clamps reputation/amplifier/
        // base far below this, so no live price changes.
        assert_eq!(special_price_diff(20, 2.0, i32::MIN,
                                      Some(i32::MAX)),
                   1_610_612_736);
        // The hero term's excess survives on its own too:
        // amplifier 4 on a u32::MAX base reduces by
        // floor(0.55F-widened * u32::MAX) = 2_362_232_063,
        // past i32::MAX, so alone it clamps at i32::MIN
        // instead of saturating at -i32::MAX; opposed by a
        // 2^31 reputation surcharge it leaves -214_748_415.
        assert_eq!(special_price_diff(u32::MAX, 0.2, 0, Some(4)),
                   i32::MIN);
        assert_eq!(special_price_diff(u32::MAX, 1.0, i32::MIN,
                                      Some(4)),
                   -214_748_415);
        // Symmetrically a lone reputation term past the i32
        // range clamps at the far end, not one short:
        // i32::MAX at multiplier 2.0 discounts by
        // 4_294_967_294, and i32::MIN at multiplier 2.0
        // surcharges by 2^32.
        assert_eq!(special_price_diff(20, 2.0, i32::MAX, None),
                   i32::MIN);
        assert_eq!(special_price_diff(20, 2.0, i32::MIN, None),
                   i32::MAX);
    }

    #[test]
    fn pricing_owners_sanitize_multiplier_themselves() {
        // Negative multiplier against negative demand was a
        // positive demand term (surcharge from a corrupt
        // sensitivity); sanitized to 0, price stays at base.
        assert_eq!(modified_cost_count(10, -3, -0.2, 0, 64), 10);
        // A finite multiplier above 1.0 is honoured, not
        // capped at 1.0: floor(10 * 1 * 2.0) = 20 surcharge
        // on base 10, and floor(100 * 2.0) = 200 reputation
        // discount. A huge finite multiplier's term is
        // capped safely (float cap + i64 combine): the demand
        // price caps at the stack limit and the reputation
        // discount clamps at i32::MIN, never wrapping.
        assert_eq!(modified_cost_count(10, 1, 2.0, 0, 64), 30);
        assert_eq!(modified_cost_count(10, 3, 1e30, 0, 64), 64);
        // Negative multiplier cannot invert the reputation
        // discount into a surcharge.
        assert_eq!(special_price_diff(20, -0.2, 100, None), 0);
        assert_eq!(special_price_diff(20, 2.0, 100, None), -200);
        assert_eq!(special_price_diff(20, 1e30, 100, None),
                   i32::MIN);
        // Vanilla sensitivities are untouched by the owner
        // sanitation (production prices unchanged).
        assert_eq!(modified_cost_count(20, 16, 0.05, -6, 64), 30);
        assert_eq!(special_price_diff(20, 0.05, 100, Some(0)), -11);
    }

    #[test]
    fn modified_cost_honours_full_u32_base_and_maximum() {
        // Base/maximum above i32::MAX are not capped there:
        // a huge base with a small discount still prices at
        // base - 100 (previously i32::MAX - 100, below the
        // stack cap), and caps at a huge maximum, not at
        // i32::MAX. Production bases/maxima clamp to 64, so
        // no live price changes.
        assert_eq!(modified_cost_count(u32::MAX, 0, 0.2, -100, u32::MAX),
                   u32::MAX - 100);
        assert_eq!(modified_cost_count(u32::MAX, 0, 0.2, 0, u32::MAX),
                   u32::MAX);
        assert_eq!(modified_cost_count(3_000_000_000, 0, 0.2, 0, u32::MAX),
                   3_000_000_000);
        // A maximum special price on a small base reaches
        // past i32::MAX when the stack limit allows it,
        // instead of clamping at i32::MAX.
        assert_eq!(modified_cost_count(10, 0, 0.2, i32::MAX, u32::MAX),
                   i32::MAX as u32 + 10);
        // The demand term sees the full u32 base too:
        // floor((float)u32::MAX * 1 * 0.5) is exactly 2^31,
        // one past i32::MAX; floored in i64 it cancels
        // i32::MIN exactly and the price stays at u32::MAX.
        // Saturating the term at i32::MAX first (Java's int
        // cast) landed one below here and, with a small
        // base, collapsed onto the 1 floor (next test).
        assert_eq!(modified_cost_count(u32::MAX, 1, 0.5, i32::MIN, u32::MAX),
                   u32::MAX);
        // Zero base still floors at 1 (vanilla clamp), and a
        // maximum of 1 pins every price to 1.
        assert_eq!(modified_cost_count(0, 0, 0.2, 0, 64), 1);
        assert_eq!(modified_cost_count(64, 16, 0.2, 50, 1), 1);
    }

    #[test]
    fn demand_term_excess_over_i32_max_is_not_lost() {
        // Regression: the demand term saturated at i32::MAX
        // (Java's int cast) before the i64 sum, losing the
        // excess over i32::MAX. A huge demand opposed by a
        // corrupt i32::MIN special price then collapsed onto
        // the 1 floor — maximum demand pricing cheapest, the
        // saturation twin of the wrap-to-cheap the i64 sum
        // prevents. Floored in i64, the true total caps at
        // the stack limit. Production callers clamp the
        // special price to +-1_000_000, so no live price
        // changes.
        assert_eq!(modified_cost_count(2, i32::MAX, 1.0, i32::MIN, 64),
                   64);
        assert_eq!(modified_cost_count(64, i32::MAX, 1.0, i32::MIN, 64),
                   64);
        // Exact cancellation past i32::MAX: demand term
        // floor(2 * 2^30 * 1.0) = 2^31 cancels i32::MIN,
        // leaving the base — saturation priced this at 1.
        assert_eq!(modified_cost_count(
            2, 1_073_741_824, 1.0, i32::MIN, u32::MAX), 2);
        // A huge authored multiplier's term is capped far
        // past i32, not at it: even against i32::MIN the
        // price caps at
        // the stack limit instead of landing at 9.
        assert_eq!(modified_cost_count(10, 3, 1e30, i32::MIN, 64), 64);
    }

    #[test]
    fn demand_updates_on_restock() {
        // demand += uses - (max_uses - uses)
        assert_eq!(updated_demand(0, 16, 16), 16);
        assert_eq!(updated_demand(5, 0, 16), -11);
        assert_eq!(updated_demand(5, 8, 16), 5);
        // Saturation, not Java `int` wrapping (and not a
        // debug panic — the deleted mod-vocab inline
        // duplicate overflowed here): demand near MAX
        // restocking at full uses stays at MAX instead of
        // wrapping to a hugely negative demand whose
        // surcharge vanishes in `modified_cost_count`
        // (maximum demand pricing at base). Symmetrically
        // near MIN it stays at MIN instead of wrapping to
        // maximum demand. Production callers clamp inputs
        // to ±1_000_000, so no live demand changes.
        assert_eq!(updated_demand(i32::MAX - 8, 16, 16),
                   i32::MAX);
        assert_eq!(updated_demand(i32::MIN + 8, 0, 16),
                   i32::MIN);
        assert_eq!(updated_demand(i32::MAX, i32::MAX, 0),
                   i32::MAX);
        assert_eq!(updated_demand(i32::MIN, i32::MIN, 0),
                   i32::MIN);
        // The saturated demand still surcharges to the
        // stack cap; the wrapped demand priced at base.
        assert_eq!(modified_cost_count(
            10, updated_demand(i32::MAX - 8, 16, 16),
            0.2, 0, 64), 64);
    }

    #[test]
    fn corrupt_negative_counts_do_not_manufacture_demand() {
        // Regression: negative uses/max_uses (corrupt
        // persisted counts) fed the raw Java formula, so a
        // negative max_uses manufactured a +16 demand
        // surcharge on restock and a negative uses banked a
        // -26 demand drop, beyond an unused trade's -16.
        // Harmonized to 0, the first restocks at demand 0
        // (base price, not 42) and the second drops exactly
        // like an unused trade. Both corrupt together leave
        // demand untouched, even at the i32 ends.
        assert_eq!(updated_demand(0, 0, -16), 0);
        assert_eq!(modified_cost_count(
            10, updated_demand(0, 0, -16), 0.2, 0, 64), 10);
        assert_eq!(updated_demand(0, -5, 16), -16);
        assert_eq!(updated_demand(5, -5, -16), 5);
        assert_eq!(updated_demand(i32::MAX, -1, -1), i32::MAX);
        // Regression: a negative max_uses with positive
        // uses harmonized the limit to 0 and manufactured
        // a surcharge of twice the uses (demand 0, uses
        // 16, max_uses -16 restocked to +32 and priced a
        // base-10 offer at the 64 cap), so the corrupt
        // limit still surcharged. Demand is now unchanged
        // for any uses, at either i32 end, and the price
        // stays at base.
        assert_eq!(updated_demand(0, 16, -16), 0);
        assert_eq!(modified_cost_count(
            10, updated_demand(0, 16, -16), 0.2, 0, 64), 10);
        assert_eq!(updated_demand(5, 20, -1), 5);
        assert_eq!(updated_demand(i32::MIN, i32::MAX, -1),
                   i32::MIN);
        assert_eq!(updated_demand(i32::MAX, 16, -16),
                   i32::MAX);
        // A valid zero limit is not corrupt and keeps the
        // Java delta, so the guard does not swallow the
        // lowered-to-zero shape.
        assert_eq!(updated_demand(0, 16, 0), 32);
        // Valid counts keep the Java delta, including
        // uses past a lowered max_uses.
        assert_eq!(updated_demand(0, 20, 16), 24);
        assert_eq!(updated_demand(0, 16, 16), 16);
    }

    #[test]
    fn f32_overflow_to_infinity_still_clamps_exactly() {
        // The demand product itself overflows f32 to +inf
        // (u32::MAX * i32::MAX * 1e30), a distinct path from
        // the finite-but-huge products above: the 2^33
        // float cap reads +inf as the cap, still past any
        // maximum even against i32::MIN, and the price caps
        // at the stack limit instead of wrapping to cheap.
        assert_eq!(modified_cost_count(
            u32::MAX, i32::MAX, 1e30, i32::MIN, 64), 64);
        // Symmetrically a -inf demand product floors to
        // i64::MIN and is dropped by the max(0, ..): a huge
        // multiplier against negative demand never discounts
        // below base (nor surcharges).
        assert_eq!(modified_cost_count(
            10, i32::MIN, 1e30, 0, 64), 10);
        // A reputation term past the 2^62 cap likewise
        // stays past the i32 clamp after the largest Hero
        // reduction opposes it, in both signs.
        assert_eq!(special_price_diff(
            20, 1e30, -100, Some(i32::MAX)), i32::MAX);
        assert_eq!(special_price_diff(
            20, 1e30, 100, Some(i32::MAX)), i32::MIN);
    }

    #[test]
    fn nonnegative_terms_truncate_exactly_like_floor() {
        // The demand and Hero terms cast-truncate instead
        // of calling `floor_i64` (see owners): exact only
        // because both are kept nonnegative (`max(0, ..)` /
        // positive modifier on a `u32` base). Pin the
        // fractional cases that equivalence rests on: a
        // fractional surcharge drops its fraction, a
        // fractional negative demand product still prices
        // at base (floor -1 and trunc 0 both die in the
        // `max`), and fractional Hero reductions floor.
        assert_eq!(modified_cost_count(3, 7, 0.2, 0, 64), 7);
        assert_eq!(modified_cost_count(10, 1, 0.05, 0, 64), 10);
        assert_eq!(modified_cost_count(10, -1, 0.05, 0, 64), 10);
        assert_eq!(special_price_diff(7, 0.05, 0, Some(0)), -2);
        assert_eq!(special_price_diff(10, 0.05, 0, Some(1)), -3);
    }

    #[test]
    fn positive_reputation_truncates_exactly_like_floor() {
        // Regression for the positive-reputation fast path:
        // the sanitized multiplier is nonnegative, so the
        // product is nonnegative and cast-truncation is its
        // floor, skipping `floor_i64`'s compare-and-step-
        // down. Fractional discounts drop their fraction
        // (99 * 0.05F = 4.9500... -> 4, not rounded to 5),
        // a sub-one product grants nothing, a zero
        // multiplier stays zero, and a product past the
        // 2^62 cap still clamps at `i32::MIN`.
        assert_eq!(special_price_diff(20, 0.05, 99, None), -4);
        assert_eq!(special_price_diff(20, 0.2, 1, None), 0);
        assert_eq!(special_price_diff(20, 0.0, 100, None), 0);
        assert_eq!(special_price_diff(20, 1e30, i32::MAX, None),
                   i32::MIN);
        // Negative reputation keeps the true floor, away
        // from zero: -99 * 0.05F = -4.9500... floors to
        // -5 (a truncating cast would surcharge only 4),
        // and -1 * 0.2F floors to -1, not 0.
        assert_eq!(special_price_diff(20, 0.05, -99, None), 5);
        assert_eq!(special_price_diff(20, 0.2, -1, None), 1);
    }

    #[test]
    fn nonpositive_demand_term_is_skipped_exactly() {
        // Regression for the demand-term skip: the term is
        // computed only for positive demand/base/multiplier,
        // so pin every skipped shape at the price the former
        // compute-then-`max(0, ..)` form gave — zero demand
        // (fresh offer) and negative demand (unused restock)
        // price at base plus special, however huge the
        // multiplier (the negative product overflowed to
        // `-inf` and saturated the cast before the `max`
        // discarded it), and a zero base or zero/corrupt
        // multiplier never surcharges.
        assert_eq!(modified_cost_count(10, 0, 0.2, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 0, 1e30, -3, 64), 7);
        assert_eq!(modified_cost_count(10, -16, 0.2, 0, 64), 10);
        assert_eq!(modified_cost_count(10, i32::MIN, 1e30, 0, 64), 10);
        assert_eq!(modified_cost_count(0, i32::MAX, 1e30, 5, 64), 5);
        assert_eq!(modified_cost_count(10, i32::MAX, 0.0, 0, 64), 10);
        assert_eq!(modified_cost_count(10, i32::MAX, f32::NAN, 0, 64), 10);
        // The branch does not swallow a real surcharge:
        // positive demand still floors its fraction, and a
        // subnormal multiplier's positive product underflows
        // toward +0.0 and casts to a zero term, not a
        // negative one the removed `max` would have caught.
        assert_eq!(modified_cost_count(10, 3, 0.2, 0, 64), 16);
        assert_eq!(modified_cost_count(3, 7, 0.2, 0, 64), 7);
        assert_eq!(modified_cost_count(
            10, 3, f32::from_bits(1), 0, 64), 10);
    }

    #[test]
    fn sane_multiplier_bit_range_boundaries_are_exact() {
        // Regression for the single unsigned range test in
        // `sane_price_multiplier`: pin both ends of the
        // positive-finite bit range and the patterns just
        // outside it, so an off-by-one bound cannot silently
        // neutralize a real sensitivity or admit a corrupt
        // one. Smallest subnormal and largest finite pass
        // through bit-exact; negative subnormal, signaling
        // NaN, and negative NaN read as no adjustment.
        assert_eq!(sane_price_multiplier(f32::from_bits(1)).to_bits(), 1);
        assert_eq!(sane_price_multiplier(f32::MIN_POSITIVE),
                   f32::MIN_POSITIVE);
        assert_eq!(sane_price_multiplier(f32::MAX), f32::MAX);
        assert_eq!(sane_price_multiplier(f32::from_bits(0x8000_0001)),
                   0.0);
        assert_eq!(sane_price_multiplier(f32::from_bits(0x7f80_0001)),
                   0.0);
        assert_eq!(sane_price_multiplier(f32::from_bits(0xffc0_0000)),
                   0.0);
        // The zero-multiplier reputation skip is exact: a
        // zero or corrupt sensitivity grants no reputation
        // term in either sign (the former product was ±0.0,
        // flooring to 0), while the multiplier-independent
        // Hero reduction still applies on top.
        assert_eq!(special_price_diff(20, 0.0, -100, None), 0);
        assert_eq!(special_price_diff(20, 0.0, 100, None), 0);
        assert_eq!(special_price_diff(20, f32::NAN, -100, Some(0)), -6);
        assert_eq!(special_price_diff(20, -0.2, -100, Some(4)), -11);
        // A nonzero sensitivity still prices reputation,
        // including a subnormal one whose product floors
        // to no discount rather than being skipped as zero.
        assert_eq!(special_price_diff(20, 0.2, 100, None), -20);
        assert_eq!(special_price_diff(
            20, f32::from_bits(1), i32::MAX, None), 0);
    }

    #[test]
    fn sanitation_runs_only_where_multiplier_is_read() {
        // Regression for moving `sane_price_multiplier`
        // inside the demand/reputation branches: in every
        // skipped shape the multiplier is never read, so a
        // corrupt sensitivity (infinite/NaN/negative) must
        // price exactly as the former unconditional
        // sanitation did — base plus special for a fresh
        // (demand 0) or unused-restocked (negative demand)
        // offer and for a zero base, and the Hero-only diff
        // at zero reputation.
        assert_eq!(modified_cost_count(10, 0, f32::INFINITY, -3, 64), 7);
        assert_eq!(modified_cost_count(10, -16, f32::NAN, 0, 64), 10);
        assert_eq!(modified_cost_count(0, i32::MAX, -0.2, 5, 64), 5);
        assert_eq!(special_price_diff(20, f32::INFINITY, 0, Some(0)), -6);
        assert_eq!(special_price_diff(20, f32::NAN, 0, None), 0);
        assert_eq!(special_price_diff(20, -0.2, 0, Some(4)), -11);
        // The computed shapes still sanitize before the
        // same product: a corrupt sensitivity grants no
        // demand surcharge and no reputation term, while a
        // sane one prices both as before.
        assert_eq!(modified_cost_count(10, 3, f32::INFINITY, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 3, 0.2, 0, 64), 16);
        assert_eq!(special_price_diff(20, f32::INFINITY, 100, None), 0);
        assert_eq!(special_price_diff(20, -0.2, -100, None), 0);
        assert_eq!(special_price_diff(20, 0.2, 100, None), -20);
    }

    #[test]
    fn unit_stack_limit_pins_price_without_demand_term() {
        // Regression for the `maximum <= 1` early return:
        // the clamp range is the single value `1..=1`, so
        // every shape prices at 1 — a surcharge cannot
        // raise it, a discount cannot drop it below the
        // floor, and corrupt extremes in the skipped
        // demand term (infinite/huge multiplier, maximum
        // demand) or special price cannot wrap it away.
        assert_eq!(modified_cost_count(64, 16, 0.2, 50, 1), 1);
        assert_eq!(modified_cost_count(10, 3, 0.2, -30, 1), 1);
        assert_eq!(modified_cost_count(
            u32::MAX, i32::MAX, 1e30, i32::MAX, 1), 1);
        assert_eq!(modified_cost_count(
            0, i32::MAX, f32::INFINITY, i32::MIN, 0), 1);
        assert_eq!(modified_cost_count(10, 0, f32::NAN, 0, 0), 1);
        // The boundary just above still prices normally:
        // a limit of 2 caps a surcharged price at 2 and
        // leaves a base-1 price at 1, so the early return
        // does not swallow a real two-item stack.
        assert_eq!(modified_cost_count(10, 3, 0.2, 0, 2), 2);
        assert_eq!(modified_cost_count(1, 1, 2.0, 0, 2), 2);
        assert_eq!(modified_cost_count(1, 0, 0.2, 0, 2), 1);
    }

    #[test]
    fn inlined_owners_keep_exact_branch_shapes() {
        // Regression for the speed pass on the three
        // pricing/demand owners (`#[inline]` for their
        // cross-crate callers, the single multiplier test
        // in `special_price_diff`, and the unguarded clamp
        // bound in `modified_cost_count`): pin every branch
        // shape those edits touch. Zero reputation never
        // enters the reputation term whatever the
        // multiplier holds, and the Hero term still
        // applies; nonzero reputation with a zero/corrupt
        // sensitivity likewise skips only the reputation
        // term; a sane sensitivity prices both signs.
        assert_eq!(special_price_diff(20, f32::INFINITY, 0, Some(0)), -6);
        assert_eq!(special_price_diff(20, 0.2, 0, None), 0);
        assert_eq!(special_price_diff(20, f32::NAN, 100, Some(0)), -6);
        assert_eq!(special_price_diff(20, 0.0, -100, Some(4)), -11);
        assert_eq!(special_price_diff(20, 0.2, 100, Some(0)), -26);
        assert_eq!(special_price_diff(20, 0.2, -100, None), 21);
        // The smallest maximum reaching the final clamp
        // (2, past the `<= 1` early return) still floors
        // a discounted price at 1 and caps a surcharged
        // one at 2 without the former `max(1)` guard.
        assert_eq!(modified_cost_count(2, 0, 0.2, -5, 2), 1);
        assert_eq!(modified_cost_count(1, 0, 0.2, 50, 2), 2);
        assert_eq!(modified_cost_count(2, 0, 0.2, 0, 2), 2);
        // Restock demand is unchanged by inlining.
        assert_eq!(updated_demand(5, 8, 16), 5);
        assert_eq!(updated_demand(0, 16, 16), 16);
    }

    #[test]
    fn base_plus_special_combines_before_capped_demand_add() {
        // Regression for the plain i64 sum over the capped
        // demand term (a u32 plus an i32 plus at most 2^33
        // cannot overflow i64): pin the exact-cancellation
        // shape where the
        // intermediate goes negative — demand term
        // floor(1 * 2^30 * 2.0) = 2^31 against i32::MIN
        // leaves exactly the base — and a large exact
        // opposing pair past i32::MAX, term
        // floor(3 * 2^30 * 1.0) = 3_221_225_472.
        assert_eq!(modified_cost_count(
            1, 1_073_741_824, 2.0, i32::MIN, u32::MAX), 1);
        assert_eq!(modified_cost_count(
            3, 1_073_741_824, 1.0, i32::MIN, u32::MAX),
            1_073_741_827);
        assert_eq!(modified_cost_count(1, 1, 10.0, -5, 64), 6);
        // The plain-add extremes themselves: base plus
        // special at both i32 ends, with no demand term,
        // still cap/floor exactly instead of wrapping.
        assert_eq!(modified_cost_count(
            u32::MAX, 0, 0.2, i32::MAX, u32::MAX), u32::MAX);
        assert_eq!(modified_cost_count(0, 0, 0.2, i32::MIN, 64), 1);
        // Cap region: a demand term past the 2^33 float
        // cap still caps at the maximum against either
        // special-price extreme — the capped total is at
        // least 2^33 - 2^31, past any u32 maximum, so the
        // clamp is identical to the saturated term's.
        assert_eq!(modified_cost_count(
            10, 3, 1e30, i32::MIN, u32::MAX), u32::MAX);
        assert_eq!(modified_cost_count(
            10, 3, 1e30, i32::MAX, u32::MAX), u32::MAX);
    }

    #[test]
    fn float_term_caps_are_exact_at_the_clamps() {
        // Regression for capping the demand product at
        // 2^33 and the reputation product at +-2^62 on
        // the float, replacing the saturating cast/add/
        // subs: below each cap the term is the true floor
        // (the exact-cancellation pairs above, and a 2^32
        // demand term against `i32::MIN` here), at the
        // cap it is the cap itself, and past it the
        // capped total still lands past the final clamp
        // even against the strongest opposing term — the
        // most negative special price on the smallest
        // computed base, an infinite demand product, and
        // the largest Hero reduction (extreme amplifier
        // on a `u32::MAX` base) against either reputation
        // sign. A cap set any lower, or a plain add/sub
        // overflowing, would move one of these off its
        // clamp end.
        assert_eq!(modified_cost_count(
            1, 1_073_741_824, 4.0, i32::MIN, u32::MAX),
            2_147_483_649);
        assert_eq!(modified_cost_count(
            1, 1_073_741_824, 8.0, i32::MIN, u32::MAX),
            u32::MAX);
        assert_eq!(modified_cost_count(
            1, i32::MAX, 10.0, i32::MIN, u32::MAX),
            u32::MAX);
        assert_eq!(modified_cost_count(
            u32::MAX, i32::MAX, 1e30, i32::MIN, u32::MAX),
            u32::MAX);
        // Reputation product exactly +-2^62 (2^30 at a
        // 2^32 multiplier), then past the cap against
        // the largest Hero reduction in both signs.
        assert_eq!(special_price_diff(
            20, 4_294_967_296.0, 1_073_741_824, None),
            i32::MIN);
        assert_eq!(special_price_diff(
            20, 4_294_967_296.0, -1_073_741_824, None),
            i32::MAX);
        assert_eq!(special_price_diff(
            u32::MAX, 3_000_000_000.0, i32::MAX,
            Some(i32::MAX)), i32::MIN);
        assert_eq!(special_price_diff(
            u32::MAX, 3_000_000_000.0, i32::MIN,
            Some(i32::MAX)), i32::MAX);
    }

    #[test]
    fn capped_base_plus_special_skips_demand_term_exactly() {
        // Regression for the base-plus-special early return:
        // the demand term is never negative, so a total
        // already at/past the stack limit caps at `maximum`
        // whatever demand or a corrupt multiplier holds —
        // exactly at the limit, past it via special price,
        // and at the u32/i32 extremes. Just below the limit
        // the demand term still prices normally, including
        // lifting the total onto the cap and a discount
        // pulling a full-stack base back under it.
        assert_eq!(modified_cost_count(64, 16, 0.2, 0, 64), 64);
        assert_eq!(modified_cost_count(64, 0, f32::INFINITY, 0, 64), 64);
        assert_eq!(modified_cost_count(10, 3, 0.2, 54, 64), 64);
        assert_eq!(modified_cost_count(
            u32::MAX, i32::MAX, 1e30, i32::MAX, u32::MAX), u32::MAX);
        assert_eq!(modified_cost_count(63, 1, 0.2, 0, 64), 64);
        assert_eq!(modified_cost_count(64, 0, 0.2, -1, 64), 63);
        assert_eq!(modified_cost_count(64, 16, 0.05, -20, 64), 64);
    }

    #[test]
    fn positive_finite_bit_test_subsumes_zero_checks() {
        // Regression for branching both pricing owners on
        // `positive_finite` directly instead of sanitizing
        // and then re-testing against zero (and, in
        // `special_price_diff`, the `0.0` placeholder
        // select): a positive finite sensitivity — vanilla,
        // above 1.0, and `f32::MAX` — still enters both
        // terms and prices exactly as the sanitized value
        // did, while authored 0, persisted -0.0, and every
        // corrupt shape skip both terms in either sign.
        // The multiplier-independent Hero reduction and
        // the zero-reputation / nonpositive-demand skips
        // are untouched.
        assert_eq!(modified_cost_count(10, 1, 0.2, 0, 64), 12);
        assert_eq!(modified_cost_count(10, 1, 2.0, 0, 64), 30);
        assert_eq!(modified_cost_count(10, 1, f32::MAX, 0, 64), 64);
        assert_eq!(modified_cost_count(10, 1, 0.0, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 1, -0.0, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 1, -0.2, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 1, f32::NAN, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 1, f32::INFINITY, 0, 64), 10);
        assert_eq!(modified_cost_count(
            10, 1, f32::NEG_INFINITY, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 0, 0.2, -3, 64), 7);
        assert_eq!(special_price_diff(20, 0.2, 100, None), -20);
        assert_eq!(special_price_diff(20, 0.2, -100, None), 21);
        assert_eq!(special_price_diff(20, f32::MAX, 100, None),
                   i32::MIN);
        assert_eq!(special_price_diff(20, 0.0, 100, Some(0)), -6);
        assert_eq!(special_price_diff(20, -0.0, -100, Some(0)), -6);
        assert_eq!(special_price_diff(20, -0.2, 100, None), 0);
        assert_eq!(special_price_diff(20, f32::NAN, -100, None), 0);
        assert_eq!(special_price_diff(20, f32::INFINITY, 100, None), 0);
        assert_eq!(special_price_diff(
            20, f32::NEG_INFINITY, -100, None), 0);
        assert_eq!(special_price_diff(20, 0.2, 0, Some(0)), -6);
    }

    #[test]
    fn skipped_demand_term_returns_base_plus_special_floored() {
        // Regression for returning directly on the skipped
        // demand term instead of adding a zero term and
        // clamping both bounds: `base_plus_special` is
        // already below `maximum` there, so only the 1
        // floor applies. Pin every skipped shape at the
        // floor, just below the cap, and in between — a
        // discount past the floor, a total one below the
        // stack limit (the dropped upper bound must not
        // be needed to keep it there), a zero base, and
        // zero/corrupt sensitivities on positive demand.
        assert_eq!(modified_cost_count(10, 0, 0.2, -20, 64), 1);
        assert_eq!(modified_cost_count(10, -16, 0.2, -9, 64), 1);
        assert_eq!(modified_cost_count(10, 0, 0.2, 53, 64), 63);
        assert_eq!(modified_cost_count(10, -1, f32::INFINITY, 53, 64), 63);
        assert_eq!(modified_cost_count(0, i32::MAX, 1e30, 5, 64), 5);
        assert_eq!(modified_cost_count(0, 3, 0.2, -5, 64), 1);
        assert_eq!(modified_cost_count(10, 3, 0.0, 0, 64), 10);
        assert_eq!(modified_cost_count(10, 3, f32::NAN, -30, 64), 1);
        assert_eq!(modified_cost_count(10, 3, -0.2, 53, 64), 63);
        // The computed shape is untouched: positive demand
        // on a nonzero base with a sane sensitivity still
        // surcharges, including onto the cap the skipped
        // path's total sits one below.
        assert_eq!(modified_cost_count(63, 1, 0.2, 0, 64), 64);
        assert_eq!(modified_cost_count(10, 3, 0.2, 0, 64), 16);
    }

    #[test]
    fn no_reputation_or_hero_term_returns_zero_diff() {
        // Regression for the zero-diff early return in
        // `special_price_diff`: with no Hero amplifier and
        // no reputation term (zero reputation, or a
        // zero/corrupt sensitivity at any reputation) the
        // diff is exactly 0 whatever the base or the
        // multiplier holds, as the former fall-through to
        // the final clamp gave.
        assert_eq!(special_price_diff(20, 0.2, 0, None), 0);
        assert_eq!(special_price_diff(0, 0.2, 0, None), 0);
        assert_eq!(special_price_diff(u32::MAX, f32::MAX, 0, None), 0);
        assert_eq!(special_price_diff(20, f32::NAN, 0, None), 0);
        assert_eq!(special_price_diff(20, f32::INFINITY, 100, None), 0);
        assert_eq!(special_price_diff(20, -0.2, -100, None), 0);
        assert_eq!(special_price_diff(20, 0.0, i32::MAX, None), 0);
        assert_eq!(special_price_diff(20, -0.0, i32::MIN, None), 0);
        // The return does not swallow a real term: a sane
        // sensitivity still prices reputation in both
        // signs without Hero, and a present amplifier
        // still reduces — at zero reputation, with a
        // corrupt sensitivity, and even on a zero base,
        // where the at-least-one reduction applies.
        assert_eq!(special_price_diff(20, 0.2, 100, None), -20);
        assert_eq!(special_price_diff(20, 0.2, -100, None), 21);
        assert_eq!(special_price_diff(20, 0.2, 0, Some(4)), -11);
        assert_eq!(special_price_diff(
            20, f32::INFINITY, -100, Some(0)), -6);
        assert_eq!(special_price_diff(0, 0.2, 0, Some(0)), -1);
    }

    #[test]
    fn reputation_branch_decided_once_carries_zero_return() {
        // Regression for deciding the reputation branch
        // first and carrying the zero-diff return in its
        // `else`, instead of testing the same condition
        // negated in an early return and again to enter
        // the branch: pin every combination of the two
        // branch outcomes. Reputation term without Hero
        // prices both signs and neither returns 0 nor
        // falls through to a Hero reduction.
        assert_eq!(special_price_diff(20, 0.2, 100, None), -20);
        assert_eq!(special_price_diff(20, 0.2, -100, None), 21);
        // No reputation term without Hero is the zero
        // return, for zero reputation and for a
        // zero/corrupt sensitivity at nonzero reputation.
        assert_eq!(special_price_diff(20, 0.2, 0, None), 0);
        assert_eq!(special_price_diff(20, 0.0, 100, None), 0);
        assert_eq!(special_price_diff(20, f32::NAN, -100, None), 0);
        // No reputation term with Hero must not take the
        // zero return: the Hero reduction still applies
        // at zero reputation and with a corrupt
        // sensitivity, and a nonpositive modifier still
        // grants nothing.
        assert_eq!(special_price_diff(20, 0.2, 0, Some(0)), -6);
        assert_eq!(special_price_diff(20, f32::INFINITY, 100, Some(4)), -11);
        assert_eq!(special_price_diff(20, 0.0, -100, Some(-5)), 0);
        // Both terms together still stack.
        assert_eq!(special_price_diff(20, 0.2, 100, Some(0)), -26);
        assert_eq!(special_price_diff(20, 0.2, -100, Some(4)), 10);
    }
}

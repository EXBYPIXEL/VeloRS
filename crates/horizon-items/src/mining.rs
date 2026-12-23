//! How fast a player mines a block: `Player.getDestroySpeed`,
//! `Player.hasCorrectToolForDrops` and `BlockBehaviour.getDestroyProgress`,
//! from plain inputs so any frontend (the game, a headless server, an
//! embedded port) mines by the same rules.
//!
//! A tick's progress is
//! `destroy_progress(hardness, harvest, destroy_speed(tool_speed, &player))`,
//! with `tool_speed` from [`Items::mining_speed`] and `harvest` from
//! `Items::has_correct_tool_for_drops`. horizon-client lets native mods
//! change the speed between the last two steps, where vanilla's
//! `getDestroySpeed` ends.
//!
//! Bedrock status: the Bedrock entry points here are live in `src/`.
//! `destroy_speed`/`destroy_progress`/
//! `DestroySpeedModifiers::from_effects` (with `haste_factor`/
//! `mining_fatigue_factor`/`mining_efficiency_bonus`) run in
//! `player.rs` and the `server.rs` break path (the live
//! `player.rs` `mining_modifiers` builder constructs through
//! `from_effects` here, its inline field restatements deleted;
//! `horizon_adapter.rs` `destroy_speed_modifiers` also constructs
//! through it but has no production caller today — only the
//! tests-only `items.rs` `dig_speed` and adapter tests — while
//! adapter `mining_progress` is the live `server.rs` `break_speed`
//! path; `server.rs` `break_time_seconds` likewise
//! inverts `destroy_progress` instead of restating hardness*1.5/5), and
//! the harvest
//! gate is [`has_correct_tool_for_drops_bedrock`]: `server.rs`
//! `tool_compatible` is now only a registry lookup feeding it (block tool
//! type + harvest level vs held tool + tier), its old inline tier check
//! deleted. That is the Bedrock harmonization of
//! `Items::has_correct_tool_for_drops` below — same vanilla decision
//! (`!requiresCorrectTool || tool.isCorrectForDrops`, shared through
//! `has_correct_tool`), with Bedrock's registry pair standing in for the
//! Java tool rules the Route B catalog does not project (`ItemInfo.tool`
//! stays empty there, so the catalog entry point would answer false for
//! every tool-required block; it is `cfg(test)`-only today, so a
//! catalog that does carry tool rules (e.g. Horizon's own
//! `items.json` load) would first need that gate lifted here —
//! only the Bedrock gate above is live).
//!
//! Vendored-only surfaces are private/`cfg(test)`, compile-enforced:
//! `mining_efficiency_bonus`/`haste_factor`/`mining_fatigue_factor`
//! (reached in production only through
//! `DestroySpeedModifiers::from_effects`) and the catalog
//! `Items::has_correct_tool_for_drops` (this file's tests only)
//! have no caller outside this file in `src/`/`crates/`. The remaining `pub`
//! surface (`DestroySpeedModifiers` and its fields, `from_effects`,
//! `destroy_speed`, `destroy_progress`,
//! `has_correct_tool_for_drops_bedrock`) has live `src/` production
//! callers; the fields additionally stay `pub` for root-crate test
//! struct literals/reads, which a sole-file demotion would break.
//! Exact blockers: `block_break_speed` has no named external
//! caller and `from_effects` hardcodes it to the attribute
//! default 1 (no Bedrock builder feeds a live
//! `minecraft:block_break_speed` attribute value — that wiring
//! belongs to `src/player.rs` `mining_modifiers` /
//! `src/horizon_adapter.rs` `destroy_speed_modifiers`, outside
//! this file), yet demoting the field to `pub(crate)` would
//! still break the `src/items.rs` test struct-update literal
//! (`DestroySpeedModifiers { ..ground }` requires every field
//! visible), and the `Default` impl likewise has only test
//! callers (`src/items.rs` `DestroySpeedModifiers::default()`)
//! but a trait impl cannot be visibility-demoted; removing
//! either needs that root-crate test changed by its owner.
//! One duplicate remains outside this file, not deletable from
//! here: `src/gameplay.rs` `efficiency_bonus` restates the
//! Efficiency bonus, reached today only through the tests-only
//! `dig_speed` speed-at-or-below-1 corner; the live server break
//! path no longer uses it.
#[cfg(test)]
use crate::items::{ItemStack, Items};

/// The player's side of `Player.getDestroySpeed`: everything after the held
/// stack's tool speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DestroySpeedModifiers {
    /// `Attributes.MINING_EFFICIENCY` (efficiency), added to a tool speed
    /// above one. Vanilla reads it only then, so a caller whose attribute reads
    /// have side effects (a dirty instance recomputes) may leave it 0 otherwise.
    pub mining_efficiency: f32,
    /// The haste (or conduit power) factor, `haste_factor` of the higher
    /// amplifier; 1 without either.
    pub haste: f32,
    /// The mining fatigue scale, `mining_fatigue_factor` of the amplifier;
    /// 1 without it. Vanilla multiplies the speed by haste and then by this,
    /// each rounded to float, so the two are kept apart rather than
    /// multiplied first.
    pub mining_fatigue: f32,
    /// `Attributes.BLOCK_BREAK_SPEED`.
    pub block_break_speed: f32,
    /// `Attributes.SUBMERGED_MINING_SPEED` while the eyes are in water
    /// (`isEyeInFluid(FluidTags.WATER)`), `None` otherwise.
    pub submerged_mining_speed: Option<f32>,
    pub on_ground: bool,
}

impl Default for DestroySpeedModifiers {
    /// A player standing on the ground, in the air, with no effects and the
    /// attributes' defaults.
    fn default() -> Self {
        Self {
            mining_efficiency: 0.0,
            haste: 1.0,
            mining_fatigue: 1.0,
            block_break_speed: 1.0,
            submerged_mining_speed: None,
            on_ground: true,
        }
    }
}

/// The Efficiency enchantment's `Attributes.MINING_EFFICIENCY` value:
/// `level^2 + 1` for a held tool (level 0 = no enchantment, so 0, not
/// the squared form's 1), capped at the attribute's vanilla range
/// maximum 1024 (level 32's 1025 already exceeds it; an unclamped
/// corrupt level read as up to ~1.8e19 of bonus). The defined levels
/// (0 and Efficiency I..=V, the enchantment's vanilla maximum) are a
/// table, so the builder every mine constructs through pays no
/// square, cast or cap for them; only a corrupt level above V
/// computes, and the cap branch is taken before any square, so a
/// huge level cannot overflow it (levels 6..=31 square in u32,
/// at most 962, exactly representable and under the cap, so the
/// old u64 square and `min` were both no-ops there). Every level's
/// value is bit-identical to the squared-and-capped form.
///
/// Live: the Bedrock modifier builders reach this through
/// [`DestroySpeedModifiers::from_effects`] (the player builder
/// in production, the adapter builder tests-only today); their
/// inline `(level * level + 1) as f32` restatements are deleted.
fn mining_efficiency_bonus(level: u32) -> f32 {
    match level {
        0 => 0.0,
        1 => 2.0,
        2 => 5.0,
        3 => 10.0,
        4 => 17.0,
        5 => 26.0,
        6..=31 => (level * level + 1) as f32,
        _ => 1024.0,
    }
}

impl DestroySpeedModifiers {
    /// The one modifier builder: Efficiency level, Haste/Conduit and
    /// Mining Fatigue amplifiers (`None` = effect absent), the submerged
    /// factor while the eyes are in water (`None` = dry; Bedrock passes
    /// its Aqua Affinity factor, 0.2 without it; a corrupt negative or
    /// NaN factor floors to 0 and one above the attribute's vanilla
    /// range maximum 20 caps there, as in [`destroy_speed`]) and ground
    /// contact. `block_break_speed` keeps the attribute default 1.
    ///
    /// Live: `src/player.rs` (`mining_modifiers`, the server break
    /// path's builder) constructs through here, so the field
    /// formulas have a single owner; `src/horizon_adapter.rs`
    /// (`destroy_speed_modifiers`) also constructs through here
    /// but is tests-only today (see module header).
    #[inline]
    pub fn from_effects(
        efficiency_level: u32,
        haste_amplifier: Option<i32>,
        fatigue_amplifier: Option<i32>,
        submerged_mining_speed: Option<f32>,
        on_ground: bool,
    ) -> Self {
        Self {
            mining_efficiency: mining_efficiency_bonus(efficiency_level),
            haste: haste_amplifier.map_or(1.0, haste_factor),
            mining_fatigue: fatigue_amplifier.map_or(1.0, mining_fatigue_factor),
            block_break_speed: 1.0,
            submerged_mining_speed: submerged_mining_speed
                .map(|s| s.max(0.0).min(20.0)),
            on_ground,
        }
    }
}

/// The haste factor in `Player.getDestroySpeed`:
/// `1.0F + (amplifier + 1) * 0.2F`, where the amplifier is the higher of
/// Haste and Conduit Power (`MobEffectUtil.getDigSpeedAmplification` takes
/// the max, they never stack). This is also Bedrock's factor since
/// 26.70 brought Haste/Conduit Power to Java parity; before that
/// Bedrock multiplied by a further `1.2^level` (Haste I 1.44, II
/// 2.016), so a pre-26.70 client joining a native-version server
/// predicts a faster break than this server-authoritative factor
/// allows — the native rules win here, as with fatigue below.
/// Bedrock harmonization of the corrupt
/// edges: the amplifier clamps to `0..=255` (the effect-amplifier byte
/// range both editions cap at, and the clamp `src/player.rs`
/// `mining_modifiers` already applied at its edge), so this single
/// owner now bounds every builder — the adapter builder previously let
/// a corrupt `i32::MAX` amplifier through as a ~4.3e8 factor while the
/// player builder capped it at 52.2. No defined input changes.
/// The defined amplifiers (0 and 1: Haste/Conduit Power I and
/// Haste II, the beacon maximum) are a table, so the builder
/// every hasted mine constructs through pays no clamp, cast,
/// multiply or add for them -- the arithmetic's serial
/// cmov/cast/multiply/add chain -- matching
/// `mining_efficiency_bonus`'s and `mining_fatigue_factor`'s
/// tables; only an amplifier outside them (a command-granted
/// level III or above, or a corrupt negative) computes,
/// clamped as above. Both table values are bit-identical to
/// the formula.
///
/// Live: `src/player.rs` (`mining_modifiers`) calls this
/// through [`DestroySpeedModifiers::from_effects`] in
/// production (the adapter builder likewise, tests-only today);
/// their inline restatements are deleted.
fn haste_factor(amplifier: i32) -> f32 {
    match amplifier {
        0 => 1.2,
        1 => 1.4,
        _ => 1.0 + (amplifier.clamp(0, 255) + 1) as f32 * 0.2,
    }
}

/// The mining-fatigue scale in `Player.getDestroySpeed`:
/// `0.3^min(level, 4)`: Java's scale since 26.3 fixed its
/// switch (whose level III was 0.0027 and level IV 0.00081,
/// ten times too slow), and Bedrock's since 26.70 brought
/// Mining Fatigue to Java parity. Before that Bedrock scaled
/// by `0.21^level` (`0.3^level * 0.7^level`, uncapped:
/// fatigue III 0.009261), so a pre-26.70 client predicts a
/// slower break than this native-version factor allows.
/// Level III (amplifier 2, what an elder guardian inflicts)
/// is 0.027, and level IV and above cap at 0.0081. A corrupt
/// negative amplifier clamps to level I, matching the
/// Bedrock callers' clamp.
///
/// Live: the Bedrock modifier builders call this (the player
/// builder in production, still capping the amplifier at 3,
/// which this cap makes unnecessary but harmless; the
/// adapter builder tests-only today). Their uncapped
/// `0.3f32.powi(amplifier + 1)` power formulas are deleted:
/// past level IV they kept shrinking below the vanilla cap.
fn mining_fatigue_factor(amplifier: i32) -> f32 {
    match amplifier.max(0) {
        0 => 0.3,
        1 => 0.09,
        2 => 0.027,
        _ => 0.0081,
    }
}

/// `Player.getDestroySpeed` for a held stack whose tool speed against the
/// block is `tool_speed`, in vanilla's multiply order (each step rounded
/// to float). The Efficiency bonus is added here, and only above tool
/// speed 1: callers pass the held Efficiency level unconditionally
/// (through [`DestroySpeedModifiers::from_effects`]), never gated on
/// harvest — a too-low-tier pickaxe (speed 2, no drops) still gains
/// the bonus, while an Efficiency pickaxe on dirt (speed 1, harvests
/// bare-handed) does not. Bedrock harmonization of the corrupt edges, matching
/// [`destroy_progress`]'s guard below: a NaN or negative result (NaN or
/// negative tool speed / modifier field — none occur for defined
/// inputs, whose attributes vanilla range-clamps) floors to 0 instead
/// of leaking NaN/negative speed to direct consumers (the live
/// one is adapter `mining_progress` on the server break path;
/// `src/player.rs` `mining_speed_multiplier` also returns this
/// value without passing through `destroy_progress`, but is
/// tests-only today). Each modifier is floored at 0 before use,
/// not just the result: a negative Efficiency bonus must not
/// subtract from the tool speed, and paired negative factors
/// (haste × fatigue, haste × submerged) must not multiply back
/// into a positive speed. A NaN bonus still poisons to the
/// floored 0; a NaN factor floors to 0 outright. The three
/// attribute-backed fields also cap at their vanilla range
/// maxima (`mining_efficiency`/`block_break_speed` 1024,
/// `submerged_mining_speed` 20), which the attribute read
/// vanilla performs would already have applied, and the two
/// effect factors cap at what their constructors can produce
/// (haste at amplifier 255's 52.2, mining fatigue at 1, the
/// absent-effect value — a larger literal would make fatigue
/// speed mining up, and an infinite haste break instantly);
/// defined in-range inputs are unchanged. Only a true
/// overflow stays infinite (instant, as before): an
/// intermediate one does not, matching [`destroy_progress`]'s
/// intermediate-overflow recovery below — a huge-but-finite
/// tool speed times haste overflowed to infinity that a
/// later fatigue factor could no longer pull back, though
/// the true product is finite, and symmetrically a tiny
/// speed underflowed to 0 (or lost bits subnormal) before
/// later block-break/submerged factors could restore it.
/// When a multiply step leaves the normal f32 range from a
/// finite nonzero speed by a nonzero factor, the product is
/// recomputed in f64 (whose range covers every clamped
/// factor combination) and cast back; defined inputs never
/// leave that range, so their stepwise float rounding is
/// bit-identical, and a product that truly overflows or
/// underflows f32 still casts to infinity or 0. The plain
/// case (every factor 1, dry or Aqua Affinity's submerged
/// 1, on the ground or off it — most mining, Efficiency
/// included) returns after the bonus alone, plus the
/// off-ground division when airborne: multiplying by the
/// 1.0 factors is exact identity even for subnormal,
/// infinite and NaN speeds, and the range-loss recovery
/// would only cast the same value back (airborne, its f64
/// division by 5 casts to the same correctly rounded f32
/// quotient the direct division gives, subnormal results
/// included), so skipping the clamps, multiplies and
/// range checks is bit-identical, not an approximation.
/// Aqua Affinity's `Some(1.0)` belongs here for the same
/// reason: it previously took the full clamp/loop/range
/// path (a subnormal speed even tripped the range-loss
/// recovery) only to multiply by 1.0 four times, and an
/// airborne plain mine likewise took that full path only
/// to multiply by 1.0 three or four times before the same
/// division by 5. The bonus clamp likewise runs only above tool
/// speed 1, the one case vanilla reads it: at hand speed
/// (fist or wrong tool, plain or not) it previously paid
/// the NaN check and both clamps for a value every branch
/// then discarded. The non-plain multiply chain is four
/// unrolled steps, not an iterator over
/// `[Some(haste), Some(fatigue), Some(block_break), submerged]`
/// flattened: that iterator did not unroll, so every
/// non-plain mine paid its per-element discriminant and
/// loop machinery for three factors that are always
/// present and one presence check. The steps run in the
/// same vanilla order with the same range-loss predicate,
/// so every result bit is identical; only the submerged
/// step is conditional, exactly as the flattened `None`
/// skipped it. A step whose clamped factor is exactly
/// 1.0 -- every factor but the one effect a non-plain
/// mine usually carries (haste only, fatigue only,
/// underwater only) -- is skipped rather than multiplied
/// through: the multiply is exact identity, and the only
/// other effect the step had, flagging range loss when
/// the speed it carried was subnormal (the one finite
/// nonzero non-normal case its predicate could flag), is
/// kept as that single test, so the f64 recovery triggers
/// on exactly the same inputs and every result bit is
/// identical. The clamps are likewise skipped for a raw
/// factor already at the value its clamp would return
/// (fatigue at or above 1 clamps to 1; the others only
/// at exactly 1), and a fatigue below 1 needs no cap.
pub fn destroy_speed(tool_speed: f32, player: &DestroySpeedModifiers) -> f32 {
    // Negative bonus clamps to 0 and the attribute range
    // caps it at 1024; NaN is kept so it still poisons
    // the result to the floor below (`f32::min` alone
    // would silently turn NaN into the cap). A closure,
    // called only above tool speed 1 (see above): at hand
    // speed the clamp is never paid for a discarded value.
    let bonus = || {
        if player.mining_efficiency.is_nan() {
            f32::NAN
        } else {
            player.mining_efficiency.max(0.0).min(1024.0)
        }
    };
    // Plain-case fast path (see above): the 1.0
    // factors and no submerged factor (or Aqua
    // Affinity's exact 1.0) leave the bonus step's
    // result untouched, bit for bit, corrupt speeds
    // included; airborne, only the division by 5
    // remains, exactly as the full path ends.
    if player.haste == 1.0
        && player.mining_fatigue == 1.0
        && player.block_break_speed == 1.0
        && matches!(player.submerged_mining_speed, None | Some(1.0))
    {
        let speed = if tool_speed > 1.0 {
            tool_speed + bonus()
        } else {
            tool_speed
        };
        let speed = if player.on_ground {
            speed
        } else {
            speed / 5.0
        };
        return speed.max(0.0);
    }
    // The placeholder 0 is never added: both uses below
    // (the multiply chain and the f64 recovery) add the
    // bonus only above tool speed 1, where this is the
    // real clamped value.
    let bonus = if tool_speed > 1.0 { bonus() } else { 0.0 };
    // `f32::max` floors negative and NaN factors alike to 0;
    // the caps are the constructors' maxima (see above), so a
    // corrupt literal cannot exceed what an effect can give.
    // A raw factor already at its clamp's result (see above)
    // skips both clamps: in a single-effect mine that is
    // three of the four factors, every tick.
    let haste = if player.haste == 1.0 {
        1.0
    } else {
        player.haste.max(0.0).min(haste_factor(255))
    };
    let fatigue = if player.mining_fatigue >= 1.0 {
        1.0
    } else {
        player.mining_fatigue.max(0.0)
    };
    let block_break = if player.block_break_speed == 1.0 {
        1.0
    } else {
        player.block_break_speed.max(0.0).min(1024.0)
    };
    let submerged = player.submerged_mining_speed.map(|s| {
        if s == 1.0 {
            1.0
        } else {
            s.max(0.0).min(20.0)
        }
    });
    let mut speed = tool_speed;
    if speed > 1.0 {
        speed += bonus;
    }
    let mut range_lost = false;
    // One multiply step of the chain below, unrolled at
    // each call site (see above): the macro is the single
    // owner of the step and its range-loss predicate, so
    // the four steps cannot drift apart. A unit factor is
    // skipped (see above): its multiply is exact identity
    // and its predicate reduces to the subnormal test --
    // the speed it carries is finite, nonzero and
    // non-normal exactly when it is subnormal.
    macro_rules! step {
        ($factor:expr) => {{
            let factor = $factor;
            if factor == 1.0 {
                range_lost |= speed.is_subnormal();
            } else {
                let before = speed;
                speed *= factor;
                // A finite nonzero speed times a nonzero
                // (clamped, hence finite) factor cannot
                // yield NaN, so a non-normal result here
                // is exactly the range loss above:
                // overflow to infinity, underflow to 0,
                // or a subnormal step shedding bits a
                // later factor would have amplified back
                // into the normal range. The non-normal
                // test comes first: it is the one that
                // fails on every ordinary step, so
                // short-circuiting there skips the
                // finite/nonzero tests (of `before` and
                // `factor`) that the old order paid for
                // on all four factors of every non-plain
                // mine. The predicate is unchanged --
                // the same four pure conditions,
                // reordered -- so which steps count as
                // range loss, and every result bit, is
                // identical.
                range_lost |= !speed.is_normal()
                    && before.is_finite()
                    && before != 0.0
                    && factor != 0.0;
            }
        }};
    }
    step!(haste);
    step!(fatigue);
    step!(block_break);
    if let Some(submerged) = submerged {
        step!(submerged);
    }
    if range_lost {
        let mut speed = f64::from(tool_speed);
        if tool_speed > 1.0 {
            speed += f64::from(bonus);
        }
        speed *= f64::from(haste);
        speed *= f64::from(fatigue);
        speed *= f64::from(block_break);
        if let Some(submerged) = submerged {
            speed *= f64::from(submerged);
        }
        if !player.on_ground {
            speed /= 5.0;
        }
        return (speed as f32).max(0.0);
    }
    if !player.on_ground {
        speed /= 5.0;
    }
    // `f32::max` returns the non-NaN operand, so this floors both
    // negative and NaN results to 0 and leaves defined speeds
    // (including +infinity) bit-identical.
    speed.max(0.0)
}

/// `BlockBehaviour.getDestroyProgress`: the share of the block one tick of
/// mining at `destroy_speed` removes (1 or more breaks it at once).
/// Unbreakable blocks (hardness -1) never progress.
///
/// Bedrock harmonization of the corrupt edges, matching the live
/// callers' own guards (`src/server.rs` treats every negative
/// hardness as unbreakable, `horizon_adapter::mining_progress`
/// treats hardness 0 as instant): any negative or NaN hardness
/// never progresses, infinite hardness likewise never progresses
/// (even at infinite speed, where the raw formula's inf/inf
/// would leak NaN into accumulated progress), hardness 0
/// (either sign) is instant for a positive speed, and a
/// NaN/non-positive speed never progresses
/// instead of poisoning the server's accumulated break progress
/// with NaN. Progress is always finite: hardness 0 returns
/// exactly 1 (one tick, as every Bedrock caller already
/// harmonized it), not the raw formula's infinity, and an
/// infinite speed or an overflowing quotient against a tiny
/// positive hardness caps at `f32::MAX` instead of leaking
/// infinity — either infinity inverted to a break time is
/// 0 ticks (`ceil(1 / inf)`), the one answer no consumer
/// may report for a block that still takes its first tick.
/// The NaN and negative-hardness refusals share the one
/// `!(hardness >= 0.0)` test below (false exactly for NaN
/// and negative hardness, `-0.0` included on the instant
/// side), so the ordinary mine pays one hardness compare
/// fewer; every edge answers as the two tests did.
/// Defined vanilla inputs are unchanged: the formula
/// below is Java's `speed / hardness / (harvest ? 30 : 100)`,
/// in that order and rounding. Only when that first quotient
/// overflows to infinity is the divisor applied first: a
/// huge-but-finite speed against a moderate hardness (2e38
/// against 0.5) has a finite true progress (~1.3e37) that
/// the intermediate overflow misreported as the `f32::MAX`
/// cap, while a quotient that truly overflows still caps
/// there (and an infinite speed still does). The mirror
/// intermediate loss is recovered too: a quotient that
/// underflows to subnormal has already shed bits, so the
/// divisor division double-rounds it — at exactly half the
/// divisor in subnormal ulps (50 for 100, 15 for 30) the
/// tie-to-even rounds progress to 0 even when the true
/// progress exceeds half the smallest subnormal and must
/// round to it, the same intermediate-range loss
/// [`destroy_speed`] recovers in f64. The same loss hides
/// one step later: a quotient that is still normal but
/// below `divisor * f32::MIN_POSITIVE` lands subnormal
/// only after the divisor division, so the quotient's
/// own rounding double-rounds the progress — pinned
/// rows in the tests below answered one subnormal ulp
/// below the true progress for both divisors while the
/// recovery above, keyed on the quotient alone, never
/// ran. Every quotient below that threshold (subnormal,
/// zero, or normal-but-subnormal-progress) therefore
/// recomputes in f64 and casts back; a quotient at or
/// above it — every defined mine — keeps Java's
/// stepwise rounding bit for bit, and the threshold is
/// selected beside the divisor as a constant, so the
/// ordinary mine pays the same one compare the old
/// subnormal test cost, no multiply.
#[inline]
pub fn destroy_progress(hardness: f32, harvest: bool, destroy_speed: f32) -> f32 {
    if !(destroy_speed > 0.0)
        || !(hardness >= 0.0)
        || hardness == f32::INFINITY
    {
        return 0.0;
    }
    if hardness == 0.0 {
        return 1.0;
    }
    // The second value is the smallest quotient whose
    // progress is still normal: below it the progress is
    // subnormal (or rounds to `MIN_POSITIVE` from below),
    // however normal the quotient itself is.
    let (divisor, normal_progress_from) = if harvest {
        (30.0, 30.0 * f32::MIN_POSITIVE)
    } else {
        (100.0, 100.0 * f32::MIN_POSITIVE)
    };
    let quotient = destroy_speed / hardness;
    if quotient.is_infinite() {
        (destroy_speed / divisor / hardness).min(f32::MAX)
    } else if quotient < normal_progress_from {
        // Intermediate underflow (see above): a subnormal
        // quotient has shed bits the divisor division cannot
        // restore, and at the tie ulp it rounds a true
        // nonzero progress to 0; a normal quotient below
        // the threshold double-rounds its subnormal
        // progress the same way, one ulp off. Recompute in
        // f64, whose range and precision cover both
        // divisions exactly enough to cast back correctly
        // rounded; the result is subnormal, `MIN_POSITIVE`
        // or 0, never near the cap above.
        (f64::from(destroy_speed) / f64::from(hardness)
            / f64::from(divisor)) as f32
    } else {
        // No cap needed here: the guards above leave a
        // positive finite hardness and a positive speed,
        // so a quotient reaching here is normal finite
        // (never NaN) and at most `f32::MAX`; dividing it
        // by 30 or 100 lands strictly below the cap the
        // overflow branch applies. The old
        // `.min(f32::MAX)` on this branch was a no-op
        // every ordinary mine paid for.
        quotient / divisor
    }
}

/// Vanilla's `Player.hasCorrectToolForDrops` decision itself:
/// `!state.requiresCorrectToolForDrops() || stack.isCorrectToolForDrops(state)`.
/// Both entry points below share it, so the short-circuit (a block that
/// needs no tool harvests even empty-handed) has one owner. The
/// correct-for-drops side is a closure so the short-circuit is real:
/// passing it as a plain `bool` evaluated the catalog tool-rule lookup
/// even for blocks that need no tool, where vanilla's `||` (and
/// Horizon's original entry point) never reads it.
fn has_correct_tool(
    requires_tool: bool,
    correct_for_drops: impl FnOnce() -> bool,
) -> bool {
    !requires_tool || correct_for_drops()
}

#[cfg(test)]
impl Items {
    /// `Player.hasCorrectToolForDrops`: whether mining the block with `held`
    /// drops its loot, which also decides how fast it is mined.
    /// The catalog-rules entry point (see module header for why Bedrock
    /// calls [`has_correct_tool_for_drops_bedrock`] instead): a
    /// tool-required block delegates to the held stack's
    /// `correct_for_drops` tool rule.
    fn has_correct_tool_for_drops(
        &self,
        held: Option<&ItemStack>,
        requires_tool: bool,
        block: &str,
    ) -> bool {
        has_correct_tool(requires_tool, || {
            self.correct_for_drops(held, block)
        })
    }
}

/// `Player.hasCorrectToolForDrops`, Bedrock-harmonized: the same vanilla
/// decision as `Items::has_correct_tool_for_drops`, from the plain
/// inputs Bedrock's registry carries instead of Java tool rules/tags.
/// `block_tool`/`held_tool` are the registry tool ids (0 = none, 1
/// pickaxe, 2 axe, 3 shovel, 4 hoe, 5 shears, 6 sword; an empty hand is
/// `(0, 0)`), `block_level` the block's harvest level and `held_level`
/// the held tier's (wooden 1, golden 2, stone 3, iron 4, diamond 5,
/// netherite 6).
///
/// A block requires a correct tool exactly when it names a tool *and* a
/// positive level — the registry's level-0 rows (wood under an axe, dirt
/// under a shovel, leaves under a hoe, wool under shears) are
/// mineable-faster only and harvest bare-handed, matching vanilla's
/// `requiresCorrectToolForDrops` being false for them. The held stack
/// is correct for drops when it is that tool at or above the block's
/// level (Java's `#needs_*_tool` tag tiers, as the registry encodes
/// them) — with vanilla's one two-tool harvest: the registry's only
/// sword-required row is cobweb (`web`, sword level 1), and shears
/// are also correct for drops there (their tool rule / the loot
/// tables' `HAS_SHEARS` match), so a held shears harvests it too
/// instead of mining at the no-harvest divisor and dropping no
/// string. The exception is scoped to that row's level (1): a
/// sword-required row above it is not cobweb, and shears must not
/// harvest it (or mine it at the harvest divisor) just for naming
/// the sword tool. Symmetrically, shears held at any level but
/// their one defined encoding (0) are a corrupt held pair, not a
/// tiered shears: the tierless exceptions never compare levels,
/// so a positive level slipped through them exactly as a
/// negative one once did, harvesting a shears-required row and
/// cobweb for a pair no registry row can produce
/// (`bedrock_held_tool` always encodes shears as `(5, 0)`).
/// A corrupt block row — a negative tool id or
/// level, a level above the top tier (6), an unknown tool id, or
/// a positive level naming no tool — is not a defined
/// no-tool/faster-only row and harvests for no
/// held pair, matching the unknown-tool refusal below instead of
/// normalizing to `(0, 0)` and granting bare-handed drops (and
/// the harvest divisor) to exactly the rows whose requirement
/// cannot be read. Shears themselves are the one tierless tool in
/// either edition — the held pair always encodes them at level 0 —
/// so a shears-required row's level can only mean "requires
/// shears", never a tier threshold: held shears harvest such a row
/// at any defined positive level (1..=6; above that the row is
/// corrupt, as for every other tool), where the plain tier comparison
/// (`0 >= level`) made the row unharvestable even by its own
/// correct tool (a dead row, mined at the no-harvest divisor and
/// dropping nothing). No live registry row is shears-required
/// today (wool is shears level 0, harvests bare-handed), so this
/// only un-deadens the encoding. Corrupt held ids/levels
/// normalize to none/0, as the factor constructors above clamp
/// corrupt amplifiers, so a negative held pair matches no
/// tool-required row. Likewise a held tool id outside the
/// registry's 0..=6 range normalizes to none (an unknown id
/// matching an equally unknown block tool id must not grant
/// harvest; the block side keeps demanding its tool, so no
/// valid held tool matches it either), and a held level above
/// the top tier (netherite 6) clamps to 6, so a corrupt level
/// cannot harvest a block row above every real tier. That
/// normalization sits inside the short-circuit closure below,
/// so a row requiring no tool never reads the held pair at
/// all — vanilla's `||` never reads the stack there either,
/// and the no-tool/faster-only rows are most of mining.
///
/// Live: `src/server.rs` `tool_compatible` (the harvest gate behind
/// break progress, drops and ore XP) feeds it the registry pair and the
/// held pair; the inline duplicate check there is deleted.
#[inline]
pub fn has_correct_tool_for_drops_bedrock(
    block_tool: i32,
    block_level: i32,
    held_tool: i32,
    held_level: i32,
) -> bool {
    // A defined row is a known tool id (0 = none) at a level
    // in 0..=6 (the tier range), with a level only beside a
    // named tool; anything else is corrupt and unharvestable
    // (see above), never a bare-handed row. The upper bound
    // matters for shears: their tierless exception below would
    // otherwise harvest a corrupt level-7+ row that every
    // tiered tool is already refused on.
    if !(0..=6).contains(&block_tool)
        || !(0..=6).contains(&block_level)
        || (block_tool == 0 && block_level != 0)
    {
        return false;
    }
    let requires_tool = block_tool != 0 && block_level != 0;
    // The held normalization lives inside the closure, so
    // the short-circuit above it is real for the held pair
    // too: a row requiring no tool (the common mine) never
    // pays the range checks and clamp for a pair whose
    // answer cannot matter, exactly as vanilla's `||`
    // never reads the stack there.
    has_correct_tool(requires_tool, || {
        // A negative held level is a corrupt pair, not a
        // tier: normalize it to no tool before the clamp
        // below erases the sign, or tierless shears (whose
        // exceptions never compare levels) would harvest a
        // shears-required row and cobweb at level -1, where
        // every tiered tool at a negative level is already
        // refused. A positive shears level is the same
        // corrupt pair from the other side — shears have no
        // tier, so level 0 is their only defined encoding —
        // and slipped through the same exceptions. Defined
        // held pairs (shears at level 0 included) are
        // unchanged.
        let held_tool = if (0..=6).contains(&held_tool)
            && held_level >= 0
            && (held_tool != 5 || held_level == 0)
        {
            held_tool
        } else {
            0
        };
        let held_level = held_level.clamp(0, 6);
        // Shears are tierless (held level always 0): a
        // shears-required row is harvested by shears at any
        // defined positive level, not refused by `0 >= level`.
        (held_tool == block_tool
            && (held_level >= block_level || block_tool == 5))
            // Cobweb (sword level 1): shears-correct in vanilla
            // (see above); shears carry level 0, so the tier
            // comparison alone would wrongly refuse them. Scoped
            // to level 1 so a higher sword-required row does not
            // inherit cobweb's exception.
            || (block_tool == 6 && block_level == 1 && held_tool == 5)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_world::loot::PackOverlay;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A scratch directory for the catalog test below, removed
    /// on drop (including a panicking assert). The name is
    /// unique per call and created with `create_dir`, never
    /// `create_dir_all`: the old pid-only path was predictable
    /// and reused whatever already sat there, so a leftover
    /// directory -- or a symlink planted at that path -- was
    /// written into and then removed recursively, and a
    /// failed assert left it behind for the next run to reuse.
    /// The label is truncated before it reaches the file
    /// name: an over-long label otherwise pushed the name
    /// past the filesystem's 255-byte component limit and
    /// `create_dir` panicked with ENAMETOOLONG instead of
    /// making the scratch directory (uniqueness never came
    /// from the label -- pid, sequence and nanos carry it --
    /// so truncating it cannot collide two guards).
    struct TempCatalogDir {
        path: PathBuf,
    }

    impl TempCatalogDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let label: String = label
                .chars()
                .take(48)
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect();
            for _ in 0..100 {
                let seq = NEXT.fetch_add(1, Ordering::Relaxed);
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let path = std::env::temp_dir().join(format!(
                    "horizon-mining-{label}-{}-{seq}-{nanos}",
                    std::process::id()
                ));
                match std::fs::create_dir(&path) {
                    Ok(()) => return Self { path },
                    Err(e)
                        if e.kind()
                            == std::io::ErrorKind::AlreadyExists =>
                    {
                        continue;
                    }
                    Err(e) => panic!(
                        "create temp catalog dir {}: {e}",
                        path.display()
                    ),
                }
            }
            panic!(
                "create temp catalog dir: \
                 100 candidate names already existed"
            );
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempCatalogDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// The break time in ticks that vanilla's break-time tables list:
    /// `ceil(1 / progress)`.
    fn ticks(progress: f32) -> u32 {
        (1.0 / progress).ceil() as u32
    }

    const STONE: f32 = 1.5;

    /// Stone (hardness 1.5, needs a pickaxe) by tool: the fist and every
    /// pickaxe tier's `ToolMaterial` speed, against vanilla's break times.
    #[test]
    fn stone_breaks_in_vanilla_ticks_per_pickaxe_tier() {
        let ground = DestroySpeedModifiers::default();
        let fist = destroy_progress(STONE, false, destroy_speed(1.0, &ground));
        // Java's `speed / destroySpeed / modifier`, in float.
        assert_eq!(fist.to_bits(), (1.0f32 / 1.5 / 100.0).to_bits());
        assert_eq!(ticks(fist), 150);
        for (speed, expected) in [
            (2.0, 23),
            (4.0, 12),
            (6.0, 8),
            (8.0, 6),
            (9.0, 5),
            (12.0, 4),
        ] {
            let progress = destroy_progress(STONE, true, destroy_speed(speed, &ground));
            assert_eq!(ticks(progress), expected, "tool speed {speed}");
        }
    }

    /// The wrong tool keeps its speed but mines at a hundredth, not a thirtieth.
    #[test]
    fn harvest_divides_by_30_otherwise_100() {
        let ground = DestroySpeedModifiers::default();
        let wooden_pick = destroy_speed(2.0, &ground);
        assert_eq!(ticks(destroy_progress(STONE, true, wooden_pick)), 23);
        assert_eq!(ticks(destroy_progress(STONE, false, wooden_pick)), 75);
        // Dirt (0.5) needs no tool: a fist harvests it in 15 ticks.
        assert_eq!(ticks(destroy_progress(0.5, true, 1.0)), 15);
    }

    #[test]
    fn unbreakable_and_instant_blocks() {
        // Bedrock, even with efficiency V and haste II.
        let fast = DestroySpeedModifiers {
            mining_efficiency: 26.0,
            haste: 1.4,
            ..Default::default()
        };
        assert_eq!(destroy_progress(-1.0, true, destroy_speed(8.0, &fast)), 0.0);
        // Hardness 0 (torches, short grass) breaks on the first tick, even off the ground.
        let falling = DestroySpeedModifiers {
            on_ground: false,
            ..Default::default()
        };
        assert!(destroy_progress(0.0, true, destroy_speed(1.0, &falling)) >= 1.0);
        // Bedrock corrupt edges: every negative hardness is the
        // unbreakable sentinel (not just Java's -1), -0.0 is still
        // instant, and NaN hardness/speed or a non-positive speed
        // yields no progress rather than NaN/negative progress.
        assert_eq!(destroy_progress(-2.0, true, 8.0), 0.0);
        assert_eq!(destroy_progress(f32::NAN, true, 8.0), 0.0);
        // Hardness 0 is exactly one tick of progress, never the
        // raw formula's infinity (which inverts to 0 ticks):
        // either sign of zero, any positive speed however
        // fatigued, harvest or not.
        assert_eq!(destroy_progress(-0.0, true, 1.0), 1.0);
        assert_eq!(destroy_progress(0.0, false, 0.0081), 1.0);
        assert_eq!(ticks(destroy_progress(0.0, true, 1.0)), 1);
        assert_eq!(destroy_progress(STONE, true, f32::NAN), 0.0);
        assert_eq!(destroy_progress(STONE, true, 0.0), 0.0);
        assert_eq!(destroy_progress(STONE, true, -8.0), 0.0);
        assert_eq!(destroy_progress(0.0, true, 0.0), 0.0);
        // Infinite speed, and a quotient overflowing against a
        // tiny positive hardness, cap finite instead of leaking
        // infinity into accumulated progress / tick inversion.
        assert_eq!(
            destroy_progress(STONE, true, f32::INFINITY),
            f32::MAX
        );
        assert_eq!(ticks(destroy_progress(STONE, true, f32::INFINITY)), 1);
        assert_eq!(
            destroy_progress(f32::from_bits(1), true, 8.0),
            f32::MAX
        );
        // But an intermediate overflow is not a true one: a
        // huge-but-finite speed against a moderate hardness
        // has finite progress, which `speed / hardness`
        // overflowing first misreported as the MAX cap. The
        // divisor-first fallback recovers it exactly, for
        // both divisors, while the truly overflowing cases
        // above still cap.
        assert_eq!(
            destroy_progress(0.5, true, 2.0e38).to_bits(),
            (2.0e38f32 / 30.0 / 0.5).to_bits()
        );
        assert_eq!(
            destroy_progress(0.5, false, 2.0e38).to_bits(),
            (2.0e38f32 / 100.0 / 0.5).to_bits()
        );
        assert!(destroy_progress(0.5, true, 2.0e38) < f32::MAX);
        // Infinite hardness is unbreakable even at infinite
        // speed (raw inf/inf would be NaN progress).
        assert_eq!(destroy_progress(f32::INFINITY, true, 8.0), 0.0);
        assert_eq!(
            destroy_progress(f32::INFINITY, true, f32::INFINITY),
            0.0
        );
    }

    /// The finite-quotient branch of `destroy_progress`
    /// applies no `f32::MAX` cap (a finite quotient is at
    /// most MAX, and the 30/100 divisor lands strictly
    /// below it); the cap belongs only to the overflow
    /// branch. Pin both sides of that boundary: a quotient
    /// of exactly MAX progresses at MAX/divisor, a quotient
    /// overflowing past it recovers through the divisor
    /// first, and a truly overflowing progress still caps.
    #[test]
    fn destroy_progress_finite_quotient_never_caps() {
        // Quotient exactly f32::MAX (finite): no cap.
        assert_eq!(
            destroy_progress(1.0, true, f32::MAX).to_bits(),
            (f32::MAX / 30.0).to_bits()
        );
        assert_eq!(
            destroy_progress(1.0, false, f32::MAX).to_bits(),
            (f32::MAX / 100.0).to_bits()
        );
        assert!(destroy_progress(1.0, true, f32::MAX) < f32::MAX);
        // Quotient overflows (MAX / 0.5) but the true
        // progress is finite: divisor-first recovery,
        // still no cap.
        assert_eq!(
            destroy_progress(0.5, true, f32::MAX).to_bits(),
            (f32::MAX / 30.0 / 0.5).to_bits()
        );
        // True progress past MAX still caps, both divisors.
        assert_eq!(
            destroy_progress(f32::from_bits(1), true, f32::MAX),
            f32::MAX
        );
        assert_eq!(
            destroy_progress(f32::from_bits(1), false, 8.0),
            f32::MAX
        );
    }

    /// An intermediate underflow is not a true one,
    /// mirroring the overflow recovery above: when
    /// `speed / hardness` lands subnormal it has already
    /// shed bits, and dividing that quotient by 30 or 100
    /// double-rounds — at exactly half the divisor in
    /// subnormal ulps the tie-to-even answered 0 for a
    /// true progress above half the smallest subnormal.
    /// Both divisors' tie cases now recover the smallest
    /// subnormal, every subnormal-quotient row matches
    /// the f64 recomputation, a quotient that underflowed
    /// to 0 still progresses 0 (its true progress rounds
    /// to 0 either way), and a quotient at or above
    /// `divisor * MIN_POSITIVE` keeps Java's stepwise
    /// rounding bit for bit. The recovery also covers
    /// the step after: a normal quotient below that
    /// threshold lands subnormal only after the divisor
    /// division and double-rounds there — the pinned
    /// rows below answered one subnormal ulp below the
    /// true progress for both divisors when the recovery
    /// was keyed on the quotient being subnormal alone,
    /// and the sweep around them (hundreds of rows where
    /// stepwise and true progress differ) now matches
    /// the f64 recomputation throughout.
    #[test]
    fn destroy_progress_subnormal_quotient_recovers_true_progress() {
        // No-harvest tie: quotient exactly 50 subnormal
        // ulps, stepwise 50/100 ties to even 0, but the
        // true progress exceeds half the smallest
        // subnormal.
        let speed = f32::from_bits(3);
        assert_eq!((speed / 0.06).to_bits(), 50);
        assert_eq!((speed / 0.06 / 100.0).to_bits(), 0);
        assert_eq!(destroy_progress(0.06, false, speed).to_bits(), 1);
        // Harvest tie: quotient exactly 15 ulps.
        assert_eq!((speed / 0.195).to_bits(), 15);
        assert_eq!((speed / 0.195 / 30.0).to_bits(), 0);
        assert_eq!(destroy_progress(0.195, true, speed).to_bits(), 1);
        // Every subnormal-quotient row equals the f64
        // recomputation cast back, both divisors.
        for hardness in [0.06, 0.195, 0.5, 1.5, 3.0, 50.0] {
            for bits in 1..=4096u32 {
                let speed = f32::from_bits(bits);
                if !(speed / hardness).is_subnormal() {
                    continue;
                }
                for (harvest, divisor) in [(true, 30.0), (false, 100.0)] {
                    let expected = (f64::from(speed)
                        / f64::from(hardness)
                        / divisor) as f32;
                    assert_eq!(
                        destroy_progress(hardness, harvest, speed)
                            .to_bits(),
                        expected.to_bits(),
                        "hardness {hardness} speed bits {bits} \
                         harvest {harvest}"
                    );
                }
            }
        }
        // Normal quotient, subnormal progress: the
        // quotient itself never trips a subnormal test,
        // yet stepwise rounding lands one ulp below the
        // true progress, both divisors.
        for (
            hardness_bits,
            speed_bits,
            harvest,
            divisor,
            stepwise,
            expected,
        ) in [
            (
                1057430669u32,
                44219866u32,
                false,
                100.0f32,
                3233300u32,
                3233301u32,
            ),
            (977108802, 180425, true, 30.0, 8319798, 8319799),
        ] {
            let hardness = f32::from_bits(hardness_bits);
            let quotient = f32::from_bits(speed_bits) / hardness;
            assert!(quotient.is_normal(), "harvest {harvest}");
            assert!(quotient < divisor * f32::MIN_POSITIVE);
            assert_eq!((quotient / divisor).to_bits(), stepwise);
            assert_eq!(
                destroy_progress(
                    hardness,
                    harvest,
                    f32::from_bits(speed_bits)
                )
                .to_bits(),
                expected,
                "harvest {harvest}"
            );
            // The neighbourhood sweep: every normal
            // quotient below the threshold matches the
            // f64 recomputation, not the stepwise bits.
            for offset in -4096i64..=4096 {
                let speed =
                    f32::from_bits((speed_bits as i64 + offset) as u32);
                let quotient = speed / hardness;
                if !quotient.is_normal()
                    || quotient >= divisor * f32::MIN_POSITIVE
                {
                    continue;
                }
                let expected = (f64::from(speed)
                    / f64::from(hardness)
                    / f64::from(divisor)) as f32;
                assert_eq!(
                    destroy_progress(hardness, harvest, speed)
                        .to_bits(),
                    expected.to_bits(),
                    "harvest {harvest} speed bits {}",
                    speed.to_bits()
                );
            }
        }
        // Quotient underflowed to 0: still 0 either way.
        assert_eq!((f32::from_bits(1) / f32::MAX).to_bits(), 0);
        assert_eq!(
            destroy_progress(f32::MAX, true, f32::from_bits(1)),
            0.0
        );
        // Quotient at/above the threshold: stepwise Java
        // rounding, unchanged.
        assert_eq!(
            destroy_progress(STONE, true, 8.0).to_bits(),
            (8.0f32 / STONE / 30.0).to_bits()
        );
    }

    /// The combined `!(hardness >= 0.0)` guard refuses
    /// exactly the hardnesses the old `is_nan() || < 0.0`
    /// pair did -- NaN, negative infinity and every
    /// negative finite value -- while `-0.0` stays on the
    /// instant side and positive hardness (subnormal to
    /// `MAX`, infinite refused separately) progresses as
    /// before, at every speed edge.
    #[test]
    fn destroy_progress_combined_hardness_guard_matches_old_edges() {
        for hardness in [
            f32::NAN,
            f32::NEG_INFINITY,
            -1.0,
            -f32::MIN_POSITIVE,
            -0.0,
            0.0,
            f32::MIN_POSITIVE,
            STONE,
            f32::MAX,
            f32::INFINITY,
        ] {
            for speed in [
                f32::NAN,
                -1.0,
                -0.0,
                0.0,
                1.0,
                f32::INFINITY,
            ] {
                let expected = if !(speed > 0.0)
                    || hardness.is_nan()
                    || hardness < 0.0
                    || hardness == f32::INFINITY
                {
                    0.0
                } else if hardness == 0.0 {
                    1.0
                } else {
                    let quotient = speed / hardness;
                    if quotient.is_infinite() {
                        (speed / 30.0 / hardness).min(f32::MAX)
                    } else {
                        quotient / 30.0
                    }
                };
                assert_eq!(
                    destroy_progress(hardness, true, speed).to_bits(),
                    expected.to_bits(),
                    "hardness {hardness} speed {speed}"
                );
            }
        }
    }

    #[test]
    fn efficiency_needs_a_tool_speed_above_one() {
        // Efficiency V: `MINING_EFFICIENCY` = level² + 1 = 26.
        let efficiency = DestroySpeedModifiers {
            mining_efficiency: 26.0,
            ..Default::default()
        };
        assert_eq!(destroy_speed(1.0, &efficiency), 1.0);
        assert_eq!(destroy_speed(8.0, &efficiency), 34.0);
        // The gate is tool speed, not harvest: a wooden pickaxe
        // (speed 2) with Efficiency V on iron ore gains the bonus
        // even though it cannot harvest it (divisor 100), while an
        // Efficiency pickaxe on dirt (speed 1, harvests) gains
        // nothing. The server break path once gated/folded on
        // harvest and got both directions wrong.
        assert_eq!(destroy_speed(2.0, &efficiency), 28.0);
        assert_eq!(
            ticks(destroy_progress(3.0, false, destroy_speed(2.0, &efficiency))),
            11
        );
        assert_eq!(
            ticks(destroy_progress(0.5, true, destroy_speed(1.0, &efficiency))),
            15
        );
        // A diamond pickaxe with efficiency V breaks stone in 2 ticks.
        assert_eq!(
            ticks(destroy_progress(
                STONE,
                true,
                destroy_speed(8.0, &efficiency)
            )),
            2
        );
    }

    #[test]
    fn effects_attributes_water_and_air_multiply_in_order() {
        let diamond = 8.0;
        let haste_ii = DestroySpeedModifiers {
            haste: 1.4,
            ..Default::default()
        };
        assert_eq!(destroy_speed(diamond, &haste_ii), 8.0 * 1.4);
        let half = DestroySpeedModifiers {
            block_break_speed: 0.5,
            ..Default::default()
        };
        assert_eq!(destroy_speed(diamond, &half), 4.0);
        // Under water without aqua affinity (0.2), off the ground (÷ 5): 25 times slower.
        let swimming = DestroySpeedModifiers {
            submerged_mining_speed: Some(0.2),
            on_ground: false,
            ..Default::default()
        };
        assert_eq!(destroy_speed(diamond, &swimming), 8.0 * 0.2 / 5.0);
        assert_eq!(
            ticks(destroy_progress(
                STONE,
                true,
                destroy_speed(diamond, &swimming)
            )),
            141
        );
        // Off the ground alone: five times slower.
        let falling = DestroySpeedModifiers {
            on_ground: false,
            ..Default::default()
        };
        assert_eq!(destroy_speed(diamond, &falling), 1.6);
    }

    /// Haste then mining fatigue, each rounded to float as vanilla's
    /// `speed *= ...` lines do, not their product: a diamond shovel with
    /// efficiency IV (8 + 17 = 25), Haste I and Mining Fatigue I digs gravel
    /// (0.6) in 2 ticks, where `25 * (1.2 * 0.3)` = 9 would take 3.
    #[test]
    fn haste_then_mining_fatigue_round_one_after_the_other() {
        let player = DestroySpeedModifiers {
            mining_efficiency: 17.0,
            haste: 1.2,
            mining_fatigue: 0.3,
            ..Default::default()
        };
        let speed = destroy_speed(8.0, &player);
        // Java: `(25F * 1.2F) * 0.3F`.
        assert_eq!(speed.to_bits(), 0x4110_0001, "{speed}");
        assert_eq!(ticks(destroy_progress(0.6, true, speed)), 2);
    }

    /// The one builder both Bedrock callers construct through: field
    /// formulas pinned, including the corrupt-level extremes the two
    /// deleted inline restatements guarded.
    #[test]
    fn from_effects_builds_every_field() {
        assert_eq!(mining_efficiency_bonus(0), 0.0);
        assert_eq!(mining_efficiency_bonus(1), 2.0);
        assert_eq!(mining_efficiency_bonus(5), 26.0);
        // The attribute range caps the bonus at 1024: level 31
        // (962) is the last under it, level 32 (1025) caps.
        assert_eq!(mining_efficiency_bonus(31), 962.0);
        assert_eq!(mining_efficiency_bonus(32), 1024.0);
        assert_eq!(mining_efficiency_bonus(u32::MAX), 1024.0);
        let plain = DestroySpeedModifiers::from_effects(0, None, None, None, true);
        assert_eq!(plain, DestroySpeedModifiers::default());
        let loaded = DestroySpeedModifiers::from_effects(
            5,
            Some(1),
            Some(2),
            Some(0.2),
            false,
        );
        assert_eq!(
            loaded,
            DestroySpeedModifiers {
                mining_efficiency: 26.0,
                haste: haste_factor(1),
                mining_fatigue: mining_fatigue_factor(2),
                block_break_speed: 1.0,
                submerged_mining_speed: Some(0.2),
                on_ground: false,
            }
        );
        // Aqua Affinity's Some(1.0) and dry None mine identically.
        let aqua = DestroySpeedModifiers::from_effects(0, None, None, Some(1.0), true);
        assert_eq!(destroy_speed(8.0, &aqua), destroy_speed(8.0, &plain));
    }

    /// The defined Efficiency levels (0 and I..=V) are a
    /// table in `mining_efficiency_bonus`, corrupt levels
    /// 6..=31 square in u32 and 32.. cap before squaring:
    /// every level must stay bit-identical to the old
    /// u64 square capped at 1024, through the builder the
    /// live path constructs with, not just the helper.
    #[test]
    fn efficiency_bonus_table_matches_squared_and_capped_form() {
        for level in (0..=64).chain([255, 65_535, u32::MAX]) {
            let expected = if level == 0 {
                0.0
            } else {
                ((u64::from(level) * u64::from(level) + 1) as f32)
                    .min(1024.0)
            };
            assert_eq!(
                mining_efficiency_bonus(level).to_bits(),
                expected.to_bits(),
                "level {level}"
            );
            assert_eq!(
                DestroySpeedModifiers::from_effects(
                    level, None, None, None, true,
                )
                .mining_efficiency
                .to_bits(),
                expected.to_bits(),
                "builder level {level}"
            );
        }
        // The table rows themselves, and the cap boundary:
        // level 31 (962) is the last computed value under
        // the cap, level 32 (1025) the first capped one.
        for (level, expected) in [
            (0, 0.0),
            (1, 2.0),
            (2, 5.0),
            (3, 10.0),
            (4, 17.0),
            (5, 26.0),
            (6, 37.0),
            (31, 962.0),
            (32, 1024.0),
        ] {
            assert_eq!(mining_efficiency_bonus(level), expected);
        }
    }

    #[test]
    fn haste_factor_is_one_plus_a_fifth_per_level() {
        // Haste I/II/III, as `1.0F + (amplifier + 1) * 0.2F` in float.
        assert_eq!(haste_factor(0).to_bits(), 1.2f32.to_bits());
        assert_eq!(haste_factor(1).to_bits(), 1.4f32.to_bits());
        assert_eq!(haste_factor(2).to_bits(), (1.0f32 + 3.0 * 0.2).to_bits());
        // Corrupt amplifiers clamp to the 0..=255 amplifier range
        // instead of inverting, wrapping, or scaling without bound:
        // the adapter builder now caps at the player builder's 52.2.
        assert_eq!(haste_factor(-3), haste_factor(0));
        assert_eq!(haste_factor(255).to_bits(), (1.0f32 + 256.0 * 0.2).to_bits());
        assert_eq!(haste_factor(256), haste_factor(255));
        assert_eq!(haste_factor(i32::MAX), haste_factor(255));
        // The defined amplifiers are a table (0 and 1) and
        // every other amplifier computes the clamped formula:
        // sweep across both, the clamp boundary and the
        // corrupt negatives, bit for bit, through the builder
        // the live path constructs with too.
        for amplifier in (-2..=300).chain([i32::MIN, i32::MAX]) {
            let expected =
                1.0f32 + (amplifier.clamp(0, 255) + 1) as f32 * 0.2;
            assert_eq!(
                haste_factor(amplifier).to_bits(),
                expected.to_bits(),
                "amplifier {amplifier}"
            );
            assert_eq!(
                DestroySpeedModifiers::from_effects(
                    0,
                    Some(amplifier),
                    None,
                    None,
                    true,
                )
                .haste
                .to_bits(),
                expected.to_bits(),
                "builder amplifier {amplifier}"
            );
        }
    }

    /// Corrupt speed inputs floor to 0, never NaN/negative, so direct
    /// consumers of `destroy_speed` (the player's speed multiplier)
    /// cannot be poisoned; defined speeds are bit-identical.
    #[test]
    fn destroy_speed_corrupt_inputs_floor_to_zero() {
        let ground = DestroySpeedModifiers::default();
        assert_eq!(destroy_speed(f32::NAN, &ground), 0.0);
        assert_eq!(destroy_speed(-8.0, &ground), 0.0);
        assert_eq!(destroy_speed(0.0, &ground), 0.0);
        for corrupt in [
            DestroySpeedModifiers { mining_efficiency: f32::NAN, ..ground },
            DestroySpeedModifiers { haste: f32::NAN, ..ground },
            DestroySpeedModifiers { haste: -1.2, ..ground },
            DestroySpeedModifiers { mining_fatigue: f32::NAN, ..ground },
            DestroySpeedModifiers { block_break_speed: -1.0, ..ground },
            DestroySpeedModifiers { block_break_speed: f32::NAN, ..ground },
            DestroySpeedModifiers {
                submerged_mining_speed: Some(f32::NAN),
                ..ground
            },
            DestroySpeedModifiers {
                submerged_mining_speed: Some(f32::NEG_INFINITY),
                ..ground
            },
        ] {
            assert_eq!(destroy_speed(8.0, &corrupt), 0.0, "{corrupt:?}");
            assert_eq!(
                destroy_progress(STONE, true, destroy_speed(8.0, &corrupt)),
                0.0
            );
        }
        // Defined and infinite speeds pass through unchanged.
        assert_eq!(destroy_speed(8.0, &ground), 8.0);
        assert_eq!(destroy_speed(f32::INFINITY, &ground), f32::INFINITY);
        // Paired negative factors must not multiply back into a
        // positive speed, and a negative Efficiency bonus must
        // not subtract from the tool speed: each modifier floors
        // at 0 before use, not just the result.
        for corrupt in [
            DestroySpeedModifiers {
                haste: -1.2,
                mining_fatigue: -0.3,
                ..ground
            },
            DestroySpeedModifiers {
                haste: -1.2,
                submerged_mining_speed: Some(-0.2),
                ..ground
            },
            DestroySpeedModifiers {
                block_break_speed: -1.0,
                mining_fatigue: -0.3,
                ..ground
            },
        ] {
            assert_eq!(destroy_speed(8.0, &corrupt), 0.0, "{corrupt:?}");
        }
        let negative_bonus = DestroySpeedModifiers {
            mining_efficiency: -4.0,
            ..ground
        };
        assert_eq!(destroy_speed(8.0, &negative_bonus), 8.0);
        // The builder floors a corrupt submerged factor the
        // same way, so the struct it hands out is already sane.
        assert_eq!(
            DestroySpeedModifiers::from_effects(0, None, None, Some(-0.2), true)
                .submerged_mining_speed,
            Some(0.0)
        );
        assert_eq!(
            DestroySpeedModifiers::from_effects(0, None, None, Some(f32::NAN), true)
                .submerged_mining_speed,
            Some(0.0)
        );
        // Attribute range maxima cap direct struct literals
        // too, as vanilla's attribute read would: efficiency
        // and block-break speed at 1024, submerged at 20.
        for corrupt_bonus in [5000.0, f32::INFINITY] {
            let over_cap = DestroySpeedModifiers {
                mining_efficiency: corrupt_bonus,
                ..ground
            };
            assert_eq!(destroy_speed(8.0, &over_cap), 1032.0);
        }
        // The bonus is read only above tool speed 1, so even a
        // NaN bonus cannot poison a hand-speed mine.
        let nan_bonus = DestroySpeedModifiers {
            mining_efficiency: f32::NAN,
            ..ground
        };
        assert_eq!(destroy_speed(1.0, &nan_bonus), 1.0);
        for corrupt_break in [5000.0, f32::INFINITY] {
            let over_cap = DestroySpeedModifiers {
                block_break_speed: corrupt_break,
                ..ground
            };
            assert_eq!(destroy_speed(8.0, &over_cap), 8192.0);
        }
        for corrupt_submerged in [100.0, f32::INFINITY] {
            let over_cap = DestroySpeedModifiers {
                submerged_mining_speed: Some(corrupt_submerged),
                ..ground
            };
            assert_eq!(destroy_speed(8.0, &over_cap), 160.0);
            assert_eq!(
                DestroySpeedModifiers::from_effects(
                    0,
                    None,
                    None,
                    Some(corrupt_submerged),
                    true,
                )
                .submerged_mining_speed,
                Some(20.0)
            );
        }
        // The effect factors cap at their constructors' maxima
        // too: haste at amplifier 255's factor (an infinite or
        // huge literal must not break instantly), mining
        // fatigue at 1 (a larger literal must not make fatigue
        // speed mining up).
        for corrupt_haste in [f32::INFINITY, 1.0e30] {
            let over_cap = DestroySpeedModifiers {
                haste: corrupt_haste,
                ..ground
            };
            assert_eq!(destroy_speed(8.0, &over_cap), 8.0 * haste_factor(255));
        }
        for corrupt_fatigue in [f32::INFINITY, 100.0] {
            let over_cap = DestroySpeedModifiers {
                mining_fatigue: corrupt_fatigue,
                ..ground
            };
            assert_eq!(destroy_speed(8.0, &over_cap), 8.0);
        }
        // Defined effect factors are untouched by the caps.
        let defined = DestroySpeedModifiers {
            haste: haste_factor(255),
            mining_fatigue: mining_fatigue_factor(0),
            ..ground
        };
        assert_eq!(
            destroy_speed(8.0, &defined),
            8.0 * haste_factor(255) * mining_fatigue_factor(0)
        );
    }

    /// An intermediate overflow/underflow is not a true one:
    /// a huge-but-finite tool speed overflowed at the haste
    /// step to an infinity fatigue could no longer pull
    /// back, and a tiny speed underflowed to 0 at the
    /// fatigue step before block-break/submerged factors
    /// could restore it. Both recover the true finite
    /// product; a product that truly overflows or
    /// underflows f32 still answers infinity or 0.
    #[test]
    fn destroy_speed_intermediate_range_loss_recovers_true_product() {
        let ground = DestroySpeedModifiers::default();
        let overflow = DestroySpeedModifiers {
            haste: haste_factor(255),
            mining_fatigue: mining_fatigue_factor(3),
            ..ground
        };
        let recovered = destroy_speed(1.0e37, &overflow);
        assert!(recovered.is_finite(), "{recovered}");
        assert_eq!(
            recovered.to_bits(),
            ((1.0e37f64
                * f64::from(haste_factor(255))
                * f64::from(mining_fatigue_factor(3)))
                as f32)
                .to_bits()
        );
        let underflow = DestroySpeedModifiers {
            mining_fatigue: mining_fatigue_factor(3),
            block_break_speed: 1024.0,
            submerged_mining_speed: Some(20.0),
            ..ground
        };
        let restored = destroy_speed(f32::from_bits(1), &underflow);
        assert_ne!(restored, 0.0);
        assert_eq!(
            restored.to_bits(),
            ((f64::from(f32::from_bits(1))
                * f64::from(mining_fatigue_factor(3))
                * 1024.0
                * 20.0) as f32)
                .to_bits()
        );
        // True range loss is unchanged: no later factor
        // pulls this product back into f32, and none
        // restores this one above half the smallest
        // subnormal.
        let true_overflow = DestroySpeedModifiers {
            block_break_speed: 1024.0,
            submerged_mining_speed: Some(20.0),
            ..overflow
        };
        assert_eq!(
            destroy_speed(1.0e37, &true_overflow),
            f32::INFINITY
        );
        let true_underflow = DestroySpeedModifiers {
            mining_fatigue: mining_fatigue_factor(3),
            ..ground
        };
        assert_eq!(destroy_speed(f32::from_bits(1), &true_underflow), 0.0);
    }

    /// The range-loss predicate in `destroy_speed` tests
    /// the non-normal result first so ordinary steps
    /// short-circuit; the reordering must not change
    /// which steps count. An ordinary non-plain chain
    /// keeps vanilla's stepwise float rounding bit for
    /// bit, and a non-normal step the other conditions
    /// exclude -- an infinite or NaN speed before the
    /// step, a zero speed, a zero factor -- still does
    /// not count as range loss, while a subnormal speed
    /// carried into a step still does (the f64 recovery
    /// restores what later factors amplify back).
    #[test]
    fn range_loss_predicate_reorder_keeps_every_step() {
        let ground = DestroySpeedModifiers::default();
        // Ordinary non-plain chain, every step normal:
        // haste, fatigue, block-break, submerged, then
        // the off-ground division, each rounded to float.
        let chain = DestroySpeedModifiers {
            haste: 1.4,
            mining_fatigue: 0.3,
            block_break_speed: 0.5,
            submerged_mining_speed: Some(0.2),
            on_ground: false,
            ..ground
        };
        assert_eq!(
            destroy_speed(8.0, &chain).to_bits(),
            (8.0f32 * 1.4 * 0.3 * 0.5 * 0.2 / 5.0).to_bits()
        );
        // Non-normal steps the predicate excludes:
        // infinite speed stays infinite through haste,
        // and a following zero fatigue factor floors the
        // NaN it makes to 0, exactly as before.
        let hasted = DestroySpeedModifiers {
            haste: 1.4,
            ..ground
        };
        assert_eq!(destroy_speed(f32::INFINITY, &hasted), f32::INFINITY);
        let zero_fatigue = DestroySpeedModifiers {
            mining_fatigue: 0.0,
            block_break_speed: 1024.0,
            ..hasted
        };
        assert_eq!(destroy_speed(f32::INFINITY, &zero_fatigue), 0.0);
        // A zero factor zeroes a finite speed and no
        // later factor restores it (a speed that first
        // overflows at the haste step floors through the
        // NaN instead); a zero or NaN tool speed likewise
        // stays floored through the chain.
        assert_eq!(destroy_speed(8.0, &zero_fatigue), 0.0);
        assert_eq!(destroy_speed(1.0e37, &zero_fatigue), 0.0);
        assert_eq!(destroy_speed(0.0, &chain), 0.0);
        assert_eq!(destroy_speed(f32::NAN, &hasted), 0.0);
        // A negative speed overflowing at the haste step
        // is range loss, recovers negative in f64, and
        // still floors to 0.
        let overflow = DestroySpeedModifiers {
            haste: haste_factor(255),
            mining_fatigue: mining_fatigue_factor(3),
            ..ground
        };
        assert_eq!(destroy_speed(-1.0e37, &overflow), 0.0);
        // A subnormal speed carried into the first step
        // still counts: the recovery restores the bits
        // the block-break and submerged factors amplify
        // back into the normal range.
        let restore = DestroySpeedModifiers {
            mining_fatigue: mining_fatigue_factor(0),
            block_break_speed: 1024.0,
            submerged_mining_speed: Some(20.0),
            ..ground
        };
        assert_eq!(
            destroy_speed(f32::from_bits(1), &restore).to_bits(),
            ((f64::from(f32::from_bits(1))
                * f64::from(mining_fatigue_factor(0))
                * 1024.0
                * 20.0) as f32)
                .to_bits()
        );
    }

    /// The unrolled multiply steps in `destroy_speed`
    /// (haste, fatigue, block-break, then submerged only
    /// when present) keep vanilla's order and presence
    /// exactly as the flattened iterator they replaced:
    /// each factor alone, all four together with the
    /// off-ground division, a zero factor mid-chain that
    /// no later factor restores, and a dry `None`
    /// submerged skipping its step where `Some(0.0)`
    /// zeroes the speed. Every expected value is the
    /// stepwise float expression, bit for bit.
    #[test]
    fn unrolled_factor_steps_keep_vanilla_order_and_presence() {
        let ground = DestroySpeedModifiers::default();
        for (player, expected) in [
            (
                DestroySpeedModifiers { haste: 1.4, ..ground },
                8.0f32 * 1.4,
            ),
            (
                DestroySpeedModifiers {
                    mining_fatigue: 0.3,
                    ..ground
                },
                8.0f32 * 0.3,
            ),
            (
                DestroySpeedModifiers {
                    block_break_speed: 0.5,
                    ..ground
                },
                8.0f32 * 0.5,
            ),
            (
                DestroySpeedModifiers {
                    submerged_mining_speed: Some(0.2),
                    ..ground
                },
                8.0f32 * 0.2,
            ),
            // All four steps, then the off-ground division,
            // on an Efficiency IV tool speed (8 + 17 = 25):
            // the order is observable in the last bits.
            (
                DestroySpeedModifiers {
                    mining_efficiency: 17.0,
                    haste: 1.2,
                    mining_fatigue: 0.3,
                    block_break_speed: 0.5,
                    submerged_mining_speed: Some(0.2),
                    on_ground: false,
                },
                25.0f32 * 1.2 * 0.3 * 0.5 * 0.2 / 5.0,
            ),
            // A zero factor mid-chain zeroes the speed and
            // the later maximal factors do not restore it.
            (
                DestroySpeedModifiers {
                    haste: 1.4,
                    mining_fatigue: 0.0,
                    block_break_speed: 1024.0,
                    submerged_mining_speed: Some(20.0),
                    ..ground
                },
                0.0,
            ),
            // Dry (`None`) skips the submerged step even
            // on the full path; `Some(0.0)` runs it.
            (
                DestroySpeedModifiers { haste: 1.4, ..ground },
                8.0f32 * 1.4,
            ),
            (
                DestroySpeedModifiers {
                    haste: 1.4,
                    submerged_mining_speed: Some(0.0),
                    ..ground
                },
                0.0,
            ),
        ] {
            assert_eq!(
                destroy_speed(8.0, &player).to_bits(),
                expected.to_bits(),
                "{player:?}"
            );
        }
    }

    /// Unit factors in the non-plain chain are skipped,
    /// clamps included, bit-identically: a corrupt fatigue
    /// at or above 1 clamps to the unit factor and leaves
    /// an Efficiency speed untouched (airborne division
    /// aside), Aqua Affinity's submerged 1.0 beside a real
    /// haste changes nothing, and a subnormal speed
    /// carried past skipped unit steps still flags range
    /// loss, so the f64 recovery -- not the stepwise
    /// float chain -- produces the amplified result.
    #[test]
    fn unit_factor_steps_are_skipped_bit_identically() {
        let ground = DestroySpeedModifiers::default();
        for fatigue in [1.0, 5.0, f32::INFINITY] {
            let player = DestroySpeedModifiers {
                mining_efficiency: 17.0,
                mining_fatigue: fatigue,
                submerged_mining_speed: Some(1.0),
                on_ground: false,
                ..ground
            };
            assert_eq!(
                destroy_speed(8.0, &player).to_bits(),
                (25.0f32 / 5.0).to_bits(),
                "{player:?}"
            );
        }
        let hasted = DestroySpeedModifiers {
            haste: 1.4,
            submerged_mining_speed: Some(1.0),
            ..ground
        };
        assert_eq!(
            destroy_speed(8.0, &hasted).to_bits(),
            (8.0f32 * 1.4).to_bits()
        );
        // Subnormal speed, unit haste and corrupt-unit
        // fatigue skipped, then block-break amplifies:
        // the skipped steps still flag the recovery.
        let restore = DestroySpeedModifiers {
            mining_fatigue: 5.0,
            block_break_speed: 1024.0,
            ..ground
        };
        assert_eq!(
            destroy_speed(f32::from_bits(1), &restore).to_bits(),
            ((f64::from(f32::from_bits(1)) * 1024.0) as f32).to_bits()
        );
    }

    /// The parity fatigue scale `0.3^min(level, 4)` (Java
    /// since 26.3, Bedrock since 26.70; Java's old switch
    /// was tenfold too slow from level III up, Bedrock's
    /// old `0.21^level` kept shrinking past level IV
    /// instead of capping at 0.0081).
    #[test]
    fn mining_fatigue_factor_is_the_capped_parity_power() {
        assert_eq!(mining_fatigue_factor(0), 0.3);
        assert_eq!(mining_fatigue_factor(1), 0.09);
        assert_eq!(mining_fatigue_factor(2), 0.027);
        assert_eq!(mining_fatigue_factor(3), 0.0081);
        assert_eq!(mining_fatigue_factor(255), 0.0081);
        assert_eq!(mining_fatigue_factor(-1), mining_fatigue_factor(0));
        // Elder guardian fatigue III on a diamond pickaxe vs stone:
        // 8 * 0.027 = 0.216 speed, 209 ticks — the old switch's
        // 0.0027 took 2084.
        let fatigued = DestroySpeedModifiers {
            mining_fatigue: mining_fatigue_factor(2),
            ..Default::default()
        };
        assert_eq!(
            ticks(destroy_progress(
                STONE,
                true,
                destroy_speed(8.0, &fatigued)
            )),
            209
        );
        // Constructors feed the modifiers without changing the ordering:
        // haste II then fatigue I on a diamond pickaxe is (8 * 1.4) * 0.3.
        let both = DestroySpeedModifiers {
            haste: haste_factor(1),
            mining_fatigue: mining_fatigue_factor(0),
            ..Default::default()
        };
        assert_eq!(destroy_speed(8.0, &both), 8.0 * 1.4 * 0.3);
    }

    /// The plain-case fast path in `destroy_speed` (every
    /// factor 1, dry or Aqua Affinity's submerged 1, on
    /// the ground) is bit-identical to the full multiply
    /// chain it skips, corrupt speeds included: the 1.0
    /// factors are exact identity and the range-loss
    /// recovery would cast the same value back. Aqua
    /// Affinity's `Some(1.0)` once missed the fast path
    /// and ran the full clamp/loop/range chain (tripping
    /// the f64 recovery on a subnormal speed) for the
    /// same bits, so every row below runs both ways.
    /// Anything non-plain still takes the full path.
    #[test]
    fn plain_modifiers_fast_path_is_bit_identical() {
        for (tool_speed, bonus, expected) in [
            (8.0, 26.0, 34.0),
            (2.0, 0.0, 2.0),
            // The bonus gate is tool speed above 1, so a
            // NaN bonus cannot poison a hand-speed mine.
            (1.0, 26.0, 1.0),
            (1.0, f32::NAN, 1.0),
            (8.0, f32::NAN, 0.0),
            (8.0, 5000.0, 1032.0),
            (8.0, -4.0, 8.0),
            (f32::INFINITY, 26.0, f32::INFINITY),
            (f32::INFINITY, f32::NAN, 0.0),
            (f32::NAN, 26.0, 0.0),
            (-8.0, 26.0, 0.0),
            // A subnormal hand speed survives untouched:
            // the full path's range-loss recovery casts
            // exactly this value back.
            (f32::from_bits(1), 26.0, f32::from_bits(1)),
        ] {
            for submerged_mining_speed in [None, Some(1.0)] {
                let plain = DestroySpeedModifiers {
                    mining_efficiency: bonus,
                    submerged_mining_speed,
                    ..Default::default()
                };
                assert_eq!(
                    destroy_speed(tool_speed, &plain).to_bits(),
                    expected.to_bits(),
                    "tool {tool_speed} bonus {bonus} \
                     submerged {submerged_mining_speed:?}"
                );
            }
        }
        // Off the ground still divides by 5 (even with
        // Aqua Affinity's submerged 1; the airborne plain
        // rows are pinned in full below), and a submerged
        // factor just off 1 still multiplies through the
        // full chain.
        let falling = DestroySpeedModifiers {
            mining_efficiency: 26.0,
            on_ground: false,
            ..Default::default()
        };
        assert_eq!(destroy_speed(8.0, &falling), 34.0 / 5.0);
        let aqua_falling = DestroySpeedModifiers {
            mining_efficiency: 26.0,
            submerged_mining_speed: Some(1.0),
            on_ground: false,
            ..Default::default()
        };
        assert_eq!(destroy_speed(8.0, &aqua_falling), 34.0 / 5.0);
        let submerged = DestroySpeedModifiers {
            mining_efficiency: 26.0,
            submerged_mining_speed: Some(0.2),
            ..Default::default()
        };
        assert_eq!(destroy_speed(8.0, &submerged), 34.0 * 0.2);
    }

    /// An airborne plain mine (every factor 1, dry or
    /// Aqua Affinity's submerged 1, off the ground) takes
    /// the same fast path as the grounded one, ending in
    /// the division by 5: it previously ran the full
    /// clamp/multiply/range chain (a subnormal speed even
    /// tripped the f64 range-loss recovery) only to
    /// multiply by 1.0 before that same division. Every
    /// row is bit-identical to the full path's result,
    /// corrupt speeds included: the direct f32 division
    /// and the recovery's f64 division cast to the same
    /// correctly rounded quotient, subnormal results
    /// included (bits 1 and 2 round to 0, bits 3 to
    /// bits 1), and -0.0 still floors to +0.0. A non-plain
    /// airborne mine still takes the full chain.
    #[test]
    fn airborne_plain_modifiers_fast_path_is_bit_identical() {
        for (tool_speed, bonus, expected) in [
            (8.0, 26.0, 34.0f32 / 5.0),
            (2.0, 0.0, 2.0f32 / 5.0),
            // The bonus gate is tool speed above 1, so a
            // NaN bonus cannot poison a hand-speed mine.
            (1.0, 26.0, 1.0f32 / 5.0),
            (1.0, f32::NAN, 1.0f32 / 5.0),
            (8.0, f32::NAN, 0.0),
            (8.0, 5000.0, 1032.0f32 / 5.0),
            (8.0, -4.0, 8.0f32 / 5.0),
            (f32::INFINITY, 26.0, f32::INFINITY),
            (f32::INFINITY, f32::NAN, 0.0),
            (f32::NAN, 26.0, 0.0),
            (-8.0, 26.0, 0.0),
            (-0.0, 26.0, 0.0),
            // Subnormal hand speeds divide exactly as the
            // f64 recovery cast them: no identity multiply
            // or recovery may resurrect or drop a bit.
            (f32::from_bits(1), 26.0, 0.0),
            (f32::from_bits(2), 26.0, 0.0),
            (f32::from_bits(3), 26.0, f32::from_bits(1)),
            (
                f32::MIN_POSITIVE,
                26.0,
                f32::MIN_POSITIVE / 5.0,
            ),
        ] {
            for submerged_mining_speed in [None, Some(1.0)] {
                let airborne = DestroySpeedModifiers {
                    mining_efficiency: bonus,
                    submerged_mining_speed,
                    on_ground: false,
                    ..Default::default()
                };
                assert_eq!(
                    destroy_speed(tool_speed, &airborne).to_bits(),
                    expected.to_bits(),
                    "tool {tool_speed} bonus {bonus} \
                     submerged {submerged_mining_speed:?}"
                );
            }
        }
        // Non-plain airborne modifiers are not swallowed
        // by the fast path: haste and a submerged factor
        // off 1 still multiply through the full chain
        // before the division.
        let hasted_falling = DestroySpeedModifiers {
            haste: 1.4,
            on_ground: false,
            ..Default::default()
        };
        assert_eq!(
            destroy_speed(8.0, &hasted_falling).to_bits(),
            (8.0f32 * 1.4 / 5.0).to_bits()
        );
        let submerged_falling = DestroySpeedModifiers {
            submerged_mining_speed: Some(0.2),
            on_ground: false,
            ..Default::default()
        };
        assert_eq!(
            destroy_speed(8.0, &submerged_falling).to_bits(),
            (8.0f32 * 0.2 / 5.0).to_bits()
        );
    }

    /// At hand speed the Efficiency bonus is never read
    /// (vanilla adds it only above tool speed 1), so the
    /// lazy clamp in `destroy_speed` must leave every
    /// corrupt bonus value without effect, plain or not:
    /// a NaN bonus cannot poison a fist/wrong-tool mine,
    /// and an over-cap or negative one cannot move it.
    /// Above tool speed 1 the same values still apply
    /// exactly as before (NaN poisons to the floor, the
    /// cap and floor clamp), pinning both sides of the
    /// gate the clamp now hides behind.
    #[test]
    fn hand_speed_never_reads_the_efficiency_bonus() {
        for bonus in [f32::NAN, f32::INFINITY, 5000.0, -4.0, 26.0] {
            let plain = DestroySpeedModifiers {
                mining_efficiency: bonus,
                ..Default::default()
            };
            assert_eq!(
                destroy_speed(1.0, &plain).to_bits(),
                1.0f32.to_bits(),
                "plain bonus {bonus}"
            );
            let hasted = DestroySpeedModifiers {
                mining_efficiency: bonus,
                haste: 1.4,
                ..Default::default()
            };
            assert_eq!(
                destroy_speed(1.0, &hasted).to_bits(),
                (1.0f32 * 1.4).to_bits(),
                "hasted bonus {bonus}"
            );
            let falling = DestroySpeedModifiers {
                mining_efficiency: bonus,
                on_ground: false,
                ..Default::default()
            };
            assert_eq!(
                destroy_speed(1.0, &falling).to_bits(),
                (1.0f32 / 5.0).to_bits(),
                "falling bonus {bonus}"
            );
        }
        // Above the gate the bonus is read and clamped as
        // before, on both the plain and the full path.
        for (bonus, expected) in [
            (f32::NAN, 0.0),
            (f32::INFINITY, 1032.0),
            (5000.0, 1032.0),
            (-4.0, 8.0),
            (26.0, 34.0),
        ] {
            let plain = DestroySpeedModifiers {
                mining_efficiency: bonus,
                ..Default::default()
            };
            assert_eq!(
                destroy_speed(8.0, &plain).to_bits(),
                expected.to_bits(),
                "plain bonus {bonus}"
            );
            let hasted = DestroySpeedModifiers {
                mining_efficiency: bonus,
                haste: 1.4,
                ..Default::default()
            };
            assert_eq!(
                destroy_speed(8.0, &hasted).to_bits(),
                (expected * 1.4).to_bits(),
                "hasted bonus {bonus}"
            );
        }
    }

    /// Haste/Conduit and Mining Fatigue use the Java
    /// factors Bedrock adopted at 26.70, not Bedrock's
    /// pre-parity ones (haste `(1 + 0.2n) * 1.2^n`,
    /// fatigue `0.21^n`): an Efficiency V diamond
    /// pickaxe under Haste I mines stone in 2 ticks, not
    /// the instant break pre-parity Haste I (1.44)
    /// predicted, Haste II still instant-mines it, and
    /// an elder guardian's fatigue III takes 209 ticks,
    /// not pre-parity fatigue's 608.
    #[test]
    fn effect_factors_are_bedrock_26_70_parity_not_pre_parity() {
        let haste_i =
            DestroySpeedModifiers::from_effects(5, Some(0), None, None, true);
        assert_eq!(haste_i.haste.to_bits(), 1.2f32.to_bits());
        assert_eq!(
            ticks(destroy_progress(
                STONE,
                true,
                destroy_speed(8.0, &haste_i)
            )),
            2
        );
        let haste_ii =
            DestroySpeedModifiers::from_effects(5, Some(1), None, None, true);
        assert_eq!(haste_ii.haste.to_bits(), 1.4f32.to_bits());
        assert_eq!(
            ticks(destroy_progress(
                STONE,
                true,
                destroy_speed(8.0, &haste_ii)
            )),
            1
        );
        let fatigue_iii =
            DestroySpeedModifiers::from_effects(0, None, Some(2), None, true);
        assert_eq!(fatigue_iii.mining_fatigue, 0.027);
        assert_eq!(
            ticks(destroy_progress(
                STONE,
                true,
                destroy_speed(8.0, &fatigue_iii)
            )),
            209
        );
    }

    /// The held stack's own tool rules decide the speed and the harvest.
    #[test]
    fn fist_and_pickaxe_on_stone_through_the_item_table() {
        // Removed on drop, even if an assert below panics.
        let root = TempCatalogDir::new("catalog");
        std::fs::write(
            root.path().join("items.json"),
            r#"{"minecraft:stick":{},"minecraft:diamond_pickaxe":{"minecraft:tool":{"rules":[{"blocks":"minecraft:stone","speed":8.0,"correct_for_drops":true}],"damage_per_block":1}}}"#,
        )
        .unwrap();
        let defaults =
            horizon_world::item_defaults::read(root.path()).unwrap();
        let items =
            Items::catalog(root.path(), &PackOverlay::NONE, &defaults)
                .unwrap();
        let pick = ItemStack::new("minecraft:diamond_pickaxe", 1);
        let stick = ItemStack::new("minecraft:stick", 1);
        let ground = DestroySpeedModifiers::default();
        let progress = |held: Option<&ItemStack>, block: &str, hardness, requires_tool| {
            destroy_progress(
                hardness,
                items.has_correct_tool_for_drops(held, requires_tool, block),
                destroy_speed(items.mining_speed(held, block), &ground),
            )
        };
        assert!(!items.has_correct_tool_for_drops(None, true, "minecraft:stone"));
        assert!(!items.has_correct_tool_for_drops(Some(&stick), true, "minecraft:stone"));
        assert!(items.has_correct_tool_for_drops(Some(&pick), true, "minecraft:stone"));
        assert!(items.has_correct_tool_for_drops(None, false, "minecraft:dirt"));
        assert_eq!(ticks(progress(None, "minecraft:stone", STONE, true)), 150);
        assert_eq!(
            ticks(progress(Some(&stick), "minecraft:stone", STONE, true)),
            150
        );
        assert_eq!(
            ticks(progress(Some(&pick), "minecraft:stone", STONE, true)),
            6
        );
        // The pickaxe has no rule for dirt: hand speed, but dirt needs no tool.
        assert_eq!(
            ticks(progress(Some(&pick), "minecraft:dirt", 0.5, false)),
            15
        );
    }

    /// Scratch dirs never collide or outlive their guard: two
    /// live guards hold distinct directories, and dropping one
    /// removes only its own.
    #[test]
    fn temp_catalog_dirs_are_unique_and_removed_on_drop() {
        let first = TempCatalogDir::new("unique");
        let second = TempCatalogDir::new("unique");
        assert_ne!(first.path(), second.path());
        assert!(first.path().is_dir());
        assert!(second.path().is_dir());
        let first_path = first.path().to_owned();
        drop(first);
        assert!(!first_path.exists());
        assert!(second.path().is_dir());
        // An over-long label is truncated, not a panic: the
        // untruncated name exceeded the 255-byte file-name
        // limit and `create_dir` failed with ENAMETOOLONG.
        // A path-like label is sanitized into one component
        // under the temp dir, never a traversal out of it.
        let long = TempCatalogDir::new(&"x".repeat(300));
        assert!(long.path().is_dir());
        assert!(long.path().file_name().unwrap().len() <= 128);
        let long_path = long.path().to_owned();
        drop(long);
        assert!(!long_path.exists());
        let evil = TempCatalogDir::new("../../evil");
        assert!(evil.path().is_dir());
        assert!(evil
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("horizon-mining-------evil-"));
    }

    /// The Bedrock registry-pair harvest gate, against the registry's own
    /// rows: no-tool and level-0 blocks harvest bare-handed, tool-required
    /// blocks need that tool at or above their level.
    #[test]
    fn bedrock_harvest_gate_matches_registry_rows() {
        // (block_tool, block_level, held_tool, held_level, harvest)
        for (bt, bl, ht, hl, expected) in [
            // No tool named at all: empty hand harvests.
            (0, 0, 0, 0, true),
            // Oak log (axe, level 0): faster with an axe, harvests without.
            (2, 0, 0, 0, true),
            (2, 0, 2, 1, true),
            // Dirt (shovel, level 0) and leaves (hoe, level 0) likewise.
            (3, 0, 0, 0, true),
            (4, 0, 0, 0, true),
            // Stone (pickaxe, level 1): fist and wrong tool fail, wooden passes.
            (1, 1, 0, 0, false),
            (1, 1, 2, 6, false),
            (1, 1, 1, 1, true),
            // Iron ore (pickaxe, level 3): wooden/golden fail, stone passes.
            (1, 3, 1, 1, false),
            (1, 3, 1, 2, false),
            (1, 3, 1, 3, true),
            // Diamond ore (pickaxe, level 4): stone fails, iron passes.
            (1, 4, 1, 3, false),
            (1, 4, 1, 4, true),
            // Obsidian (pickaxe, level 5): iron fails, diamond/netherite pass.
            (1, 5, 1, 4, false),
            (1, 5, 1, 5, true),
            (1, 5, 1, 6, true),
            // Cobweb (sword, level 1): a sword or shears harvest
            // it; fist and pickaxe do not.
            (6, 1, 0, 0, false),
            (6, 1, 1, 6, false),
            (6, 1, 6, 1, true),
            (6, 1, 5, 0, true),
            // The shears exception is cobweb's (sword level 1)
            // alone: a higher sword-required row refuses shears
            // and a too-low sword, and takes a sword at its level.
            (6, 3, 5, 0, false),
            (6, 3, 6, 1, false),
            (6, 3, 6, 3, true),
            // Snow layer (shovel, level 1): fist fails, wooden shovel passes.
            (3, 1, 0, 0, false),
            (3, 1, 3, 1, true),
            // Wool (shears, level 0): faster with shears, harvests without.
            (5, 0, 0, 0, true),
            (5, 0, 5, 0, true),
            // A shears-required row (level >= 1): shears are
            // tierless (held level 0 is their only encoding), so
            // they harvest it where the tier comparison refused
            // even the correct tool; fist and sword still fail.
            (5, 1, 5, 0, true),
            (5, 1, 0, 0, false),
            (5, 1, 6, 6, false),
            (5, 3, 5, 0, true),
            (5, 6, 5, 0, true),
            // But the tierless exception stops at the defined
            // tier range: a shears row above level 6 is corrupt
            // like a pickaxe row there, not harvestable.
            (5, 7, 5, 0, false),
            (5, i32::MAX, 5, 0, false),
            // Corrupt block rows harvest for no held pair: a
            // negative tool id or level, an unknown tool id
            // (even at faster-only level 0), or a positive
            // level naming no tool must not normalize to the
            // bare-handed (0, 0) row. A corrupt held level
            // alone still just matches nothing.
            (-1, 3, -1, 6, false),
            (-1, 0, 0, 0, false),
            (1, -3, 0, 0, false),
            (1, -3, 1, 6, false),
            (0, 3, 0, 0, false),
            (0, 3, 1, 6, false),
            (0, -1, 0, 0, false),
            (7, 0, 0, 0, false),
            (1, 3, 1, -1, false),
            // Unknown tool ids never match, even each other,
            // and a corrupt held level above netherite (6)
            // cannot harvest a row above every real tier.
            (7, 1, 7, 6, false),
            (1, 3, 7, 6, false),
            // A negative held level is corrupt for shears too:
            // their tierless exceptions must not let level -1
            // shears harvest a shears-required row or cobweb,
            // while defined level-0 shears still harvest both.
            // A positive shears level is equally undefined
            // (shears encode only at level 0) and must not
            // slip through the same exceptions, at any size.
            (5, 1, 5, -1, false),
            (6, 1, 5, -1, false),
            (5, 1, 5, 1, false),
            (6, 1, 5, 6, false),
            (5, 1, 5, 999, false),
            (1, 7, 1, 999, false),
            (1, 6, 1, 999, true),
            // A row requiring no tool never reads the held
            // pair (the normalization sits inside the
            // short-circuit closure), so every corrupt held
            // pair above still harvests it bare-handed —
            // unknown id, negative or over-tier level,
            // corrupt shears, the i32 extremes — exactly as
            // the empty hand does, while the same pairs are
            // refused by the tool-required rows above.
            (0, 0, 7, 999, true),
            (2, 0, 5, 999, true),
            (3, 0, -1, -1, true),
            (5, 0, 5, -1, true),
            (0, 0, i32::MIN, i32::MAX, true),
            (1, 1, 7, 999, false),
        ] {
            assert_eq!(
                has_correct_tool_for_drops_bedrock(bt, bl, ht, hl),
                expected,
                "block ({bt}, {bl}) held ({ht}, {hl})"
            );
        }
    }
}

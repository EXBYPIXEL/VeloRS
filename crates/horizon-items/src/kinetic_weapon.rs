//! The pose timing projected once from a kinetic component at its load boundary.
//!
//! Bedrock status (wired, not phone-proven): production reaches this module
//! through `src/items.rs` — `kinetic_use_timing` selects the catalog
//! prototype timing (`ItemInfo::kinetic_timing`, decoded by
//! `UseTiming::from_json` at load) through [`UseTiming::of_stack`],
//! `item_use_animation` maps a present timing to the Horizon `Spear` use
//! animation, and the `use_item_air` kinetic arm in `src/server.rs`
//! (guarded by `kinetic_use_timing`) starts that spear held-use pose via
//! `classify_use`/`begin_use` — pose broadcast with the Bedrock
//! using-item flag — instead of falling into the equip/false default;
//! release ends it through the generic `end_use` arm, like
//! shield/spyglass. [`UseTiming::present_on_stack`] (Horizon's
//! `carries_component` presence, which a malformed timing still has)
//! feeds `kinetic_present` -> `item_use_duration`/`item_use_ticks`,
//! which would give a present component the 72000-tick kinetic hold
//! owned by Horizon `item_use_catalog::bedrock_use_duration` (no
//! second duration constant lives here) — but grep-verified
//! 2026-12-17, that chain currently dead-ends: `item_use_ticks` in
//! `src/items.rs` has only test callers and `item_use_duration`'s
//! only non-test caller is `item_use_ticks` itself, so
//! presence drives no production output today (the pose is held
//! until release and no expiry timer consumes the duration); only
//! the `of_stack` pose path above is production-live. It stays
//! `pub` because its sole caller is cross-crate (`src/items.rs`),
//! so demoting it here would break that caller, which is outside
//! this file's scope. `item_data` also carries the
//! modelled component (raw tag plus this timing projection) for
//! Java-shaped item data. Honest limits: the production caller passes a
//! bare stack, so only the prototype arm of [`UseTiming::of_stack`] is
//! exercised in production today — a Bedrock held stack carries no Java
//! component patch to feed its replacement/removal arms, which serve
//! stack-holding callers and are unit-pinned here; and the spear is
//! post-1.21.50 Java content, so no vanilla Bedrock 766 item carries
//! `minecraft:kinetic_weapon` and no vanilla item triggers the path
//! today (live for any catalog prototype that carries it); and
//! `UseTiming::phase_ticks`/`UseTiming::use_params` (the copied
//! `SpearAnimations.UseParams` progress math) have no production
//! renderer caller — Bedrock clients render the held pose themselves
//! from the using-item flag, so only a decodable timing's
//! presence (the pose gate) drives server output today; that math is therefore `#[cfg(test)]`-only
//! (unit-pinned, compile-excluded from production) until a real
//! renderer caller exists, as is `KineticComponent::timing`, whose
//! only readers were this module's tests (production reads the
//! field through `of_stack`). Compile-enforced surface: only
//! [`UseTiming`], [`UseTiming::of_stack`], and
//! [`UseTiming::present_on_stack`] are `pub` (the `src/items.rs`
//! production callers above); `UseTiming::from_json` (sole caller:
//! this crate's catalog load in `items.rs`) and `KineticComponent`
//! (sole holder: this crate's `item_data.rs` private field, read
//! via its `pub(crate)` accessor and directly by its
//! `item_data/ingredient_components.rs` submodule for raw-tag
//! equality) are `pub(crate)`, so no
//! vendored-only surface is reachable outside the crate. It must
//! not be wired to the local mace rules or claimed phone-proven.
use crate::items::ItemStack;
use serde_json::Value;
#[cfg(test)]
use std::f32::consts::PI;
#[cfg(test)]
use horizon_core::{geometry::trig::Mth, jmath::pow};
use {horizon_core::nbt::Tag, horizon_world::datafix::dynamic::as_number};

/// The fields read by `SpearAnimations.UseParams`, not combat or sound data.
/// Fields are module-private (no production reader outside this module;
/// presence drives output today) and retained as the copied projection
/// the test-only phase math reads, hence the dead-code allowance for
/// non-test builds.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseTiming {
    delay_ticks: i32,
    dismount_conditions: Option<UseDuration>,
    knockback_conditions: Option<UseDuration>,
    damage_conditions: Option<UseDuration>,
}

#[cfg_attr(not(test), allow(dead_code))] // read by the test-only phase math (see UseTiming)
#[derive(Clone, Copy, Debug, PartialEq)]
struct UseDuration {
    max_duration_ticks: i32,
}

/// The integer phase boundaries Horizon `SpearAnimations.UseParams`
/// derives from a [`UseTiming`] before any float progress is computed:
/// raising finishes at `delay_ticks`, swaying/lowering/raising-back
/// finish at `delay_ticks` plus their condition's `max_duration_ticks`
/// (an absent condition contributes 0), and each of those phases starts
/// a fixed lead before its finish (sway 20, lower 40, raise-back 5).
/// Java `int` arithmetic wraps, so every sum/difference here is
/// `wrapping_*` exactly as in Horizon; a maximal delay therefore wraps
/// the finish ticks negative instead of saturating.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UsePhaseTicks {
    finish_raising: i32,
    start_swaying: i32,
    finish_swaying: i32,
    start_lowering: i32,
    finish_lowering: i32,
    start_raising_back: i32,
    finish_raising_back: i32,
}

/// Horizon `SpearAnimations.UseParams`: the eased pose progresses at one
/// held-use time, derived from [`UsePhaseTicks`] by
/// [`UseTiming::use_params`]. Copied from Horizon
/// `horizon-client/src/spear.rs` (which owns the first/third-person
/// matrices built on these values); the timing projection lives here, so
/// the progress math lives with it and no second copy of the phase sums
/// or easings is kept. Bedrock harmonization: the server's held-use path
/// consumes only a decodable timing's presence today (the spear pose;
/// the 72000 hold chain dead-ends, see the module header); no pose
/// renderer reads these progresses today,
/// so this is test-only until one does.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct UseParams {
    raise: f32,
    raise_start: f32,
    raise_middle: f32,
    raise_end: f32,
    sway: f32,
    lower: f32,
    raise_back: f32,
    sway_intensity: f32,
    sway_slow: f32,
    sway_fast: f32,
}

// `Mth.clamp` on floats (a NaN stays one), as in Horizon `spear.rs`.
#[cfg(test)]
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}
/// `SpearAnimations.progress`.
#[cfg(test)]
fn progress(time: f32, start: f32, end: f32) -> f32 {
    clamp((time - start) / (end - start), 0.0, 1.0)
}
#[cfg(test)]
fn square(x: f32) -> f32 {
    x * x
}
#[cfg(test)]
fn cube(x: f32) -> f32 {
    x * x * x
}
#[cfg(test)]
fn p(x: f32, y: f64) -> f64 {
    pow(f64::from(x), y)
}

// `net.minecraft.util.Ease`, the curves `UseParams` uses, copied from
// Horizon `spear.rs`.
#[cfg(test)]
fn out_cubic(x: f32) -> f32 {
    1.0 - cube(1.0 - x)
}
#[cfg(test)]
fn in_out_elastic(x: f32) -> f32 {
    if x == 0.0 {
        return 0.0;
    }
    if x == 1.0 {
        return 1.0;
    }
    let sin = (f64::from(20.0 * x - 11.125) * f64::from(PI * 4.0 / 9.0)).sin();
    if x < 0.5 {
        (-(p(2.0, f64::from(20.0 * x - 10.0)) * sin) / 2.0) as f32
    } else {
        (p(2.0, f64::from(-20.0 * x + 10.0)) * sin / 2.0 + 1.0) as f32
    }
}
#[cfg(test)]
fn out_circ(x: f32) -> f32 {
    f64::from(1.0 - square(x - 1.0)).sqrt() as f32
}
#[cfg(test)]
fn in_circ(x: f32) -> f32 {
    (-f64::from(1.0 - x * x).sqrt()) as f32 + 1.0
}

/// Every field name the whole-component decode reads, at any of its
/// three levels (component, condition, inline sound); a name that is
/// known at one level is unknown at the others, exactly as a keyed
/// lookup for it there would miss.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    DelayTicks,
    ContactCooldownTicks,
    ForwardMovement,
    DamageMultiplier,
    Sound,
    HitSound,
    DismountConditions,
    KnockbackConditions,
    DamageConditions,
    MaxDurationTicks,
    MinSpeed,
    MinRelativeSpeed,
    SoundId,
    Range,
    Unknown,
}
fn field_of(name: &str) -> Field {
    // Dispatch on length first, as `field_of_units` does for NBT:
    // a flat match over the fourteen names length-checks each in
    // turn, so a late name (`damage_conditions`, `range`) pays
    // for every earlier miss on each decode; here an unknown key
    // is refused by its length alone unless it collides with a
    // known name's. A shared length picks its one candidate by
    // the byte the pair differs at (`r`ange/`s`ound,
    // `m`in_speed/`h`it_sound, damage_`c`onditions/`m`ultiplier,
    // m`i`n_relative_speed/m`a`x_duration_ticks), exactly as
    // `field_of_units` picks by unit, instead of trying both:
    // `damage_conditions` — on every spear-shaped component —
    // otherwise re-walked the shared `damage_` prefix against
    // `damage_multiplier` before matching its own name, and
    // `range`/`min_speed`/`min_relative_speed` likewise paid a
    // doomed first compare. The picked candidate is still
    // verified in full, so a key whose discriminating byte
    // selects a name it does not spell is unknown, exactly as
    // the two-candidate search read it. The discriminating
    // index is inside the matched length, so the byte read
    // cannot go out of bounds whatever the key spells.
    let (candidate, field) = match name.len() {
        5 if name.as_bytes()[0] == b'r' => ("range", Field::Range),
        5 => ("sound", Field::Sound),
        8 => ("sound_id", Field::SoundId),
        9 if name.as_bytes()[0] == b'm' => ("min_speed", Field::MinSpeed),
        9 => ("hit_sound", Field::HitSound),
        11 => ("delay_ticks", Field::DelayTicks),
        16 => ("forward_movement", Field::ForwardMovement),
        17 if name.as_bytes()[7] == b'c' => {
            ("damage_conditions", Field::DamageConditions)
        }
        17 => ("damage_multiplier", Field::DamageMultiplier),
        18 if name.as_bytes()[1] == b'i' => {
            ("min_relative_speed", Field::MinRelativeSpeed)
        }
        18 => ("max_duration_ticks", Field::MaxDurationTicks),
        19 => ("dismount_conditions", Field::DismountConditions),
        20 => ("knockback_conditions", Field::KnockbackConditions),
        22 => (
            "contact_cooldown_ticks",
            Field::ContactCooldownTicks,
        ),
        _ => return Field::Unknown,
    };
    if name == candidate {
        field
    } else {
        Field::Unknown
    }
}
/// A field name's UTF-16 units, built at compile time so
/// [`field_of_units`] verifies its picked candidate by slice
/// equality — one memcmp over the units — instead of zipping
/// the key's units against the name's bytes and converting
/// each byte again for every key classified (every entry of
/// every raw component re-decoded on the animation path).
const fn field_name_units<const N: usize>(name: &[u8; N]) -> [u16; N] {
    let mut units = [0; N];
    let mut index = 0;
    while index < N {
        units[index] = name[index] as u16;
        index += 1;
    }
    units
}

/// The NBT twin of [`field_of`], over a compound key's UTF-16 units
/// without decoding it: dispatch on length first (the names above
/// share a length only in the pairs listed), so an unknown key is
/// refused by its length alone unless it collides with a known
/// name's, and never by a lossy decode. A shared length picks its
/// one candidate by the unit the pair differs at (`r`ange/`s`ound,
/// `m`in_speed/`h`it_sound, damage_`c`onditions/`m`ultiplier,
/// m`i`n_relative_speed/m`a`x_duration_ticks) instead of trying
/// both: `damage_conditions` — on every spear-shaped component —
/// otherwise re-walked the shared `damage_` prefix against
/// `damage_multiplier` before matching its own name. The picked
/// candidate is still verified unit for unit (slice equality
/// against its compile-time units, see [`field_name_units`]),
/// so a key whose discriminating unit selects a name it does
/// not spell is unknown, exactly as the two-candidate search
/// read it.
fn field_of_units(units: &[u16]) -> Field {
    const RANGE: [u16; 5] = field_name_units(b"range");
    const SOUND: [u16; 5] = field_name_units(b"sound");
    const SOUND_ID: [u16; 8] = field_name_units(b"sound_id");
    const MIN_SPEED: [u16; 9] = field_name_units(b"min_speed");
    const HIT_SOUND: [u16; 9] = field_name_units(b"hit_sound");
    const DELAY_TICKS: [u16; 11] = field_name_units(b"delay_ticks");
    const FORWARD_MOVEMENT: [u16; 16] =
        field_name_units(b"forward_movement");
    const DAMAGE_CONDITIONS: [u16; 17] =
        field_name_units(b"damage_conditions");
    const DAMAGE_MULTIPLIER: [u16; 17] =
        field_name_units(b"damage_multiplier");
    const MIN_RELATIVE_SPEED: [u16; 18] =
        field_name_units(b"min_relative_speed");
    const MAX_DURATION_TICKS: [u16; 18] =
        field_name_units(b"max_duration_ticks");
    const DISMOUNT_CONDITIONS: [u16; 19] =
        field_name_units(b"dismount_conditions");
    const KNOCKBACK_CONDITIONS: [u16; 20] =
        field_name_units(b"knockback_conditions");
    const CONTACT_COOLDOWN_TICKS: [u16; 22] =
        field_name_units(b"contact_cooldown_ticks");
    let (name, field): (&[u16], Field) = match units.len() {
        5 if units[0] == u16::from(b'r') => (&RANGE, Field::Range),
        5 => (&SOUND, Field::Sound),
        8 => (&SOUND_ID, Field::SoundId),
        9 if units[0] == u16::from(b'm') => {
            (&MIN_SPEED, Field::MinSpeed)
        }
        9 => (&HIT_SOUND, Field::HitSound),
        11 => (&DELAY_TICKS, Field::DelayTicks),
        16 => (&FORWARD_MOVEMENT, Field::ForwardMovement),
        17 if units[7] == u16::from(b'c') => {
            (&DAMAGE_CONDITIONS, Field::DamageConditions)
        }
        17 => (&DAMAGE_MULTIPLIER, Field::DamageMultiplier),
        18 if units[1] == u16::from(b'i') => {
            (&MIN_RELATIVE_SPEED, Field::MinRelativeSpeed)
        }
        18 => (&MAX_DURATION_TICKS, Field::MaxDurationTicks),
        19 => (&DISMOUNT_CONDITIONS, Field::DismountConditions),
        20 => (&KNOCKBACK_CONDITIONS, Field::KnockbackConditions),
        22 => (
            &CONTACT_COOLDOWN_TICKS,
            Field::ContactCooldownTicks,
        ),
        _ => return Field::Unknown,
    };
    if units == name {
        field
    } else {
        Field::Unknown
    }
}

// Both codec inputs use Number.intValue before NON_NEGATIVE_INT validates it.
trait TimingValue: Sized {
    fn is_object(&self) -> bool;
    /// The cheap shape half of `is_identifier`: a string value,
    /// whatever it spells. Lets the decode refuse a sound that is
    /// neither an id string nor an inline object as it lands,
    /// without paying the identifier scan (see `decode`).
    fn is_string(&self) -> bool;
    fn is_number(&self) -> bool;
    /// A number whose `Number.floatValue` is finite: the
    /// `SoundEvent` inline `range` is a float field, so an NBT
    /// NaN/infinity — or a magnitude past `f32` range, which
    /// `floatValue` turns into infinity — is outside its codec
    /// (the command lane's `sound_event_value` rejects exactly
    /// this), unlike the plain numeric fields above.
    fn is_finite_number(&self) -> bool;
    fn is_identifier(&self) -> bool;
    /// Visit each present field once, classified by [`Field`], until
    /// the visitor returns `false`; a non-object visits nothing.
    /// Speed: the decode collects every field it reads in this one
    /// pass over the entries actually present (and stops as soon as
    /// it has them all), instead of up to nineteen keyed lookups —
    /// each a B-tree search, and on the NBT arm each also encoding
    /// the key into UTF-16 in a thread-local buffer first — for a
    /// component that carries at most nine known fields. That is
    /// the raw-replacement arm of `of_stack`, re-decoded on every
    /// animation update, as well as the load boundary.
    fn visit_fields<'a>(&'a self, visit: &mut impl FnMut(Field, &'a Self) -> bool);
    fn int(&self) -> Option<i32>;
}
impl TimingValue for Value {
    fn is_object(&self) -> bool {
        self.is_object()
    }
    fn is_string(&self) -> bool {
        self.is_string()
    }
    fn is_number(&self) -> bool {
        self.is_number()
    }
    fn is_finite_number(&self) -> bool {
        // JSON text has no NaN/infinity token, but a finite
        // decimal past `f32` range (1e308) still overflows
        // `floatValue` to infinity.
        self.as_f64().is_some_and(|v| (v as f32).is_finite())
    }
    fn is_identifier(&self) -> bool {
        // `Identifier.CODEC`, not any string: Horizon's owner
        // validates the namespace/path charsets (a bare or
        // empty-namespace path defaults to `minecraft`), so an
        // upper-case, spaced, multi-colon or trailing-colon
        // spelling names no sound at all.
        self.as_str().is_some_and(|id| {
            horizon_core::identifier::Identifier::borrowed_parse_parts(id).is_some()
        })
    }
    fn visit_fields<'a>(&'a self, visit: &mut impl FnMut(Field, &'a Self) -> bool) {
        // Horizon copy: a JSON null reads as an absent optional field, so
        // `delay_ticks: null` defaults to 0 and a null condition is
        // dropped (pinned by Horizon's `kinetic_numeric_codecs` test).
        // A required field read through the same filter
        // (`max_duration_ticks: null`) still fails the whole decode,
        // because its caller requires a value.
        if let Value::Object(map) = self {
            for (key, value) in map {
                if !value.is_null() && !visit(field_of(key), value) {
                    break;
                }
            }
        }
    }
    fn int(&self) -> Option<i32> {
        Some(if let Some(n) = self.as_i64() {
            n as i32
        } else if let Some(n) = self.as_u64() {
            n as i32
        } else if let Some(n) = self.as_f64() {
            // JsonParser's decimal tokens use BigDecimal.intValue: truncate
            // toward zero, then retain the low 32 bits, unlike NBT
            // Float/Double.intValue's saturating cast. Below 2^53 that
            // is exactly `(n as i64) as i32` — the truncation fits an
            // i64 and the cast keeps its low 32 bits — and it agrees
            // with the decimal-text parse below: every integer that
            // small is itself an f64, so the f64's shortest
            // round-trip decimal lies on the same side of every
            // integer as the f64 itself (an integer between them
            // would be nearer the decimal, so parsing it would land
            // there instead), and both truncate alike. Taking it
            // avoids formatting the number into a fresh `String`
            // and re-parsing it digit by digit for every
            // fractional-spelled int field (`40.0`) in the catalog.
            // At or past 2^53 the shortest decimal can sit a whole
            // ulp-step away from the f64 and carry different low
            // bits (and past 2^63 the i64 cast would saturate:
            // 1e30 wraps to 1073741824, not 0), so those magnitudes
            // still parse the decimal text in wrapping arithmetic,
            // exactly as before — but into a stack buffer, not a
            // fresh `String`: the shortest round-trip text of an
            // f64 is at most 23 bytes (sign, 17 significant
            // digits, point, `e`, three exponent digits), so it
            // always fits, and the heap form remains only as the
            // total fallback if that ever stopped holding. That
            // was this module's last production allocation.
            // Honest limit: without
            // serde_json's arbitrary_precision feature that text is
            // the f64's shortest round-trip form, not the original
            // token, so a token past f64 integer precision
            // (e.g. 9007199254740993.0) already lost its low bits at
            // parse time, before this decode ever sees it.
            if n.abs() < 9007199254740992.0 {
                (n as i64) as i32
            } else {
                use std::fmt::Write as _;
                let mut text = NumberText {
                    buffer: [0; 32],
                    len: 0,
                };
                match write!(text, "{self}") {
                    Ok(()) => decimal_int_value(text.as_str())?,
                    Err(_) => decimal_int_value(&self.to_string())?,
                }
            }
        } else {
            return None;
        })
    }
}
/// Stack sink for a JSON number's shortest round-trip text (see
/// `TimingValue::int` for `Value`): accumulates `Display` output
/// without allocating, refusing — never truncating — past 32
/// bytes so the caller can fall back to the heap form.
struct NumberText {
    buffer: [u8; 32],
    len: usize,
}
impl NumberText {
    fn as_str(&self) -> &str {
        // Only `write_str` input lands here, so the bytes are
        // UTF-8 by construction; the fallback keeps it total.
        std::str::from_utf8(&self.buffer[..self.len]).unwrap_or("")
    }
}
impl std::fmt::Write for NumberText {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let end = self.len + text.len();
        if end > self.buffer.len() {
            return Err(std::fmt::Error);
        }
        self.buffer[self.len..end].copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}
/// `BigDecimal.intValue` of a JSON decimal token: truncate toward zero,
/// then keep the low 32 bits. The token comes from `serde_json::Number`'s
/// own text, so it is always a well-formed JSON number within f64 range
/// (serde_json rejects out-of-range exponents before a `Value` exists);
/// the helper itself stays total for any exponent text regardless.
fn decimal_int_value(text: &str) -> Option<i32> {
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        // Saturate instead of `parse::<i64>()`: an exponent past i64 range
        // is still a well-formed token whose intValue the length logic
        // below settles (huge positive wraps to 0, huge negative
        // truncates to 0); failing the parse would reject the whole
        // component where BigDecimal accepts it.
        Some((mantissa, exponent)) => {
            let (negative, digits) = match exponent.strip_prefix('-') {
                Some(rest) => (true, rest),
                None => (false, exponent.strip_prefix('+').unwrap_or(exponent)),
            };
            let mut value = 0i64;
            for digit in digits.bytes() {
                value = value
                    .saturating_mul(10)
                    .saturating_add(i64::from(digit.checked_sub(b'0')?));
            }
            (mantissa, if negative { value.saturating_neg() } else { value })
        }
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    // Digits left of the decimal point after applying the exponent; the
    // rest of the fraction is truncated away. Saturating keeps the helper
    // total for any exponent text, however large: such a length appends
    // at least 32 zeroes and wraps to 0 below.
    let length = (whole.len() as i64).saturating_add(exponent);
    if length <= 0 {
        return Some(0);
    }
    let available = (whole.len() + fraction.len()) as i64;
    let zeroes = length.saturating_sub(available).max(0);
    if zeroes >= 32 {
        // 10^32 is a multiple of 2^32, so further zeroes keep the low
        // 32 bits at zero.
        return Some(0);
    }
    let mut result = 0u32;
    for digit in whole.bytes().chain(fraction.bytes()).take(length as usize) {
        result = result
            .wrapping_mul(10)
            .wrapping_add(u32::from(digit.checked_sub(b'0')?));
    }
    // One wrapping power (exponentiation by squaring) instead
    // of up to 31 single multiplications by 10; `zeroes < 32`
    // here, so the cast cannot lose any.
    result = result.wrapping_mul(10u32.wrapping_pow(zeroes as u32));
    Some(if negative {
        result.wrapping_neg()
    } else {
        result
    } as i32)
}
impl TimingValue for Tag {
    fn is_object(&self) -> bool {
        matches!(self, Tag::Compound(_))
    }
    fn is_string(&self) -> bool {
        matches!(self, Tag::String(_))
    }
    fn is_number(&self) -> bool {
        as_number(self).is_some()
    }
    fn is_finite_number(&self) -> bool {
        // Only the float tags can be non-finite: an integer
        // tag's `floatValue` is always finite (its magnitude
        // is at most 2^63, far inside `f32` range), so the
        // integer arms answer without building a `Number`
        // and converting through `float_value` — verbatim,
        // every numeric range paid that construction plus an
        // int-to-float conversion on the raw-replacement
        // re-decode. A double still goes through `as f32`,
        // so a magnitude past `f32` range overflows to
        // infinity exactly as `floatValue` read it.
        match self {
            Tag::Float(bits) => f32::from_bits(*bits).is_finite(),
            Tag::Double(bits) => {
                (f64::from_bits(*bits) as f32).is_finite()
            }
            Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) => {
                true
            }
            _ => false,
        }
    }
    fn is_identifier(&self) -> bool {
        // The NBT twin of the JSON arm above, over the Java
        // string's UTF-16 units without decoding it (an unpaired
        // surrogate is no identifier character, never lossy).
        matches!(self, Tag::String(id)
            if horizon_core::identifier::Identifier::validated_utf16_parts(&id.0).is_some())
    }
    fn visit_fields<'a>(&'a self, visit: &mut impl FnMut(Field, &'a Self) -> bool) {
        if let Tag::Compound(map) = self {
            for (key, value) in map {
                // The compound is a `BTreeMap` over the keys'
                // UTF-16 units, so entries arrive in unit order,
                // and every field name at any level starts at or
                // before `s` (`sound` / `sound_id` are the last):
                // a key whose first unit is past `s` can name no
                // known field, and neither can anything sorted
                // after it, so the visit stops there instead of
                // classifying an unknown tail (`zzz_…` entries a
                // corrupt or forward-written component carries)
                // entry by entry. The JSON arm cannot do this —
                // its map order is not guaranteed — and keeps
                // scanning. An empty key sorts first and a key
                // starting at or before `s` is still classified
                // in full, so no verdict changes.
                if key.0.first().is_some_and(|unit| *unit > u16::from(b's')) {
                    break;
                }
                if !visit(field_of_units(&key.0), value) {
                    break;
                }
            }
        }
    }
    fn int(&self) -> Option<i32> {
        Some(as_number(self)?.int_value())
    }
}
impl UseTiming {
    fn decode<V: TimingValue>(value: &V) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        // Collect the nine known fields in one pass (see
        // `visit_fields`), stopping once all nine have landed:
        // unknown fields are ignored, like every other record
        // codec here, and a field name known only at a nested
        // level (`max_duration_ticks` at the top, `delay_ticks`
        // inside a condition) is unknown here, exactly as a keyed
        // lookup for it at this level would miss. Map keys are
        // unique on both inputs, so no field can land twice.
        let ticks = |v: &V| v.int().filter(|n| *n >= 0);
        // The four scalar fields are validated as they land,
        // not after the pass: each check is one int conversion
        // or one numeric test, while the condition/sound
        // validation below visits nested maps and scans
        // identifier strings, so a malformed scalar (the
        // raw-replacement arm of `of_stack` re-decodes on every
        // animation update) must neither finish scanning the
        // remaining entries nor pay for nested checks whose
        // verdict cannot revive it — the visitor returns
        // `false` at once and the decode fails below. This
        // decode is the component's load boundary (the
        // prototype catalog load and `KineticComponent::new`),
        // so it stands in for the whole-component codec, not
        // just the timing fields it projects:
        // `contact_cooldown_ticks` must be a positive int
        // (`POSITIVE_INT`, unlike `delay_ticks`'
        // `NON_NEGATIVE_INT`: zero is outside the codec, and a
        // fractional cooldown truncates to zero before
        // validation, exactly as the delay truncates), and
        // `forward_movement` / `damage_multiplier` must be
        // numeric — verbatim, all three were ignored here, so
        // a zero/string cooldown or a string multiplier still
        // posed while a malformed `delay_ticks` did not. The
        // cooldown/float values are combat/animation data, not
        // timing, so they are validated and dropped, never
        // retained; absence (or a JSON null, read as absent
        // above) keeps the codec default. Presence is
        // unaffected: `present_on_stack` still counts the
        // malformed component present. The condition and sound
        // references are retained for the ordered deep
        // validation below, but their cheap shape is checked
        // as they land, like the scalars: a condition that is
        // not an object has no `max_duration_ticks` to find,
        // and a sound that is neither a string nor an object
        // is no `SoundEvent` in either form, so each malforms
        // the component whatever else it carries — refusing it
        // here stops the pass at once instead of scanning the
        // remaining entries and then paying the condition
        // decodes / identifier scans below for a verdict that
        // cannot revive it. A JSON null never reaches the
        // visitor (read as absent above), so the shape check
        // cannot refuse a defaulted field. Every malformed
        // field still fails the whole decode, in whichever
        // order they are checked.
        let mut delay_ticks = 0;
        let mut malformed = false;
        // A sound's shape as the pass below classifies it,
        // retained with the reference so the deep validation
        // does not re-derive it: verbatim, that validation
        // re-ran `is_identifier` on an inline object (a
        // discriminant check that could only fail) and then
        // `is_object` again, and an id string that was no
        // identifier likewise fell through to a doomed
        // `is_object` check. The shape is settled exactly
        // once, where the malformed-shape refusal already
        // pays for it; every verdict is unchanged.
        enum SoundRef<'a, V> {
            Id(&'a V),
            Inline(&'a V),
        }
        let mut sound: Option<SoundRef<'_, V>> = None;
        let mut hit_sound: Option<SoundRef<'_, V>> = None;
        let mut dismount = None;
        let mut knockback = None;
        let mut damage = None;
        let mut found = 0u8;
        value.visit_fields(&mut |field, v| {
            match field {
                Field::DelayTicks => match ticks(v) {
                    Some(n) => delay_ticks = n,
                    None => {
                        malformed = true;
                        return false;
                    }
                },
                Field::ContactCooldownTicks => {
                    if v.int().filter(|n| *n > 0).is_none() {
                        malformed = true;
                        return false;
                    }
                }
                Field::ForwardMovement | Field::DamageMultiplier => {
                    if !v.is_number() {
                        malformed = true;
                        return false;
                    }
                }
                // Cheap nested shape, as above: the
                // discriminant checks classify the sound once
                // and the shape is retained with the reference
                // for the deep validation below (see
                // `SoundRef`).
                Field::Sound | Field::HitSound => {
                    let shape = if v.is_string() {
                        SoundRef::Id(v)
                    } else if v.is_object() {
                        SoundRef::Inline(v)
                    } else {
                        malformed = true;
                        return false;
                    };
                    if field == Field::Sound {
                        sound = Some(shape);
                    } else {
                        hit_sound = Some(shape);
                    }
                }
                Field::DismountConditions
                | Field::KnockbackConditions
                | Field::DamageConditions => {
                    if !v.is_object() {
                        malformed = true;
                        return false;
                    }
                    match field {
                        Field::DismountConditions => {
                            dismount = Some(v)
                        }
                        Field::KnockbackConditions => {
                            knockback = Some(v)
                        }
                        _ => damage = Some(v),
                    }
                }
                _ => return true,
            }
            found += 1;
            found < 9
        });
        if malformed {
            return None;
        }
        let duration = |condition: Option<&V>| match condition {
            None => Some(None),
            Some(condition) => {
                // Same whole-component rule as the scalar fields above:
                // a condition's speed thresholds are numeric codec
                // fields, so a present non-numeric `min_speed` /
                // `min_relative_speed` malforms the component and
                // no timing is projected — verbatim, both were
                // ignored here, so a string threshold still posed
                // while a malformed `max_duration_ticks` did not.
                // The values are combat data, not timing, so they
                // are validated and dropped, never retained; a
                // JSON null reads as absent (see `visit_fields`
                // above) and keeps the codec default. A condition
                // that is not an object was already refused by
                // the shape check in the pass above, so only an
                // object reaches this visit; an object without
                // the required duration still fails here, as the
                // keyed lookup did.
                let mut max_duration = None;
                let mut condition_valid = true;
                let mut seen = 0u8;
                condition.visit_fields(&mut |field, v| match field {
                    Field::MaxDurationTicks => {
                        // The required duration is validated as
                        // it lands, like the speed thresholds
                        // below and the scalar fields above: one
                        // int conversion, while the remaining
                        // entries each pay a key classification,
                        // so a malformed duration (negative, or
                        // non-numeric) stops the visit at once
                        // instead of scanning entries whose
                        // verdict cannot revive it. The valid
                        // value is retained, so the conversion
                        // still runs exactly once.
                        match ticks(v) {
                            Some(n) => max_duration = Some(n),
                            None => {
                                condition_valid = false;
                                return false;
                            }
                        }
                        seen += 1;
                        seen < 3
                    }
                    Field::MinSpeed | Field::MinRelativeSpeed => {
                        // A non-numeric threshold malforms the
                        // whole component whatever else the
                        // condition carries, so stop visiting
                        // its remaining entries at once instead
                        // of collecting fields whose verdict
                        // cannot revive it.
                        if !v.is_number() {
                            condition_valid = false;
                            return false;
                        }
                        seen += 1;
                        seen < 3
                    }
                    _ => true,
                });
                if !condition_valid {
                    return None;
                }
                Some(Some(UseDuration {
                    max_duration_ticks: max_duration?,
                }))
            }
        };
        // Decode the conditions before the sound fields, for the
        // same fail-fast reason as the scalar validation
        // above: a condition
        // decode is one bounded field visit (it stops once its
        // three known fields land) plus one int conversion,
        // while the sound validation below scans identifier
        // strings, so a malformed condition (a missing or
        // negative `max_duration_ticks`, a non-numeric speed
        // threshold) must not pay for sound scans whose verdict
        // cannot revive it. The results are retained for the
        // projection at the end; every malformed field still
        // fails the whole decode, in whichever order they are
        // checked.
        let dismount_conditions = duration(dismount)?;
        let knockback_conditions = duration(knockback)?;
        let damage_conditions = duration(damage)?;
        // Same whole-component rule for the sound fields:
        // `sound` and `hit_sound` are `SoundEvent.CODEC` fields
        // (an id string, or the inline `{sound_id, range}` form
        // this crate's `items::sound_event` already accepts), so
        // a present value in neither form — a number, a bool or
        // a list (refused by the shape check in the pass above),
        // an inline object without a string `sound_id`, or
        // one whose `range` is not a finite float — malforms the
        // component and no timing is projected — verbatim, both
        // were ignored here, so `{"delay_ticks": 10,
        // "sound": 7}` still posed while a malformed
        // `delay_ticks` did not. The id itself is
        // `Identifier.CODEC`, so a string that is no identifier
        // (`"item spear use!"`, `"Minecraft:Item.X"`, `"a:b:c"`,
        // a trailing colon) malforms it too: checking only
        // string-ness still posed from a sound no codec accepts.
        // The inline `range` is likewise a finite-float field,
        // not any number: checking only numeric-ness still posed
        // from an NBT NaN/infinite range (or a JSON magnitude
        // overflowing `floatValue`) the command lane's
        // `sound_event_value` rejects as an invalid sound range.
        // The values are sound data, not timing, so they are
        // validated and dropped, never
        // retained; absence (or a JSON null, read as absent
        // above) keeps the codec default.
        for sound in [sound, hit_sound] {
            if let Some(sound) = sound {
                // The shape retained from the pass above
                // selects the validation directly: an id
                // string is scanned as an identifier and
                // nothing else, an inline object is visited
                // for its `sound_id`/`range` and nothing else.
                let valid = match sound {
                    SoundRef::Id(id) => id.is_identifier(),
                    SoundRef::Inline(sound) => {
                        let mut sound_id = None;
                        let mut inline_valid = true;
                        let mut seen = 0u8;
                        sound.visit_fields(&mut |field, v| match field {
                            Field::SoundId => {
                                // The cheap shape half, as in
                                // the top pass: a non-string
                                // `sound_id` is no identifier
                                // whatever it spells, so refuse
                                // it as it lands instead of
                                // scanning the remaining entries
                                // first; the identifier scan
                                // itself stays last, below.
                                if !v.is_string() {
                                    inline_valid = false;
                                    return false;
                                }
                                sound_id = Some(v);
                                seen += 1;
                                seen < 2
                            }
                            Field::Range => {
                                // The finite-range check is one
                                // number read, so it runs as the
                                // field lands: a non-finite range
                                // malforms the sound whatever
                                // else the object carries, and
                                // stopping here skips both the
                                // remaining entries and the
                                // identifier scan below (which
                                // scans the whole id string, so
                                // it stays last).
                                if !v.is_finite_number() {
                                    inline_valid = false;
                                    return false;
                                }
                                seen += 1;
                                seen < 2
                            }
                            _ => true,
                        });
                        inline_valid
                            && sound_id
                                .is_some_and(|id| id.is_identifier())
                    }
                };
                valid.then_some(())?;
            }
        }
        Some(Self {
            delay_ticks,
            dismount_conditions,
            knockback_conditions,
            damage_conditions,
        })
    }
    /// Normalize prototype timing using the vanilla numeric codec and defaults.
    /// `pub(crate)`: sole production caller is this crate's catalog
    /// load (`items.rs` prototype decode); no external caller.
    pub(crate) fn from_json(value: &Value) -> Option<Self> {
        Self::decode(value)
    }

    /// Horizon `SpearAnimations.UseParams` phase boundaries for this
    /// timing (see `UsePhaseTicks`); test-only — the Bedrock held-use
    /// path consumes only a decodable timing's presence for the spear
    /// pose today (the hold-duration chain dead-ends, see the module
    /// header), and no pose renderer reads these boundaries yet.
    #[cfg(test)]
    fn phase_ticks(&self) -> UsePhaseTicks {
        let finish_raising = self.delay_ticks;
        let duration = |c: Option<UseDuration>| c.map_or(0, |c| c.max_duration_ticks);
        let finish_swaying =
            duration(self.dismount_conditions).wrapping_add(finish_raising);
        let finish_lowering =
            duration(self.knockback_conditions).wrapping_add(finish_raising);
        let finish_raising_back =
            duration(self.damage_conditions).wrapping_add(finish_raising);
        UsePhaseTicks {
            finish_raising,
            start_swaying: finish_swaying.wrapping_sub(20),
            finish_swaying,
            start_lowering: finish_lowering.wrapping_sub(40),
            finish_lowering,
            start_raising_back: finish_raising_back.wrapping_sub(5),
            finish_raising_back,
        }
    }

    /// Horizon `SpearAnimations.UseParams::of` at `time` ticks held,
    /// over this timing's `UsePhaseTicks` (the single owner of the
    /// wrapping phase sums; Horizon recomputes them inline, here they
    /// are read back so the two can never drift).
    #[cfg(test)]
    fn use_params(&self, time: f32) -> UseParams {
        let phases = self.phase_ticks();
        let raise = progress(time, 0.0, phases.finish_raising as f32);
        let sway = progress(
            time,
            phases.start_swaying as f32,
            phases.finish_swaying as f32,
        );
        let lower = out_cubic(in_out_elastic(progress(
            time - 20.0,
            phases.start_lowering as f32,
            phases.finish_lowering as f32,
        )));
        let raise_back = progress(
            time,
            phases.start_raising_back as f32,
            phases.finish_raising_back as f32,
        );
        let sway_intensity = 2.0 * out_circ(sway) - 2.0 * in_circ(raise_back);
        let degrees = PI / 180.0;
        UseParams {
            raise,
            raise_start: progress(raise, 0.0, 0.5),
            raise_middle: progress(raise, 0.5, 0.8),
            raise_end: progress(raise, 0.8, 1.0),
            sway,
            lower,
            raise_back,
            sway_intensity,
            sway_slow: (time * 19.0 * degrees).msin() * sway_intensity,
            sway_fast: (time * 30.0 * degrees).msin() * sway_intensity,
        }
    }

    /// Resolve the stack's own patch in one pass, shared by timing
    /// selection and presence so the two can never disagree.
    ///
    /// Speed: this replaces a `removed()` guard plus a `value_tag()`
    /// lookup that each rescanned `data.other` (up to six linear
    /// scans per call, on the animation-update path). A modelled
    /// component is the canonical entry and outranks every raw
    /// spelling and any stale removal marker beside it, so it
    /// answers without scanning `other` at all; otherwise one pass
    /// collects the first bare / empty-namespace value and any
    /// removal marker, and a raw canonical value returns at once
    /// because nothing later in the list can outrank it. Once a
    /// bare value has landed, only a later canonical entry can
    /// still outrank it — a marker beside a value is stale and
    /// the empty-namespace spelling ranks below the bare — so
    /// the rest of the pass checks the canonical spelling alone
    /// instead of re-classifying every remaining key against all
    /// six spellings. Likewise, once an empty-namespace value
    /// has landed, only a later bare or canonical entry can
    /// outrank it (a marker beside it is stale, and the first
    /// empty-namespace entry wins over its duplicates), so the
    /// rest of the pass checks those two spellings alone. The
    /// three states are three loops over the remaining entries,
    /// not one loop re-testing which value has landed on every
    /// entry: the common no-patch scan (every preserved
    /// component unrelated) pays only the length dispatch per
    /// key, and each tail loop's body is only the spellings
    /// that can still outrank its landed value. The
    /// presence-only pass
    /// (`PRESENCE_ONLY`, for `present_on_stack`) stops earlier
    /// still: any value spelling, in any position relative to a
    /// marker, already settles presence, so the first one
    /// returns at once and the remaining entries are not scanned
    /// at all; timing selection keeps the full priority pass, so
    /// the two answers still cannot disagree.
    ///
    /// The patch key is a component-type `Identifier`, read by
    /// vanilla's patch codec with the default namespace, so a bare
    /// `kinetic_weapon` or empty-namespace `:kinetic_weapon` key
    /// (and the `!kinetic_weapon` / `!:kinetic_weapon` removals)
    /// name the one component exactly as the canonical spelling
    /// does — the same spelling rule `cooldowns::component`
    /// resolves for `use_cooldown`. Storage keeps a non-canonical
    /// spelling raw in `other` (only the canonical key is
    /// modelled), so reading the canonical key alone made such a
    /// patch invisible: a bare replacement fell back to the
    /// prototype timing and a bare removal left the prototype
    /// standing. Several spellings in one patch are a corrupt
    /// representation (one patch entry per type, order
    /// unrecoverable after storage sorts by key), resolved
    /// deterministically: among value spellings the canonical —
    /// the spelling every production writer emits — wins, then
    /// the bare, then the empty-namespace spelling (first entry
    /// within a spelling); and a value beside a removal marker is
    /// the entry that landed, whichever spelling carries each
    /// half: the storage owner (`item_data::decode_components`)
    /// resolves a saved patch carrying both
    /// `minecraft:kinetic_weapon` and `!minecraft:kinetic_weapon`
    /// to the value entry alone and drops the marker, and
    /// `StackData::set_other` likewise keeps latest-patch-wins,
    /// so a marker beside a value is stale, not a removal. A
    /// marker alone is the removal: it hides both the prototype
    /// and any prototype presence. A single-spelling patch (the
    /// only shape production writes) is unaffected.
    fn scan_patch<const PRESENCE_ONLY: bool>(stack: &ItemStack) -> StackPatch<'_> {
        let Some(data) = stack.data() else {
            return StackPatch {
                modelled: None,
                value: None,
                removed: false,
            };
        };
        if let Some(kinetic) = data.kinetic_weapon() {
            return StackPatch {
                modelled: Some(kinetic.timing),
                value: Some(kinetic.raw()),
                removed: false,
            };
        }
        let mut bare = None;
        let mut empty_namespace = None;
        let mut marker = false;
        // Phase one: no value has landed yet, so every spelling
        // is still in play. Dispatch on length first, as the
        // field classifiers do: this scan runs on every
        // animation update over every preserved component, and
        // a flat match length-checks all six spellings per
        // unrelated key. Only the lengths below can name the
        // component (15 is shared by the empty-namespace value
        // and the bare removal), so any other key is refused by
        // its length alone; a colliding length still compares
        // in full. The shared length picks its one candidate by
        // the first byte the pair differs at (`:`/`!`), as
        // `field_of` picks by its discriminating byte, instead
        // of trying both spellings: a bare removal otherwise
        // paid a doomed compare against the empty-namespace
        // spelling first, and an unrelated 15-byte key paid
        // both. The picked candidate is still verified in
        // full, so a key whose first byte selects a spelling
        // it does not spell is unknown, exactly as the
        // two-spelling match read it; the byte read is inside
        // the matched length, so it cannot go out of bounds.
        // Landing a bare or empty-namespace value
        // breaks into that value's tail loop below (the
        // presence pass returns on it instead); a marker alone
        // keeps scanning, because a later value beside it is
        // the entry that landed.
        let mut rest = &data.other[..];
        while let Some(((key, value), tail)) = rest.split_first() {
            rest = tail;
            match key.len() {
                24 if key == "minecraft:kinetic_weapon" => {
                    return StackPatch {
                        modelled: None,
                        value: Some(value),
                        removed: false,
                    };
                }
                14 if key == "kinetic_weapon" => {
                    if PRESENCE_ONLY {
                        return StackPatch {
                            modelled: None,
                            value: Some(value),
                            removed: false,
                        };
                    }
                    bare = Some(value);
                    break;
                }
                15 if key.as_bytes()[0] == b':'
                    && key == ":kinetic_weapon" =>
                {
                    if PRESENCE_ONLY {
                        return StackPatch {
                            modelled: None,
                            value: Some(value),
                            removed: false,
                        };
                    }
                    empty_namespace = Some(value);
                    break;
                }
                15 if key.as_bytes()[0] == b'!'
                    && key == "!kinetic_weapon" =>
                {
                    marker = true;
                }
                16 if key == "!:kinetic_weapon" => marker = true,
                25 if key == "!minecraft:kinetic_weapon" => {
                    marker = true;
                }
                _ => {}
            }
        }
        // Empty-namespace tail (timing pass only; the presence
        // pass returned above): only a later bare or canonical
        // entry can outrank the landed value — a marker beside
        // it is stale and the first empty-namespace entry wins
        // over its duplicates — so every other key, markers,
        // duplicates and unrelated components alike, is refused
        // by its length alone, and a colliding length still
        // compares in full. A bare entry breaks into the bare
        // tail with the entries after it.
        if empty_namespace.is_some() {
            while let Some(((key, value), tail)) = rest.split_first() {
                rest = tail;
                match key.len() {
                    24 if key == "minecraft:kinetic_weapon" => {
                        return StackPatch {
                            modelled: None,
                            value: Some(value),
                            removed: false,
                        };
                    }
                    14 if key == "kinetic_weapon" => {
                        bare = Some(value);
                        break;
                    }
                    _ => {}
                }
            }
        }
        // Bare tail (timing pass only): only a later canonical
        // entry can outrank the landed bare value — a marker
        // beside it is stale, the empty-namespace spelling
        // ranks below it, and the first bare entry wins over
        // its duplicates — so the rest of the list is checked
        // against the canonical spelling alone.
        if bare.is_some() {
            for (key, value) in rest {
                if key.len() == 24 && key == "minecraft:kinetic_weapon" {
                    return StackPatch {
                        modelled: None,
                        value: Some(value),
                        removed: false,
                    };
                }
            }
        }
        let value = bare.or(empty_namespace);
        StackPatch {
            modelled: None,
            value,
            removed: marker && value.is_none(),
        }
    }

    /// Select the typed replacement, removal, or prototype without rebuilding a
    /// stack view or decoding any unrelated components in animation updates.
    pub fn of_stack(stack: &ItemStack, prototype: Option<Self>) -> Option<Self> {
        let patch = Self::scan_patch::<false>(stack);
        if patch.removed {
            return None;
        }
        // The modelled component answers from the timing projected
        // at load; any other own component (see `scan_patch`) is a
        // replacement preserved raw in `other` (the fallback
        // `StackData::other` documents for a patch whose payload
        // refused modelling, and every non-canonical spelling).
        // Decode it here instead of falling back to the prototype,
        // so timing selection agrees with `present_on_stack`,
        // which already counts it present. An undecodable
        // replacement therefore yields no timing, exactly like a
        // modelled malformed one.
        if let Some(timing) = patch.modelled {
            return timing;
        }
        if let Some(raw) = patch.value {
            return Self::decode(raw);
        }
        prototype
    }

    /// Whether the stack carries `minecraft:kinetic_weapon` at all,
    /// Horizon's `ItemStack::carries_component` presence: a lone
    /// `!minecraft:kinetic_weapon` removal patch hides the
    /// prototype (the same `scan_patch` resolution as
    /// [`UseTiming::of_stack`], so presence and timing selection
    /// can never disagree; a marker beside a value is the stale
    /// half of a both-entries patch the storage owner already
    /// resolved to the value); otherwise the stack's own
    /// component (even one whose timing does not decode — a
    /// malformed replacement is still present) wins, and failing
    /// that the prototype's presence stands.
    /// This is the presence Horizon's `getUseDuration` reads for the
    /// 72000 hold (`stack.carries_component(info,
    /// "minecraft:kinetic_weapon")`), distinct from the decodable
    /// timing [`UseTiming::of_stack`] selects for the spear pose:
    /// presence without a timing would hold but not pose — today
    /// its only caller chain (`kinetic_present` ->
    /// `item_use_duration`/`item_use_ticks`) has no production
    /// consumer (see the module header), so it drives no output
    /// yet; it remains `pub` for that cross-crate caller.
    pub fn present_on_stack(stack: &ItemStack, prototype_present: bool) -> bool {
        let patch = Self::scan_patch::<true>(stack);
        !patch.removed && (patch.value.is_some() || prototype_present)
    }
}

/// One [`UseTiming::scan_patch`] resolution of a stack's own patch:
/// the modelled component's projected timing when one landed
/// (`Some(None)` for a modelled malformed component, which must not
/// fall back to a raw spelling or the prototype), the winning value
/// tag under any spelling, and whether a lone removal marker hides
/// the prototype.
struct StackPatch<'a> {
    modelled: Option<Option<UseTiming>>,
    value: Option<&'a Tag>,
    removed: bool,
}

/// A modelled kinetic component: retain all fields for saving and transmission,
/// with a typed projection for rendering. They can only be replaced together.
/// `pub(crate)`: sole holder is this crate's `item_data.rs`
/// (private `StackData` field, `pub(crate)` accessor; its
/// `ingredient_components` submodule also reads `raw()` for
/// equality); no external caller names this type.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KineticComponent {
    raw: Tag,
    timing: Option<UseTiming>,
}
impl KineticComponent {
    pub(crate) fn new(raw: Tag) -> Self {
        Self {
            timing: UseTiming::decode(&raw),
            raw,
        }
    }
    pub(crate) fn raw(&self) -> &Tag {
        &self.raw
    }
    /// The timing projected from the raw component at load, or `None` when the
    /// retained raw value does not decode as a kinetic component.
    /// Test-only: production reads the field through
    /// [`UseTiming::of_stack`], the replacement/removal/prototype
    /// selection over a whole stack; no caller holding the component
    /// itself (via `StackData::kinetic_weapon`) reads it today.
    #[cfg(test)]
    fn timing(&self) -> Option<UseTiming> {
        self.timing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::nbt::JavaString;
    use std::collections::BTreeMap;

    fn compound(entries: &[(&str, Tag)]) -> Tag {
        Tag::Compound(
            entries
                .iter()
                .map(|(key, value)| (JavaString::from(*key), value.clone()))
                .collect::<BTreeMap<_, _>>(),
        )
    }

    #[test]
    fn json_timing_defaults_and_conditions() {
        let timing = UseTiming::from_json(&serde_json::json!({
            "damage_conditions": {"max_duration_ticks": 40}
        }))
        .expect("valid timing");
        assert_eq!(timing.delay_ticks, 0);
        assert_eq!(timing.dismount_conditions, None);
        assert_eq!(
            timing.damage_conditions,
            Some(UseDuration {
                max_duration_ticks: 40
            })
        );
        // NON_NEGATIVE_INT rejects a negative delay instead of defaulting it.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({"delay_ticks": -1})),
            None
        );
        // Horizon parity: a JSON null optional field reads as absent —
        // the delay defaults and the condition drops — while a null
        // required `max_duration_ticks` still fails the whole decode.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": null,
                "damage_conditions": null
            })),
            UseTiming::from_json(&serde_json::json!({}))
        );
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "damage_conditions": {"max_duration_ticks": null}
            })),
            None
        );
        // A present condition without its required duration, or one that
        // is not an object at all, fails the whole decode.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({"damage_conditions": {}})),
            None
        );
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({"damage_conditions": 5})),
            None
        );
    }

    #[test]
    fn single_pass_decode_collects_every_field_on_both_inputs() {
        // Regression pin for the one-pass `visit_fields` decode:
        // a component carrying all nine known fields (so the pass
        // stops early), unknown fields, length-colliding unknown
        // keys (`damage_conditionx` is 17 units like
        // `damage_conditions`/`damage_multiplier`), and names
        // known only at a nested level (`max_duration_ticks` /
        // `range` at the top, `delay_ticks` inside a condition)
        // must decode exactly as the keyed lookups did, on both
        // inputs — the NBT arm classifies keys by UTF-16 length
        // first, so every field name's length is pinned here.
        let expected = UseTiming {
            delay_ticks: 12,
            dismount_conditions: Some(UseDuration {
                max_duration_ticks: 50,
            }),
            knockback_conditions: Some(UseDuration {
                max_duration_ticks: 135,
            }),
            damage_conditions: Some(UseDuration {
                max_duration_ticks: 225,
            }),
        };
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 12,
                "contact_cooldown_ticks": 10,
                "forward_movement": 0.9,
                "damage_multiplier": 2,
                "sound": {"sound_id": "minecraft:item.spear.use", "range": 16.0},
                "hit_sound": "minecraft:item.spear.hit",
                "dismount_conditions": {
                    "max_duration_ticks": 50, "min_speed": 1.5,
                    "delay_ticks": "nested name, ignored here"
                },
                "knockback_conditions": {
                    "max_duration_ticks": 135, "min_relative_speed": 0.5
                },
                "damage_conditions": {
                    "max_duration_ticks": 225, "min_speed": 2,
                    "min_relative_speed": 1
                },
                "max_duration_ticks": "nested name, ignored at the top",
                "range": "nested name, ignored at the top",
                "damage_conditionx": "length-colliding unknown, ignored",
                "unknown_field": [1, 2, 3]
            })),
            Some(expected)
        );
        let condition = |max: i32| {
            compound(&[
                ("max_duration_ticks", Tag::Int(max)),
                ("min_speed", Tag::Double(1.5f64.to_bits())),
                ("min_relative_speed", Tag::Double(0.5f64.to_bits())),
                (
                    "delay_ticks",
                    Tag::String(JavaString::from("nested name, ignored here")),
                ),
            ])
        };
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(12)),
                ("contact_cooldown_ticks", Tag::Int(10)),
                ("forward_movement", Tag::Double(0.9f64.to_bits())),
                ("damage_multiplier", Tag::Int(2)),
                (
                    "sound",
                    compound(&[
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.use",
                            )),
                        ),
                        ("range", Tag::Float(16.0f32.to_bits())),
                    ]),
                ),
                (
                    "hit_sound",
                    Tag::String(JavaString::from("minecraft:item.spear.hit")),
                ),
                ("dismount_conditions", condition(50)),
                ("knockback_conditions", condition(135)),
                ("damage_conditions", condition(225)),
                (
                    "max_duration_ticks",
                    Tag::String(JavaString::from("nested name, ignored")),
                ),
                (
                    "damage_conditionx",
                    Tag::String(JavaString::from("length-colliding unknown")),
                ),
            ]))
            .timing(),
            Some(expected)
        );
        // The early stop collects, it does not skip validation: a
        // malformed field among all nine still fails the whole
        // decode on both inputs.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 12,
                "contact_cooldown_ticks": 10,
                "forward_movement": 0.9,
                "damage_multiplier": 2,
                "sound": "minecraft:item.spear.use",
                "hit_sound": "minecraft:item.spear.hit",
                "dismount_conditions": {"max_duration_ticks": 50},
                "knockback_conditions": {"max_duration_ticks": 135},
                "damage_conditions": {
                    "max_duration_ticks": 225, "min_speed": "fast"
                }
            })),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(12)),
                ("contact_cooldown_ticks", Tag::Int(10)),
                ("forward_movement", Tag::Double(0.9f64.to_bits())),
                ("damage_multiplier", Tag::Int(2)),
                (
                    "sound",
                    Tag::String(JavaString::from("minecraft:item.spear.use")),
                ),
                (
                    "hit_sound",
                    Tag::String(JavaString::from("minecraft:item.spear.hit")),
                ),
                ("dismount_conditions", condition(50)),
                ("knockback_conditions", condition(135)),
                (
                    "damage_conditions",
                    compound(&[
                        ("max_duration_ticks", Tag::Int(225)),
                        (
                            "min_speed",
                            Tag::String(JavaString::from("fast")),
                        ),
                    ]),
                ),
            ]))
            .timing(),
            None
        );
    }

    #[test]
    fn malformed_contact_cooldown_fails_the_whole_decode() {
        // The load-boundary decode stands in for the
        // whole-component codec: a present
        // `contact_cooldown_ticks` outside the positive-int
        // codec malforms the component, so no timing is
        // projected from it on either input, while a valid or
        // absent (JSON null) cooldown decodes as before.
        for value in [
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": -1}),
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": "10"}),
            // Zero is outside POSITIVE_INT (unlike the delay's
            // NON_NEGATIVE_INT), and 0.9 truncates to zero
            // before validation, so both malform it too.
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": 0}),
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": 0.9}),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        for value in [
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": 10}),
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": 1}),
            serde_json::json!({"delay_ticks": 10, "contact_cooldown_ticks": null}),
            serde_json::json!({"delay_ticks": 10}),
        ] {
            assert_eq!(
                UseTiming::from_json(&value).map(|t| t.delay_ticks),
                Some(10),
                "{value}"
            );
        }
        for cooldown in [
            Tag::Int(-1),
            Tag::Int(0),
            Tag::String(JavaString::from("10")),
        ] {
            assert_eq!(
                KineticComponent::new(compound(&[
                    ("delay_ticks", Tag::Int(10)),
                    ("contact_cooldown_ticks", cooldown),
                ]))
                .timing(),
                None
            );
        }
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                ("contact_cooldown_ticks", Tag::Int(10)),
            ]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(10)
        );
        // Presence is not timing: the malformed component still
        // counts present on a stack, it just cannot pose.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[
                ("delay_ticks", Tag::Int(10)),
                ("contact_cooldown_ticks", Tag::Int(-1)),
            ])),
        );
        assert_eq!(UseTiming::of_stack(&stack, None), None);
        assert!(UseTiming::present_on_stack(&stack, false));
    }

    #[test]
    fn malformed_condition_speed_fails_the_whole_decode() {
        // A condition's speed thresholds are numeric codec
        // fields: a present non-numeric one malforms the whole
        // component, so no timing is projected on either input,
        // while a numeric or absent (JSON null) threshold
        // decodes as before.
        for value in [
            serde_json::json!({"damage_conditions": {
                "max_duration_ticks": 40, "min_speed": "fast"
            }}),
            serde_json::json!({"knockback_conditions": {
                "max_duration_ticks": 40, "min_relative_speed": true
            }}),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        for value in [
            serde_json::json!({"damage_conditions": {
                "max_duration_ticks": 40,
                "min_speed": 0.5,
                "min_relative_speed": 1
            }}),
            serde_json::json!({"damage_conditions": {
                "max_duration_ticks": 40, "min_speed": null
            }}),
        ] {
            assert_eq!(
                UseTiming::from_json(&value)
                    .and_then(|t| t.damage_conditions)
                    .map(|c| c.max_duration_ticks),
                Some(40),
                "{value}"
            );
        }
        assert_eq!(
            KineticComponent::new(compound(&[(
                "dismount_conditions",
                compound(&[
                    ("max_duration_ticks", Tag::Int(40)),
                    ("min_speed", Tag::String(JavaString::from("fast"))),
                ]),
            )]))
            .timing(),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[(
                "dismount_conditions",
                compound(&[
                    ("max_duration_ticks", Tag::Int(40)),
                    ("min_relative_speed", Tag::Double(0.5f64.to_bits())),
                ]),
            )]))
            .timing()
            .and_then(|t| t.dismount_conditions)
            .map(|c| c.max_duration_ticks),
            Some(40)
        );
    }

    #[test]
    fn condition_decode_before_sound_validation_keeps_every_verdict() {
        // Regression pin for decoding the conditions before the
        // sound fields (the fail-fast order in `decode`): the
        // reorder must change no verdict — a malformed condition
        // beside valid sounds still fails the whole decode, a
        // malformed sound beside valid conditions still fails
        // it, and both halves valid still project the timing —
        // on both inputs.
        for value in [
            // Malformed condition (missing, negative, and
            // non-numeric-threshold forms), valid sounds.
            serde_json::json!({
                "sound": "minecraft:item.spear.use",
                "hit_sound": "minecraft:item.spear.hit",
                "damage_conditions": {"min_speed": 1.5}
            }),
            serde_json::json!({
                "sound": "minecraft:item.spear.use",
                "knockback_conditions": {"max_duration_ticks": -1}
            }),
            serde_json::json!({
                "hit_sound": {"sound_id": "minecraft:item.spear.hit", "range": 16.0},
                "dismount_conditions": {
                    "max_duration_ticks": 50, "min_relative_speed": "fast"
                }
            }),
            // Valid conditions, malformed sound.
            serde_json::json!({
                "sound": 7,
                "damage_conditions": {"max_duration_ticks": 225}
            }),
            serde_json::json!({
                "hit_sound": "item spear hit!",
                "dismount_conditions": {"max_duration_ticks": 50},
                "knockback_conditions": {"max_duration_ticks": 135}
            }),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 12,
                "sound": "minecraft:item.spear.use",
                "hit_sound": {"sound_id": "minecraft:item.spear.hit", "range": 16.0},
                "dismount_conditions": {"max_duration_ticks": 50},
                "knockback_conditions": {"max_duration_ticks": 135},
                "damage_conditions": {"max_duration_ticks": 225}
            })),
            Some(UseTiming {
                delay_ticks: 12,
                dismount_conditions: Some(UseDuration {
                    max_duration_ticks: 50
                }),
                knockback_conditions: Some(UseDuration {
                    max_duration_ticks: 135
                }),
                damage_conditions: Some(UseDuration {
                    max_duration_ticks: 225
                }),
            })
        );
        // The NBT arm resolves the same combinations the same
        // way: malformed condition with a valid sound, and a
        // malformed sound with a valid condition, both fail;
        // both valid project.
        let sound = || {
            (
                "sound",
                Tag::String(JavaString::from("minecraft:item.spear.use")),
            )
        };
        assert_eq!(
            KineticComponent::new(compound(&[
                sound(),
                (
                    "damage_conditions",
                    compound(&[("min_speed", Tag::Double(1.5f64.to_bits()))]),
                ),
            ]))
            .timing(),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[
                ("sound", Tag::Int(7)),
                (
                    "damage_conditions",
                    compound(&[("max_duration_ticks", Tag::Int(225))]),
                ),
            ]))
            .timing(),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[
                sound(),
                (
                    "damage_conditions",
                    compound(&[("max_duration_ticks", Tag::Int(225))]),
                ),
            ]))
            .timing()
            .and_then(|t| t.damage_conditions)
            .map(|c| c.max_duration_ticks),
            Some(225)
        );
    }

    #[test]
    fn malformed_float_field_fails_the_whole_decode() {
        // `forward_movement` / `damage_multiplier` are numeric
        // codec fields: a present non-numeric one malforms the
        // whole component, so no timing is projected on either
        // input, while a numeric or absent (JSON null) value
        // decodes as before.
        for value in [
            serde_json::json!({"delay_ticks": 10, "forward_movement": "far"}),
            serde_json::json!({"delay_ticks": 10, "damage_multiplier": true}),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        for value in [
            serde_json::json!({
                "delay_ticks": 10,
                "forward_movement": 0.9,
                "damage_multiplier": 2
            }),
            serde_json::json!({"delay_ticks": 10, "forward_movement": null}),
        ] {
            assert_eq!(
                UseTiming::from_json(&value).map(|t| t.delay_ticks),
                Some(10),
                "{value}"
            );
        }
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                ("forward_movement", Tag::String(JavaString::from("far"))),
            ]))
            .timing(),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                ("damage_multiplier", Tag::Double(2.0f64.to_bits())),
            ]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(10)
        );
    }

    #[test]
    fn malformed_sound_field_fails_the_whole_decode() {
        // `sound` / `hit_sound` are `SoundEvent.CODEC` fields:
        // a present value that is neither an id string nor the
        // inline `{sound_id, range}` form malforms the whole
        // component, so no timing is projected on either input,
        // while a string, a well-formed inline form, or an
        // absent (JSON null) value decodes as before.
        for value in [
            serde_json::json!({"delay_ticks": 10, "sound": 7}),
            serde_json::json!({"delay_ticks": 10, "hit_sound": true}),
            serde_json::json!({"delay_ticks": 10, "sound": ["minecraft:item.spear.use"]}),
            serde_json::json!({"delay_ticks": 10, "sound": {"range": 16.0}}),
            serde_json::json!({"delay_ticks": 10, "hit_sound": {"sound_id": 7}}),
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {"sound_id": "minecraft:item.spear.use", "range": "far"}
            }),
            // A finite JSON decimal past `f32` range overflows
            // `floatValue` to infinity: no finite sound range.
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {"sound_id": "minecraft:item.spear.use", "range": 1e308}
            }),
            // A string that is no `Identifier` is no sound either:
            // upper-case, spaces/punctuation, a second colon, and
            // a trailing colon all fail `Identifier.CODEC`.
            serde_json::json!({"delay_ticks": 10, "sound": "Minecraft:Item.Spear.Use"}),
            serde_json::json!({"delay_ticks": 10, "hit_sound": "item spear hit!"}),
            serde_json::json!({"delay_ticks": 10, "sound": "a:b:c"}),
            serde_json::json!({"delay_ticks": 10, "sound": "minecraft:"}),
            serde_json::json!({
                "delay_ticks": 10,
                "hit_sound": {"sound_id": "..:item.spear.hit"}
            }),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        for value in [
            serde_json::json!({
                "delay_ticks": 10,
                "sound": "minecraft:item.spear.use",
                "hit_sound": "item.spear.hit"
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {"sound_id": "minecraft:item.spear.use", "range": 16.0},
                "hit_sound": {"sound_id": "minecraft:item.spear.hit"}
            }),
            serde_json::json!({"delay_ticks": 10, "sound": null}),
            serde_json::json!({"delay_ticks": 10}),
            // Bare, empty-namespace and foreign-namespace ids are
            // all identifiers (`Identifier.parse` defaults the
            // first two to `minecraft`).
            serde_json::json!({
                "delay_ticks": 10,
                "sound": ":item.spear.use",
                "hit_sound": "example:item.spear.hit"
            }),
        ] {
            assert_eq!(
                UseTiming::from_json(&value).map(|t| t.delay_ticks),
                Some(10),
                "{value}"
            );
        }
        // Regression pin for retaining each sound's shape
        // from the collecting pass instead of re-deriving it
        // in the deep validation: both forms in both slots
        // must keep their verdicts — a valid inline form
        // beside an id string that is no identifier (and the
        // mirror) still fails the whole decode, while both
        // slots inline with finite ranges still project.
        for value in [
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {"sound_id": "minecraft:item.spear.use", "range": 16.0},
                "hit_sound": "item spear hit!"
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "sound": "item spear use!",
                "hit_sound": {"sound_id": "minecraft:item.spear.hit", "range": 16.0}
            }),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 10,
                "sound": {"sound_id": "minecraft:item.spear.use", "range": 16.0},
                "hit_sound": {"sound_id": "minecraft:item.spear.hit", "range": 8.0}
            }))
            .map(|t| t.delay_ticks),
            Some(10)
        );
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                ("sound", Tag::Int(7)),
            ]))
            .timing(),
            None
        );
        // The NBT arm validates the identifier too, in both the
        // bare-string and inline `sound_id` forms; and the
        // inline `range` must be a finite float, so a NaN, an
        // infinity, and a double past `f32` range (which
        // `floatValue` overflows to infinity) each malform the
        // component instead of posing from an invalid range.
        for sound in [
            Tag::String(JavaString::from("item spear use!")),
            compound(&[(
                "sound_id",
                Tag::String(JavaString::from("Minecraft:Item.Spear.Use")),
            )]),
            compound(&[
                (
                    "sound_id",
                    Tag::String(JavaString::from("minecraft:item.spear.use")),
                ),
                ("range", Tag::Float(f32::NAN.to_bits())),
            ]),
            compound(&[
                (
                    "sound_id",
                    Tag::String(JavaString::from("minecraft:item.spear.use")),
                ),
                ("range", Tag::Double(f64::INFINITY.to_bits())),
            ]),
            compound(&[
                (
                    "sound_id",
                    Tag::String(JavaString::from("minecraft:item.spear.use")),
                ),
                ("range", Tag::Double(1e308f64.to_bits())),
            ]),
        ] {
            assert_eq!(
                KineticComponent::new(compound(&[
                    ("delay_ticks", Tag::Int(10)),
                    ("sound", sound),
                ]))
                .timing(),
                None
            );
        }
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                (
                    "hit_sound",
                    compound(&[("sound_id", Tag::Int(7))]),
                ),
            ]))
            .timing(),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                (
                    "sound",
                    Tag::String(JavaString::from("minecraft:item.spear.use")),
                ),
                (
                    "hit_sound",
                    compound(&[
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.hit",
                            )),
                        ),
                        ("range", Tag::Float(16.0f32.to_bits())),
                    ]),
                ),
            ]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(10)
        );
        // Regression pin for the integer arms of the NBT
        // finite-range check: every integer tag's
        // `floatValue` is finite, even at the `long`
        // extremes, so an integer-spelled inline `range`
        // projects like the float spelling above; a
        // non-numeric range still malforms the component.
        for range in [
            Tag::Byte(16),
            Tag::Short(16),
            Tag::Int(16),
            Tag::Long(i64::MAX),
            Tag::Long(i64::MIN),
            Tag::Double(16.0f64.to_bits()),
        ] {
            assert_eq!(
                KineticComponent::new(compound(&[
                    ("delay_ticks", Tag::Int(10)),
                    (
                        "sound",
                        compound(&[
                            (
                                "sound_id",
                                Tag::String(JavaString::from(
                                    "minecraft:item.spear.use",
                                )),
                            ),
                            ("range", range),
                        ]),
                    ),
                ]))
                .timing()
                .map(|t| t.delay_ticks),
                Some(10)
            );
        }
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(10)),
                (
                    "sound",
                    compound(&[
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.use",
                            )),
                        ),
                        (
                            "range",
                            Tag::String(JavaString::from("far")),
                        ),
                    ]),
                ),
            ]))
            .timing(),
            None
        );
    }

    #[test]
    fn json_decimal_tokens_wrap_like_big_decimal() {
        // BigDecimal.intValue keeps the low 32 bits of the exact decimal:
        // 10^30 mod 2^32, where an f64 round-trip would give 0.
        let timing = UseTiming::from_json(&serde_json::json!({"delay_ticks": 1e30}))
            .expect("valid timing");
        assert_eq!(timing.delay_ticks, 1_073_741_824);
        // The negative mirror wraps below zero, so NON_NEGATIVE_INT
        // rejects it instead of seeing a saturated/defaulted value.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({"delay_ticks": -1e30})),
            None
        );
        // Fractional tokens truncate toward zero before wrapping.
        let timing = UseTiming::from_json(&serde_json::json!({"delay_ticks": 4294967297.5}))
            .expect("valid timing");
        assert_eq!(timing.delay_ticks, 1);
        // Extreme in-range exponents: the huge positive value wraps to 0
        // (at least 32 appended zeroes) and the tiny one truncates to 0.
        for token in ["1e308", "5e-324"] {
            let value: Value =
                serde_json::from_str(&format!("{{\"delay_ticks\": {token}}}"))
                    .expect("valid json");
            assert_eq!(
                UseTiming::from_json(&value).map(|t| t.delay_ticks),
                Some(0),
                "{token}"
            );
        }
        // Exponents past i64 range never reach the decode through
        // serde_json (it rejects out-of-range numbers while parsing, so
        // no `Value` is built); pin the helper's totality directly:
        // saturation gives the same wrap/truncate-to-0 outcome.
        for token in ["1e99999999999999999999", "1e-99999999999999999999"] {
            assert_eq!(decimal_int_value(token), Some(0), "{token}");
        }
    }

    #[test]
    fn fractional_int_tokens_below_2_pow_53_wrap_like_big_decimal() {
        // Regression pin for the allocation-free fast path in
        // `TimingValue::int` for `Value`: below 2^53 a fractional
        // token's BigDecimal.intValue is the f64 truncation's low
        // 32 bits, taken without formatting/re-parsing the number.
        // The wrap cases distinguish it from a saturating
        // `as i32` cast (which would pin 2147483648.0 and
        // 4294967296.0 at i32::MAX and accept both), and the last
        // two pin the threshold itself: 2^53 - 1 still wraps to
        // -1 and rejects, while 2^53 keeps the decimal-text
        // parse and wraps to 0.
        for (token, expected) in [
            ("40.0", Some(40)),
            ("40.9", Some(40)),
            ("-0.9", Some(0)),
            ("2147483647.9", Some(i32::MAX)),
            ("2147483648.0", None),
            ("4294967296.0", Some(0)),
            ("-4294967296.0", Some(0)),
            ("8589934592.0", Some(0)),
            ("9007199254740991.0", None),
            ("9007199254740992.0", Some(0)),
        ] {
            let value: Value =
                serde_json::from_str(&format!("{{\"delay_ticks\": {token}}}"))
                    .expect("valid json");
            assert_eq!(
                UseTiming::from_json(&value).map(|t| t.delay_ticks),
                expected,
                "{token}"
            );
        }
    }

    #[test]
    fn huge_decimal_tokens_wrap_through_the_stack_buffer() {
        // Regression pin for formatting a >= 2^53 token into the
        // stack `NumberText` buffer (and the single wrapping
        // power for its appended zeroes) instead of a heap
        // `String`: every verdict must match the decimal-text
        // parse it replaced, including the longest shortest
        // round-trip text an f64 produces (the maximal finite
        // magnitude, both signs — its appended zeroes wrap the
        // low 32 bits to 0) and a 17-significant-digit mantissa
        // whose wrapped value is neither 0 nor a saturation.
        for (token, expected) in [
            ("9007199254740992.0", Some(0)),
            ("1e30", Some(1_073_741_824)),
            ("-1e30", None),
            ("123456789012345680000.0", Some(792_096_896)),
            ("1.7976931348623157e308", Some(0)),
            ("-1.7976931348623157e308", Some(0)),
        ] {
            let value: Value =
                serde_json::from_str(&format!("{{\"delay_ticks\": {token}}}"))
                    .expect("valid json");
            assert_eq!(
                UseTiming::from_json(&value).map(|t| t.delay_ticks),
                expected,
                "{token}"
            );
        }
        // The sink refuses rather than truncates past its
        // capacity, so the caller's heap fallback — never a
        // clipped token — settles any text that outgrows it.
        use std::fmt::Write as _;
        let mut text = NumberText {
            buffer: [0; 32],
            len: 0,
        };
        assert!(write!(text, "{}", "1".repeat(32)).is_ok());
        assert_eq!(text.as_str().len(), 32);
        assert!(write!(text, "1").is_err());
        assert_eq!(text.as_str().len(), 32);
    }

    #[test]
    fn nbt_float_timing_saturates_where_json_decimal_wraps() {
        // The two codec inputs deliberately differ (see the
        // `TimingValue` comment): an NBT Double goes through
        // `Number.intValue`, whose cast saturates, so a huge delay
        // pins at i32::MAX and passes NON_NEGATIVE_INT; the same
        // magnitude as a JSON decimal token goes through
        // `BigDecimal.intValue` and wraps (1e30 -> 1073741824,
        // pinned above), never saturating. A NaN NBT delay reads
        // as 0 in Java's `Double.intValue`, not as a decode failure.
        assert_eq!(
            KineticComponent::new(compound(&[(
                "delay_ticks",
                Tag::Double(1e30f64.to_bits()),
            )]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(i32::MAX)
        );
        assert_eq!(
            KineticComponent::new(compound(&[(
                "delay_ticks",
                Tag::Double(f64::NAN.to_bits()),
            )]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(0)
        );
        // A negative condition duration fails the whole decode on
        // both inputs (NON_NEGATIVE_INT), while a fractional JSON
        // duration truncates toward zero like the delay does.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "damage_conditions": {"max_duration_ticks": -1}
            })),
            None
        );
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "damage_conditions": {"max_duration_ticks": 40.9}
            }))
            .and_then(|t| t.damage_conditions)
            .map(|c| c.max_duration_ticks),
            Some(40)
        );
    }

    #[test]
    fn component_timing_is_readable_without_a_stack() {
        let component = KineticComponent::new(compound(&[
            ("delay_ticks", Tag::Int(15)),
            (
                "knockback_conditions",
                compound(&[("max_duration_ticks", Tag::Int(60))]),
            ),
        ]));
        assert_eq!(
            component.timing(),
            Some(UseTiming {
                delay_ticks: 15,
                dismount_conditions: None,
                knockback_conditions: Some(UseDuration {
                    max_duration_ticks: 60
                }),
                damage_conditions: None,
            })
        );
        // A retained raw value that is not a component object has no timing,
        // rather than falling back to a prototype the caller never supplied.
        assert_eq!(KineticComponent::new(Tag::Int(1)).timing(), None);
        // NBT numbers go through Number.intValue before NON_NEGATIVE_INT:
        // a negative delay is rejected, a Long keeps its low 32 bits, and
        // a non-numeric tag fails the whole decode.
        assert_eq!(
            KineticComponent::new(compound(&[("delay_ticks", Tag::Int(-1))]))
                .timing(),
            None
        );
        assert_eq!(
            KineticComponent::new(compound(&[(
                "delay_ticks",
                Tag::Long(4_294_967_297),
            )]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(1)
        );
        assert_eq!(
            KineticComponent::new(compound(&[(
                "delay_ticks",
                Tag::String(JavaString::from("15")),
            )]))
            .timing(),
            None
        );
    }

    #[test]
    fn of_stack_selects_replacement_removal_or_prototype() {
        let prototype = UseTiming {
            delay_ticks: 10,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        let mut stack = ItemStack::new("minecraft:trident", 1);
        // No patch: the prototype timing stands.
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)),
            Some(prototype)
        );
        assert_eq!(UseTiming::of_stack(&stack, None), None);
        // A replacement component wins over the prototype.
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        // An undecodable replacement is still a replacement: it must not
        // silently fall back to the prototype timing.
        stack
            .data_mut()
            .set_other("minecraft:kinetic_weapon", Some(Tag::Int(1)));
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        // A removal patch beats the prototype, as in
        // `PatchedDataComponentMap.get` returning null.
        stack.data_mut().set_other("minecraft:kinetic_weapon", None);
        stack.data_mut().set_other(
            "!minecraft:kinetic_weapon",
            Some(compound(&[])),
        );
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        // Removal applied over a modelled replacement still removes:
        // Horizon's patch map holds one entry per type, latest wins.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        stack.data_mut().set_other(
            "!minecraft:kinetic_weapon",
            Some(compound(&[])),
        );
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        // The reverse sequence is the regression this pins: a
        // replacement applied after a removal must supersede it,
        // not stay hidden behind the stale removal entry.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().set_other(
            "!minecraft:kinetic_weapon",
            Some(compound(&[])),
        );
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        assert!(UseTiming::present_on_stack(&stack, false));
        // A replacement preserved raw in `other` (unmodelled patch)
        // is still the stack's component: a decodable raw value
        // beats the prototype and an undecodable one yields no
        // timing, never the prototype fallback — the same answer
        // `present_on_stack` gives for its presence.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().other.push((
            "minecraft:kinetic_weapon".to_owned(),
            compound(&[("delay_ticks", Tag::Int(7))]),
        ));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        stack.data_mut().other[0].1 = Tag::Int(1);
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        assert!(UseTiming::present_on_stack(&stack, false));
        // A removal marker beside that raw replacement is the same
        // stale half of a both-entries patch as beside a modelled
        // component: the value entry is the one that landed, so
        // timing selection and presence both read the raw
        // replacement instead of the marker hiding it.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().other.push((
            "!minecraft:kinetic_weapon".to_owned(),
            compound(&[]),
        ));
        stack.data_mut().other.push((
            "minecraft:kinetic_weapon".to_owned(),
            compound(&[("delay_ticks", Tag::Int(7))]),
        ));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        assert!(UseTiming::present_on_stack(&stack, false));
    }

    #[test]
    fn bare_and_empty_namespace_spellings_name_the_component() {
        let prototype = UseTiming {
            delay_ticks: 10,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        // A bare-spelling replacement is the stack's component:
        // it beats the prototype timing and counts present,
        // instead of reading as no patch at all.
        for key in ["kinetic_weapon", ":kinetic_weapon"] {
            let mut stack = ItemStack::new("minecraft:trident", 1);
            stack.data_mut().set_other(
                key,
                Some(compound(&[("delay_ticks", Tag::Int(3))])),
            );
            assert_eq!(
                UseTiming::of_stack(&stack, Some(prototype))
                    .map(|t| t.delay_ticks),
                Some(3),
                "{key}"
            );
            assert!(UseTiming::present_on_stack(&stack, false), "{key}");
        }
        // A bare-spelling removal hides the prototype, in timing
        // and presence alike.
        for key in ["!kinetic_weapon", "!:kinetic_weapon"] {
            let mut stack = ItemStack::new("minecraft:trident", 1);
            stack
                .data_mut()
                .set_other(key, Some(compound(&[])));
            assert_eq!(
                UseTiming::of_stack(&stack, Some(prototype)),
                None,
                "{key}"
            );
            assert!(!UseTiming::present_on_stack(&stack, true), "{key}");
        }
        // Several spellings at once resolve deterministically:
        // the canonical value wins over a bare one, and a value
        // beside a removal marker is the entry that landed,
        // whichever spelling carries each half.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().set_other(
            "kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(7))])),
        );
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack
            .data_mut()
            .set_other("!minecraft:kinetic_weapon", Some(compound(&[])));
        stack.data_mut().set_other(
            "kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        assert!(UseTiming::present_on_stack(&stack, false));
    }

    #[test]
    fn present_on_stack_is_carries_component_presence_not_timing() {
        let mut stack = ItemStack::new("minecraft:trident", 1);
        // No patch: the prototype's presence stands either way.
        assert!(UseTiming::present_on_stack(&stack, true));
        assert!(!UseTiming::present_on_stack(&stack, false));
        // A malformed replacement has no timing, but it is present:
        // Horizon's use duration reads presence, so it still holds.
        stack
            .data_mut()
            .set_other("minecraft:kinetic_weapon", Some(Tag::Int(1)));
        assert_eq!(UseTiming::of_stack(&stack, None), None);
        assert!(UseTiming::present_on_stack(&stack, false));
        // A removal patch hides a present prototype.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().set_other(
            "!minecraft:kinetic_weapon",
            Some(compound(&[])),
        );
        assert!(!UseTiming::present_on_stack(&stack, true));
        // Own component set after a removal patch supersedes it
        // (one patch entry per type, latest wins), so presence and
        // timing selection agree again.
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        assert!(UseTiming::present_on_stack(&stack, false));
        // A saved patch decoded with both entries resolves to the
        // value entry alone — the storage owner
        // (`item_data::decode_components`, one patch entry per
        // type) drops the removal marker when a modelled
        // component landed, exactly as it does for consumable /
        // custom_name — so timing selection and presence both
        // read the component, never a spearless hold or a
        // timingless removal.
        let saved = compound(&[
            (
                "minecraft:kinetic_weapon",
                compound(&[("delay_ticks", Tag::Int(3))]),
            ),
            ("!minecraft:kinetic_weapon", compound(&[])),
        ]);
        let mut stack = ItemStack::new("minecraft:trident", 1);
        (stack.damage, stack.extra) =
            crate::item_data::decode_components(Some(&saved));
        assert_eq!(
            UseTiming::of_stack(&stack, None).map(|t| t.delay_ticks),
            Some(3)
        );
        assert!(UseTiming::present_on_stack(&stack, false));
    }

    #[test]
    fn scan_patch_priority_survives_entry_order_and_duplicates() {
        // Regression pin for the single-pass `scan_patch`: entry
        // order in a corrupt multi-spelling patch must not change
        // the deterministic priority (canonical, then bare, then
        // empty-namespace; first entry within a spelling; a value
        // beside a removal marker is the entry that landed), and
        // a modelled component must keep answering over stale raw
        // entries pushed beside it.
        let prototype = UseTiming {
            delay_ticks: 10,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        let raw = |stack: &mut ItemStack, key: &str, delay: i32| {
            stack.data_mut().other.push((
                key.to_owned(),
                compound(&[("delay_ticks", Tag::Int(delay))]),
            ));
        };
        // Canonical wins even when it lands after the marker and
        // both lower spellings; the first canonical entry wins.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "!minecraft:kinetic_weapon", 0);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, "kinetic_weapon", 3);
        raw(&mut stack, "minecraft:kinetic_weapon", 7);
        raw(&mut stack, "minecraft:kinetic_weapon", 9);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        assert!(UseTiming::present_on_stack(&stack, false));
        // Without a canonical entry the first bare value wins over
        // the empty-namespace spelling and the marker.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "!kinetic_weapon", 0);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, "kinetic_weapon", 3);
        raw(&mut stack, "kinetic_weapon", 9);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        // A modelled component answers over stale raw spellings
        // and a marker pushed beside it, and a malformed modelled
        // component does not fall back to a valid bare spelling.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().set_other(
            "minecraft:kinetic_weapon",
            Some(compound(&[("delay_ticks", Tag::Int(3))])),
        );
        raw(&mut stack, "!minecraft:kinetic_weapon", 0);
        raw(&mut stack, "kinetic_weapon", 9);
        raw(&mut stack, "minecraft:kinetic_weapon", 11);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        assert!(UseTiming::present_on_stack(&stack, false));
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack
            .data_mut()
            .set_other("minecraft:kinetic_weapon", Some(Tag::Int(1)));
        raw(&mut stack, "kinetic_weapon", 3);
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        assert!(UseTiming::present_on_stack(&stack, false));
        // A lone marker behind many unrelated entries still hides
        // the prototype in timing and presence alike.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        for i in 0..64 {
            raw(&mut stack, &format!("minecraft:unrelated_{i}"), i);
        }
        raw(&mut stack, "!:kinetic_weapon", 0);
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        assert!(!UseTiming::present_on_stack(&stack, true));
    }

    #[test]
    fn presence_early_exit_and_bare_canonical_only_tail_keep_priority() {
        // Regression pin for the two scan shortenings: the
        // presence pass returns on the first value spelling and
        // the timing pass, once a bare value has landed, checks
        // only the canonical spelling for the rest of the list.
        // Neither may change an answer: presence is settled by
        // any value beside any marker, while timing still
        // resolves canonical > bare > empty-namespace over the
        // whole list, including entries after the one presence
        // stopped at.
        let prototype = UseTiming {
            delay_ticks: 10,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        let raw = |stack: &mut ItemStack, key: &str, delay: i32| {
            stack.data_mut().other.push((
                key.to_owned(),
                compound(&[("delay_ticks", Tag::Int(delay))]),
            ));
        };
        // Bare value first, then a marker and a malformed
        // canonical entry: presence stops at the bare value and
        // counts the component present, but timing still sees
        // the canonical entry outrank the bare one and yields
        // no timing from the malformed winner.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "kinetic_weapon", 3);
        raw(&mut stack, "!minecraft:kinetic_weapon", 0);
        stack.data_mut().other.push((
            "minecraft:kinetic_weapon".to_owned(),
            Tag::Int(1),
        ));
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        // Bare value first, then only markers, lower spellings
        // and unrelated entries: the canonical-only tail finds
        // no canonical entry, so the first bare value stands.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "kinetic_weapon", 3);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, "kinetic_weapon", 9);
        raw(&mut stack, "!kinetic_weapon", 0);
        for i in 0..64 {
            raw(&mut stack, &format!("minecraft:unrelated_{i}"), i);
        }
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        // Empty-namespace value first: presence stops there,
        // but timing must not — a later bare value outranks it,
        // and a later canonical value outranks both.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, "kinetic_weapon", 3);
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        raw(&mut stack, "minecraft:kinetic_weapon", 7);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        // A marker before the first value does not settle
        // presence either way: the value beside it is the entry
        // that landed, and a marker with no value after it
        // still hides the prototype.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "!kinetic_weapon", 0);
        raw(&mut stack, ":kinetic_weapon", 5);
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(5)
        );
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "minecraft:unrelated", 0);
        raw(&mut stack, "!kinetic_weapon", 0);
        assert!(!UseTiming::present_on_stack(&stack, true));
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
    }

    #[test]
    fn empty_namespace_tail_only_checks_outranking_spellings() {
        // Regression pin for the empty-namespace tail in
        // `scan_patch`: once that value has landed, the timing
        // pass checks only the bare/canonical spellings that
        // can outrank it. Markers beside it stay stale, the
        // first empty-namespace entry wins over duplicates,
        // and length-colliding keys (14/24 units, not the
        // spellings) never outrank it; a real bare or canonical
        // entry after the skipped tail still does.
        let prototype = UseTiming {
            delay_ticks: 10,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        let raw = |stack: &mut ItemStack, key: &str, delay: i32| {
            stack.data_mut().other.push((
                key.to_owned(),
                compound(&[("delay_ticks", Tag::Int(delay))]),
            ));
        };
        let tail = |stack: &mut ItemStack| {
            raw(stack, ":kinetic_weapon", 9);
            raw(stack, "!kinetic_weapon", 0);
            raw(stack, "!:kinetic_weapon", 0);
            raw(stack, "!minecraft:kinetic_weapon", 0);
            raw(stack, "kinetic_weapox", 8);
            raw(stack, "minecraft:kinetic_weapox", 8);
            for i in 0..64 {
                raw(stack, &format!("minecraft:unrelated_{i}"), i);
            }
        };
        // Nothing after the tail outranks the first
        // empty-namespace value.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, ":kinetic_weapon", 5);
        tail(&mut stack);
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(5)
        );
        // A bare entry after the tail outranks it, and a
        // canonical entry after that outranks both.
        raw(&mut stack, "kinetic_weapon", 3);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        raw(&mut stack, "minecraft:kinetic_weapon", 7);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        // A malformed canonical winner after the tail yields
        // no timing, while presence still counts the component.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, ":kinetic_weapon", 5);
        tail(&mut stack);
        stack.data_mut().other.push((
            "minecraft:kinetic_weapon".to_owned(),
            Tag::Int(1),
        ));
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
    }

    #[test]
    fn scan_patch_phase_loops_keep_priority_across_transitions() {
        // Regression pin for splitting `scan_patch` into three
        // phase loops (no value landed, empty-namespace tail,
        // bare tail) instead of one loop re-testing the landed
        // state per entry: every transition must keep the
        // deterministic priority — a marker before the first
        // value is stale once a value lands, the first entry
        // within a spelling wins, a bare entry found in the
        // empty-namespace tail hands the remaining entries to
        // the bare tail (where only a canonical entry can
        // still outrank it), and a scan that lands no value at
        // all still reads a lone marker as the removal.
        let prototype = UseTiming {
            delay_ticks: 10,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        let raw = |stack: &mut ItemStack, key: &str, delay: i32| {
            stack.data_mut().other.push((
                key.to_owned(),
                compound(&[("delay_ticks", Tag::Int(delay))]),
            ));
        };
        // Marker and unrelated entries first, then the
        // empty-namespace value, its tail (duplicate, markers,
        // length-colliding keys), the bare transition, the
        // bare tail (duplicate bare, lower spelling, marker,
        // colliding canonical length) and finally the
        // canonical winner.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "minecraft:unrelated", 0);
        raw(&mut stack, "!minecraft:kinetic_weapon", 0);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, ":kinetic_weapon", 9);
        raw(&mut stack, "!kinetic_weapon", 0);
        raw(&mut stack, "kinetic_weapox", 8);
        raw(&mut stack, "kinetic_weapon", 3);
        raw(&mut stack, "kinetic_weapon", 9);
        raw(&mut stack, ":kinetic_weapon", 9);
        raw(&mut stack, "!:kinetic_weapon", 0);
        raw(&mut stack, "minecraft:kinetic_weapox", 8);
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        raw(&mut stack, "minecraft:kinetic_weapon", 7);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(7)
        );
        // The bare transition as the very last entry: the bare
        // tail has nothing left to scan and the bare value
        // stands over the empty-namespace one.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, "minecraft:unrelated", 0);
        raw(&mut stack, "kinetic_weapon", 3);
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(3)
        );
        // The empty-namespace value as the last entry, behind
        // a marker: the marker is stale and the value stands.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "!kinetic_weapon", 0);
        raw(&mut stack, "minecraft:unrelated", 0);
        raw(&mut stack, ":kinetic_weapon", 5);
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)).map(|t| t.delay_ticks),
            Some(5)
        );
        // A malformed canonical winner found in the bare tail
        // (after the empty-to-bare transition) yields no
        // timing, while presence still counts the component.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, ":kinetic_weapon", 5);
        raw(&mut stack, "kinetic_weapon", 3);
        stack.data_mut().other.push((
            "minecraft:kinetic_weapon".to_owned(),
            Tag::Int(1),
        ));
        assert!(UseTiming::present_on_stack(&stack, false));
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        // No value ever lands: the tails never run and a lone
        // marker behind unrelated entries still hides the
        // prototype in timing and presence alike.
        let mut stack = ItemStack::new("minecraft:trident", 1);
        raw(&mut stack, "minecraft:unrelated", 0);
        raw(&mut stack, "kinetic_weapox", 8);
        raw(&mut stack, "!:kinetic_weapon", 0);
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        assert!(!UseTiming::present_on_stack(&stack, true));
    }

    #[test]
    fn length_dispatch_never_misclassifies_a_colliding_key() {
        // Regression pin for the length-first dispatch in
        // `field_of` / `field_of_units` / `scan_patch` and the
        // delay-first fail-fast in `decode`: a key that merely
        // shares a known name's length (including one whose
        // discriminating unit selects a name it does not spell,
        // like `rangx` or `damage_conditionx`) is unknown at
        // every level on both inputs, so its malformed value is
        // ignored exactly as a flat match ignored it, while the
        // real fields beside it still decode.
        let expected = UseTiming {
            delay_ticks: 12,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: Some(UseDuration {
                max_duration_ticks: 40,
            }),
        };
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 12,
                "sound": {
                    "sound_id": "minecraft:item.spear.use",
                    "range": 16.0, "rangx": "bad", "sound_ix": "bad"
                },
                "damage_conditions": {
                    "max_duration_ticks": 40,
                    "min_speex": "bad",
                    "min_relative_speex": "bad",
                    "max_duration_tickx": "bad"
                },
                "sounx": "bad",
                "sound_ix": "bad",
                "hit_sounx": "bad",
                "delay_tickx": "bad",
                "forward_movemenx": "bad",
                "damage_conditionx": "bad",
                "max_duration_tickx": "bad",
                "dismount_conditionx": "bad",
                "knockback_conditionx": "bad",
                "contact_cooldown_tickx": "bad"
            })),
            Some(expected)
        );
        let bad = || Tag::String(JavaString::from("bad"));
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(12)),
                (
                    "sound",
                    compound(&[
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.use",
                            )),
                        ),
                        ("range", Tag::Float(16.0f32.to_bits())),
                        ("rangx", bad()),
                        ("sound_ix", bad()),
                    ]),
                ),
                (
                    "damage_conditions",
                    compound(&[
                        ("max_duration_ticks", Tag::Int(40)),
                        ("min_speex", bad()),
                        ("min_relative_speex", bad()),
                        ("max_duration_tickx", bad()),
                    ]),
                ),
                ("sounx", bad()),
                ("sound_ix", bad()),
                ("hit_sounx", bad()),
                ("delay_tickx", bad()),
                ("forward_movemenx", bad()),
                ("damage_conditionx", bad()),
                ("max_duration_tickx", bad()),
                ("dismount_conditionx", bad()),
                ("knockback_conditionx", bad()),
                ("contact_cooldown_tickx", bad()),
            ]))
            .timing(),
            Some(expected)
        );
        // The same for patch keys: every spelling length with a
        // wrong final letter is neither a value nor a removal,
        // and neither is a 15-byte key whose first byte selects
        // neither spelling sharing that length (`xkinetic_weapon`,
        // a namespaced 15-byte key), so the prototype stands
        // and nothing is present; the real bare value and bare
        // removal beside such keys still resolve.
        let prototype = UseTiming {
            delay_ticks: 10,
            ..expected
        };
        let colliding = [
            "kinetic_weapox",
            ":kinetic_weapox",
            "!kinetic_weapox",
            "xkinetic_weapon",
            "minecraft:xxxxx",
            "!:kinetic_weapox",
            "minecraft:kinetic_weapox",
            "!minecraft:kinetic_weapox",
        ];
        let mut stack = ItemStack::new("minecraft:trident", 1);
        for key in colliding {
            stack.data_mut().other.push((
                key.to_owned(),
                compound(&[("delay_ticks", Tag::Int(99))]),
            ));
        }
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype)),
            Some(prototype)
        );
        assert!(!UseTiming::present_on_stack(&stack, false));
        stack.data_mut().other.push((
            "kinetic_weapon".to_owned(),
            compound(&[("delay_ticks", Tag::Int(3))]),
        ));
        assert_eq!(
            UseTiming::of_stack(&stack, Some(prototype))
                .map(|t| t.delay_ticks),
            Some(3)
        );
        let mut stack = ItemStack::new("minecraft:trident", 1);
        for key in colliding {
            stack.data_mut().other.push((
                key.to_owned(),
                compound(&[("delay_ticks", Tag::Int(99))]),
            ));
        }
        stack
            .data_mut()
            .other
            .push(("!kinetic_weapon".to_owned(), compound(&[])));
        assert_eq!(UseTiming::of_stack(&stack, Some(prototype)), None);
        assert!(!UseTiming::present_on_stack(&stack, true));
        // Checking the delay before the sound scans changes no
        // verdict: each malformed half alone, and both together,
        // still fail the whole decode on both inputs.
        for value in [
            serde_json::json!({
                "delay_ticks": -1, "sound": "minecraft:item.spear.use"
            }),
            serde_json::json!({"delay_ticks": -1, "sound": 7}),
            serde_json::json!({"delay_ticks": 12, "sound": 7}),
            serde_json::json!({
                "delay_ticks": 12,
                "sound": {
                    "sound_id": "minecraft:item.spear.use",
                    "range": "far"
                }
            }),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        assert_eq!(
            KineticComponent::new(compound(&[
                ("delay_ticks", Tag::Int(-1)),
                (
                    "sound",
                    Tag::String(JavaString::from(
                        "minecraft:item.spear.use",
                    )),
                ),
            ]))
            .timing(),
            None
        );
    }

    #[test]
    fn json_field_dispatch_picks_one_candidate_per_shared_length() {
        // Regression pin for `field_of` picking its candidate by
        // the discriminating byte (as `field_of_units` already
        // did for NBT) instead of trying both names sharing a
        // length: each member of every shared-length pair must
        // still classify as itself — a malformed value under
        // either spelling fails the whole decode — while a
        // near-miss whose discriminating byte selects a name it
        // does not spell stays unknown and is ignored beside
        // the real fields.
        for value in [
            // 17 bytes: damage_conditions / damage_multiplier.
            serde_json::json!({"damage_conditions": {"min_speed": 1.5}}),
            serde_json::json!({"damage_multiplier": "bad"}),
            // 18 bytes, inside a condition:
            // min_relative_speed / max_duration_ticks.
            serde_json::json!({"damage_conditions": {
                "max_duration_ticks": 40, "min_relative_speed": "bad"
            }}),
            serde_json::json!({"damage_conditions": {
                "max_duration_tickx": 40
            }}),
            // 9 bytes: min_speed / hit_sound.
            serde_json::json!({"damage_conditions": {
                "max_duration_ticks": 40, "min_speed": "bad"
            }}),
            serde_json::json!({"hit_sound": 7}),
            // 5 bytes: range / sound.
            serde_json::json!({"sound": {
                "sound_id": "minecraft:item.spear.use", "range": "far"
            }}),
            serde_json::json!({"sound": 7}),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        // Near-misses selecting each candidate in turn are
        // unknown at their level, so the valid component beside
        // them still projects exactly.
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 12,
                "damage_conditionx": "bad",
                "damage_multipliex": "bad",
                "hit_sounx": "bad",
                "sounx": "bad",
                "sound": {
                    "sound_id": "minecraft:item.spear.use",
                    "range": 16.0, "rangx": "bad"
                },
                "damage_conditions": {
                    "max_duration_ticks": 40,
                    "min_speex": "bad",
                    "min_relative_speex": "bad",
                    "max_duration_tickx": "bad"
                }
            })),
            Some(UseTiming {
                delay_ticks: 12,
                dismount_conditions: None,
                knockback_conditions: None,
                damage_conditions: Some(UseDuration {
                    max_duration_ticks: 40
                }),
            })
        );
    }

    #[test]
    fn field_of_units_verifies_the_whole_candidate() {
        // Regression pin for verifying the picked candidate by
        // slice equality against its compile-time UTF-16 units
        // instead of zipping units against bytes: every known
        // name still classifies as itself, and a key differing
        // in any one unit — including the discriminating unit
        // that selects between a shared-length pair, which then
        // selects the other name it also does not spell — is
        // unknown, as are empty, truncated and extended keys.
        let known = [
            ("range", Field::Range),
            ("sound", Field::Sound),
            ("sound_id", Field::SoundId),
            ("min_speed", Field::MinSpeed),
            ("hit_sound", Field::HitSound),
            ("delay_ticks", Field::DelayTicks),
            ("forward_movement", Field::ForwardMovement),
            ("damage_conditions", Field::DamageConditions),
            ("damage_multiplier", Field::DamageMultiplier),
            ("min_relative_speed", Field::MinRelativeSpeed),
            ("max_duration_ticks", Field::MaxDurationTicks),
            ("dismount_conditions", Field::DismountConditions),
            ("knockback_conditions", Field::KnockbackConditions),
            (
                "contact_cooldown_ticks",
                Field::ContactCooldownTicks,
            ),
        ];
        for (name, field) in known {
            let units: Vec<u16> = name.encode_utf16().collect();
            assert!(field_of_units(&units) == field, "{name}");
            for index in 0..units.len() {
                let mut mutated = units.clone();
                mutated[index] = u16::from(b'x');
                assert!(
                    field_of_units(&mutated) == Field::Unknown,
                    "{name} mutated at {index}"
                );
            }
            assert!(
                field_of_units(&units[..units.len() - 1])
                    == Field::Unknown,
                "{name} truncated"
            );
            let mut extended = units;
            extended.push(u16::from(b'x'));
            assert!(
                field_of_units(&extended) == Field::Unknown,
                "{name} extended"
            );
        }
        assert!(field_of_units(&[]) == Field::Unknown);
    }

    #[test]
    fn cheap_malformed_fields_abort_the_pass_without_changing_verdicts() {
        // Regression pin for validating the scalar fields (and
        // a condition's required duration / speed thresholds /
        // an inline sound's range, plus the cheap nested shape
        // of a condition / sound / inline `sound_id`) as they
        // land and stopping the visit at once:
        // the early stop must change no verdict — a malformed
        // cheap field beside valid nested fields and unknown
        // entries still fails the whole decode, and the same
        // component with every cheap field valid still
        // projects — on both inputs.
        for value in [
            serde_json::json!({
                "delay_ticks": -1,
                "contact_cooldown_ticks": 10,
                "forward_movement": 0.9,
                "damage_multiplier": 2,
                "sound": "minecraft:item.spear.use",
                "damage_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "contact_cooldown_ticks": 0,
                "sound": "minecraft:item.spear.use",
                "damage_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "forward_movement": "far",
                "sound": "minecraft:item.spear.use",
                "damage_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "damage_multiplier": true,
                "sound": "minecraft:item.spear.use",
                "damage_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            // Malformed speed threshold / inline range, each
            // beside unknown entries the visit no longer scans.
            serde_json::json!({
                "delay_ticks": 10,
                "damage_conditions": {
                    "max_duration_ticks": 40,
                    "min_speed": "fast",
                    "zzz_unknown": [1, 2, 3]
                }
            }),
            // Malformed required duration (negative, then
            // non-numeric), validated as it lands beside a
            // valid speed threshold and unknown entries.
            serde_json::json!({
                "delay_ticks": 10,
                "damage_conditions": {
                    "max_duration_ticks": -40,
                    "min_speed": 0.5,
                    "zzz_unknown": [1, 2, 3]
                }
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "damage_conditions": {
                    "max_duration_ticks": "long",
                    "min_relative_speed": 0.5,
                    "zzz_unknown": [1, 2, 3]
                }
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {
                    "sound_id": "minecraft:item.spear.use",
                    "range": "far",
                    "zzz_unknown": [1, 2, 3]
                }
            }),
            // Malformed nested shape (a condition that is not
            // an object, a sound in neither form, a non-string
            // inline `sound_id`), each beside valid nested
            // fields and unknown entries the pass no longer
            // scans; a JSON null in any of these slots still
            // reads as absent, pinned by the valid cases in
            // the sound/condition tests above.
            serde_json::json!({
                "delay_ticks": 10,
                "damage_conditions": 7,
                "sound": "minecraft:item.spear.use",
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "knockback_conditions": "soon",
                "dismount_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "sound": 7,
                "damage_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "hit_sound": ["minecraft:item.spear.hit"],
                "damage_conditions": {"max_duration_ticks": 40},
                "zzz_unknown": [1, 2, 3]
            }),
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {
                    "sound_id": 7,
                    "range": 16.0,
                    "zzz_unknown": [1, 2, 3]
                },
                "damage_conditions": {"max_duration_ticks": 40}
            }),
            // A null inline `sound_id` reads as absent, and
            // the inline form requires one: still malformed,
            // by absence rather than by shape.
            serde_json::json!({
                "delay_ticks": 10,
                "sound": {"sound_id": null, "range": 16.0}
            }),
        ] {
            assert_eq!(UseTiming::from_json(&value), None, "{value}");
        }
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "delay_ticks": 10,
                "contact_cooldown_ticks": 10,
                "forward_movement": 0.9,
                "damage_multiplier": 2,
                "sound": {
                    "sound_id": "minecraft:item.spear.use",
                    "range": 16.0,
                    "zzz_unknown": [1, 2, 3]
                },
                "damage_conditions": {
                    "max_duration_ticks": 40,
                    "min_speed": 0.5,
                    "zzz_unknown": [1, 2, 3]
                },
                "zzz_unknown": [1, 2, 3]
            }))
            .map(|t| t.delay_ticks),
            Some(10)
        );
        // The NBT arm aborts the same way: each malformed cheap
        // field fails beside valid nested fields and an unknown
        // entry sorted after it, and the valid component
        // projects.
        let unknown = || ("zzz_unknown", Tag::Int(1));
        for component in [
            compound(&[
                ("delay_ticks", Tag::Int(-1)),
                (
                    "damage_conditions",
                    compound(&[("max_duration_ticks", Tag::Int(40))]),
                ),
                unknown(),
            ]),
            compound(&[
                ("contact_cooldown_ticks", Tag::Int(0)),
                ("delay_ticks", Tag::Int(10)),
                unknown(),
            ]),
            compound(&[
                ("delay_ticks", Tag::Int(10)),
                (
                    "forward_movement",
                    Tag::String(JavaString::from("far")),
                ),
                unknown(),
            ]),
            compound(&[
                (
                    "damage_conditions",
                    compound(&[
                        ("max_duration_ticks", Tag::Int(40)),
                        (
                            "min_relative_speed",
                            Tag::String(JavaString::from("fast")),
                        ),
                        unknown(),
                    ]),
                ),
                ("delay_ticks", Tag::Int(10)),
            ]),
            compound(&[
                (
                    "damage_conditions",
                    compound(&[
                        (
                            "max_duration_ticks",
                            Tag::String(JavaString::from("long")),
                        ),
                        ("min_speed", Tag::Double(0.5f64.to_bits())),
                        unknown(),
                    ]),
                ),
                ("delay_ticks", Tag::Int(10)),
            ]),
            compound(&[
                ("delay_ticks", Tag::Int(10)),
                (
                    "sound",
                    compound(&[
                        ("range", Tag::Float(f32::NAN.to_bits())),
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.use",
                            )),
                        ),
                        unknown(),
                    ]),
                ),
            ]),
            // Malformed nested shape on the NBT arm too: a
            // condition that is not a compound, a sound in
            // neither form, and a non-string inline
            // `sound_id`, each beside valid fields and an
            // unknown entry sorted after it.
            compound(&[
                ("damage_conditions", Tag::Int(7)),
                ("delay_ticks", Tag::Int(10)),
                unknown(),
            ]),
            compound(&[
                ("delay_ticks", Tag::Int(10)),
                ("hit_sound", Tag::List(Vec::new())),
                unknown(),
            ]),
            compound(&[
                ("delay_ticks", Tag::Int(10)),
                (
                    "sound",
                    compound(&[
                        ("sound_id", Tag::Int(7)),
                        unknown(),
                    ]),
                ),
                unknown(),
            ]),
        ] {
            assert_eq!(KineticComponent::new(component).timing(), None);
        }
        assert_eq!(
            KineticComponent::new(compound(&[
                ("contact_cooldown_ticks", Tag::Int(10)),
                ("delay_ticks", Tag::Int(10)),
                ("forward_movement", Tag::Double(0.9f64.to_bits())),
                (
                    "sound",
                    compound(&[
                        ("range", Tag::Float(16.0f32.to_bits())),
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.use",
                            )),
                        ),
                        unknown(),
                    ]),
                ),
                unknown(),
            ]))
            .timing()
            .map(|t| t.delay_ticks),
            Some(10)
        );
    }

    #[test]
    fn phase_ticks_match_horizon_use_params() {
        // Iron-spear-shaped timing: delay 12, dismount 50,
        // knockback 135, damage 225 ticks.
        let timing = UseTiming {
            delay_ticks: 12,
            dismount_conditions: Some(UseDuration {
                max_duration_ticks: 50,
            }),
            knockback_conditions: Some(UseDuration {
                max_duration_ticks: 135,
            }),
            damage_conditions: Some(UseDuration {
                max_duration_ticks: 225,
            }),
        };
        assert_eq!(
            timing.phase_ticks(),
            UsePhaseTicks {
                finish_raising: 12,
                start_swaying: 42,
                finish_swaying: 62,
                start_lowering: 107,
                finish_lowering: 147,
                start_raising_back: 232,
                finish_raising_back: 237,
            }
        );
        // An absent condition contributes 0, so its phase finishes
        // at the delay tick and starts its fixed lead before it.
        let bare = UseTiming {
            delay_ticks: 15,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
        };
        assert_eq!(
            bare.phase_ticks(),
            UsePhaseTicks {
                finish_raising: 15,
                start_swaying: -5,
                finish_swaying: 15,
                start_lowering: -25,
                finish_lowering: 15,
                start_raising_back: 10,
                finish_raising_back: 15,
            }
        );
        // Java int arithmetic wraps: maximal delay plus maximal
        // dismount duration wraps finish-swaying to -2 (Horizon's
        // own UseParams test case), never saturates.
        let maximal = UseTiming {
            delay_ticks: i32::MAX,
            dismount_conditions: Some(UseDuration {
                max_duration_ticks: i32::MAX,
            }),
            knockback_conditions: None,
            damage_conditions: None,
        };
        let phases = maximal.phase_ticks();
        assert_eq!(phases.finish_swaying, -2);
        assert_eq!(phases.start_swaying, -22);
    }

    #[test]
    fn use_params_match_horizon_spear_animations() {
        // Same iron-spear-shaped timing as the phase test: raise by
        // 12, sway 42..62, lower (time-20) 107..147, raise back
        // 232..237.
        let timing = UseTiming {
            delay_ticks: 12,
            dismount_conditions: Some(UseDuration {
                max_duration_ticks: 50,
            }),
            knockback_conditions: Some(UseDuration {
                max_duration_ticks: 135,
            }),
            damage_conditions: Some(UseDuration {
                max_duration_ticks: 225,
            }),
        };
        let at = |time: f32| timing.use_params(time);
        // Nothing has started at time 0; sway intensity is 0, so the
        // sway oscillators are silent however the sine table reads.
        let start = at(0.0);
        assert_eq!(
            (start.raise, start.sway, start.lower, start.raise_back),
            (0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            (start.sway_intensity, start.sway_slow, start.sway_fast),
            (0.0, 0.0, 0.0)
        );
        // Raising finishes at the delay tick, all three raise
        // sub-progresses with it; sway has not started yet.
        let raised = at(12.0);
        assert_eq!(
            (
                raised.raise,
                raised.raise_start,
                raised.raise_middle,
                raised.raise_end,
                raised.sway
            ),
            (1.0, 1.0, 1.0, 1.0, 0.0)
        );
        // Half-raised splits across the sub-progress windows:
        // 0.5 is past raise_start, at raise_middle's start.
        let half = at(6.0);
        assert_eq!(
            (half.raise, half.raise_start, half.raise_middle, half.raise_end),
            (0.5, 1.0, 0.0, 0.0)
        );
        // Swaying finishes at 62 with full intensity 2 (raise-back
        // still 0); the oscillators are bounded by that intensity.
        let swaying = at(62.0);
        assert_eq!((swaying.sway, swaying.sway_intensity), (1.0, 2.0));
        assert!(swaying.sway_slow.abs() <= 2.0 && swaying.sway_fast.abs() <= 2.0);
        // Lowering midpoint: progress(147-20, 107, 147) = 0.5,
        // in_out_elastic(0.5) = 0.5, out_cubic(0.5) = 0.875.
        assert!((at(147.0).lower - 0.875).abs() < 1e-6);
        // Raising back finishes at 237: lower and raise_back are 1
        // and the sway intensity cancels back to 0.
        let done = at(237.0);
        assert_eq!(
            (done.lower, done.raise_back, done.sway_intensity),
            (1.0, 1.0, 0.0)
        );
        assert_eq!((done.sway_slow, done.sway_fast), (0.0, 0.0));
        // A zero delay raises instantly past time 0 (progress over a
        // zero-width window), exactly as Horizon's division does;
        // NaN time stays NaN through Mth.clamp.
        let instant = UseTiming {
            delay_ticks: 0,
            ..timing
        };
        assert_eq!(instant.use_params(1.0).raise, 1.0);
        assert!(timing.use_params(f32::NAN).raise.is_nan());
    }

    #[test]
    fn nbt_visit_stops_past_s_without_changing_verdicts() {
        // Regression pin for the NBT visit stopping at the first
        // key whose first unit is past `s` (the compound is a
        // `BTreeMap` in unit order and no known field name at
        // any level starts past `s`): the `s`-starting known
        // fields (`sound`, inline `sound_id`) and every earlier
        // field beside an unknown `t`–`z`/non-ASCII tail must
        // still be read — valid ones projecting, malformed
        // ones failing the whole decode — at the top level, in
        // a condition, and in an inline sound alike. The JSON
        // arm keeps scanning whatever its map order, so an
        // unknown entry written before the real fields there
        // still decodes.
        let expected = UseTiming {
            delay_ticks: 12,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: Some(UseDuration {
                max_duration_ticks: 40,
            }),
        };
        let bad = || Tag::String(JavaString::from("bad"));
        assert_eq!(
            KineticComponent::new(compound(&[
                ("", bad()),
                ("delay_ticks", Tag::Int(12)),
                (
                    "damage_conditions",
                    compound(&[
                        ("max_duration_ticks", Tag::Int(40)),
                        ("min_speed", Tag::Double(0.5f64.to_bits())),
                        ("zzz_unknown", bad()),
                    ]),
                ),
                (
                    "sound",
                    compound(&[
                        (
                            "sound_id",
                            Tag::String(JavaString::from(
                                "minecraft:item.spear.use",
                            )),
                        ),
                        ("zzz_unknown", bad()),
                    ]),
                ),
                ("sword", bad()),
                ("zzz_unknown", bad()),
                ("\u{e9}unknown", bad()),
            ]))
            .timing(),
            Some(expected)
        );
        // A malformed `s`-starting field before the tail still
        // fails, as does a malformed condition threshold; the
        // tail cannot revive either.
        for component in [
            compound(&[
                ("delay_ticks", Tag::Int(12)),
                ("sound", Tag::Int(7)),
                ("zzz_unknown", bad()),
            ]),
            compound(&[
                (
                    "damage_conditions",
                    compound(&[
                        ("max_duration_ticks", Tag::Int(40)),
                        ("min_speed", bad()),
                        ("zzz_unknown", bad()),
                    ]),
                ),
                ("delay_ticks", Tag::Int(12)),
                ("zzz_unknown", bad()),
            ]),
            compound(&[
                ("delay_ticks", Tag::Int(12)),
                (
                    "sound",
                    compound(&[
                        ("sound_id", Tag::Int(7)),
                        ("zzz_unknown", bad()),
                    ]),
                ),
                ("zzz_unknown", bad()),
            ]),
        ] {
            assert_eq!(KineticComponent::new(component).timing(), None);
        }
        assert_eq!(
            UseTiming::from_json(&serde_json::json!({
                "zzz_unknown": "bad",
                "delay_ticks": 12,
                "damage_conditions": {
                    "zzz_unknown": "bad",
                    "max_duration_ticks": 40
                }
            })),
            Some(expected)
        );
    }
}

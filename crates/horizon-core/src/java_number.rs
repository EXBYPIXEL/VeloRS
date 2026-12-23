//! Java's floating-point spelling, shared by SNBT and JSON numeric conversions.
//!
//! Decimal selection follows the public Java 25 `Double.toString` and
//! `Float.toString` contracts: choose the closest shortest round-trip decimal
//! (considering both one and two digits when one suffices), breaking ties with
//! an even significand. No Java runtime implementation source is used.
//!
//! Bedrock status: live in production; every public formatter below has a
//! production caller outside this crate, so none can be demoted to
//! `pub(crate)`/`cfg(test)` without breaking those callers (verified by
//! grep over `src/` and `crates/`, excluding this file's tests):
//! - `double_to_string` / `float_to_string`: `src/commands.rs`
//!   (`/worldborder`, `/tick rate`, `/attribute`, `/data` Health),
//!   `crates/horizon-world/src/{datafix/dynamic,datafix/json,snbt_text}.rs`,
//!   `crates/horizon-command/src/{args,component}.rs`, and
//!   `crates/horizon-client-core/src/snbt.rs`; `double_to_string` also
//!   `crates/horizon-gameplay/src/commands/worldborder.rs`;
//!   `float_to_string` also
//!   `crates/horizon-core/src/json_nbt.rs` (plugin boundary via
//!   `src/plugins.rs`), `crates/horizon-gameplay/src/commands/time.rs`,
//!   `crates/horizon-items/src/item_data/component_values.rs`, and
//!   `crates/horizon-command/src/item.rs`.
//! - `format_fixed`: `src/commands.rs` (`/worldborder` get/set),
//!   `crates/horizon-gameplay/src/commands/{profiler,worldborder}.rs`, and
//!   `crates/horizon-client-lib/src/data_cmd.rs`, matching Horizon's
//!   `%.0f`/`%.1f`/`%.2f` spellings.
//! - `format_fixed2`: `src/commands.rs` (`/worldborder` center/damage) and
//!   `crates/horizon-client-lib/src/clock.rs`.
//! - `format_fixed_f32`: `crates/horizon-gameplay/src/commands/misc.rs`
//!   (Horizon's `/tick rate` `%.1f` on a Java `float`); Java's `Formatter`
//!   widens a `Float` to `double` before rounding, so that path deliberately
//!   shares the `double` digits rather than the float's shortest decimal.
//! The former local duplicate (`fmt_g`, Python `%g` in `src/commands.rs`) was
//! deleted in the same change; this module is the single owner of Java
//! floating-point spelling for those outputs. It is not yet the owner of
//! every fixed-precision spelling in the tree: `src/commands.rs` still has
//! production Rust `{:.1}`/`{:.2}` formats (TPS/MSPT, teleport, rotation,
//! bossbar) that round the exact binary value half-even instead of Java's
//! shortest-decimal half-up. Routing those through `format_fixed` is a
//! caller-side (integrator-owned) change, not done here. Likewise
//! `crates/horizon-world/src/worldgen/material_condition/codec.rs` still
//! spells Gson non-finite thresholds (`NaN`/`Infinity`) and finite values
//! via `serde_json` locally; that is a JSON codec spelling, not a
//! `Double.toString`/`%f` caller, and routing it here is that module's
//! integrator decision. Re-export shape: only `pub mod java_number` in
//! `crates/horizon-core/src/lib.rs`; no `pub use` re-export exists.

use std::fmt::{self, Write};

// Scientific f64 text needs at most 24 ASCII bytes, including a sign.
struct NumberBuffer {
    bytes: [u8; 32],
    len: usize,
}

impl NumberBuffer {
    fn new() -> Self {
        Self {
            bytes: [0; 32],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("numeric formatting is ASCII")
    }
}

impl Write for NumberBuffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len + text.len();
        let destination = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
        destination.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// One grid step from a scientific candidate to the adjacent decimal with
/// the same digit count, written as scientific text. Returns false only
/// for a step below zero, which a nonzero candidate never does.
fn neighbour_text(candidate: &str, delta: i64, out: &mut NumberBuffer) -> bool {
    let (mantissa, exponent) = candidate.split_once('e').expect("scientific notation");
    let mut significand: i64 = 0;
    let mut digits = 0i32;
    for digit in mantissa.bytes().filter(u8::is_ascii_digit) {
        significand = significand * 10 + i64::from(digit - b'0');
        digits += 1;
    }
    let mut stepped = significand + delta;
    let mut exponent_adjust = 0;
    if delta < 0 && significand == 10i64.pow((digits - 1) as u32) {
        // Stepping the significand alone (1000 - 1 = 999, rendered
        // 9.99e4 for 1.000e5) jumps ten grid steps: the adjacent
        // same-digit-count decimal below a power of ten is all nines at
        // one exponent lower (9.999e4), because the grid below the power
        // is ten times finer than the grid above it.
        stepped = 10i64.pow(digits as u32) - 1;
        exponent_adjust = -1;
    }
    if stepped <= 0 {
        return false;
    }
    // Decimal digits of the stepped significand, least significant first.
    let mut reversed = [0u8; 20];
    let mut len = 0usize;
    let mut rest = stepped as u64;
    while rest > 0 {
        reversed[len] = b'0' + (rest % 10) as u8;
        rest /= 10;
        len += 1;
    }
    // The candidate is significand * 10^(exponent - digits + 1); keep that
    // scale, renormalising the exponent to the stepped digit count (which
    // differs when stepping up across a power of ten: 9999 + 1 is
    // 1.0000 at one exponent higher, the same value as 1.000 there).
    let exponent: i32 = exponent.parse().expect("scientific exponent");
    let exponent = exponent - digits + len as i32 + exponent_adjust;
    out.bytes[0] = reversed[len - 1];
    out.bytes[1] = b'.';
    out.len = 2;
    if len == 1 {
        out.bytes[out.len] = b'0';
        out.len += 1;
    } else {
        for i in (0..len - 1).rev() {
            out.bytes[out.len] = reversed[i];
            out.len += 1;
        }
    }
    write!(out, "e{exponent}").expect("scientific text fits");
    true
}

/// Whether two scientific texts name the same decimal, ignoring trailing
/// significand zeros (`1.0e5` versus Rust's shortest `1e5`). Both texts come
/// from Rust's float formatting, so their exponents share one spelling.
fn same_decimal(a: &str, b: &str) -> bool {
    fn normalized(text: &str) -> (&str, &str) {
        let (mantissa, exponent) = text.split_once('e').expect("scientific notation");
        // A mantissa without a point is a single nonzero digit (or zero);
        // trimming zeros from it would erase it, so only trim past a point.
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        (mantissa, exponent)
    }
    normalized(a) == normalized(b)
}

/// Significand digits (trailing zeros stripped) and exponent of a
/// scientific text.
fn decimal_digits(selected: &str) -> (NumberBuffer, i32) {
    let (mantissa, exponent) = selected.split_once('e').expect("scientific notation");
    let mut digits = NumberBuffer::new();
    for digit in mantissa.bytes().filter(u8::is_ascii_digit) {
        digits.bytes[digits.len] = digit;
        digits.len += 1;
    }
    while digits.len > 1 && digits.bytes[digits.len - 1] == b'0' {
        digits.len -= 1;
    }
    (digits, exponent.parse().expect("scientific exponent"))
}

/// Java selects the decimal before either rendering it or rounding to a fixed precision.
///
/// `exact_grid_limit` is the largest shortest-digit count for which a
/// normal value's shortest text is provably already Java's choice, so the
/// explicit-precision formatting below (a second exact decimal conversion
/// on every SNBT/JSON/command number) can be skipped: the shortest text
/// round-trips, putting it within half an ulp of the value (relative
/// distance at most 2^-53 for `f64`, 2^-24 for `f32`), while half a grid
/// step at `m` digits is a relative distance above 0.5 * 10^-m. For
/// `m <= 15` (`f64`) or `m <= 6` (`f32`) the former is strictly smaller,
/// so the shortest text is the unique closest grid point and therefore
/// the closest round-tripping one Java selects, with no tie to break.
/// Callers pass 0 for subnormals (whose relative ulp is far larger) and
/// the one-digit case still takes the slow path, since Java considers
/// two digits there.
fn nearest_decimal(
    value: f64,
    shortest: &str,
    exact_grid_limit: usize,
    mut round_trips: impl FnMut(&str) -> bool,
) -> (NumberBuffer, i32) {
    let mantissa = shortest.split_once('e').expect("scientific notation").0;
    let length = mantissa.bytes().filter(u8::is_ascii_digit).count();
    if (2..=exact_grid_limit).contains(&length) {
        return decimal_digits(shortest);
    }
    let precision = length.max(2) - 1;
    let mut nearest = NumberBuffer::new();
    // Explicit precision rounds the exact binary value, with ties to even;
    // Rust's shortest formatting can instead choose the odd upper candidate.
    write!(&mut nearest, "{value:.precision$e}").expect("scientific text fits");
    let candidate = nearest.as_str();
    // The nearest grid point usually round-trips, but not by construction:
    // at normal powers of two the round-trip interval is asymmetric, and a
    // candidate landing exactly on an interval endpoint parses to the
    // even-mantissa neighbour, which need not be this value. Java's chosen
    // decimal is the closest grid point that does round-trip, so verify
    // instead of trusting the symmetric-interval argument. When the nearest
    // point fails, the round-trip interval lies entirely on one side of it,
    // so exactly one adjacent grid point can be that closest choice; take
    // it rather than falling back to Rust's shortest text, whose closeness
    // among shortest decimals this contract must not silently rely on (and
    // which, in the one-digit case, is a coarser grid than Java's two).
    // The shortest text remains only as a defensive fallback. In the common
    // case the candidate is that very decimal (modulo a trailing zero), and
    // Rust's shortest text round-trips by construction, so skip re-parsing
    // it on every SNBT/JSON/command number; only a candidate that differs
    // from the shortest text needs the parse verification above.
    let mut neighbour = NumberBuffer::new();
    let selected = if same_decimal(candidate, shortest) || round_trips(candidate) {
        candidate
    } else if neighbour_text(candidate, 1, &mut neighbour) && round_trips(neighbour.as_str()) {
        neighbour.as_str()
    } else {
        neighbour = NumberBuffer::new();
        if neighbour_text(candidate, -1, &mut neighbour) && round_trips(neighbour.as_str()) {
            neighbour.as_str()
        } else {
            shortest
        }
    };
    decimal_digits(selected)
}

fn double_decimal(magnitude: f64) -> (NumberBuffer, i32) {
    let mut shortest = NumberBuffer::new();
    write!(&mut shortest, "{magnitude:e}").expect("scientific text fits");
    let exact_grid_limit = if magnitude >= f64::MIN_POSITIVE { 15 } else { 0 };
    nearest_decimal(magnitude, shortest.as_str(), exact_grid_limit, |text| {
        text.parse::<f64>().is_ok_and(|parsed| parsed == magnitude)
    })
}

fn float_decimal(magnitude: f32) -> (NumberBuffer, i32) {
    let mut shortest = NumberBuffer::new();
    write!(&mut shortest, "{magnitude:e}").expect("scientific text fits");
    let exact_grid_limit = if magnitude >= f32::MIN_POSITIVE { 6 } else { 0 };
    nearest_decimal(
        f64::from(magnitude),
        shortest.as_str(),
        exact_grid_limit,
        |text| text.parse::<f32>().is_ok_and(|parsed| parsed == magnitude),
    )
}

fn render(negative: bool, digits: &str, exponent: i32) -> String {
    let mut out = String::with_capacity(24);
    if negative {
        out.push('-');
    }
    let digits = if digits.is_empty() { "0" } else { digits };
    if (-3..7).contains(&exponent) {
        if exponent >= 0 {
            let int_len = exponent as usize + 1;
            if digits.len() <= int_len {
                out.push_str(digits);
                out.extend(std::iter::repeat_n('0', int_len - digits.len()));
                out.push_str(".0");
            } else {
                out.push_str(&digits[..int_len]);
                out.push('.');
                out.push_str(&digits[int_len..]);
            }
        } else {
            out.push_str("0.");
            out.extend(std::iter::repeat_n('0', (-exponent - 1) as usize));
            out.push_str(digits);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        if digits.len() > 1 {
            out.push_str(&digits[1..]);
        } else {
            out.push('0');
        }
        out.push('E');
        write!(&mut out, "{exponent}").expect("writing to a string");
    }
    out
}

/// Java spelling of a non-finite value, shared by `Double.toString`,
/// `Float.toString`, and `Formatter` `%f` (all three spell them alike).
fn non_finite_text(is_nan: bool, is_infinite: bool, negative: bool) -> Option<&'static str> {
    if is_nan {
        Some("NaN")
    } else if is_infinite {
        Some(if negative { "-Infinity" } else { "Infinity" })
    } else {
        None
    }
}

/// `Double.toString`/`Float.toString` spelling of a signed zero.
fn signed_zero_text(negative: bool) -> &'static str {
    if negative {
        "-0.0"
    } else {
        "0.0"
    }
}

/// Decimal digits of `value`, least significant first; returns the count.
fn reversed_digits(mut value: u64, reversed: &mut [u8; 20]) -> usize {
    let mut len = 0usize;
    loop {
        reversed[len] = b'0' + (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    len
}

/// Spelling of an integral magnitude below `limit`, without the shortest
/// decimal conversion. Production numbers are very often integral (tick
/// rate 20.0, worldborder sizes, health), and for them that conversion --
/// the expensive part of every formatter here -- is pure waste: below
/// 10^15 the selected decimal is the integer itself (its trailing-zero
/// stripped form round-trips exactly, so the minimal digit count never
/// reaches a fractional grid step, and the chosen decimal sits within
/// half an ulp -- under 0.1 there -- of the integer, hence equals it),
/// so `%.<n>f` is the integer digits plus a zero fraction. The
/// `toString` callers pass a 10^7 limit instead, Java's plain/scientific
/// boundary, with one forced fraction digit.
fn integral_text(negative: bool, magnitude: f64, limit: f64, decimals: usize) -> Option<String> {
    if magnitude >= limit || magnitude.trunc() != magnitude {
        return None;
    }
    let mut reversed = [0u8; 20];
    let len = reversed_digits(magnitude as u64, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    if decimals > 0 {
        out.push('.');
        out.extend(std::iter::repeat_n('0', decimals));
    }
    Some(out)
}

/// Spelling of a half-integral magnitude (`k + 0.5`) below `limit`,
/// without the shortest-decimal conversion, for the same reason as
/// `integral_text`: health and coordinates are very often exact halves,
/// and for them that conversion is pure waste. The selected decimal is
/// the value itself: it round-trips exactly, no shorter decimal does
/// (a shorter one is an integer multiple of a grid step of at least 1,
/// hence at least 0.5 away, while half an ulp below either caller's
/// limit is under 0.1 -- for a widened `float` below 10^7 a half value
/// is at most 8388607.5, where half an ulp is 0.25), and on its own
/// digit grid the value sits exactly on a grid point, so it is the
/// unique closest choice. `%.0f` therefore rounds it up (away from
/// zero, the sign being separate), and `%.<n>f`/`toString` spell the
/// `.5` followed by zero padding.
fn half_text(negative: bool, magnitude: f64, limit: f64, decimals: usize) -> Option<String> {
    if !(magnitude < limit) {
        return None;
    }
    // Below either limit the doubled value is under 2 * 10^15 < 2^53, so
    // the integer cast and back-conversion are exact; an odd result that
    // round-trips is precisely a half-integral magnitude. This avoids a
    // `trunc`/`fmod` pair on every non-half value that reaches here.
    let doubled = magnitude * 2.0;
    let doubled_int = doubled as u64;
    if doubled_int % 2 == 0 || doubled != doubled_int as f64 {
        return None;
    }
    let integer_part = doubled_int / 2;
    let shown = if decimals == 0 {
        integer_part + 1
    } else {
        integer_part
    };
    let mut reversed = [0u8; 20];
    let len = reversed_digits(shown, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    if decimals > 0 {
        out.push_str(".5");
        out.extend(std::iter::repeat_n('0', decimals - 1));
    }
    Some(out)
}

/// Spelling of a quarter-integral magnitude (`k + 0.25` / `k + 0.75`)
/// below `limit`, without the shortest-decimal conversion, for the same
/// reason as `integral_text`: coordinates and health land on quarters
/// often enough that the conversion is pure waste for them. The selected
/// decimal is the value itself provided half an ulp is under 0.05: the
/// exact decimal's last digit is the hundredths place, so any shorter
/// decimal is a multiple of 0.1 at least 0.05 away and cannot round-trip,
/// while on its own digit grid the value sits exactly on a grid point.
/// Each caller picks its limit from that condition: the plain/scientific
/// boundary 10^7 for `Double.toString`, 2^20 for `Float.toString`
/// (spacing below it is at most 1/16; at 2^20 spacing is 1/8 and the
/// Java spelling of 1048576.25f is the shorter 1048576.2), and 2^49 for
/// `%.<n>f` on a `double` (spacing below it is at most 1/16; at 2^49
/// the selected decimal of 562949953421312.25 is ...312.2, not the exact
/// value). `%.0f` rounds .75 up and .25 down, `%.1f` spells .3/.8, and
/// `%.<n>f` for `n >= 2` (including `toString`, which passes 2) spells
/// .25/.75 plus zero padding.
fn quarter_text(negative: bool, magnitude: f64, limit: f64, decimals: usize) -> Option<String> {
    if !(magnitude < limit) {
        return None;
    }
    // Below the largest caller's limit the quadrupled value is under
    // 2^51 < 2^53, so the integer cast and back-conversion are exact; an
    // odd result that round-trips is precisely a quarter-integral (not
    // half-integral) magnitude.
    let quadrupled = magnitude * 4.0;
    let quadrupled_int = quadrupled as u64;
    if quadrupled_int % 2 == 0 || quadrupled != quadrupled_int as f64 {
        return None;
    }
    let integer_part = quadrupled_int / 4;
    let three_quarters = quadrupled_int % 4 == 3;
    let shown = if decimals == 0 && three_quarters {
        integer_part + 1
    } else {
        integer_part
    };
    let mut reversed = [0u8; 20];
    let len = reversed_digits(shown, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    if decimals == 1 {
        out.push('.');
        out.push(if three_quarters { '8' } else { '3' });
    } else if decimals >= 2 {
        out.push_str(if three_quarters { ".75" } else { ".25" });
        out.extend(std::iter::repeat_n('0', decimals - 2));
    }
    Some(out)
}

/// Spelling of an eighth-integral magnitude (`k + 0.125` / `0.375` /
/// `0.625` / `0.875`) below `limit`, without the shortest-decimal
/// conversion, for the same reason as `integral_text`: coordinates land
/// on eighths often enough that the conversion is pure waste for them.
/// The selected decimal is the value itself provided half an ulp is
/// under 0.005: the exact decimal's last digit is the thousandths
/// place, so any shorter decimal is a multiple of 0.01 at least 0.005
/// away and cannot round-trip, while on its own digit grid the value
/// sits exactly on a grid point. Each caller picks its limit from that
/// condition: the plain/scientific boundary 10^7 for `Double.toString`,
/// 2^17 for `Float.toString` (spacing below it is at most 1/128; at
/// 2^17 spacing is 1/64 and the Java spelling of 131072.125f is the
/// shorter 131072.12), and 2^46 for `%.<n>f` on a `double` (spacing
/// below it is at most 1/128; at 2^46 the selected decimal of
/// 70368744177664.125 is ...664.12, not the exact value). `%.0f` rounds
/// .625/.875 up and .125/.375 down, `%.1f` spells .1/.4/.6/.9, `%.2f`
/// spells .13/.38/.63/.88 (half-up on the thousandths 5), and
/// `%.<n>f` for `n >= 3` (including `toString`, which passes 3) spells
/// the exact eighth plus zero padding.
fn eighth_text(negative: bool, magnitude: f64, limit: f64, decimals: usize) -> Option<String> {
    if !(magnitude < limit) {
        return None;
    }
    // Below the largest caller's limit the octupled value is under
    // 2^49 < 2^53, so the integer cast and back-conversion are exact; an
    // odd result that round-trips is precisely an eighth-integral (not
    // quarter-integral) magnitude.
    let octupled = magnitude * 8.0;
    let octupled_int = octupled as u64;
    if octupled_int % 2 == 0 || octupled != octupled_int as f64 {
        return None;
    }
    let integer_part = octupled_int / 8;
    // Odd numerator of the eighth: 1, 3, 5, or 7.
    let numerator = octupled_int % 8;
    let shown = if decimals == 0 && numerator >= 5 {
        integer_part + 1
    } else {
        integer_part
    };
    let mut reversed = [0u8; 20];
    let len = reversed_digits(shown, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    match decimals {
        0 => {}
        1 => {
            out.push('.');
            out.push(match numerator {
                1 => '1',
                3 => '4',
                5 => '6',
                _ => '9',
            });
        }
        2 => out.push_str(match numerator {
            1 => ".13",
            3 => ".38",
            5 => ".63",
            _ => ".88",
        }),
        _ => {
            out.push_str(match numerator {
                1 => ".125",
                3 => ".375",
                5 => ".625",
                _ => ".875",
            });
            out.extend(std::iter::repeat_n('0', decimals - 3));
        }
    }
    Some(out)
}

/// Spelling of a sixteenth-integral magnitude (`k + n/16`, odd `n`)
/// below `limit`, without the shortest-decimal conversion, for the same
/// reason as `integral_text`: coordinates land on sixteenths often
/// enough that the conversion is pure waste for them. The selected
/// decimal is the value itself provided half an ulp is under 0.0005:
/// the exact decimal's last digit is the ten-thousandths place, so any
/// shorter decimal is a multiple of 0.001 at least 0.0005 away and
/// cannot round-trip, while on its own digit grid the value sits
/// exactly on a grid point. Each caller picks its limit from that
/// condition: the plain/scientific boundary 10^7 for `Double.toString`,
/// 2^14 for `Float.toString` (spacing below it is at most 1/1024; at
/// 2^14 spacing is 1/512 and the Java spelling of 16384.0625f is the
/// shorter 16384.062), and 2^43 for `%.<n>f` on a `double` (spacing
/// below it is at most 1/1024; at 2^43 the selected decimal of
/// 8796093022208.0625 is ...208.062, not the exact value). `%.0f`
/// rounds .5625 and up, `%.1f`/`%.2f`/`%.3f` spell the half-up
/// roundings tabulated below, and `%.<n>f` for `n >= 4` (including
/// `toString`, which passes 4) spells the exact sixteenth plus zero
/// padding.
fn sixteenth_text(negative: bool, magnitude: f64, limit: f64, decimals: usize) -> Option<String> {
    if !(magnitude < limit) {
        return None;
    }
    // Below the largest caller's limit the scaled value is under
    // 2^47 < 2^53, so the integer cast and back-conversion are exact;
    // an odd result that round-trips is precisely a sixteenth-integral
    // (not eighth-integral) magnitude.
    let scaled = magnitude * 16.0;
    let scaled_int = scaled as u64;
    if scaled_int % 2 == 0 || scaled != scaled_int as f64 {
        return None;
    }
    let integer_part = scaled_int / 16;
    // Odd numerator of the sixteenth: 1, 3, 5, ..., 15.
    let numerator = scaled_int % 16;
    let shown = if decimals == 0 && numerator >= 9 {
        integer_part + 1
    } else {
        integer_part
    };
    let mut reversed = [0u8; 20];
    let len = reversed_digits(shown, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    match decimals {
        0 => {}
        1 => {
            out.push('.');
            out.push(match numerator {
                1 => '1',
                3 => '2',
                5 => '3',
                7 => '4',
                9 => '6',
                11 => '7',
                13 => '8',
                _ => '9',
            });
        }
        2 => out.push_str(match numerator {
            1 => ".06",
            3 => ".19",
            5 => ".31",
            7 => ".44",
            9 => ".56",
            11 => ".69",
            13 => ".81",
            _ => ".94",
        }),
        3 => out.push_str(match numerator {
            1 => ".063",
            3 => ".188",
            5 => ".313",
            7 => ".438",
            9 => ".563",
            11 => ".688",
            13 => ".813",
            _ => ".938",
        }),
        _ => {
            out.push_str(match numerator {
                1 => ".0625",
                3 => ".1875",
                5 => ".3125",
                7 => ".4375",
                9 => ".5625",
                11 => ".6875",
                13 => ".8125",
                _ => ".9375",
            });
            out.extend(std::iter::repeat_n('0', decimals - 4));
        }
    }
    Some(out)
}

/// Spelling of a thirty-second-integral magnitude (`k + n/32`, odd `n`)
/// below `limit`, without the shortest-decimal conversion, for the same
/// reason as `integral_text`. The selected decimal is the value itself
/// provided half an ulp is under 0.00005: the exact decimal's last digit
/// is the hundred-thousandths place, so any shorter decimal is a
/// multiple of 0.0001 at least 0.00005 away and cannot round-trip, while
/// on its own digit grid the value sits exactly on a grid point. Each
/// caller picks its limit from that condition: the plain/scientific
/// boundary 10^7 for `Double.toString`, 2^10 for `Float.toString`
/// (spacing below it is at most 1/16384; at 2^10 spacing is 1/8192 and
/// the Java spelling of 1024.03125f is the shorter 1024.0312), and 2^39
/// for `%.<n>f` on a `double` (spacing below it is at most 1/16384; at
/// 2^39 the selected decimal of 549755813888.03125 is ...888.0312, not
/// the exact value). Rounding is half-up on the exact fraction, so
/// `%.0f` rounds .53125 and up, `%.1f` carries .96875 into the next
/// integer's `.0`, and `%.<n>f` for `n >= 5` (including `toString`,
/// which passes 5) spells the exact thirty-second plus zero padding.
fn thirty_second_text(
    negative: bool,
    magnitude: f64,
    limit: f64,
    decimals: usize,
) -> Option<String> {
    if !(magnitude < limit) {
        return None;
    }
    // Below the largest caller's limit the scaled value is under
    // 2^44 < 2^53, so the integer cast and back-conversion are exact;
    // an odd result that round-trips is precisely a thirty-second-
    // integral (not sixteenth-integral) magnitude.
    let scaled = magnitude * 32.0;
    let scaled_int = scaled as u64;
    if scaled_int % 2 == 0 || scaled != scaled_int as f64 {
        return None;
    }
    let mut integer_part = scaled_int / 32;
    // Odd numerator of the thirty-second: 1, 3, 5, ..., 31.
    let numerator = scaled_int % 32;
    // The fraction in units of the last shown place, rounded half-up
    // below five places and exact at five (n/32 = n * 3125 / 100000).
    let (fraction, width) = if decimals == 0 {
        if numerator >= 17 {
            integer_part += 1;
        }
        (0, 0)
    } else if decimals < 5 {
        let scale = 10u64.pow(decimals as u32);
        let mut units = (numerator * scale + 16) / 32;
        if units == scale {
            integer_part += 1;
            units = 0;
        }
        (units, decimals)
    } else {
        (numerator * 3125, 5)
    };
    let mut reversed = [0u8; 20];
    let len = reversed_digits(integer_part, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    if decimals > 0 {
        out.push('.');
        let mut fraction_reversed = [0u8; 20];
        let fraction_len = reversed_digits(fraction, &mut fraction_reversed);
        out.extend(std::iter::repeat_n('0', width - fraction_len));
        for &digit in fraction_reversed[..fraction_len].iter().rev() {
            out.push(digit as char);
        }
        out.extend(std::iter::repeat_n('0', decimals - width));
    }
    Some(out)
}

/// Spelling of a sixty-fourth-integral magnitude (`k + n/64`, odd `n`)
/// below `limit`, without the shortest-decimal conversion, for the same
/// reason as `integral_text`. The selected decimal is the value itself
/// provided half an ulp is under 0.000005: the exact decimal's last digit
/// is the millionths place, so any shorter decimal is a multiple of
/// 0.00001 at least 0.000005 away and cannot round-trip, while on its own
/// digit grid the value sits exactly on a grid point. Each caller picks
/// its limit from that condition: the plain/scientific boundary 10^7 for
/// `Double.toString`, 2^7 for `Float.toString` (spacing below it is at
/// most 1/131072; at 2^7 spacing is 1/65536 and the Java spelling of
/// 128.015625f is the shorter 128.01562, the tie breaking to the even
/// significand), and 2^36 for `%.<n>f` on a `double` (spacing below it
/// is at most 1/131072; at 2^36 the selected decimal of
/// 68719476736.015625 is ...736.01562, not the exact value). Rounding is
/// half-up on the exact fraction, so `%.1f` carries .984375 into the
/// next integer's `.0`, and `%.<n>f` for `n >= 6` (including `toString`,
/// which passes 6) spells the exact sixty-fourth plus zero padding.
fn sixty_fourth_text(
    negative: bool,
    magnitude: f64,
    limit: f64,
    decimals: usize,
) -> Option<String> {
    if !(magnitude < limit) {
        return None;
    }
    // Below the largest caller's limit the scaled value is under
    // 2^42 < 2^53, so the integer cast and back-conversion are exact;
    // an odd result that round-trips is precisely a sixty-fourth-
    // integral (not thirty-second-integral) magnitude.
    let scaled = magnitude * 64.0;
    let scaled_int = scaled as u64;
    if scaled_int % 2 == 0 || scaled != scaled_int as f64 {
        return None;
    }
    let mut integer_part = scaled_int / 64;
    // Odd numerator of the sixty-fourth: 1, 3, 5, ..., 63.
    let numerator = scaled_int % 64;
    // The fraction in units of the last shown place, rounded half-up
    // below six places and exact at six (n/64 = n * 15625 / 1000000).
    let (fraction, width) = if decimals < 6 {
        let scale = 10u64.pow(decimals as u32);
        let mut units = (numerator * scale + 32) / 64;
        if units == scale {
            integer_part += 1;
            units = 0;
        }
        (units, decimals)
    } else {
        (numerator * 15625, 6)
    };
    let mut reversed = [0u8; 20];
    let len = reversed_digits(integer_part, &mut reversed);
    let capacity = usize::from(negative)
        .saturating_add(len)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(decimals);
    let mut out = String::with_capacity(capacity);
    if negative {
        out.push('-');
    }
    for &digit in reversed[..len].iter().rev() {
        out.push(digit as char);
    }
    if decimals > 0 {
        out.push('.');
        let mut fraction_reversed = [0u8; 20];
        let fraction_len = reversed_digits(fraction, &mut fraction_reversed);
        out.extend(std::iter::repeat_n('0', width - fraction_len));
        for &digit in fraction_reversed[..fraction_len].iter().rev() {
            out.push(digit as char);
        }
        out.extend(std::iter::repeat_n('0', decimals - width));
    }
    Some(out)
}

/// `Double.toString`.
pub fn double_to_string(value: f64) -> String {
    if let Some(text) =
        non_finite_text(value.is_nan(), value.is_infinite(), value.is_sign_negative())
    {
        return text.into();
    }
    if value == 0.0 {
        return signed_zero_text(value.is_sign_negative()).into();
    }
    if let Some(text) = integral_text(value.is_sign_negative(), value.abs(), 1.0e7, 1) {
        return text;
    }
    if let Some(text) = half_text(value.is_sign_negative(), value.abs(), 1.0e7, 1) {
        return text;
    }
    if let Some(text) = quarter_text(value.is_sign_negative(), value.abs(), 1.0e7, 2) {
        return text;
    }
    if let Some(text) = eighth_text(value.is_sign_negative(), value.abs(), 1.0e7, 3) {
        return text;
    }
    if let Some(text) = sixteenth_text(value.is_sign_negative(), value.abs(), 1.0e7, 4) {
        return text;
    }
    if let Some(text) = thirty_second_text(value.is_sign_negative(), value.abs(), 1.0e7, 5) {
        return text;
    }
    if let Some(text) = sixty_fourth_text(value.is_sign_negative(), value.abs(), 1.0e7, 6) {
        return text;
    }
    let (digits, exponent) = double_decimal(value.abs());
    render(value.is_sign_negative(), digits.as_str(), exponent)
}

/// `Float.toString`.
pub fn float_to_string(value: f32) -> String {
    if let Some(text) =
        non_finite_text(value.is_nan(), value.is_infinite(), value.is_sign_negative())
    {
        return text.into();
    }
    if value == 0.0 {
        return signed_zero_text(value.is_sign_negative()).into();
    }
    if let Some(text) = integral_text(value.is_sign_negative(), f64::from(value.abs()), 1.0e7, 1) {
        return text;
    }
    if let Some(text) = half_text(value.is_sign_negative(), f64::from(value.abs()), 1.0e7, 1) {
        return text;
    }
    if let Some(text) =
        quarter_text(value.is_sign_negative(), f64::from(value.abs()), 1_048_576.0, 2)
    {
        return text;
    }
    if let Some(text) =
        eighth_text(value.is_sign_negative(), f64::from(value.abs()), 131_072.0, 3)
    {
        return text;
    }
    if let Some(text) =
        sixteenth_text(value.is_sign_negative(), f64::from(value.abs()), 16_384.0, 4)
    {
        return text;
    }
    if let Some(text) =
        thirty_second_text(value.is_sign_negative(), f64::from(value.abs()), 1_024.0, 5)
    {
        return text;
    }
    if let Some(text) =
        sixty_fourth_text(value.is_sign_negative(), f64::from(value.abs()), 128.0, 6)
    {
        return text;
    }
    let (digits, exponent) = float_decimal(value.abs());
    render(value.is_sign_negative(), digits.as_str(), exponent)
}

/// `String.format(Locale.ROOT, "%.<n>f", value)` for a Java `double`: Java
/// rounds the shortest round-trip decimal expansion half-up (so 1.005
/// gives 1.01).
pub fn format_fixed(value: f64, decimals: usize) -> String {
    if let Some(text) =
        non_finite_text(value.is_nan(), value.is_infinite(), value.is_sign_negative())
    {
        return text.into();
    }
    if let Some(text) = integral_text(value.is_sign_negative(), value.abs(), 1.0e15, decimals) {
        return text;
    }
    if let Some(text) = half_text(value.is_sign_negative(), value.abs(), 1.0e15, decimals) {
        return text;
    }
    if let Some(text) =
        quarter_text(value.is_sign_negative(), value.abs(), 562_949_953_421_312.0, decimals)
    {
        return text;
    }
    if let Some(text) =
        eighth_text(value.is_sign_negative(), value.abs(), 70_368_744_177_664.0, decimals)
    {
        return text;
    }
    if let Some(text) =
        sixteenth_text(value.is_sign_negative(), value.abs(), 8_796_093_022_208.0, decimals)
    {
        return text;
    }
    if let Some(text) =
        thirty_second_text(value.is_sign_negative(), value.abs(), 549_755_813_888.0, decimals)
    {
        return text;
    }
    if let Some(text) =
        sixty_fourth_text(value.is_sign_negative(), value.abs(), 68_719_476_736.0, decimals)
    {
        return text;
    }
    let (digits, exponent) = double_decimal(value.abs());
    render_fixed(value.is_sign_negative(), digits, exponent, decimals)
}

/// `String.format(Locale.ROOT, "%.<n>f", value)` for a Java `float`.
/// `java.util.Formatter` widens a `Float` argument to `double` before
/// applying `%f`, so the rounding digits are the widened double's shortest
/// decimal, not `Float.toString`'s: 1.15f widens to 1.149999976158142 and
/// prints "1.1" at one place (likewise 2.675f prints "2.67", not "2.68").
/// Horizon's `/tick rate` formats its `float` rate this way. Delegating to
/// `format_fixed` keeps one owner for the fixed-rounding logic.
pub fn format_fixed_f32(value: f32, decimals: usize) -> String {
    format_fixed(f64::from(value), decimals)
}

fn render_fixed(negative: bool, digits: NumberBuffer, exponent: i32, decimals: usize) -> String {
    // Build the output in its final buffer. The previous shape first
    // materialised separate integer/fraction `Vec`s (two extra heap
    // allocations on every call, growing by repeated reallocation for
    // huge magnitudes) and only then copied them into a string whose
    // exact capacity was already known.
    //
    // Digit positions are counted without the sign or decimal point:
    // position 0 is the most significant integer digit. The selected
    // decimal's first digit sits at `int_len - 1 - exponent` (position 0
    // for magnitudes >= 1, later for small magnitudes, where the integer
    // part is a single zero and leading fractional zeros precede it).
    // Every other output position is a zero, and the digit at position
    // `int_len + decimals` -- the first discarded one -- decides the
    // half-up rounding, whether or not it lies inside `digits`.
    let int_len = (exponent + 1).max(1) as usize;
    let total = int_len.saturating_add(decimals);
    let first = (int_len as i64 - 1 - i64::from(exponent)) as usize;
    let digits = &digits.bytes[..digits.len];
    let round_up = total
        .checked_sub(first)
        .and_then(|index| digits.get(index))
        .is_some_and(|&digit| digit >= b'5');
    // One spare byte for a carry that prepends a digit (9.995 -> 10.00),
    // so that path does not reallocate either. Saturating: an absurd
    // `decimals` must fail on the output allocation itself, not on
    // capacity arithmetic overflow before it.
    let capacity = usize::from(negative)
        .saturating_add(total)
        .saturating_add(usize::from(decimals > 0))
        .saturating_add(1);
    let mut out = Vec::with_capacity(capacity);
    if negative {
        out.push(b'-');
    }
    let sign_len = out.len();
    out.resize(
        sign_len
            .saturating_add(total)
            .saturating_add(usize::from(decimals > 0)),
        b'0',
    );
    if decimals > 0 {
        out[sign_len + int_len] = b'.';
    }
    // Copy the selected digits that fall inside the output; digits past
    // the rounding position cannot affect it, and a subnormal formatted
    // to two places must not materialise hundreds of leading zeros --
    // they are already the buffer's fill, not a separate allocation.
    for (offset, &digit) in digits.iter().enumerate() {
        let position = first + offset;
        if position >= total {
            break;
        }
        let index = sign_len + position + usize::from(decimals > 0 && position >= int_len);
        out[index] = digit;
    }
    if round_up {
        let mut carry = true;
        for byte in out[sign_len..].iter_mut().rev() {
            if *byte == b'.' {
                continue;
            }
            if *byte == b'9' {
                *byte = b'0';
            } else {
                *byte += 1;
                carry = false;
                break;
            }
        }
        if carry {
            // The decimal point shifts right with the new integer digit,
            // so the fractional length is unchanged.
            out.insert(sign_len, b'1');
        }
    }
    String::from_utf8(out).expect("fixed formatting is ASCII")
}

/// `%.2f`.
pub fn format_fixed2(value: f64) -> String {
    format_fixed(value, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_rounding_uses_the_nearest_even_decimal_then_half_up() {
        let base = 100_000_000_000_000.0;
        assert_eq!(format_fixed2(-base - 0.125), "-100000000000000.12");
        assert_eq!(format_fixed2(base + 0.375), "100000000000000.38");
        assert_eq!(format_fixed2(1.125), "1.13");
        assert_eq!(format_fixed2(1.005), "1.01");
        assert_eq!(format_fixed(-0.0, 1), "-0.0");
        // Carry across the decimal point, half-up away from zero at zero
        // decimals, and the sign surviving a result that rounds to zero.
        assert_eq!(format_fixed(9.995, 2), "10.00");
        assert_eq!(format_fixed(-2.5, 0), "-3");
        assert_eq!(format_fixed(-0.001, 2), "-0.00");
        assert_eq!(format_fixed(0.5, 0), "1");
        assert_eq!(format_fixed(-0.5, 0), "-1");
        assert_eq!(format_fixed(0.4, 0), "0");
        assert_eq!(format_fixed(-0.4, 0), "-0");
        // Tiny magnitudes: leading fractional zeros beyond the rounding
        // digit are not materialised, but digits at the rounding place
        // still decide. 4.9E-324 rounds down at 323 places and up (the
        // trailing 9) at 324.
        assert_eq!(format_fixed2(f64::from_bits(1)), "0.00");
        assert_eq!(format_fixed2(-f64::from_bits(1)), "-0.00");
        assert_eq!(
            format_fixed(f64::from_bits(1), 323),
            format!("0.{}", "0".repeat(323))
        );
        assert_eq!(
            format_fixed(f64::from_bits(1), 324),
            format!("0.{}5", "0".repeat(323))
        );
    }

    #[test]
    fn integral_fast_path_matches_the_selected_decimal_spelling() {
        // Integral production values skip the shortest-decimal conversion;
        // pin both limits: plain `toString` below 10^7 (scientific at it,
        // via the slow path) and `%.<n>f` below 10^15, where the selected
        // decimal is the integer itself. At 10^15 the slow path must
        // still produce the same padded spelling.
        assert_eq!(double_to_string(9_999_999.0), "9999999.0");
        assert_eq!(double_to_string(10_000_000.0), "1.0E7");
        assert_eq!(double_to_string(-20.0), "-20.0");
        assert_eq!(float_to_string(-20.0), "-20.0");
        assert_eq!(format_fixed2(-59_999_968.0), "-59999968.00");
        assert_eq!(
            format_fixed(123_456_789_012_345.0, 2),
            "123456789012345.00"
        );
        assert_eq!(
            format_fixed(999_999_999_999_999.0, 2),
            "999999999999999.00"
        );
        assert_eq!(
            format_fixed(1_000_000_000_000_000.0, 2),
            "1000000000000000.00"
        );
        assert_eq!(format_fixed(-0.0, 2), "-0.00");
        // Non-integral values are untouched by the fast path.
        assert_eq!(format_fixed2(2.675), "2.68");
        assert_eq!(double_to_string(20.5), "20.5");
    }

    #[test]
    fn half_integral_fast_path_matches_the_selected_decimal_spelling() {
        // Exact halves skip the shortest-decimal conversion; pin both
        // limits and the rounding at zero decimals. At 10^7 the slow
        // path must still spell the scientific form, and a `float` half
        // above 2^23 does not exist (9999999.5f is already 10000000.0f).
        assert_eq!(double_to_string(0.5), "0.5");
        assert_eq!(double_to_string(-0.5), "-0.5");
        assert_eq!(double_to_string(19.5), "19.5");
        assert_eq!(double_to_string(9_999_999.5), "9999999.5");
        assert_eq!(double_to_string(10_000_000.5), "1.00000005E7");
        assert_eq!(float_to_string(19.5), "19.5");
        assert_eq!(float_to_string(8_388_607.5), "8388607.5");
        assert_eq!(float_to_string(9_999_999.5), "1.0E7");
        assert_eq!(format_fixed(2.5, 0), "3");
        assert_eq!(format_fixed(-2.5, 0), "-3");
        assert_eq!(format_fixed(2.5, 2), "2.50");
        assert_eq!(format_fixed(-0.5, 1), "-0.5");
        assert_eq!(format_fixed(0.5, 3), "0.500");
        assert_eq!(format_fixed(19.5, 1), "19.5");
        assert_eq!(
            format_fixed(999_999_999_999_999.5, 2),
            "999999999999999.50"
        );
        assert_eq!(format_fixed_f32(19.5, 1), "19.5");
        assert_eq!(format_fixed_f32(2.5, 0), "3");
        // Quarters are not halves and stay on the slow path.
        assert_eq!(double_to_string(2.25), "2.25");
        assert_eq!(double_to_string(2.75), "2.75");
        assert_eq!(format_fixed2(2.25), "2.25");
        assert_eq!(format_fixed(2.75, 1), "2.8");
    }

    #[test]
    fn quarter_integral_fast_path_matches_the_selected_decimal_spelling() {
        // Exact quarters skip the shortest-decimal conversion; pin each
        // caller's limit, since past it a shorter decimal can round-trip
        // and the exact spelling stops being Java's choice: at 2^20 a
        // `float` quarter spells with one fraction digit, at 10^7 a
        // `double` quarter goes scientific, and at 2^49 `%.2f` rounds
        // the selected ...312.2, not the exact ...312.25.
        assert_eq!(double_to_string(2.25), "2.25");
        assert_eq!(double_to_string(-2.75), "-2.75");
        assert_eq!(double_to_string(9_999_999.25), "9999999.25");
        assert_eq!(double_to_string(10_000_000.25), "1.000000025E7");
        assert_eq!(float_to_string(2.25), "2.25");
        assert_eq!(float_to_string(1_048_575.75), "1048575.75");
        assert_eq!(float_to_string(1_048_576.25), "1048576.2");
        assert_eq!(float_to_string(4_194_303.75), "4194303.8");
        assert_eq!(format_fixed(2.25, 0), "2");
        assert_eq!(format_fixed(2.75, 0), "3");
        assert_eq!(format_fixed(-2.75, 0), "-3");
        assert_eq!(format_fixed(2.25, 1), "2.3");
        assert_eq!(format_fixed(2.75, 1), "2.8");
        assert_eq!(format_fixed(2.25, 3), "2.250");
        assert_eq!(format_fixed(-0.25, 2), "-0.25");
        assert_eq!(
            format_fixed(281_474_976_710_656.25, 2),
            "281474976710656.25"
        );
        assert_eq!(
            format_fixed(562_949_953_421_312.25, 2),
            "562949953421312.20"
        );
        // A widened `float` quarter keeps the exact spelling under `%f`
        // even where `Float.toString` shortens it.
        assert_eq!(format_fixed_f32(4_194_303.75, 2), "4194303.75");
        // Eighths are not quarters and stay on the slow path.
        assert_eq!(double_to_string(2.125), "2.125");
        assert_eq!(format_fixed(2.125, 2), "2.13");
    }

    #[test]
    fn eighth_integral_fast_path_matches_the_selected_decimal_spelling() {
        // Exact eighths skip the shortest-decimal conversion; pin each
        // caller's limit, since past it a shorter decimal can round-trip
        // and the exact spelling stops being Java's choice: at 2^17 a
        // `float` eighth spells with two fraction digits, at 10^7 a
        // `double` eighth goes scientific, and at 2^46 `%.2f` rounds
        // the selected ...664.12, not the exact ...664.125.
        assert_eq!(double_to_string(2.125), "2.125");
        assert_eq!(double_to_string(-2.875), "-2.875");
        assert_eq!(double_to_string(0.375), "0.375");
        assert_eq!(double_to_string(9_999_999.125), "9999999.125");
        assert_eq!(double_to_string(10_000_000.125), "1.0000000125E7");
        assert_eq!(float_to_string(2.625), "2.625");
        assert_eq!(float_to_string(131_071.875), "131071.875");
        assert_eq!(float_to_string(131_072.125), "131072.12");
        assert_eq!(format_fixed(2.125, 0), "2");
        assert_eq!(format_fixed(2.375, 0), "2");
        assert_eq!(format_fixed(2.625, 0), "3");
        assert_eq!(format_fixed(-2.875, 0), "-3");
        assert_eq!(format_fixed(9.875, 0), "10");
        assert_eq!(format_fixed(2.125, 1), "2.1");
        assert_eq!(format_fixed(2.375, 1), "2.4");
        assert_eq!(format_fixed(2.625, 1), "2.6");
        assert_eq!(format_fixed(2.875, 1), "2.9");
        assert_eq!(format_fixed(2.125, 2), "2.13");
        assert_eq!(format_fixed(2.375, 2), "2.38");
        assert_eq!(format_fixed(2.625, 2), "2.63");
        assert_eq!(format_fixed(-2.875, 2), "-2.88");
        assert_eq!(format_fixed(2.125, 5), "2.12500");
        assert_eq!(
            format_fixed(70_368_744_177_663.875, 2),
            "70368744177663.88"
        );
        assert_eq!(
            format_fixed(70_368_744_177_664.125, 2),
            "70368744177664.12"
        );
        // A widened `float` eighth keeps the exact spelling under `%f`
        // even where `Float.toString` shortens it.
        assert_eq!(format_fixed_f32(131_072.125, 2), "131072.13");
        // Sixteenths are not eighths; their own fast path spells them.
        assert_eq!(double_to_string(2.0625), "2.0625");
        assert_eq!(format_fixed(2.0625, 2), "2.06");
    }

    #[test]
    fn sixteenth_integral_fast_path_matches_the_selected_decimal_spelling() {
        // Exact sixteenths skip the shortest-decimal conversion; pin
        // each caller's limit, since past it a shorter decimal can
        // round-trip and the exact spelling stops being Java's choice:
        // at 2^14 a `float` sixteenth spells with three fraction
        // digits, at 10^7 a `double` sixteenth goes scientific, and at
        // 2^43 `%.2f` rounds the selected ...208.062, not the exact
        // ...208.0625.
        assert_eq!(double_to_string(2.0625), "2.0625");
        assert_eq!(double_to_string(-2.9375), "-2.9375");
        assert_eq!(double_to_string(0.4375), "0.4375");
        assert_eq!(double_to_string(9_999_999.0625), "9999999.0625");
        assert_eq!(double_to_string(10_000_000.0625), "1.00000000625E7");
        assert_eq!(float_to_string(2.5625), "2.5625");
        assert_eq!(float_to_string(16_383.9375), "16383.9375");
        assert_eq!(float_to_string(16_384.0625), "16384.062");
        assert_eq!(format_fixed(2.4375, 0), "2");
        assert_eq!(format_fixed(2.5625, 0), "3");
        assert_eq!(format_fixed(-2.9375, 0), "-3");
        assert_eq!(format_fixed(9.9375, 0), "10");
        assert_eq!(format_fixed(2.0625, 1), "2.1");
        assert_eq!(format_fixed(2.1875, 1), "2.2");
        assert_eq!(format_fixed(2.3125, 1), "2.3");
        assert_eq!(format_fixed(2.4375, 1), "2.4");
        assert_eq!(format_fixed(2.5625, 1), "2.6");
        assert_eq!(format_fixed(2.6875, 1), "2.7");
        assert_eq!(format_fixed(2.8125, 1), "2.8");
        assert_eq!(format_fixed(2.9375, 1), "2.9");
        assert_eq!(format_fixed(2.0625, 2), "2.06");
        assert_eq!(format_fixed(2.1875, 2), "2.19");
        assert_eq!(format_fixed(2.3125, 2), "2.31");
        assert_eq!(format_fixed(2.4375, 2), "2.44");
        assert_eq!(format_fixed(2.5625, 2), "2.56");
        assert_eq!(format_fixed(2.6875, 2), "2.69");
        assert_eq!(format_fixed(2.8125, 2), "2.81");
        assert_eq!(format_fixed(2.9375, 2), "2.94");
        assert_eq!(format_fixed(-2.9375, 2), "-2.94");
        assert_eq!(format_fixed(2.0625, 3), "2.063");
        assert_eq!(format_fixed(2.4375, 3), "2.438");
        assert_eq!(format_fixed(2.9375, 3), "2.938");
        assert_eq!(format_fixed(2.0625, 6), "2.062500");
        assert_eq!(
            format_fixed(8_796_093_022_207.9375, 2),
            "8796093022207.94"
        );
        assert_eq!(
            format_fixed(8_796_093_022_208.0625, 2),
            "8796093022208.06"
        );
        // A widened `float` sixteenth keeps the exact spelling under
        // `%f` even where `Float.toString` shortens it.
        assert_eq!(format_fixed_f32(16_384.0625, 3), "16384.063");
        // Thirty-seconds are not sixteenths; their own fast path spells them.
        assert_eq!(double_to_string(2.03125), "2.03125");
        assert_eq!(format_fixed(2.03125, 2), "2.03");
    }

    #[test]
    fn thirty_second_integral_fast_path_matches_the_selected_decimal_spelling() {
        // Exact thirty-seconds skip the shortest-decimal conversion; pin
        // each caller's limit, since past it a shorter decimal can
        // round-trip and the exact spelling stops being Java's choice:
        // at 2^10 a `float` thirty-second spells with four fraction
        // digits (the tie between ...312 and ...313 breaks to the even
        // significand), at 10^7 a `double` thirty-second goes
        // scientific, and at 2^39 `%.4f` rounds the selected
        // ...888.0312, not the exact ...888.03125.
        assert_eq!(double_to_string(2.03125), "2.03125");
        assert_eq!(double_to_string(-2.96875), "-2.96875");
        assert_eq!(double_to_string(0.03125), "0.03125");
        assert_eq!(double_to_string(9_999_999.96875), "9999999.96875");
        assert_eq!(double_to_string(10_000_000.03125), "1.000000003125E7");
        assert_eq!(float_to_string(2.03125), "2.03125");
        assert_eq!(float_to_string(1_023.96875), "1023.96875");
        assert_eq!(float_to_string(1_024.03125), "1024.0312");
        // Every odd numerator at zero through four places, including
        // the `%.1f` carry of .96875 into the next integer.
        for (numerator, expected) in [
            (1, ["2", "2.0", "2.03", "2.031", "2.0313"]),
            (3, ["2", "2.1", "2.09", "2.094", "2.0938"]),
            (5, ["2", "2.2", "2.16", "2.156", "2.1563"]),
            (7, ["2", "2.2", "2.22", "2.219", "2.2188"]),
            (9, ["2", "2.3", "2.28", "2.281", "2.2813"]),
            (11, ["2", "2.3", "2.34", "2.344", "2.3438"]),
            (13, ["2", "2.4", "2.41", "2.406", "2.4063"]),
            (15, ["2", "2.5", "2.47", "2.469", "2.4688"]),
            (17, ["3", "2.5", "2.53", "2.531", "2.5313"]),
            (19, ["3", "2.6", "2.59", "2.594", "2.5938"]),
            (21, ["3", "2.7", "2.66", "2.656", "2.6563"]),
            (23, ["3", "2.7", "2.72", "2.719", "2.7188"]),
            (25, ["3", "2.8", "2.78", "2.781", "2.7813"]),
            (27, ["3", "2.8", "2.84", "2.844", "2.8438"]),
            (29, ["3", "2.9", "2.91", "2.906", "2.9063"]),
            (31, ["3", "3.0", "2.97", "2.969", "2.9688"]),
        ] {
            let value = 2.0 + f64::from(numerator) / 32.0;
            for (decimals, spelling) in expected.iter().enumerate() {
                assert_eq!(format_fixed(value, decimals), *spelling);
            }
        }
        assert_eq!(format_fixed(-2.96875, 1), "-3.0");
        assert_eq!(format_fixed(2.03125, 6), "2.031250");
        assert_eq!(
            format_fixed(549_755_813_887.03125, 4),
            "549755813887.0313"
        );
        assert_eq!(
            format_fixed(549_755_813_888.03125, 4),
            "549755813888.0312"
        );
        // A widened `float` thirty-second keeps the exact spelling
        // under `%f` even where `Float.toString` shortens it.
        assert_eq!(format_fixed_f32(1_024.03125, 4), "1024.0313");
        // Sixty-fourths are not thirty-seconds; their own fast path spells them.
        assert_eq!(double_to_string(2.015625), "2.015625");
        assert_eq!(format_fixed(2.015625, 2), "2.02");
    }

    #[test]
    fn sixty_fourth_integral_fast_path_matches_the_selected_decimal_spelling() {
        // Exact sixty-fourths skip the shortest-decimal conversion; pin
        // each caller's limit, since past it a shorter decimal can
        // round-trip and the exact spelling stops being Java's choice:
        // at 2^7 a `float` sixty-fourth spells with five fraction
        // digits (the tie between ...1562 and ...1563 breaks to the
        // even significand), at 10^7 a `double` sixty-fourth goes
        // scientific, and at 2^36 `%.5f` rounds the selected
        // ...736.01562, not the exact ...736.015625.
        assert_eq!(double_to_string(2.015625), "2.015625");
        assert_eq!(double_to_string(-2.984375), "-2.984375");
        assert_eq!(double_to_string(0.015625), "0.015625");
        assert_eq!(double_to_string(9_999_999.984375), "9999999.984375");
        assert_eq!(double_to_string(10_000_000.015625), "1.0000000015625E7");
        assert_eq!(float_to_string(2.015625), "2.015625");
        assert_eq!(float_to_string(127.984375), "127.984375");
        assert_eq!(float_to_string(128.015625), "128.01562");
        // Half-up at every place below the exact six, including the
        // `%.1f` carry of .984375 into the next integer.
        for (decimals, spelling) in [
            "2", "2.0", "2.02", "2.016", "2.0156", "2.01563", "2.015625", "2.0156250",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(format_fixed(2.015625, decimals), *spelling);
        }
        for (decimals, spelling) in ["3", "3.0", "2.98", "2.984", "2.9844", "2.98438"]
            .iter()
            .enumerate()
        {
            assert_eq!(format_fixed(2.984375, decimals), *spelling);
        }
        assert_eq!(format_fixed(-2.984375, 1), "-3.0");
        assert_eq!(
            format_fixed(68_719_476_735.015625, 5),
            "68719476735.01563"
        );
        assert_eq!(
            format_fixed(68_719_476_736.015625, 5),
            "68719476736.01562"
        );
        // A widened `float` sixty-fourth keeps the exact spelling under
        // `%f` even where `Float.toString` shortens it.
        assert_eq!(format_fixed_f32(128.015625, 5), "128.01563");
        // One-hundred-twenty-eighths are not sixty-fourths and stay on
        // the slow path.
        assert_eq!(double_to_string(2.0078125), "2.0078125");
        assert_eq!(format_fixed(2.0078125, 2), "2.01");
    }

    #[test]
    fn fixed_f32_rounds_the_widened_double_like_java_formatter() {
        // `/tick rate` spelling: Java's Formatter widens a Float to double
        // before `%f`, and the widened values sit below the half
        // (1.15f = 1.149999976158142, 2.675f = 2.674999952316284), so they
        // round down where rounding the Float.toString digits ("1.15",
        // "2.675") half-up would round up.
        assert_eq!(format_fixed_f32(1.15, 1), "1.1");
        assert_eq!(format_fixed_f32(-1.15, 1), "-1.1");
        assert_eq!(format_fixed_f32(2.675, 2), "2.67");
        assert_eq!(format_fixed_f32(1.005, 2), "1.00");
        assert_eq!(format_fixed_f32(20.0, 1), "20.0");
        assert_eq!(format_fixed_f32(9.995, 2), "9.99");
        assert_eq!(format_fixed_f32(-0.0, 1), "-0.0");
        assert_eq!(format_fixed_f32(f32::NAN, 1), "NaN");
        assert_eq!(format_fixed_f32(f32::NEG_INFINITY, 1), "-Infinity");
        // The widened subnormal's double digits (1.401298464324817E-45),
        // not the float's "1.4E-45", decide at their own places.
        assert_eq!(
            format_fixed_f32(f32::from_bits(1), 45),
            format!("0.{}1", "0".repeat(44))
        );
        assert_eq!(
            format_fixed_f32(f32::from_bits(1), 48),
            format!("0.{}1401", "0".repeat(44))
        );
    }

    #[test]
    fn java_number_text() {
        assert_eq!(double_to_string(1.0), "1.0");
        assert_eq!(double_to_string(0.5), "0.5");
        assert_eq!(double_to_string(0.0001), "1.0E-4");
        assert_eq!(double_to_string(0.001), "0.001");
        assert_eq!(double_to_string(1234567.0), "1234567.0");
        assert_eq!(double_to_string(12345678.0), "1.2345678E7");
        assert_eq!(double_to_string(100.0), "100.0");
        assert_eq!(float_to_string(0.15), "0.15");
        assert_eq!(float_to_string(1.0e10), "1.0E10");
        // Plain/scientific boundary at 10^7, as for Double.
        assert_eq!(float_to_string(9_999_999.0), "9999999.0");
        assert_eq!(float_to_string(10_000_000.0), "1.0E7");
        assert_eq!(double_to_string(-2.5), "-2.5");
        for (bits, expected) in [
            (0x0000_0001, "1.4E-45"),
            (0x0000_0002, "2.8E-45"),
            (0x0000_0007, "9.8E-45"),
            (0x007f_ffff, "1.1754942E-38"),
            (0x0080_0000, "1.1754944E-38"),
            (0x0080_0001, "1.1754945E-38"),
            (0x3980_0000, "2.4414062E-4"),
            (0x44a4_5900, "1314.7812"),
            (0x4811_6728, "148892.62"),
            (0x4a00_0001, "2097152.2"),
            (0x7f7f_ffff, "3.4028235E38"),
        ] {
            assert_eq!(float_to_string(f32::from_bits(bits)), expected);
            assert_eq!(
                float_to_string(f32::from_bits(bits | 0x8000_0000)),
                format!("-{expected}")
            );
        }
        for (bits, expected) in [
            (0x0000_0000_0000_0001, "4.9E-324"),
            (0x0000_0000_0000_0002, "9.9E-324"),
            (0x0000_0000_0000_0014, "9.9E-323"),
            (0x000f_ffff_ffff_ffff, "2.225073858507201E-308"),
            (0x0010_0000_0000_0000, "2.2250738585072014E-308"),
            (0x0010_0000_0000_0001, "2.225073858507202E-308"),
            (0x3fef_ffff_ffff_ffff, "0.9999999999999999"),
            (0x3ff0_0000_0000_0001, "1.0000000000000002"),
            (0x3e60_0000_0000_0000, "2.9802322387695312E-8"),
            (0x4300_0ef8_712f_e8d2, "5.650074801267462E14"),
            (0x4310_0000_0000_0001, "1.1258999068426242E15"),
            (0x7fef_ffff_ffff_ffff, "1.7976931348623157E308"),
        ] {
            assert_eq!(double_to_string(f64::from_bits(bits)), expected);
            assert_eq!(
                double_to_string(f64::from_bits(bits | 0x8000_0000_0000_0000)),
                format!("-{expected}")
            );
        }
        assert_eq!(float_to_string(-0.0), "-0.0");
        assert_eq!(double_to_string(-0.0), "-0.0");
        assert_eq!(float_to_string(f32::INFINITY), "Infinity");
        assert_eq!(double_to_string(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(float_to_string(f32::NAN), "NaN");
        assert_eq!(double_to_string(f64::NAN), "NaN");
    }

    #[test]
    fn short_normal_decimals_and_the_sixteen_digit_tie() {
        // At the exact-grid limits (15 digits for `double`, 6 for
        // `float`) the shortest text is already Java's choice; one digit
        // past the `double` limit the explicit-precision path must still
        // run, because this value sits exactly halfway between the
        // sixteen-digit grid points ...712 and ...713 (Rust's shortest
        // text ends in the odd ...713) and Java breaks the tie to the
        // even significand.
        assert_eq!(double_to_string(0.123_456_789_012_345), "0.123456789012345");
        assert_eq!(float_to_string(0.123_456), "0.123456");
        assert_eq!(
            double_to_string(f64::from_bits(0x4304_3f33_0bdc_ba9a)),
            "7.123735011387712E14"
        );
        assert_eq!(
            double_to_string(-f64::from_bits(0x4304_3f33_0bdc_ba9a)),
            "-7.123735011387712E14"
        );
    }

    #[test]
    fn endpoint_candidate_steps_to_the_round_tripping_neighbour() {
        // Powers of two whose nearest shortest-length grid point lands on
        // the round-trip interval endpoint and parses to the neighbour
        // below (e.g. 7.120236347223044E-307 for the first): Java chooses
        // the adjacent grid point above, not the endpoint candidate.
        for (bits, expected) in [
            (0x0060_0000_0000_0000, "7.120236347223045E-307"),
            (0x0100_0000_0000_0000, "7.291122019556398E-304"),
            (0x0420_0000_0000_0000, "8.209073602596753E-289"),
        ] {
            assert_eq!(double_to_string(f64::from_bits(bits)), expected);
            assert_eq!(
                double_to_string(f64::from_bits(bits | 0x8000_0000_0000_0000)),
                format!("-{expected}")
            );
        }
        // The same chosen decimal feeds fixed formatting.
        assert_eq!(
            format_fixed(f64::from_bits(0x0060_0000_0000_0000), 307),
            format!("0.{}7", "0".repeat(306))
        );
        // Grid stepping across a power of ten renormalises the exponent.
        // Downward, the adjacent same-digit-count decimal is all nines
        // at one exponent lower (9.999e4 below 1.000e5), not the
        // significand-minus-one 9.99e4 ten grid steps away; that finer
        // neighbour is the one `nearest_decimal` must be able to take
        // when the power-of-ten candidate itself does not round-trip,
        // as for the float just below 100000 (99999.9921875, whose
        // closest seven-digit decimal is 99999.99, not 100000.0).
        let mut out = NumberBuffer::new();
        assert!(neighbour_text("1.000e5", -1, &mut out));
        assert_eq!(out.as_str(), "9.999e4");
        let mut out = NumberBuffer::new();
        assert!(neighbour_text("9.999e5", 1, &mut out));
        assert_eq!(out.as_str(), "1.0000e6");
        let mut out = NumberBuffer::new();
        assert!(neighbour_text("1.0e-3", -1, &mut out));
        assert_eq!(out.as_str(), "9.9e-4");
        let mut out = NumberBuffer::new();
        assert!(neighbour_text("1.0e5", -1, &mut out));
        assert_eq!(out.as_str(), "9.9e4");
        assert_eq!(float_to_string(f32::from_bits(0x47c3_4fff)), "99999.99");
    }

    #[test]
    fn same_decimal_ignores_only_trailing_significand_zeros() {
        // The parse-skip fast path: candidate and shortest naming one
        // decimal, including the one-digit case where the candidate grid
        // is two digits wide and the zero that `format_fixed` feeds in.
        assert!(same_decimal("1.0e5", "1e5"));
        assert!(same_decimal("1.230e-4", "1.23e-4"));
        assert!(same_decimal("0.0e0", "0e0"));
        assert!(!same_decimal("1.1e5", "1e5"));
        assert!(!same_decimal("1.0e5", "1e6"));
        assert!(!same_decimal("9.9e4", "1e5"));
    }

    #[test]
    fn production_spellings_at_zero_huge_and_plain_boundary() {
        // `/worldborder get` on a fresh border and `/tick rate` spellings:
        // fixed zero keeps its sign/places, huge sizes stay plain digits
        // (Java `%.0f` never switches to scientific), and the plain/
        // scientific boundary is by magnitude, not digit count.
        assert_eq!(format_fixed(0.0, 0), "0");
        assert_eq!(format_fixed2(0.0), "0.00");
        assert_eq!(format_fixed(59_999_968.0, 0), "59999968");
        assert_eq!(format_fixed(1.0e21, 2), "1000000000000000000000.00");
        assert_eq!(double_to_string(9_999_999.5), "9999999.5");
        assert_eq!(double_to_string(0.000_999_9), "9.999E-4");
        assert_eq!(float_to_string(0.0001), "1.0E-4");
        assert_eq!(float_to_string(0.001), "0.001");
    }

    #[test]
    fn java_fixed_spelling_differs_from_rust_precision_format() {
        // The production `/worldborder` limit spelling (`Double.toString`
        // of 59999968.0) and the half-up cases where Java's shortest-decimal
        // rounding disagrees with Rust's `{:.N}` (exact binary, half-even):
        // 2.675 is stored just below the half and 1.15 likewise, yet Java
        // `%.2f`/`%.1f` print the rounded-up shortest decimal. These pin
        // why the remaining Rust `{:.1}`/`{:.2}` callers noted in the
        // module header are not interchangeable with `format_fixed`.
        assert_eq!(double_to_string(59_999_968.0), "5.9999968E7");
        assert_eq!(format_fixed(2.675, 2), "2.68");
        assert_eq!(format_fixed(-2.675, 2), "-2.68");
        assert_eq!(format_fixed(1.15, 1), "1.2");
        assert_eq!(format_fixed(0.05, 1), "0.1");
        assert_eq!(float_to_string(20.0), "20.0");
    }

    #[test]
    fn fixed_output_buffer_carry_and_selected_decimal_boundaries() {
        // Regression pins for building `render_fixed`'s output directly:
        // carry prepending an integer digit must shift the decimal point
        // (keeping the fractional length and the sign), digits beyond the
        // selected decimal are zeros, and a huge magnitude's integer part
        // is the selected decimal padded with zeros -- for 2^55 that is
        // the Java 19+ selected decimal ...397E16, so `%.2f` ends in
        // 970.00, not the exact binary integer ...968.00 that pre-19
        // `Double.toString` digits produced.
        assert_eq!(format_fixed(-99.995, 2), "-100.00");
        assert_eq!(format_fixed(9.999, 0), "10");
        assert_eq!(format_fixed(-9.999, 0), "-10");
        assert_eq!(format_fixed(1.0, 20), "1.00000000000000000000");
        assert_eq!(format_fixed(0.001, 10), "0.0010000000");
        assert_eq!(
            format_fixed(123_456_789.123_456_789, 10),
            "123456789.1234567900"
        );
        assert_eq!(format_fixed2(36_028_797_018_963_968.0), "36028797018963970.00");
        assert_eq!(
            format_fixed(f64::MAX, 2),
            format!("17976931348623157{}.00", "0".repeat(292))
        );
        // The first discarded digit decides even when it is the selected
        // decimal's first digit, far past the output's last position.
        assert_eq!(format_fixed(0.000_499_9, 3), "0.000");
        assert_eq!(format_fixed(0.000_5, 3), "0.001");
        // 2^-44: the nearest 16-digit decimal (…801E-14) lies below the
        // asymmetric round-trip interval of a power of two and parses to
        // the predecessor, so the chosen decimal is the farther neighbour
        // above (…802E-14), not the nearest grid point.
        assert_eq!(
            double_to_string(f64::from_bits(0x3d30_0000_0000_0000)),
            "5.684341886080802E-14"
        );
    }

    #[test]
    fn chosen_decimal_always_round_trips_at_boundaries() {
        // The production slice (`float_to_string` via `json_nbt::tag_to_json`)
        // reparses this text, so a non-round-tripping choice would silently
        // change the plugin-visible number. Pin the invariant where the
        // nearest-grid-point argument is weakest: powers of two (asymmetric
        // interval) and their neighbours, subnormals, and the plain/
        // scientific thresholds.
        for exp in 1..255u32 {
            for delta in -2i64..=2 {
                let bits = ((exp << 23) as i64 + delta) as u32;
                let v = f32::from_bits(bits);
                if v.is_finite() && v != 0.0 {
                    assert_eq!(
                        float_to_string(v).parse::<f32>().map(f32::to_bits),
                        Ok(bits),
                        "f32 {bits:#010x}"
                    );
                }
            }
        }
        for bits in (1..100_000u32).step_by(977) {
            assert_eq!(
                float_to_string(f32::from_bits(bits))
                    .parse::<f32>()
                    .map(f32::to_bits),
                Ok(bits),
                "f32 subnormal {bits:#010x}"
            );
        }
        for exp in 1..2047u64 {
            for delta in -2i64..=2 {
                let bits = ((exp << 52) as i64 + delta) as u64;
                let v = f64::from_bits(bits);
                if v.is_finite() && v != 0.0 {
                    assert_eq!(
                        double_to_string(v).parse::<f64>().map(f64::to_bits),
                        Ok(bits),
                        "f64 {bits:#018x}"
                    );
                }
            }
        }
        for bits in (1..100_000u64).step_by(977) {
            assert_eq!(
                double_to_string(f64::from_bits(bits))
                    .parse::<f64>()
                    .map(f64::to_bits),
                Ok(bits),
                "f64 subnormal {bits:#018x}"
            );
        }
    }
}

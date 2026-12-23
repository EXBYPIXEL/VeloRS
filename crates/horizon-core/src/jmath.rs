//! `java.lang.Math` as HotSpot computes it on the machine Horizon runs on.
//!
//! Visibility audit (grep of `src/` + `crates/`, non-test callers): every
//! `pub` surface here has one outside this crate, so none is demotable
//! without breaking a caller -- `round_f32` (horizon-world/items/command),
//! `floor_i32`/`sin`/`cos`/`atan2` (server `src/`, horizon-world/gameplay),
//! `ceil_i32` (horizon-world `entity_fluid`), `exp`/`round` (server
//! `src/structures.rs`), `log`/`pow` (horizon-world), `acos`
//! (horizon-world `view_direction`), `hypot` (horizon-assets `math`),
//! `clamp_f32` (horizon-world `combat_rules`/`living_health`).
//! The `pub(crate)` surfaces likewise have in-crate production callers
//! (`floor_i64`, `asin`, `java_min`/`java_max`/`clamp` via `geometry`,
//! `java_min_f32`/`java_max_f32` via `density::arithmetic`'s re-export;
//! those two have no caller outside this crate, so they are not `pub`).
//! Vendored-only surfaces with no production caller are already
//! compile-enforced test-only below: `tan`, `log10`, `cbrt`, `atan` and
//! the `Floor` trait are `#[cfg(test)]`. Caller presence in grep is not
//! by itself proof the calling module is wired into live output: e.g.
//! `hypot`'s only caller chain is `horizon-assets`/`horizon-client-*`
//! (no server `src/` caller), while `acos` is server-reached via
//! `src/entities.rs` -> `bedrock_blocking_angle_degrees`. This module is
//! also not yet the single owner its callers suggest: duplicate local
//! math remains outside this file (server `src/` still has many direct
//! `.floor() as i32`, `.atan2()`, `.sin()`/`.cos()`, `.hypot()`, `.ln()`
//! and `powf` sites, and several crates still carry their own `f32`
//! `java_min`/`java_max`/`clamp` copies even though the `f32` forms now
//! live here too). Deleting those duplicates belongs to their owners; until
//! then, do not claim one-owner or live-output status from this file.
//! Exact remaining blockers, none fixable from this file alone:
//! `geometry::trig` still owns `fdlibm_asin`/`fdlibm_atan`/`fdlibm_atan2`
//! (delegated to above) and the `Mth` f32 sin/cos table, and `fdlibm_acos`'s
//! `r(z)` constants duplicate that file's asin polynomial -- consolidating
//! needs the `geometry::trig` owner. The f32 forms below are live:
//! `density::arithmetic` re-exports them (its three local copies deleted),
//! horizon-world `combat_rules` imports `clamp_f32` (its local
//! `java_min(java_max(..))` composition, which differed from `Mth.clamp`'s
//! form for a NaN lower bound, is deleted), and horizon-world
//! `living_health` routes through `clamp_f32` behind its own NaN-max
//! guard.
//! Remaining f32 copies in horizon-world `environment_attributes` and
//! horizon-assets `bake`/`item_model` still need their owners to migrate. Likewise horizon-world still carries f64
//! `java_min`/`java_max` copies (`entity_fluid`, `fluid_box`, `living_fall`,
//! `movement_restitution`, `worldgen::material_extensions`) because the
//! owners here are `pub(crate)`; promoting them before those owners migrate
//! would likewise be a dead `pub`, so the copies stay until that
//! migration. On Windows -- and on every other non-AArch64 target whose
//! libm is not the measured glibc x86-64 one (musl, Bionic, Apple's,
//! the BSDs', wasm) -- `log`, `exp`, `pow` and `sin`/`cos` to |x| = 2^20
//! are correctly rounded (`exact`; fdlibm's full-reduction kernel
//! beyond, never the platform libm), because those libms are distrusted
//! for exactly the reason Microsoft's is.
//!
//! Rust's float functions call the platform's libm, and those round
//! differently: glibc, Apple's libm and fdlibm disagree in the last bit for
//! a few percent of arguments. Vanilla's own results differ between machines
//! too, because HotSpot replaces some `Math` methods with intrinsics:
//!
//! - `atan2`, `atan`, `asin`, `acos`, `hypot` and `cbrt` are `StrictMath`'s
//!   (fdlibm) everywhere.
//! - On x86-64, `sin`, `cos`, `tan`, `exp`, `log`, `log10` and `pow` are
//!   Intel's libm stubs, which round like glibc for nearly every argument;
//!   on glibc x86-64 Linux they use the platform libm, as before. Windows'
//!   libm (Microsoft's) rounds `sin` and `cos` differently for about 3% of
//!   arguments, and `log` for about 0.15%, so there -- and on every other
//!   target whose libm is not that measured glibc one -- they, `exp` and
//!   `pow` are correctly rounded instead (`exact`), as Intel's stubs are for
//!   all but about 0.1% of `sin` and `cos` and about 0.002% of `log`.
//! - On AArch64 only `sin` and `cos` are intrinsics, which compute fdlibm's
//!   `sin` and `cos` with fused multiply-adds (`aarch64`). Everything else
//!   is `StrictMath`, which the Java SE API defines as fdlibm 5.3's results
//!   (`fdlibm`).
//!
//! So these functions return what vanilla returns on the same machine, on
//! glibc Linux and on an Apple silicon Mac alike; on Windows and the
//! other non-glibc targets that holds for
//! `sin`/`cos`/`log`/`exp`/`pow` and the fdlibm functions. They are JVM
//! methods, not ports of a vanilla class, so the comments below name the
//! Java function they compute.

mod fdlibm;

/// `Math.sin` and `Math.cos` as HotSpot computes them on AArch64: fdlibm's
/// algorithm with fused multiply-adds, on every platform.
mod aarch64 {
    pub(super) use super::fdlibm::{cos_fma as cos, sin_fma as sin};
}

/// Java `float` rounding: the `int` closest to `a`, ties toward positive
/// infinity (so `-2.5` is `-2`); `NaN` is 0, and values beyond the `int`
/// range give `i32::MIN` or `i32::MAX`.
#[inline]
pub fn round_f32(a: f32) -> i32 {
    // floor(a + 1/2). The sum is exact in an f64 for 2^-30 <= |a| < 2^31.
    // Below that it rounds to within 2^-30 of 1/2, whose floor is 0 as the
    // exact sum's is; above it the cast saturates either way. The cast also
    // maps NaN to 0.
    floor_i32(f64::from(a) + 0.5)
}

/// `Mth.floor` in a couple of instructions, where `f64::floor` is a libm call: `(int) Math.floor`
/// as the game writes it at every block position, fluid and collision cell.
///
/// A baseline x86-64 build has no `roundsd` (it needs SSE4.1), so `f64::floor` becomes a call into
/// libm on the shipped binaries. Truncating to an integer and stepping down for a negative
/// fraction is the same value without the call, tens of times per entity per tick.
///
/// Exact for every input: it mirrors Java's saturating `(int) Math.floor`, `NaN` and the
/// out-of-range ends included, which `floor_tests` checks against the standard library.
#[inline]
pub fn floor_i32(value: f64) -> i32 {
    // Truncate, then step down when the value was below the truncation. Both casts saturate, so
    // the step down saturates too: below `i32::MIN` stays `i32::MIN`. Written as arithmetic on the
    // comparison's bit, not as a branch: a mob's coordinates are not predictable, and a
    // mispredicted step costs more than the call this replaces.
    let truncated = value as i32;
    truncated.saturating_sub(i32::from(value < f64::from(truncated)))
}

/// [`floor_i32`] as a method, so `x.floor_i32()` reads where `x.floor() as i32` did.
/// Test-only: production callers use the free functions.
#[cfg(test)]
trait Floor {
    /// `Mth.floor` of this value: see [`floor_i32`].
    fn floor_i32(self) -> i32;
    /// `Math.floor` of this value as an `i64` (`x.floor() as i64`): see [`floor_i64`].
    fn floor_i64(self) -> i64;
    /// `Mth.ceil` of this value (`x.ceil() as i32`): see [`ceil_i32`].
    fn ceil_i32(self) -> i32;
}

#[cfg(test)]
impl Floor for f64 {
    #[inline]
    fn floor_i32(self) -> i32 {
        floor_i32(self)
    }

    #[inline]
    fn floor_i64(self) -> i64 {
        floor_i64(self)
    }

    #[inline]
    fn ceil_i32(self) -> i32 {
        ceil_i32(self)
    }
}

/// `Math.floor` as an `i64` (`x.floor() as i64`), without the libm call: see [`floor_i32`].
#[inline]
pub(crate) fn floor_i64(value: f64) -> i64 {
    let truncated = value as i64;
    // No `i64::MAX` guard is needed, unlike the saturating step down at
    // `i64::MIN`: `i64::MAX as f64` is 2^63, and the largest `f64` below
    // it (2^63 - 1024) is still below `i64::MAX`, so it truncates to
    // itself, not by saturation to `i64::MAX`. A truncated `i64::MAX`
    // only arises at or past 2^63, where `value < truncated as f64`
    // (2^63) is already false, so the step down cannot fire there.
    truncated.saturating_sub(i64::from(value < truncated as f64))
}

/// `Mth.ceil` (`(int) Math.ceil`), without the libm call: truncate, then step up when the value
/// was above the truncation, saturating as the Java cast does with `NaN` at 0.
/// Production: `horizon-world` entity-fluid bounds (`Mth.ceil`).
#[inline]
pub fn ceil_i32(value: f64) -> i32 {
    let truncated = value as i32;
    truncated.saturating_add(i32::from(value > f64::from(truncated)))
}

/// Which platform's `Math` behaviour this build follows: AArch64 first,
/// then the measured glibc x86-64 libm, then correctly rounded
/// `sin`/`cos`/`log`/`exp`/`pow` everywhere else. Fixed at compile time;
/// every operation below that differs by platform reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    /// HotSpot on AArch64: fdlibm with fused multiply-adds for `sin`/`cos`.
    Aarch64,
    /// An untrusted libm (Windows, musl, Bionic, Apple's, the BSDs',
    /// wasm, a non-x86-64 glibc): correctly rounded `sin`, `cos`,
    /// `log`, `exp` and `pow` instead of the platform libm, which rounds
    /// them unlike Java's x86-64 intrinsics just as Microsoft's does.
    /// Only glibc x86-64 was measured to round like Intel's stubs, so
    /// only it may answer through the platform libm below.
    Exact,
    /// glibc on x86-64 Linux: the platform libm.
    Libm,
}

/// The platform selection, as a pure function so every target shape is
/// pinned by a unit test, not only the one this build happens to be.
const fn platform_for(is_aarch64: bool, is_x86_64: bool, is_glibc_linux: bool) -> Platform {
    if is_aarch64 {
        Platform::Aarch64
    } else if is_x86_64 && is_glibc_linux {
        Platform::Libm
    } else {
        Platform::Exact
    }
}

/// The platform this build follows.
const PLATFORM: Platform = platform_for(
    cfg!(target_arch = "aarch64"),
    cfg!(target_arch = "x86_64"),
    cfg!(all(target_os = "linux", target_env = "gnu")),
);

/// Java `sin`.
#[inline]
pub fn sin(x: f64) -> f64 {
    match PLATFORM {
        Platform::Aarch64 => aarch64::sin(x),
        Platform::Exact => exact::sin(x),
        Platform::Libm => x.sin(),
    }
}

/// Java `cos`.
#[inline]
pub fn cos(x: f64) -> f64 {
    match PLATFORM {
        Platform::Aarch64 => aarch64::cos(x),
        Platform::Exact => exact::cos(x),
        Platform::Libm => x.cos(),
    }
}

/// Java `tan`. On AArch64 this is not an intrinsic, so it is `StrictMath`'s
/// fdlibm result (`fdlibm::tan`), not the `libm` crate's approximation of it.
/// On an `Exact` target the distrusted platform libm must not answer
/// either (the reason `sin`/`cos`/`log`/`exp` are correctly rounded
/// there), so fdlibm's kernel answers there too; that is `StrictMath`'s
/// result, which can differ one ulp from the x86-64 Intel intrinsic, the
/// same compromise `exact::sin` makes beyond |x| = 2^20. Only the
/// measured glibc x86-64 libm answers through the platform.
/// Test-only: Horizon's only callers are client camera projection
/// (`horizon-client-render`), which a Bedrock server has no equivalent of;
/// kept pinned as above, not wired to an invented caller.
#[cfg(test)]
fn tan(x: f64) -> f64 {
    match PLATFORM {
        Platform::Aarch64 | Platform::Exact => fdlibm::tan(x),
        Platform::Libm => x.tan(),
    }
}

/// Java `exp`. On AArch64 this is not an intrinsic, so it is `StrictMath`'s
/// fdlibm result (`fdlibm::exp`), not the `libm` crate's approximation of it.
/// Production: the Bedrock server's village terrain adaptation
/// (`village_beard_target` in `src/structures.rs`) blends the apron with
/// this Gaussian weight; vanilla's density beard kernel itself is
/// `Math.pow(Math.E, ...)` (`density::beardifier` via [`pow`]).
#[inline]
pub fn exp(x: f64) -> f64 {
    match PLATFORM {
        Platform::Aarch64 => fdlibm::exp(x),
        // An untrusted libm rounds `exp` unlike Java's x86-64
        // intrinsic, as it does `sin`/`cos`/`log`: correctly rounded
        // instead.
        Platform::Exact => exact::exp(x),
        Platform::Libm => x.exp(),
    }
}

/// Java `log`.
#[inline]
pub fn log(x: f64) -> f64 {
    match PLATFORM {
        Platform::Aarch64 => fdlibm::log(x),
        Platform::Exact => exact::log(x),
        Platform::Libm => x.ln(),
    }
}

/// Java `log10`. As [`tan`]: `StrictMath`'s fdlibm result on AArch64
/// and on `Exact` targets (whose platform libm is distrusted), the
/// platform libm only on measured glibc x86-64.
/// Test-only: Horizon's only caller is the client options file
/// (`horizon-client-render`), which a Bedrock server has no equivalent of;
/// kept pinned as above, not wired to an invented caller.
#[cfg(test)]
fn log10(x: f64) -> f64 {
    match PLATFORM {
        Platform::Aarch64 | Platform::Exact => fdlibm::log10(x),
        Platform::Libm => x.log10(),
    }
}

/// Whether `y` is a finite integer, and if so whether it is odd:
/// `Some(odd)`, or `None` for a non-integer, a subnormal, `NaN` and the
/// infinities. Read from the exponent and mantissa bits instead of
/// `y.fract() == 0.0 && y % 2.0 != 0.0`: on a baseline x86-64 build
/// both of those are libm calls (`trunc` and `fmod`), and `pow` paid
/// them on every call -- a positive base included, where the parity
/// cannot affect the result -- before it even dispatched to a kernel.
fn integer_parity(y: f64) -> Option<bool> {
    let bits = y.to_bits();
    let biased_exp = ((bits >> 52) & 0x7ff) as i32;
    if biased_exp == 0x7ff {
        return None; // NaN or infinite.
    }
    if biased_exp == 0 {
        // Zero is even; a subnormal is a non-integer.
        return (bits & 0x7fff_ffff_ffff_ffff == 0).then_some(false);
    }
    let exp = biased_exp - 1023;
    if exp < 0 {
        return None; // 0 < |y| < 1.
    }
    if exp > 52 {
        return Some(false); // The spacing is at least 2, so always even.
    }
    // The integer's low bit is mantissa bit `52 - exp`; every bit below
    // it must be zero for `y` to be an integer at all.
    let mantissa = (bits & 0x000f_ffff_ffff_ffff) | 0x0010_0000_0000_0000;
    let shift = 52 - exp;
    if mantissa & ((1u64 << shift) - 1) != 0 {
        None
    } else {
        Some((mantissa >> shift) & 1 == 1)
    }
}

/// Java `pow`. On AArch64 this is not an intrinsic, so it is `StrictMath`'s
/// fdlibm result (`fdlibm::pow`), not the `libm` crate's approximation of it.
/// On an `Exact` target the distrusted platform libm must not answer
/// either (the reason `sin`/`cos`/`log`/`exp` are correctly rounded
/// there), so `exact::pow` computes the correctly rounded result; only
/// the measured glibc x86-64 libm answers through the platform.
pub fn pow(x: f64, y: f64) -> f64 {
    // Java differs from C here: a NaN exponent, or |x| == 1 with an infinite
    // exponent, yields NaN (C returns 1.0). A zero exponent is 1.0 for any
    // x, NaN included, on every platform path below. The remaining
    // `Math.pow` special cases (signed zeros, infinities, a negative
    // finite base with a non-integer exponent) are also spelled out
    // instead of trusting each platform libm to sign them as Java does
    // -- Windows' libm is exactly the one this module already distrusts
    // for `sin`/`cos`/`log`.
    if y == 0.0 {
        return 1.0;
    }
    if y.is_nan() || x.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
        return f64::NAN;
    }
    // The spec's other identity: an exponent of 1.0 returns the base
    // itself, signed zero and infinities included, rather than whatever
    // the platform libm (or fdlibm's exp/log path) rounds it to.
    if y == 1.0 {
        return x;
    }
    // A finite odd-integer exponent is what carries the sign of a
    // negative zero/infinite base through the result, and a negative
    // finite base needs an integer exponent at all. A positive base
    // (the density beardifier's `Math.pow(Math.E, ...)`) needs neither,
    // so it skips the parity test entirely.
    let parity = if x.is_sign_negative() {
        integer_parity(y)
    } else {
        None
    };
    let odd_integer = parity == Some(true);
    if x == 0.0 {
        let negative = odd_integer;
        return if y > 0.0 {
            if negative { -0.0 } else { 0.0 }
        } else if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if x.is_infinite() {
        let negative = odd_integer;
        return if y > 0.0 {
            if negative { f64::NEG_INFINITY } else { f64::INFINITY }
        } else if negative {
            -0.0
        } else {
            0.0
        };
    }
    if y.is_infinite() {
        // |x| == 1 returned NaN above; here |x| is finite and nonzero.
        return if (x.abs() > 1.0) == (y > 0.0) {
            f64::INFINITY
        } else {
            0.0
        };
    }
    // A negative `x` here is finite and `y` is finite (the infinite
    // exponent returned above), so a missing parity is exactly the
    // non-integer exponent Java answers NaN for.
    if x < 0.0 && parity.is_none() {
        return f64::NAN;
    }
    match PLATFORM {
        Platform::Aarch64 => fdlibm::pow(x, y),
        Platform::Exact => exact::pow(x, y),
        Platform::Libm => x.powf(y),
    }
}

/// Java `cbrt`: `StrictMath`'s fdlibm result on every platform, as
/// [`atan`] already was. `Math.cbrt` delegates to `StrictMath.cbrt` and
/// is not a HotSpot intrinsic on x86-64 either, so the platform libm is
/// never Java's result here: glibc rounds some arguments one ulp away
/// from fdlibm (the vectors in `demoted_math_functions_match_java_at_exact_points`).
/// Test-only: no caller anywhere in Horizon (server or client) and none in
/// the Bedrock server; kept pinned to Java's result, not wired to an
/// invented caller.
#[cfg(test)]
fn cbrt(x: f64) -> f64 {
    fdlibm::cbrt(x)
}

/// Java `atan2`: `StrictMath`'s fdlibm result on every platform.
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    crate::geometry::trig::fdlibm_atan2(y, x)
}

/// Java `atan`: `StrictMath`'s fdlibm result on every platform, as
/// [`atan2`] already was, not the `libm` crate's approximation of it.
/// Test-only: no caller anywhere in Horizon (server or client; `atan2` is
/// the one vanilla uses) and none in the Bedrock server; kept pinned to
/// Java's result, not wired to an invented caller.
#[cfg(test)]
fn atan(x: f64) -> f64 {
    crate::geometry::trig::fdlibm_atan(x)
}

/// Java `asin`: `StrictMath`'s fdlibm result on every platform, as
/// [`atan2`] already was, not the `libm` crate's approximation of it.
/// Production: `Vec3::rotation` pitch (`Math.asin(-y / length)`).
#[inline]
pub(crate) fn asin(x: f64) -> f64 {
    crate::geometry::trig::fdlibm_asin(x)
}

/// Java `acos`: `StrictMath`'s fdlibm result on every platform, as
/// [`asin`] already was, not the `libm` crate's (or the platform C
/// library's) differently rounded approximation of it. Production:
/// `horizon-world` `view_direction::blocking_angle`; its local
/// `libm::acos` duplicate is deleted.
#[inline]
pub fn acos(x: f64) -> f64 {
    fdlibm_acos(x)
}

// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//
// Developed at SunSoft, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
//
// The notice above covers `fdlibm_acos` below, a Rust port of fdlibm 5.3's
// e_acos.c (https://www.netlib.org/fdlibm/), as `geometry::trig`'s
// `fdlibm_asin` ports e_asin.c; the polynomial constants are shared.

/// fdlibm `__ieee754_acos`, as Java's `acos` computes it.
#[allow(clippy::excessive_precision, clippy::approx_constant, clippy::eq_op)] // fdlibm's constants and NaN, verbatim.
fn fdlibm_acos(x: f64) -> f64 {
    const PIO2_HI: f64 = 1.570_796_326_794_896_558_00e+00;
    const PIO2_LO: f64 = 6.123_233_995_736_766_035_87e-17;
    const HUGE: f64 = 1.000_000_000_000_000_000_00e+300;
    /// fdlibm's `R(z)`: the rational correction with `asin(w) = w + w * R(w * w)`.
    fn r(z: f64) -> f64 {
        const PS0: f64 = 1.666_666_666_666_666_574_15e-01;
        const PS1: f64 = -3.255_658_186_224_009_154_05e-01;
        const PS2: f64 = 2.012_125_321_348_629_258_81e-01;
        const PS3: f64 = -4.005_553_450_067_941_140_27e-02;
        const PS4: f64 = 7.915_349_942_898_145_321_76e-04;
        const PS5: f64 = 3.479_331_075_960_211_675_70e-05;
        const QS1: f64 = -2.403_394_911_734_414_218_78e+00;
        const QS2: f64 = 2.020_945_760_233_505_694_71e+00;
        const QS3: f64 = -6.882_839_716_054_532_930_30e-01;
        const QS4: f64 = 7.703_815_055_590_193_527_91e-02;
        let p = z * (PS0 + z * (PS1 + z * (PS2 + z * (PS3 + z * (PS4 + z * PS5)))));
        let q = 1.0 + z * (QS1 + z * (QS2 + z * (QS3 + z * QS4)));
        p / q
    }
    let bits = x.to_bits();
    let hx = (bits >> 32) as i32;
    let ix = hx & 0x7fff_ffff;
    if ix >= 0x3ff0_0000 {
        if ((ix - 0x3ff0_0000) as u32 | bits as u32) == 0 {
            // |x| == 1: acos(1) is +0, acos(-1) is pi.
            return if hx < 0 {
                2.0 * PIO2_HI + 2.0 * PIO2_LO
            } else {
                0.0
            };
        }
        return (x - x) / (x - x);
    } else if ix < 0x3fe0_0000 {
        // |x| < 0.5.
        if ix <= 0x3c80_0000 && HUGE + x > 1.0 {
            // |x| < 2^-56: acos(x) rounds to pi/2 (the sum only forces the
            // inexact flag in C; the value is what matters here).
            return PIO2_HI + PIO2_LO;
        }
        let w = r(x * x);
        return PIO2_HI - (x - (PIO2_LO - x * w));
    } else if hx < 0 {
        // x < -0.5: acos(x) = pi - 2 * asin(sqrt((1 + x) / 2)).
        let z = (1.0 + x) * 0.5;
        let p = r(z);
        let w = z.sqrt();
        let t = w + p * w;
        return 2.0 * (PIO2_HI - (t - PIO2_LO));
    }
    // x > 0.5: acos(x) = 2 * asin(sqrt((1 - x) / 2)).
    let z = (1.0 - x) * 0.5;
    let w = z.sqrt();
    let p = r(z);
    let t = w + p * w;
    2.0 * t
}

/// Java `hypot`: `StrictMath`'s fdlibm result on every platform, as
/// [`atan2`] already was, not the platform C library's (or the `libm`
/// crate's) differently rounded approximation of it. Production:
/// `horizon-assets`' `math::qr_givens` (JOML's
/// `MatrixUtil.qrGivensQuat`, `f32`s widened to `f64` as it calls
/// `Math.hypot`); its local `f64::hypot` duplicate is deleted.
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    fdlibm::hypot(x, y)
}

/// Java `double` rounding: `Math.round` — the closest `long`, ties toward
/// positive infinity (so `-2.5` is `-2`), saturating, `NaN` is 0. It is
/// not `(long) Math.floor(x + 0.5)`: that addition rounds the largest
/// `double` below a half (`0.49999999999999994`, `1.4999999999999998`)
/// up across the integer, so the JDK computes the result from the raw
/// bits instead, and this is that algorithm copied: `r` is `x / ulp(x)`
/// as an integer, `(r >> shift)` is `floor(2x)`, and
/// `((r >> shift) + 1) >> 1` is the closest integer with ties up.
/// Outside the shift range `x` is already integral (or `NaN`, infinite,
/// subnormal, or past the `long` range), where the saturating cast is
/// Java's answer.
/// Production: the Bedrock server's village terrain adaptation
/// (`village_beard_target` in `src/structures.rs`) rounds its blended
/// apron height with this, ties toward positive infinity where Rust
/// `f64::round` would step away from zero on a negative half; likewise
/// `horizon-world` stronghold ring placement (`ring_searches`) and
/// structure formations' `average` height. Their local
/// `(v + 0.5).floor()` duplicates are deleted; this is the one owner.
#[inline]
pub fn round(x: f64) -> i64 {
    let bits = x.to_bits() as i64;
    let biased_exp = (bits & 0x7ff0_0000_0000_0000) >> 52;
    // SIGNIFICAND_WIDTH - 2 + EXP_BIAS - biasedExp, as the JDK writes it.
    let shift = 1074 - biased_exp;
    if (0..64).contains(&shift) {
        let mut r = (bits & 0x000f_ffff_ffff_ffff) | 0x0010_0000_0000_0000;
        if bits < 0 {
            r = -r;
        }
        ((r >> shift) + 1) >> 1
    } else {
        x as i64
    }
}

/// Java `Math.min(double, double)`: a `NaN` argument makes the result
/// `NaN` (Rust `f64::min` returns the other argument instead), and
/// `-0.0` is smaller than `+0.0`. Production: `geometry`'s `Aabb`
/// bounds, `WorldBorder` and voxel-shape clipping, which re-export
/// this single owner instead of carrying local copies.
#[inline]
pub(crate) fn java_min(a: f64, b: f64) -> f64 {
    // The unequal case (the density/geometry hot path) settles in one
    // or two comparisons; only equality -- signed zeros included,
    // where the `or` of the bits is the `-0.0` Java orders first, and
    // for a nonzero equal pair it is that pair's own bits -- and a
    // `NaN` argument, which neither comparison orders, reach the
    // slow path. The old form paid two `is_nan` tests and both zero
    // tests before its comparison on every call.
    if a < b {
        a
    } else if b < a {
        b
    } else if a == b {
        f64::from_bits(a.to_bits() | b.to_bits())
    } else if a.is_nan() {
        a
    } else {
        b
    }
}

/// Java `Math.max(double, double)`: a `NaN` argument makes the result
/// `NaN` (Rust `f64::max` returns the other argument instead), and
/// `+0.0` is larger than `-0.0`. Production: see [`java_min`].
#[inline]
pub(crate) fn java_max(a: f64, b: f64) -> f64 {
    // As [`java_min`]: unequal settles first, equality (the `and` of
    // the bits is the `+0.0` Java orders last, and a nonzero equal
    // pair's own bits) and `NaN` take the slow path.
    if a > b {
        a
    } else if b > a {
        b
    } else if a == b {
        f64::from_bits(a.to_bits() & b.to_bits())
    } else if a.is_nan() {
        a
    } else {
        b
    }
}

/// `Mth.clamp(double, double, double)`, as vanilla writes it:
/// `value < min ? min : Math.min(value, max)`. That order is the
/// semantics, not an optimization: a `NaN` value stays `NaN` through
/// [`java_min`] where Rust `f64::clamp` would panic on the unordered
/// comparison, and unordered bounds keep the copied result instead of
/// being rejected as Java 21's `Math.clamp` would reject them.
/// Production: see [`java_min`].
#[inline]
pub(crate) fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min
    } else {
        java_min(value, max)
    }
}

/// Java `Math.min(float, float)`: a `NaN` argument makes the result
/// `NaN` (Rust `f32::min` returns the other argument instead), and
/// `-0.0` is smaller than `+0.0`. The canonical `f32::NAN` is returned
/// for a `NaN` argument, bit-identical to the deleted local copies.
/// Production: `density::arithmetic` (density unary/binary minimum,
/// interval and spline bounds, end-island heights, via its re-export).
#[inline]
pub(crate) fn java_min_f32(a: f32, b: f32) -> f32 {
    // As [`java_min`], with the canonical `NaN` this form returns.
    if a < b {
        a
    } else if b < a {
        b
    } else if a == b {
        f32::from_bits(a.to_bits() | b.to_bits())
    } else {
        f32::NAN
    }
}

/// Java `Math.max(float, float)`: a `NaN` argument makes the result
/// `NaN`, and `+0.0` is larger than `-0.0`. Production: see
/// [`java_min_f32`].
#[inline]
pub(crate) fn java_max_f32(a: f32, b: f32) -> f32 {
    // As [`java_max`], with the canonical `NaN` this form returns.
    if a > b {
        a
    } else if b > a {
        b
    } else if a == b {
        f32::from_bits(a.to_bits() & b.to_bits())
    } else {
        f32::NAN
    }
}

/// `Mth.clamp(float, float, float)`, as vanilla writes it:
/// `value < min ? min : Math.min(value, max)`. That order is the
/// semantics: a `NaN` value or `NaN` max stays `NaN` through
/// [`java_min_f32`], a `NaN` min is skipped by the false comparison
/// (unlike a `java_min(java_max(..))` composition), and unordered
/// bounds keep the copied result. Production: `density::arithmetic`
/// (density `Clamp` op and end-island candidate heights, via its
/// re-export), whose deleted local copy had exactly this form, and
/// horizon-world `combat_rules` / `living_health` (the latter behind
/// its own NaN-max guard), whose local compositions are deleted.
#[inline]
pub fn clamp_f32(value: f32, min: f32, max: f32) -> f32 {
    if value < min {
        min
    } else {
        java_min_f32(value, max)
    }
}

/// `sin`, `cos`, `log`, `exp` and `pow` correctly rounded, for Windows and
/// every other target whose libm rounds them unlike Java's x86-64
/// intrinsics (see [`Platform::Exact`]). Double-double arithmetic (two
/// `f64`s per value): `x` reduced by a four-part pi/2 (`log`: split into a
/// power of two and a mantissa near 1; `exp`: reduced by a multiple of ln 2;
/// `pow`: `exp(y * ln |x|)` in double-double, the sign carried by an
/// odd-integer exponent and a power-of-two base answered exactly),
/// a short series checked against an error bound, and where the bound leaves
/// the rounding open, the full series with its terms summed exactly. Checked
/// against 400-bit results on 1.3 million arguments (`sin`, `cos`), small
/// ones and ones next to multiples of pi/2 among them, `log` against
/// 70-digit results on 374,000 arguments (none wrong; every power of two,
/// subnormals and the arguments near 1 among them), and `exp` against
/// 200-bit results on 60,000 arguments (none wrong; subnormal results and
/// the overflow edge among them); not a proof. A result left open by the
/// series' 2^-100 is rounded as the series gives it.
mod exact {
    /// A value `hi + lo` with |lo| <= ulp(hi) / 2.
    #[derive(Clone, Copy)]
    struct Dd(f64, f64);

    /// `a + b` exactly, as a sum and its rounding error (Knuth).
    fn two_sum(a: f64, b: f64) -> Dd {
        let s = a + b;
        let v = s - a;
        Dd(s, (a - (s - v)) + (b - v))
    }

    /// `a + b` exactly when |a| >= |b| (Dekker).
    fn fast_two_sum(a: f64, b: f64) -> Dd {
        let s = a + b;
        Dd(s, b - (s - a))
    }

    /// Dekker's split of `a` into high and low halves.
    fn dekker_split(a: f64) -> (f64, f64) {
        let t = 134_217_729.0 * a; // 2^27 + 1
        let hi = t - (t - a);
        (hi, a - hi)
    }

    /// `a * b` exactly, as a product and its rounding error (Dekker's split, no fused multiply-add).
    fn two_prod(a: f64, b: f64) -> Dd {
        let p = a * b;
        let (ah, al) = dekker_split(a);
        let (bh, bl) = dekker_split(b);
        Dd(p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
    }

    impl Dd {
        fn add(self, b: Dd) -> Dd {
            let s = two_sum(self.0, b.0);
            let t = two_sum(self.1, b.1);
            let s = fast_two_sum(s.0, s.1 + t.0);
            fast_two_sum(s.0, s.1 + t.1)
        }
        /// `self + b` for a plain `f64` (the reduction constants in
        /// [`reduce`]/[`k_ln2`]/[`exp_dd`] and the f64 tails in
        /// [`fast`]/[`log_fast`]): [`Dd::add`] with `Dd(b, 0.0)`,
        /// minus the second `two_sum`. For a finite `lo` -- the
        /// `Dd` invariant at every call site -- `two_sum(lo, 0.0)`
        /// is `(lo + 0.0, 0.0)` (the `+ 0.0` is what turns a
        /// `-0.0` lo into the `+0.0` that `two_sum` returns), so
        /// substituting those two values is bit-identical, signed
        /// zeros included, and saves five of that `two_sum`'s six
        /// flops on every exact `sin`/`cos`/`log`/`exp`/`pow`.
        fn add_f64(self, b: f64) -> Dd {
            let s = two_sum(self.0, b);
            let s = fast_two_sum(s.0, s.1 + (self.1 + 0.0));
            fast_two_sum(s.0, s.1 + 0.0)
        }
        fn mul(self, b: Dd) -> Dd {
            let p = two_prod(self.0, b.0);
            fast_two_sum(p.0, p.1 + (self.0 * b.1 + self.1 * b.0))
        }
        /// Divided by a small whole number (exact in an `f64`): every
        /// caller passes one under 2^10 (series denominators to 812),
        /// whose Dekker split is `(d, 0)`, so `two_prod(q, d)`'s error
        /// term collapses to `(ah * d - p) + al * d` and splitting `d`
        /// -- a multiply and two subtractions, plus the two products
        /// by its zero low half -- is skipped on every term of the
        /// `exp`/`log`/`pow`/`sin`/`cos` series. Bit-identical to the
        /// `two_prod` form: the dropped terms are exact zeros.
        fn div(self, d: f64) -> Dd {
            let q = self.0 / d;
            let p = q * d;
            let (ah, al) = dekker_split(q);
            let e = (ah * d - p) + al * d;
            let r = ((self.0 - p) - e + self.1) / d;
            fast_two_sum(q, r)
        }
        /// `self / d` for a small whole number `d < 65`, by
        /// multiplying by the reciprocal instead of dividing: a
        /// baseline x86-64 `divsd` has ~13 cycles of latency and
        /// [`Dd::div`] pays two of them in series on every term of
        /// the `exp`/`log`/`pow`/`sin`/`cos` fast series, whose
        /// terms are a recurrence and cannot overlap. The quotient
        /// digit `q` can land one ulp from `self.0 / d`, but the
        /// residual term is computed from that `q` exactly as in
        /// [`Dd::div`], so `q + r` still carries the quotient to
        /// about 2^-105 relative -- the representation's hi/lo
        /// split can differ in the last bit, the value cannot
        /// drift. Only the fast paths use this, where the result
        /// is either checked against a 2^-60 rounding bound with
        /// the exact series as fallback (`exp_fast`, `log_fast`,
        /// `fast`) or feeds `pow`'s 2^-100 error budget
        /// (`log_dd`); the fallback series keep [`Dd::div`], so
        /// the correctly rounded claim rests on the same terms
        /// as before wherever the fast path cannot decide.
        fn div_small(self, d: u32) -> Dd {
            const RECIP: [f64; 65] = {
                let mut t = [0.0; 65];
                let mut i = 1;
                while i < 65 {
                    t[i] = 1.0 / i as f64;
                    i += 1;
                }
                t
            };
            let inv = RECIP[d as usize];
            let df = f64::from(d);
            let q = self.0 * inv;
            let p = q * df;
            let (ah, al) = dekker_split(q);
            let e = (ah * df - p) + al * df;
            let r = ((self.0 - p) - e + self.1) * inv;
            fast_two_sum(q, r)
        }
        fn neg(self) -> Dd {
            Dd(-self.0, -self.1)
        }
        /// `self * y` for a normal nonzero `y` of any magnitude: `y` is
        /// split into a mantissa in [1, 2) and a power of two, so
        /// Dekker's split in `two_prod` never overflows on a huge `y`
        /// whose product with a tiny `self` is moderate (the `pow`
        /// near-one-base case), and the final scaling by a power of
        /// two is exact where the product itself is in range.
        fn mul_f64(self, y: f64) -> Dd {
            let bits = y.to_bits();
            let e = ((bits >> 52) & 0x7ff) as i32 - 1023;
            let ym = f64::from_bits((bits & 0x800f_ffff_ffff_ffff) | 0x3ff0_0000_0000_0000);
            let p = self.mul(Dd(ym, 0.0));
            let scale = f64::from_bits(((e + 1023) as u64) << 52);
            Dd(p.0 * scale, p.1 * scale)
        }
    }

    /// pi/2 = P1 + P2 + P3 + P4 to 2^-160: the first three have 33 significant bits, so `k * Pn` is
    /// exact for |k| < 2^20.
    const P1: f64 = f64::from_bits(0x3FF9_21FB_5440_0000);
    const P2: f64 = f64::from_bits(0x3DD0_B461_1A60_0000);
    const P3: f64 = f64::from_bits(0x3BA3_198A_2E00_0000);
    const P4: f64 = f64::from_bits(0x397B_839A_2520_49C1);

    /// The integer nearest `v`, ties to even, for `|v| <= 2^51` (both
    /// callers are far inside that: a quadrant count under 2^20 and a
    /// `ln 2` multiple under 2^11). Not `f64::round`: a baseline
    /// x86-64 build has no `roundsd` (it needs SSE4.1), so `round`
    /// is a libm call there -- the same call [`super::floor_i32`]
    /// exists to avoid -- and the `Exact` kernels paid it on every
    /// `sin`/`cos` ([`reduce`]) and every `exp`/`pow` ([`exp_dd`]).
    /// Adding 2^52 + 2^51 puts the sum in [2^52, 2^53), where the
    /// spacing is 1, so the addition itself rounds to the nearest
    /// integer (ties to even, as every IEEE rounding here does) and
    /// subtracting the constant back is exact. The tie direction is
    /// the one difference from `f64::round` (which ties away from
    /// zero), and neither caller can tell: at a tie either neighbour
    /// leaves the reduced argument in the same range (`|r|` about
    /// pi/4 in [`reduce`], about `ln 2 / 2` in [`exp_dd`]), with the
    /// quadrant / power-of-two scaling following the `k` chosen.
    /// A small negative `v` gives `+0.0` where `round` gives `-0.0`;
    /// both callers only multiply `k` by a constant or cast it to
    /// `i32`, where the zero's sign cannot reach the result.
    pub(super) fn nearest_int(v: f64) -> f64 {
        const MAGIC: f64 = 6_755_399_441_055_744.0; // 2^52 + 2^51
        (v + MAGIC) - MAGIC
    }

    /// `x - k * pi/2` and the quadrant `k mod 4`, for |x| <= 2^20.
    fn reduce(x: f64) -> (Dd, u32) {
        let k = nearest_int(x * std::f64::consts::FRAC_2_PI);
        let r = Dd(x - k * P1, 0.0)
            .add_f64(-(k * P2))
            .add_f64(-(k * P3))
            .add(two_prod(k, P4).neg());
        (r, (k as i64 & 3) as u32)
    }

    /// `sum(xs)` rounded once, exactly (Shewchuk's partials, with the half-way fix-up of a final
    /// rounding that a running sum can't see).
    fn exact_sum(xs: &[f64]) -> f64 {
        let mut partials = [0.0f64; 64];
        let mut len = 0;
        for &x0 in xs {
            let mut x = x0;
            let mut i = 0;
            for j in 0..len {
                let mut y = partials[j];
                if x.abs() < y.abs() {
                    std::mem::swap(&mut x, &mut y);
                }
                let hi = x + y;
                let lo = y - (hi - x);
                if lo != 0.0 {
                    partials[i] = lo;
                    i += 1;
                }
                x = hi;
            }
            partials[i] = x;
            len = i + 1;
        }
        if len == 0 {
            return 0.0;
        }
        let mut n = len - 1;
        let mut hi = partials[n];
        let mut lo = 0.0;
        while n > 0 {
            let x = hi;
            n -= 1;
            let y = partials[n];
            hi = x + y;
            lo = y - (hi - x);
            if lo != 0.0 {
                break;
            }
        }
        if n > 0 && ((lo < 0.0 && partials[n - 1] < 0.0) || (lo > 0.0 && partials[n - 1] > 0.0)) {
            let y = lo * 2.0;
            let x = hi + y;
            if y == x - hi {
                hi = x;
            }
        }
        hi
    }

    /// sin(r) or cos(r) for |r| <= pi/4 + a little: the Taylor series to below 2^-110, each term
    /// kept as a double-double and the terms summed exactly. The leading terms are exact for a small
    /// `x` (r = x), where cos x and sin x come closest to half-way between two doubles.
    fn series(r: Dd, cos: bool) -> f64 {
        let r2 = r.mul(r);
        let mut parts = [0.0f64; 32];
        let mut len = 0;
        let (mut term, first) = if cos { (Dd(1.0, 0.0), 1.0) } else { (r, 2.0) };
        parts[0] = term.0;
        parts[1] = term.1;
        len += 2;
        for n in 1..=14 {
            let k = 2.0 * f64::from(n) + first - 1.0;
            term = term.mul(r2).div(k * (k - 1.0)).neg();
            parts[len] = term.0;
            parts[len + 1] = term.1;
            len += 2;
        }
        exact_sum(&parts[..len])
    }

    /// Taylor coefficients 1/n! with alternating sign, for the f64 tails: sin from r^7, cos from r^8.
    const SIN_TAIL: [f64; 9] = [
        -1.0 / 5040.0,
        1.0 / 362880.0,
        -1.0 / 39916800.0,
        1.0 / 6227020800.0,
        -1.0 / 1307674368000.0,
        1.0 / 355687428096000.0,
        -1.0 / 121645100408832000.0,
        1.0 / 51090942171709440000.0,
        -1.0 / 25852016738884976640000.0,
    ];
    const COS_TAIL: [f64; 8] = [
        1.0 / 40320.0,
        -1.0 / 3628800.0,
        1.0 / 479001600.0,
        -1.0 / 87178291200.0,
        1.0 / 20922789888000.0,
        -1.0 / 6402373705728000.0,
        1.0 / 2432902008176640000.0,
        -1.0 / 1124000727777607680000.0,
    ];

    fn horner(c: &[f64], x: f64) -> f64 {
        c.iter().rev().fold(0.0, |acc, &k| acc * x + k)
    }

    /// sin(r) or cos(r) to about 2^-64: the first terms in double-double, the small rest in f64.
    fn fast(r: Dd, cos: bool) -> Dd {
        let r2 = r.mul(r);
        let x2 = r2.0;
        if cos {
            let t2 = r2.div_small(2).neg();
            let t4 = r2.mul(r2).div_small(24);
            let t6 = t4.mul(r2).div_small(30).neg();
            let tail = x2 * x2 * x2 * x2 * horner(&COS_TAIL, x2);
            Dd(1.0, 0.0).add(t2).add(t4).add(t6).add_f64(tail)
        } else {
            let t3 = r2.mul(r).div_small(6).neg();
            let t5 = t3.mul(r2).div_small(20).neg();
            let tail = r.0 * x2 * x2 * x2 * horner(&SIN_TAIL, x2);
            r.add(t3).add(t5).add_f64(tail)
        }
    }

    /// Rounds `v` when its error bound can't change the rounding, else `None`.
    fn rounded(v: Dd) -> Option<f64> {
        let e = v.0.abs() * f64::from_bits(0x3C30_0000_0000_0000); // 2^-60
        let (a, b) = (v.0 + (v.1 - e), v.0 + (v.1 + e));
        (a == b).then_some(a)
    }

    /// sin (`cos == false`) or cos of a reduced angle in quadrant `q`.
    fn eval(r: Dd, q: u32, cos: bool) -> f64 {
        // sin(x) = sin r, cos r, -sin r, -cos r in quadrants 0..3; cos(x) is a quadrant later.
        let q = (q + u32::from(cos)) & 3;
        let want_cos = q & 1 == 1;
        let v = rounded(fast(r, want_cos)).unwrap_or_else(|| series(r, want_cos));
        if q >= 2 { -v } else { v }
    }

    /// `sin(x)` rounded to nearest to |x| = 2^20; beyond it fdlibm's
    /// `StrictMath` kernel, whose full argument reduction keeps a huge
    /// finite argument finite in [-1, 1] as Java's does. The platform
    /// libm this module exists to distrust off glibc must not answer
    /// there: it rounds differently for percent-scale shares of
    /// arguments and need not reduce huge ones at all.
    pub(super) fn sin(x: f64) -> f64 {
        if x.abs() < f64::from_bits(0x3E40_0000_0000_0000) {
            // |x| < 2^-27: sin x rounds to x (0 included).
            return x;
        }
        if x.is_nan() || x.abs() > 1_048_576.0 {
            return super::fdlibm::sin(x);
        }
        let (r, q) = reduce(x);
        eval(r, q, false)
    }

    /// `cos(x)` rounded to nearest to |x| = 2^20; beyond it fdlibm's
    /// `StrictMath` kernel, as [`sin`] above.
    pub(super) fn cos(x: f64) -> f64 {
        if x.abs() < f64::from_bits(0x3E40_0000_0000_0000) {
            // |x| < 2^-27: cos x rounds to 1.
            return 1.0;
        }
        if x.is_nan() || x.abs() > 1_048_576.0 {
            return super::fdlibm::cos(x);
        }
        let (r, q) = reduce(x);
        eval(r, q, true)
    }

    /// ln 2 = L1 + L2 + L3 to 2^-136: the first two have 40 significant bits, so `k * Ln` is exact
    /// for |k| < 2^13 (a double's exponent is below 2^11).
    const L1: f64 = f64::from_bits(0x3FE6_2E42_FEFA_2000);
    const L2: f64 = f64::from_bits(0x3D69_EF35_793C_6000);
    const L3: f64 = f64::from_bits(0x3AE6_7300_7E5E_D5E8);

    /// `k * ln 2` as a double-double.
    fn k_ln2(k: f64) -> Dd {
        Dd(k * L1, 0.0).add_f64(k * L2).add(two_prod(k, L3))
    }

    /// The series' last term is s^43 / 43, below 2^-110 of s for |s| <= 0.1716.
    const LOG_TERMS: u32 = 22;

    /// 1/7, 1/9, ... 1/43 for the f64 tail of atanh.
    const LOG_TAIL: [f64; 19] = [
        1.0 / 7.0,
        1.0 / 9.0,
        1.0 / 11.0,
        1.0 / 13.0,
        1.0 / 15.0,
        1.0 / 17.0,
        1.0 / 19.0,
        1.0 / 21.0,
        1.0 / 23.0,
        1.0 / 25.0,
        1.0 / 27.0,
        1.0 / 29.0,
        1.0 / 31.0,
        1.0 / 33.0,
        1.0 / 35.0,
        1.0 / 37.0,
        1.0 / 39.0,
        1.0 / 41.0,
        1.0 / 43.0,
    ];

    impl Dd {
        /// `self / b`: three quotient digits, each from the remainder of the last.
        fn div_dd(self, b: Dd) -> Dd {
            let q1 = self.0 / b.0;
            let r = self.add(Dd(q1, 0.0).mul(b).neg());
            let q2 = r.0 / b.0;
            let r = r.add(Dd(q2, 0.0).mul(b).neg());
            let q3 = r.0 / b.0;
            fast_two_sum(q1, q2).add_f64(q3)
        }
    }

    /// `x = m * 2^k` with m in [sqrt(1/2), sqrt(2)), for a positive finite `x`.
    fn split(x: f64) -> (f64, f64) {
        // A subnormal is scaled into the normal range first (an exact power of two).
        let (x, shift) = if x < f64::MIN_POSITIVE {
            (x * f64::from_bits(0x4350_0000_0000_0000), -54.0) // 2^54
        } else {
            (x, 0.0)
        };
        let bits = x.to_bits();
        let k = f64::from(((bits >> 52) & 0x7FF) as i32 - 1023) + shift;
        let m = f64::from_bits((bits & 0x000F_FFFF_FFFF_FFFF) | 0x3FF0_0000_0000_0000);
        if m > std::f64::consts::SQRT_2 {
            (m / 2.0, k + 1.0)
        } else {
            (m, k)
        }
    }

    /// atanh's argument for `m`: s = (m - 1) / (m + 1), so ln m = 2 atanh s. `m - 1` is exact for m in
    /// [1/2, 2] and `m + 1` is a two-term sum.
    fn atanh_arg(m: f64) -> Dd {
        Dd(m - 1.0, 0.0).div_dd(two_sum(m, 1.0))
    }

    /// ln(x) to about 2^-64: ln 2 times the power of two, then 2 atanh s with the first terms in
    /// double-double and the small rest in f64.
    fn log_fast(s: Dd, k: f64) -> Dd {
        let s2 = s.mul(s);
        let s3 = s2.mul(s);
        let s5 = s3.mul(s2);
        let head = s.add(s3.div_small(3)).add(s5.div_small(5));
        let x2 = s2.0;
        let tail = s.0 * x2 * x2 * x2 * horner(&LOG_TAIL, x2);
        let a = head.add_f64(tail);
        k_ln2(k).add(Dd(2.0 * a.0, 2.0 * a.1))
    }

    /// ln(x) correctly rounded where `log_fast` can't tell: every term of the series to 2^-110 as a
    /// double-double, with `k ln 2`, summed exactly.
    fn log_series(s: Dd, k: f64) -> f64 {
        let s2 = s.mul(s);
        let mut parts = [0.0f64; 4 + 2 * LOG_TERMS as usize];
        let c = two_prod(k, L3);
        parts[..4].copy_from_slice(&[k * L1, k * L2, c.0, c.1]);
        let mut power = s;
        for n in 0..LOG_TERMS {
            let t = power.div(f64::from(2 * n + 1));
            parts[4 + 2 * n as usize] = 2.0 * t.0;
            parts[5 + 2 * n as usize] = 2.0 * t.1;
            power = power.mul(s2);
        }
        exact_sum(&parts)
    }

    /// Both paths of `log` for a positive finite `x`: what the quick one decides (`None` when its
    /// bound leaves the rounding open) and the full series' result.
    #[cfg(test)]
    pub(super) fn log_paths(x: f64) -> (Option<f64>, f64) {
        let (m, k) = split(x);
        let s = if m == 1.0 { Dd(0.0, 0.0) } else { atanh_arg(m) };
        let quick = if m == 1.0 {
            rounded(k_ln2(k))
        } else {
            rounded(log_fast(s, k))
        };
        (quick, log_series(s, k))
    }

    /// `log(x)` rounded to nearest, as Java's `log` with the platform's libm out of it: NaN
    /// for NaN and negative `x`, -infinity for 0, infinity for infinity.
    pub(super) fn log(x: f64) -> f64 {
        if x.is_nan() || x < 0.0 {
            return f64::NAN;
        }
        if x == 0.0 {
            return f64::NEG_INFINITY;
        }
        if x == f64::INFINITY {
            return x;
        }
        let (m, k) = split(x);
        if m == 1.0 {
            // m == 1 only for a power of two; ln x is k ln 2 (and +0 for x = 1).
            return rounded(k_ln2(k)).unwrap_or_else(|| log_series(Dd(0.0, 0.0), k));
        }
        let s = atanh_arg(m);
        rounded(log_fast(s, k)).unwrap_or_else(|| log_series(s, k))
    }

    /// `ln(x)` as a double-double for a positive finite `x`: the full
    /// atanh series of [`log_series`], accumulated in double-double
    /// with `k ln 2` instead of summed exactly to one `f64`, so `pow`
    /// can multiply it by the exponent before any rounding to 53 bits.
    /// The error stays relative to `ln x` (near `x = 1` the split
    /// gives `k = 0`, so no large term cancels the small result).
    fn log_dd(x: f64) -> Dd {
        let (m, k) = split(x);
        if m == 1.0 {
            return k_ln2(k);
        }
        let s = atanh_arg(m);
        let s2 = s.mul(s);
        let mut sum = k_ln2(k);
        let mut power = s;
        for n in 0..LOG_TERMS {
            let t = power.div_small(2 * n + 1);
            sum = sum.add(Dd(2.0 * t.0, 2.0 * t.1));
            power = power.mul(s2);
        }
        sum
    }

    /// exp(r) to about 2^-100 for |r| <= ln 2 / 2: the Taylor series in
    /// double-double, whose last term (r^24 / 24!) is below 2^-110.
    fn exp_fast(r: Dd) -> Dd {
        let mut term = Dd(1.0, 0.0);
        let mut sum = Dd(1.0, 0.0);
        for n in 1..=24 {
            term = term.mul(r).div_small(n);
            sum = sum.add(term);
        }
        sum
    }

    /// exp(r) correctly rounded where `exp_fast`'s bound can't tell: every
    /// term of the series as a double-double, summed exactly.
    fn exp_series(r: Dd) -> f64 {
        let mut parts = [0.0f64; 50];
        parts[0] = 1.0;
        let mut term = Dd(1.0, 0.0);
        for n in 1..=24 {
            term = term.mul(r).div(f64::from(n));
            parts[2 * n as usize] = term.0;
            parts[2 * n as usize + 1] = term.1;
        }
        exact_sum(&parts)
    }

    /// `exp(x)` rounded to nearest, as Java's `exp` with the platform's
    /// libm out of it: NaN for NaN, infinity past the overflow edge, +0
    /// below half the smallest subnormal. `x = k ln 2 + r` with
    /// |r| <= ln 2 / 2 (the three-part ln 2 above, `k` a small integer, so
    /// `k * L1` and `k * L2` are exact), exp(r) in [sqrt(1/2), sqrt(2)],
    /// then scaled by 2^k in the exponent field. A subnormal result is
    /// rounded once, from the double-double mantissa straight to the
    /// subnormal grid: rounding the mantissa to 53 bits first and scaling
    /// down would round twice and land one subnormal ulp off where the
    /// exact result sits just past a subnormal half-way point.
    pub(super) fn exp(x: f64) -> f64 {
        if x.is_nan() {
            return f64::NAN;
        }
        exp_dd(Dd(x, 0.0))
    }

    /// `exp(t)` rounded to nearest for a double-double `t` (never
    /// `NaN`): [`exp`]'s reduction and scaling, with the argument kept
    /// unrounded so `pow`'s `y * ln |x|` loses nothing to a 53-bit
    /// rounding before the exponential.
    fn exp_dd(t: Dd) -> f64 {
        if t.0 > 710.0 {
            return f64::INFINITY;
        }
        if t.0 < -746.0 {
            return 0.0;
        }
        let k = nearest_int(t.0 * std::f64::consts::LOG2_E) as i32;
        if k <= -1076 {
            // exp(x) <= sqrt(2) * 2^-1076, under half the smallest
            // subnormal (2^-1075).
            return 0.0;
        }
        let kf = f64::from(k);
        let r = t
            .add_f64(-(kf * L1))
            .add_f64(-(kf * L2))
            .add(two_prod(kf, L3).neg());
        let s = exp_fast(r);
        if k <= -1022 {
            // Subnormal (or the smallest normal): the result is
            // `n * 2^-1074` with `n` the double-double mantissa scaled
            // by 2^(k + 1074) and rounded to an integer, ties to even.
            let t = k + 1074;
            if t < 0 {
                // k == -1075: n is 1 exactly when exp(r) > 1 (a tie at
                // exp(r) == 1 goes to the even 0).
                return if s.0 > 1.0 || (s.0 == 1.0 && s.1 > 0.0) {
                    f64::from_bits(1)
                } else {
                    0.0
                };
            }
            // Scaling by a power of two is exact here: the mantissa is
            // near 1 and t <= 52, and the correction only grows. The
            // scaled mantissa is in `[2^t / sqrt(2), sqrt(2) * 2^t)`
            // for `t <= 52`, so it is positive and below 2^53 and the
            // cast is its exact floor without a libm call -- a baseline
            // x86-64 build has no `roundsd`, so `a.floor()` and
            // `floor % 2.0` were both libm calls (`floor` and `fmod`),
            // as the cube in `pow` below already avoids.
            let scale = f64::from_bits(((t + 1023) as u64) << 52);
            let a = s.0 * scale;
            let b = s.1 * scale;
            let floor = (a as u64) as f64;
            // `b` against the distance to the half-way point, both exact:
            // the mantissa's fractional part has at most 52 bits.
            let rhs = 0.5 - (a - floor);
            let n = if b > rhs {
                floor + 1.0
            } else if b < rhs || (a as u64) % 2 == 0 {
                floor
            } else {
                floor + 1.0
            };
            // n < 2^53, so this product is the exact subnormal (or
            // smallest normal) it names.
            return n * f64::from_bits(1);
        }
        let m = rounded(s).unwrap_or_else(|| exp_series(r));
        let e = ((m.to_bits() >> 52) & 0x7ff) as i32 + k;
        if e >= 2047 {
            f64::INFINITY
        } else {
            f64::from_bits((m.to_bits() & !(0x7ff_u64 << 52)) | ((e as u64) << 52))
        }
    }

    /// Round a double-double mantissa `s` in `[1/8, 8)` scaled by
    /// `2^e` to one `f64`, ties to even, with `negative` carrying the
    /// sign: normalize `s` to `[1, 2)` (folding the shift into `e`;
    /// the fourth power at the split mantissa `sqrt(2)` lands just
    /// above 4, so one halving would leave it at 2 or above, where
    /// the normal-range encoding below would read its mantissa as
    /// `[1, 2)` and halve the result, and the fifth power at the
    /// split mantissa `sqrt(1/2)` lands below 1/4, where one
    /// quadrupling would likewise leave it below 1),
    /// then one rounding -- overflow and subnormal results included,
    /// as in [`exp_dd`]. The cube, fourth and fifth powers in
    /// [`pow`] share this; all three mantissas land in that range.
    fn round_scaled_pow(s: Dd, e: i32, negative: bool) -> f64 {
        let (s, e) = if s.0 < 0.25 {
            (Dd(s.0 * 8.0, s.1 * 8.0), e - 3)
        } else if s.0 < 0.5 {
            (Dd(s.0 * 4.0, s.1 * 4.0), e - 2)
        } else if s.0 < 1.0 {
            (Dd(s.0 * 2.0, s.1 * 2.0), e - 1)
        } else if s.0 >= 4.0 {
            (Dd(s.0 * 0.25, s.1 * 0.25), e + 2)
        } else if s.0 >= 2.0 {
            (Dd(s.0 * 0.5, s.1 * 0.5), e + 1)
        } else {
            (s, e)
        };
        let magnitude = if e > 1023 {
            f64::INFINITY
        } else if e >= -1022 {
            // One rounding of the double-double mantissa, ties to
            // even; rounding up to 2 renormalizes (or overflows).
            let r = s.0 + s.1;
            if r == 2.0 {
                if e == 1023 {
                    f64::INFINITY
                } else {
                    f64::from_bits(((e + 1024) as u64) << 52)
                }
            } else {
                f64::from_bits(
                    (r.to_bits() & !(0x7ff_u64 << 52)) | (((e + 1023) as u64) << 52),
                )
            }
        } else if e < -1075 {
            // Below half the smallest subnormal.
            0.0
        } else if e == -1075 {
            // Half the smallest subnormal at `s == 1` exactly,
            // tying to the even zero; above it, the smallest
            // subnormal.
            if s.0 > 1.0 || (s.0 == 1.0 && s.1 > 0.0) {
                f64::from_bits(1)
            } else {
                0.0
            }
        } else {
            // Subnormal: round `s * 2^(e + 1074)` to an integer,
            // ties to even, as in `exp_dd`. The scaled mantissa
            // is in `[2^t, 2^(t + 1))` for `t <= 51`, so the cast
            // is its exact floor without a libm call.
            let t = e + 1074;
            let scale = f64::from_bits(((t + 1023) as u64) << 52);
            let a = s.0 * scale;
            let b = s.1 * scale;
            let floor = (a as u64) as f64;
            let rhs = 0.5 - (a - floor);
            let n = if b > rhs {
                floor + 1.0
            } else if b < rhs || (a as u64) % 2 == 0 {
                floor
            } else {
                floor + 1.0
            };
            n * f64::from_bits(1)
        };
        if negative { -magnitude } else { magnitude }
    }

    /// `pow(x, y)` rounded to nearest, as Java's `pow` with the
    /// platform's libm out of it. The caller ([`super::pow`]) has
    /// already spelled out the special cases, so `x` is finite and
    /// nonzero, `y` is finite, and a negative `x` has an integer `y`;
    /// the sign is that exponent's oddness, applied to `|x|^y`
    /// computed as `exp(y * ln |x|)` in double-double (error about
    /// 2^-100 relative, as the rest of this module). A power-of-two
    /// base whose exponent product is a whole number is answered
    /// exactly instead: there the true result can sit exactly on a
    /// rounding half-way point (`2^-1075`, half the smallest
    /// subnormal, ties to the even zero), which no approximate
    /// `exp`/`log` path can be trusted to settle. The exponents a
    /// single IEEE operation answers (`1`, `2`, `-1`, and `0.5` for a
    /// positive base) are answered by that operation instead, for the
    /// same reason: a square with a short mantissa can sit exactly on
    /// a rounding half-way point, where the approximate path lands on
    /// the odd neighbour instead of tying to even, and `pow(x, 2)` is
    /// common enough in the callers that it should not pay for the
    /// `log` and `exp` series either. A cube can sit on a half-way
    /// point the same way (an 18-bit mantissa in `[4, 8)` after
    /// cubing, where the approximate path landed on the odd neighbour
    /// for about half of them), so `y == 3` is cubed in
    /// double-double instead: the mantissa from [`split`] cubed
    /// exactly enough that a half-way cube is represented exactly and
    /// ties to even, then scaled back by a power of two, rounding
    /// once -- subnormal results included, as in [`exp_dd`]. A fourth
    /// power sits on a half-way point the same way (a 14-bit mantissa
    /// in `[2, 4)` after raising, where the approximate path likewise
    /// landed on the odd neighbour for about half of them), so
    /// `y == 4` squares that mantissa twice in double-double instead:
    /// a half-way fourth power has at most a 14-bit mantissa, whose
    /// square is exact in one `f64`, so the second square represents
    /// it exactly and ties to even -- and neither exponent pays for
    /// the `log` and `exp` series. A fifth power sits on a half-way
    /// point the same way (an 11-bit mantissa, whose fifth power
    /// needs 55 bits, in `[8, 16)` after raising, where the
    /// approximate path likewise landed on the odd neighbour for
    /// about half of them), so `y == 5` raises that mantissa in
    /// double-double instead: a half-way fifth power's square and
    /// fourth power are exact in one `f64` (22 and 44 bits), so the
    /// final product represents it exactly and ties to even.
    pub(super) fn pow(x: f64, y: f64) -> f64 {
        if y == 1.0 {
            return x;
        }
        if y == 2.0 {
            return x * x;
        }
        if y == 3.0 {
            if x == 0.0 || !x.is_finite() {
                return x * x * x;
            }
            let (m, k) = split(x.abs());
            let cube = two_prod(m, m).mul(Dd(m, 0.0));
            return round_scaled_pow(cube, (3.0 * k) as i32, x < 0.0);
        }
        if y == 4.0 {
            if x == 0.0 || !x.is_finite() {
                let square = x * x;
                return square * square;
            }
            let (m, k) = split(x.abs());
            let square = two_prod(m, m);
            return round_scaled_pow(square.mul(square), (4.0 * k) as i32, false);
        }
        if y == 5.0 {
            if x == 0.0 || !x.is_finite() {
                let square = x * x;
                return square * square * x;
            }
            let (m, k) = split(x.abs());
            let square = two_prod(m, m);
            let fifth = square.mul(square).mul(Dd(m, 0.0));
            return round_scaled_pow(fifth, (5.0 * k) as i32, x < 0.0);
        }
        if y == -1.0 {
            return 1.0 / x;
        }
        if y == 0.5 && x > 0.0 {
            return x.sqrt();
        }
        let negative = x < 0.0 && super::integer_parity(y) == Some(true);
        let ax = x.abs();
        if ax == 1.0 {
            return if negative { -1.0 } else { 1.0 };
        }
        let bits = ax.to_bits();
        let e = if ax >= f64::MIN_POSITIVE {
            (bits & 0x000f_ffff_ffff_ffff == 0)
                .then(|| ((bits >> 52) & 0x7ff) as i32 - 1023)
        } else if bits & (bits - 1) == 0 {
            // A subnormal power of two: one mantissa bit set.
            Some(bits.trailing_zeros() as i32 - 1074)
        } else {
            None
        };
        if let Some(e) = e {
            if y.abs() <= 4096.0 {
                let n = two_prod(f64::from(e), y);
                if n.1 == 0.0 && super::integer_parity(n.0).is_some() {
                    if n.0 > 1023.0 {
                        return if negative { f64::NEG_INFINITY } else { f64::INFINITY };
                    }
                    if n.0 <= -1075.0 {
                        // Below half the smallest subnormal, or exactly
                        // on it, where the tie goes to the even zero.
                        return if negative { -0.0 } else { 0.0 };
                    }
                    let ni = n.0 as i32;
                    let r = if ni >= -1022 {
                        f64::from_bits(((ni + 1023) as u64) << 52)
                    } else {
                        f64::from_bits(1u64 << (ni + 1074))
                    };
                    return if negative { -r } else { r };
                }
            }
        }
        let ln = log_dd(ax);
        // `|y * ln |x||` under 2^-60: the result rounds to 1 (this
        // also covers a subnormal or zero exponent, which `mul_f64`
        // does not take). A product that overflows is not under it.
        if (y * ln.0).abs() < 1e-18 {
            return if negative { -1.0 } else { 1.0 };
        }
        if y.abs() > 2000.0 / ln.0.abs() {
            // `|y * ln |x|| > 2000`, past both the overflow edge and
            // half the smallest subnormal, by the sign of the product.
            let t_positive = (y > 0.0) == (ln.0 > 0.0);
            return match (t_positive, negative) {
                (true, false) => f64::INFINITY,
                (true, true) => f64::NEG_INFINITY,
                (false, false) => 0.0,
                (false, true) => -0.0,
            };
        }
        let result = exp_dd(ln.mul_f64(y));
        if negative { -result } else { result }
    }

    #[cfg(test)]
    mod tests {
        use super::Dd;

        /// `add_f64` is `add(Dd(b, 0.0))` with the second
        /// `two_sum` dropped: bit-identical for every finite
        /// `lo` (the call-site invariant), signed zeros and
        /// subnormals included, so the exact kernels' results
        /// cannot drift from the form it replaced.
        #[test]
        fn add_f64_matches_add_of_a_zero_lo_dd_bit_for_bit() {
            let specials = [
                0.0,
                -0.0,
                1.0,
                -1.0,
                0.5,
                -0.5,
                2.0,
                -2.0,
                f64::MAX,
                f64::MIN,
                f64::from_bits(1),
                -f64::from_bits(1),
                f64::MIN_POSITIVE,
                -f64::MIN_POSITIVE,
                123_456.789,
                -987.654,
            ];
            let check = |hi: f64, lo: f64, b: f64| {
                let want = Dd(hi, lo).add(Dd(b, 0.0));
                let got = Dd(hi, lo).add_f64(b);
                assert_eq!(
                    (got.0.to_bits(), got.1.to_bits()),
                    (want.0.to_bits(), want.1.to_bits()),
                    "add_f64({hi}, {lo}, {b})"
                );
            };
            for &hi in &specials {
                for &lo in &specials {
                    for &b in &specials {
                        check(hi, lo, b);
                    }
                }
            }
            let mut state = 0x9e37_79b9_7f4a_7c15u64;
            let mut next_finite = move || loop {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let x = f64::from_bits(state);
                if x.is_finite() {
                    break x;
                }
            };
            for _ in 0..20_000 {
                let (hi, lo, b) = (next_finite(), next_finite(), next_finite());
                check(hi, lo, b);
                // A lo at the Dd invariant's scale, not only an
                // arbitrary finite one.
                check(hi, hi * 1e-16, b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pow_matches_java_special_cases() {
        let inf = f64::INFINITY;
        assert!(super::pow(1.0, inf).is_nan());
        assert!(super::pow(1.0, -inf).is_nan());
        assert!(super::pow(-1.0, inf).is_nan());
        assert!(super::pow(-1.0, -inf).is_nan());
        assert!(super::pow(1.0, f64::NAN).is_nan());
        assert!(super::pow(2.0, f64::NAN).is_nan());
        assert_eq!(super::pow(f64::NAN, 0.0), 1.0);
        assert_eq!(super::pow(f64::NAN, -0.0), 1.0);
        // An exponent of 1.0 is the identity on the base, bit for bit:
        // signed zero, subnormals and the infinities included, and a
        // NaN base stays NaN.
        for x in [
            0.0,
            -0.0,
            1.0,
            -1.0,
            2.5,
            -2.5,
            f64::from_bits(1),
            -f64::from_bits(1),
            f64::MAX,
            f64::MIN,
            inf,
            -inf,
        ] {
            assert_eq!(super::pow(x, 1.0).to_bits(), x.to_bits(), "pow({x}, 1)");
        }
        assert!(super::pow(f64::NAN, 1.0).is_nan());
        assert_eq!(super::pow(2.0, 3.0), 8.0);
        assert_eq!(super::pow(2.0, inf), inf);
        // Signed zeros and infinities keep Java's sign, which only a
        // finite odd-integer exponent carries through a negative base.
        assert_eq!(super::pow(-0.0, 3.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(super::pow(-0.0, 2.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::pow(-0.0, 0.5).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::pow(-0.0, inf).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::pow(-0.0, -3.0), -inf);
        assert_eq!(super::pow(-0.0, -2.0), inf);
        assert_eq!(super::pow(0.0, -1.0), inf);
        assert_eq!(super::pow(-inf, 3.0), -inf);
        assert_eq!(super::pow(-inf, 2.0), inf);
        assert_eq!(super::pow(-inf, -3.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(super::pow(-inf, -2.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::pow(inf, -1.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::pow(0.5, inf).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::pow(0.5, -inf), inf);
        assert_eq!(super::pow(-2.0, -inf).to_bits(), 0.0f64.to_bits());
        // A negative finite base with a non-integer exponent is NaN,
        // and an odd-integer one keeps its sign.
        assert!(super::pow(-8.0, 1.0 / 3.0).is_nan());
        assert_eq!(super::pow(-2.0, 3.0), -8.0);
        assert_eq!(super::pow(-2.0, 2.0), 4.0);
    }
    /// The bit-level parity test that replaced `y.fract()` / `y % 2.0`
    /// (two libm calls) in `pow`: it must agree with that definition
    /// everywhere, the spacing edges included -- odd integers exist up
    /// to 2^53 - 1, and at/above 2^53 every integer is even.
    #[test]
    fn integer_parity_matches_the_fract_and_remainder_definition() {
        let oracle = |y: f64| {
            (y.is_finite() && y.fract() == 0.0).then_some(y % 2.0 != 0.0)
        };
        for y in [
            0.0,
            -0.0,
            0.5,
            -0.5,
            1.0,
            -1.0,
            2.0,
            3.0,
            -3.0,
            2.5,
            f64::from_bits(1),
            -f64::from_bits(1),
            2_251_799_813_685_248.5, // 2^51 + 0.5, the last fraction
            4_503_599_627_370_496.0, // 2^52, even
            4_503_599_627_370_497.0, // 2^52 + 1, odd
            9_007_199_254_740_991.0, // 2^53 - 1, the largest odd integer
            9_007_199_254_740_992.0, // 2^53, even from here on
            1e20,
            -1e20,
            f64::MAX,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ] {
            assert_eq!(super::integer_parity(y), oracle(y), "parity({y})");
        }
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let y = f64::from_bits(state);
            assert_eq!(super::integer_parity(y), oracle(y), "parity({y:?})");
        }
        // The sign it carries through `pow` at those edges, on whichever
        // platform kernel this build dispatches to.
        assert_eq!(super::pow(-1.0, 4_503_599_627_370_497.0), -1.0);
        assert_eq!(super::pow(-1.0, 9_007_199_254_740_992.0), 1.0);
        assert_eq!(
            super::pow(-0.5, 4_503_599_627_370_497.0).to_bits(),
            (-0.0f64).to_bits()
        );
        assert_eq!(super::pow(-2.0, 9_007_199_254_740_992.0), f64::INFINITY);
        assert!(super::pow(-8.0, 0.5).is_nan());
        assert_eq!(super::pow(2.0, 10.0), 1024.0);
    }

    use super::{aarch64, exact, fdlibm, round_f32};

    /// The production dispatch wrappers themselves, not only the
    /// per-platform kernels below them: Java's special values must hold
    /// on whichever `PLATFORM` path this build selects, so a swapped or
    /// misrouted dispatch cannot pass on kernel tests alone.
    #[test]
    fn dispatch_wrappers_match_java_special_values() {
        assert_eq!(super::sin(0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::sin(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(super::cos(0.0), 1.0);
        assert_eq!(super::cos(-0.0), 1.0);
        assert_eq!(super::sin(std::f64::consts::FRAC_PI_2), 1.0);
        assert_eq!(super::cos(std::f64::consts::PI), -1.0);
        assert!(super::sin(f64::INFINITY).is_nan());
        assert!(super::cos(f64::NEG_INFINITY).is_nan());
        assert!(super::sin(f64::NAN).is_nan());
        assert!(super::cos(f64::NAN).is_nan());
        assert_eq!(super::exp(0.0), 1.0);
        assert_eq!(super::exp(-0.0), 1.0);
        assert_eq!(super::exp(f64::INFINITY), f64::INFINITY);
        assert_eq!(super::exp(f64::NEG_INFINITY).to_bits(), 0.0f64.to_bits());
        assert!(super::exp(f64::NAN).is_nan());
        assert_eq!(super::log(1.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::log(0.0), f64::NEG_INFINITY);
        assert_eq!(super::log(-0.0), f64::NEG_INFINITY);
        assert_eq!(super::log(f64::INFINITY), f64::INFINITY);
        assert!(super::log(-1.0).is_nan());
        assert!(super::log(f64::NAN).is_nan());
    }

    /// Regression guard for the `#[inline]` dispatch wrappers: at
    /// ordinary points, not only the special values above, each one
    /// must stay bit-identical to the kernel `PLATFORM` selects, so
    /// the inlined form (where the constant `PLATFORM` match folds at
    /// the call site) cannot drift from the dispatched one.
    #[test]
    fn dispatch_wrappers_match_the_selected_platform_kernel() {
        for x in [0.5, -1.25, 3.0, 100.0] {
            let (sin_want, cos_want) = match super::PLATFORM {
                super::Platform::Aarch64 => (aarch64::sin(x), aarch64::cos(x)),
                super::Platform::Exact => (exact::sin(x), exact::cos(x)),
                super::Platform::Libm => (x.sin(), x.cos()),
            };
            assert_eq!(super::sin(x).to_bits(), sin_want.to_bits(), "sin({x})");
            assert_eq!(super::cos(x).to_bits(), cos_want.to_bits(), "cos({x})");
        }
        for x in [-2.5, 0.5, 10.0] {
            let want = match super::PLATFORM {
                super::Platform::Aarch64 => fdlibm::exp(x),
                super::Platform::Exact => exact::exp(x),
                super::Platform::Libm => x.exp(),
            };
            assert_eq!(super::exp(x).to_bits(), want.to_bits(), "exp({x})");
        }
        for x in [0.5, 2.0, 10.0] {
            let want = match super::PLATFORM {
                super::Platform::Aarch64 => fdlibm::log(x),
                super::Platform::Exact => exact::log(x),
                super::Platform::Libm => x.ln(),
            };
            assert_eq!(super::log(x).to_bits(), want.to_bits(), "log({x})");
        }
        assert_eq!(
            super::acos(0.5).to_bits(),
            super::fdlibm_acos(0.5).to_bits(),
            "acos(0.5)"
        );
        assert_eq!(
            super::hypot(3.0, 4.0).to_bits(),
            fdlibm::hypot(3.0, 4.0).to_bits(),
            "hypot(3, 4)"
        );
    }

    /// Only AArch64 (fdlibm/FMA) and glibc x86-64 Linux (the measured
    /// libm) may answer `sin`/`cos`/`log`/`exp` through a platform
    /// path; Windows, musl, Bionic, Apple, BSD, wasm and every other
    /// shape take the correctly rounded `exact` path, because their
    /// libms are distrusted for the same reason Microsoft's is.
    #[test]
    fn platform_selection_only_trusts_glibc_x86_64_libm() {
        use super::{platform_for, Platform};
        // AArch64 wins on every OS/libc.
        assert_eq!(platform_for(true, false, false), Platform::Aarch64);
        assert_eq!(platform_for(true, false, true), Platform::Aarch64);
        // The one measured platform libm.
        assert_eq!(platform_for(false, true, true), Platform::Libm);
        // Windows / musl / Bionic / Apple / BSD x86-64, and any
        // non-x86-64, non-AArch64 target: exact, never the libm.
        assert_eq!(platform_for(false, true, false), Platform::Exact);
        assert_eq!(platform_for(false, false, true), Platform::Exact);
        assert_eq!(platform_for(false, false, false), Platform::Exact);
        // This build's constant is that same selection, not a second
        // hand-written cfg chain that could drift from it.
        assert_eq!(
            super::PLATFORM,
            platform_for(
                cfg!(target_arch = "aarch64"),
                cfg!(target_arch = "x86_64"),
                cfg!(all(target_os = "linux", target_env = "gnu")),
            )
        );
    }

    #[test]
    fn round_f32_is_exact_like_java() {
        for (x, expected) in [
            (0.499_999_97, 0),
            (0.5, 1),
            (-0.5, 0),
            (2.5, 3),
            (-2.5, -2),
            (1e10, i32::MAX),
            (-1e10, i32::MIN),
            (f32::NAN, 0),
            (8_388_609.0, 8_388_609),
        ] {
            assert_eq!(round_f32(x), expected, "{x}");
        }
    }

    #[test]
    fn round_f32_at_the_edges_of_the_int_range() {
        for (x, expected) in [
            (2_147_483_520.0, 2_147_483_520), // the largest float below 2^31
            (2_147_483_648.0, i32::MAX),
            (f32::INFINITY, i32::MAX),
            (-2_147_483_648.0, i32::MIN),
            (-2_147_483_904.0, i32::MIN),
            (f32::NEG_INFINITY, i32::MIN),
            (8_388_607.5, 8_388_608), // the largest floats with a fraction
            (-8_388_607.5, -8_388_607),
            (-f32::from_bits(1), 0),
        ] {
            assert_eq!(round_f32(x), expected, "{x}");
        }
    }

    #[test]
    fn round_ties_toward_positive_infinity() {
        for (x, want) in [
            (-2.5, -2),
            (2.5, 3),
            (-0.5, 0),
            (-1.5, -1),
            (0.5, 1),
            (-2.6, -3),
            // The largest doubles below a half: floor(x + 0.5) would
            // round the sum up across the integer and give one more;
            // Java's closest-integer result is the lower one.
            (0.49999999999999994, 0),
            (1.4999999999999998, 1),
            (2.4999999999999996, 2),
            (-0.49999999999999994, 0),
            (-1.4999999999999998, -1),
            // Ties at ulp 1/2, the largest magnitude with a fraction.
            (2_251_799_813_685_248.5, 2_251_799_813_685_249),
            (-2_251_799_813_685_248.5, -2_251_799_813_685_248),
            // Odd integers at/above 2^52: already integral, so Java
            // returns them unchanged where the literal floor(x + 0.5)
            // would step one toward positive infinity.
            (4_503_599_627_370_497.0, 4_503_599_627_370_497),
            (-4_503_599_627_370_497.0, -4_503_599_627_370_497),
            (9_007_199_254_740_991.0, 9_007_199_254_740_991), // 2^53 - 1
            (4_503_599_627_370_496.0, 4_503_599_627_370_496), // 2^52, even
            (f64::NAN, 0),
            (f64::INFINITY, i64::MAX),
            (f64::NEG_INFINITY, i64::MIN),
        ] {
            assert_eq!(super::round(x), want, "round({x})");
        }
        // Deterministic sweep against the exact fraction comparison
        // (`x - floor(x)` is exact), which is Java's closest-integer,
        // ties-up definition stated directly.
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let x = (state % 4_000_000_000_000) as f64 / 1_000.0 - 2_000_000_000.0;
            let floor = x.floor();
            let want = if x - floor >= 0.5 {
                floor as i64 + 1
            } else {
                floor as i64
            };
            assert_eq!(super::round(x), want, "round({x})");
        }
    }

    /// `Math.min`/`Math.max`/`Mth.clamp`: `NaN` propagates (Rust's
    /// `f64::min`/`max` would drop it) and the signed zeros order as
    /// Java orders them, which the geometry callers' bounds rely on.
    #[test]
    fn java_min_max_and_clamp_match_java() {
        assert!(super::java_min(f64::NAN, 1.0).is_nan());
        assert!(super::java_min(1.0, f64::NAN).is_nan());
        assert!(super::java_max(f64::NAN, 1.0).is_nan());
        assert!(super::java_max(1.0, f64::NAN).is_nan());
        assert_eq!(super::java_min(0.0, -0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(super::java_min(-0.0, 0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(super::java_max(0.0, -0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::java_max(-0.0, 0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(super::java_min(2.0, -3.0), -3.0);
        assert_eq!(super::java_max(2.0, -3.0), 2.0);
        assert_eq!(super::clamp(0.5, 0.0, 1.0), 0.5);
        assert_eq!(super::clamp(-0.5, 0.0, 1.0), 0.0);
        assert_eq!(super::clamp(1.5, 0.0, 1.0), 1.0);
        assert!(super::clamp(f64::NAN, 0.0, 1.0).is_nan());
        assert!(super::clamp(0.5, 0.0, f64::NAN).is_nan());
        // Unordered bounds keep Mth.clamp's copied result: the lower
        // bound wins below it, `Math.min(value, max)` at and above it.
        assert_eq!(super::clamp(0.5, 2.0, 1.0), 2.0);
        assert_eq!(super::clamp(3.0, 2.0, 1.0), 1.0);
    }

    /// The f32 forms are bit-identical to the deleted
    /// `density::arithmetic`/`combat_rules` copies: canonical NaN,
    /// signed-zero ordering, infinities, and `Mth.clamp`'s exact
    /// unordered/NaN-bound results (a NaN min is skipped, where
    /// combat's retained composition would propagate it).
    #[test]
    fn java_min_max_and_clamp_f32_match_java() {
        assert_eq!(super::java_min_f32(f32::NAN, 1.0).to_bits(), f32::NAN.to_bits());
        assert_eq!(super::java_min_f32(1.0, f32::NAN).to_bits(), f32::NAN.to_bits());
        assert_eq!(super::java_max_f32(f32::NAN, 1.0).to_bits(), f32::NAN.to_bits());
        assert_eq!(super::java_max_f32(1.0, f32::NAN).to_bits(), f32::NAN.to_bits());
        assert_eq!(super::java_min_f32(0.0, -0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(super::java_min_f32(-0.0, 0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(super::java_max_f32(0.0, -0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(super::java_max_f32(-0.0, 0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(super::java_min_f32(2.0, -3.0), -3.0);
        assert_eq!(super::java_max_f32(2.0, -3.0), 2.0);
        assert_eq!(super::java_min_f32(f32::INFINITY, 1.0), 1.0);
        assert_eq!(super::java_max_f32(f32::NEG_INFINITY, 1.0), 1.0);
        assert_eq!(super::clamp_f32(0.5, 0.0, 1.0), 0.5);
        assert_eq!(super::clamp_f32(-0.5, 0.0, 1.0), 0.0);
        assert_eq!(super::clamp_f32(1.5, 0.0, 1.0), 1.0);
        assert_eq!(super::clamp_f32(-100.0, -100.0, 80.0), -100.0);
        assert_eq!(super::clamp_f32(90.0, -100.0, 80.0), 80.0);
        assert!(super::clamp_f32(f32::NAN, 0.0, 1.0).is_nan());
        assert!(super::clamp_f32(0.5, 0.0, f32::NAN).is_nan());
        assert_eq!(super::clamp_f32(0.5, f32::NAN, 1.0), 0.5);
        assert_eq!(super::clamp_f32(0.5, 2.0, 1.0), 2.0);
        assert_eq!(super::clamp_f32(3.0, 2.0, 1.0), 1.0);
        assert_eq!(super::clamp_f32(-0.0, 0.0, 0.0).to_bits(), (-0.0f32).to_bits());
    }

    /// Regression guard for the comparison-first `java_min`/`java_max`
    /// (f32 and f64): the unequal fast path must stay bit-identical to
    /// the `is_nan`/zero-test definition it replaced, signed zeros,
    /// `NaN` payloads (the f64 forms return the argument itself, the
    /// f32 forms the canonical `NaN`) and infinities included.
    #[test]
    fn java_min_max_fast_path_matches_the_nan_zero_definition() {
        fn min64(a: f64, b: f64) -> f64 {
            if a.is_nan() {
                a
            } else if b.is_nan() {
                b
            } else if a == 0.0 && b == 0.0 {
                f64::from_bits(a.to_bits() | b.to_bits())
            } else if a <= b {
                a
            } else {
                b
            }
        }
        fn max64(a: f64, b: f64) -> f64 {
            if a.is_nan() {
                a
            } else if b.is_nan() {
                b
            } else if a == 0.0 && b == 0.0 {
                f64::from_bits(a.to_bits() & b.to_bits())
            } else if a >= b {
                a
            } else {
                b
            }
        }
        fn min32(a: f32, b: f32) -> f32 {
            if a.is_nan() || b.is_nan() {
                f32::NAN
            } else if a == 0.0 && b == 0.0 {
                f32::from_bits(a.to_bits() | b.to_bits())
            } else if a <= b {
                a
            } else {
                b
            }
        }
        fn max32(a: f32, b: f32) -> f32 {
            if a.is_nan() || b.is_nan() {
                f32::NAN
            } else if a == 0.0 && b == 0.0 {
                f32::from_bits(a.to_bits() & b.to_bits())
            } else if a >= b {
                a
            } else {
                b
            }
        }
        let specials64 = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            2.5,
            -2.5,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            f64::from_bits(0x7ff8_0000_0000_0001),
            f64::from_bits(0xfff8_0000_0000_0001),
            f64::from_bits(1),
            -f64::from_bits(1),
            f64::MAX,
            f64::MIN,
        ];
        let specials32 = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            2.5,
            -2.5,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            f32::from_bits(0x7fc0_0001),
            f32::from_bits(0xffc0_0001),
            f32::from_bits(1),
            -f32::from_bits(1),
            f32::MAX,
            f32::MIN,
        ];
        for &a in &specials64 {
            for &b in &specials64 {
                assert_eq!(super::java_min(a, b).to_bits(), min64(a, b).to_bits());
                assert_eq!(super::java_max(a, b).to_bits(), max64(a, b).to_bits());
            }
        }
        for &a in &specials32 {
            for &b in &specials32 {
                assert_eq!(super::java_min_f32(a, b).to_bits(), min32(a, b).to_bits());
                assert_eq!(super::java_max_f32(a, b).to_bits(), max32(a, b).to_bits());
            }
        }
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let (a, b) = (f64::from_bits(next()), f64::from_bits(next()));
            assert_eq!(super::java_min(a, b).to_bits(), min64(a, b).to_bits());
            assert_eq!(super::java_max(a, b).to_bits(), max64(a, b).to_bits());
            let (a, b) = (
                f32::from_bits(next() as u32),
                f32::from_bits(next() as u32),
            );
            assert_eq!(super::java_min_f32(a, b).to_bits(), min32(a, b).to_bits());
            assert_eq!(super::java_max_f32(a, b).to_bits(), max32(a, b).to_bits());
        }
    }

    /// The demoted `Math` functions stay pinned to Java's results at
    /// exact points, so test-only does not mean untested.
    #[test]
    fn demoted_math_functions_match_java_at_exact_points() {
        assert_eq!(super::tan(0.0), 0.0);
        assert_eq!(super::exp(0.0), 1.0);
        assert!((super::log10(100.0) - 2.0).abs() < 1e-15);
        assert!((super::cbrt(27.0) - 3.0).abs() < 1e-15);
        // The dispatch itself, not only `fdlibm::cbrt` below: Java's
        // `Math.cbrt` is `StrictMath`'s on x86-64 too, where glibc's
        // `cbrt` rounds both of these one ulp away from fdlibm, so a
        // platform-libm dispatch cannot pass here.
        check1(super::cbrt, (0x401b_b21f_8568_bd0c, 0x3ffe_7ee3_0c7a_56f9));
        check1(super::cbrt, (0x3fc5_9f3a_45c8_fb80, 0x3fe1_b079_1e0f_8a74));
        // The `tan`/`log10` dispatch itself: fdlibm on AArch64 and on
        // `Exact` targets (never the distrusted platform libm there),
        // the platform libm only on measured glibc x86-64.
        for x in [0.5, -2.25, 100.0] {
            let (tan_want, log10_want) = match super::PLATFORM {
                super::Platform::Aarch64 | super::Platform::Exact => {
                    (fdlibm::tan(x), fdlibm::log10(x))
                }
                super::Platform::Libm => (x.tan(), x.log10()),
            };
            assert_eq!(super::tan(x).to_bits(), tan_want.to_bits(), "tan({x})");
            assert_eq!(
                super::log10(x).to_bits(),
                log10_want.to_bits(),
                "log10({x})"
            );
        }
        assert_eq!(super::cbrt(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(super::cbrt(f64::NEG_INFINITY), f64::NEG_INFINITY);
        assert!(super::cbrt(f64::NAN).is_nan());
        assert_eq!(super::atan(0.0), 0.0);
        assert_eq!(super::asin(0.0), 0.0);
        assert_eq!(super::hypot(3.0, 4.0), 5.0);
    }

    /// Java 24's `sin` and `cos` on x86-64 HotSpot, for arguments
    /// where Windows' libm rounds the other way.
    #[test]
    fn exact_sin_and_cos_round_like_javas_x86_intrinsics() {
        for case in [
            (0x400cfed4c52a225f, 0xbfddb6fb8dfc34d9),
            (0x401562e96dc95e79, 0xbfe9c702a472eb20),
            (0x3fe83defdda344b2, 0x3fe5fd24ae6866f7),
            (0x4015f2973d92bdce, 0xbfe6df4f6eb17f8b),
            (0x400ccab8c6bca404, 0xbfdc43578964fcd9),
            (0x4081275db9d375bb, 0x3fe835467b8bb2a8),
            (0x408545bc77918c1a, 0x3feb130e731423b6),
            (0xc08a86d7f86386d0, 0xbfe2bc064eff6f2b),
        ] {
            check1(exact::sin, case);
        }
        for case in [
            (0x3fff44a3b3c18058, 0xbfd7f1ca30696aa9),
            (0x401824074317a30f, 0x3fef055d8c6cc46e),
            (0x4001b86d21e7b163, 0xbfe33824a109fcc3),
            (0xc08b37219efa0d36, 0xbfe913c9a4e569fe),
            (0xc084ce175c9dc180, 0x3feef489ec429ba7),
            (0x400ed26ab1d4ada5, 0xbfe83e5b263a94b1),
            (0x40156db4b780dcab, 0x3fe33b5a52983c7c),
            (0x408e8b5accbb6a88, 0xbfedab57ae231703),
            // About 3e-28 below a half-way point: a double-double running sum loses that.
            (0x3e937b1311fb4936, 0x3feffffffffffe85),
        ] {
            check1(exact::cos, case);
        }
        // Small arguments, the quadrant edges and beyond the reduced range.
        assert_eq!(exact::sin(1e-300), 1e-300);
        assert_eq!(exact::cos(-1e-10), 1.0);
        assert_eq!(exact::sin(0.0).to_bits(), 0);
        assert_eq!(exact::sin(-0.0).to_bits(), (-0.0f64).to_bits());
        assert!(exact::sin(f64::NAN).is_nan() && exact::cos(f64::INFINITY).is_nan());
        assert_eq!(exact::sin(std::f64::consts::FRAC_PI_2), 1.0);
        assert_eq!(exact::cos(std::f64::consts::PI), -1.0);
        // Beyond the reduced range fdlibm answers, not the platform
        // libm, and a huge finite argument stays finite in [-1, 1].
        assert_eq!(exact::sin(3.0e6).to_bits(), fdlibm::sin(3.0e6).to_bits());
        assert_eq!(exact::cos(-3.0e6).to_bits(), fdlibm::cos(-3.0e6).to_bits());
        for v in [exact::sin(1e300), exact::cos(-1e300)] {
            assert!(v.is_finite() && (-1.0..=1.0).contains(&v), "{v}");
        }
        assert_eq!(exact::sin(-1e300), -exact::sin(1e300));
    }

    /// Java 25's `log` on x86-64 HotSpot, for arguments where Windows' libm rounds the other way.
    #[test]
    fn exact_log_rounds_like_javas_x86_intrinsic() {
        for case in [
            (0x3fc0b54b0f805bf8, 0xc00049ff997752f7),
            (0x3fe5fc1b645b70b0, 0xbfd8064e759ed413),
            (0x3fed51d47877b266, 0xbfb664f5a8926a06),
            (0x3fee6d6750850a06, 0xbfa9cd367b827495),
            (0x3fef36e69c369e4e, 0xbf99737a0b9f7bc3),
            (0x3ff067263f2b4825, 0x3f9977ced5d8d5a3),
            (0x3ff0d0afbaf78b76, 0x3fa9716a3d908db9),
            (0x3ff1159c9e7111ec, 0x3fb0c9bcebcf476b),
            (0x3ff245ab6c5b81a0, 0x3fc0ff3c2942bd99),
            (0x3ff4e7278a462123, 0x3fd11b777b0a57d5),
        ] {
            check1(exact::log, case);
        }
    }

    /// Where HotSpot's stub is one ulp off the correctly rounded value (about 0.002% of arguments:
    /// 7 in 374,000 tried, a set that over-samples arguments near 1): `exact::log` is the correctly
    /// rounded one, checked against the logarithm at 70 digits, so it differs from Java on these.
    #[test]
    fn exact_log_is_correctly_rounded_where_the_hotspot_stub_is_not() {
        let cases: [(u64, u64, u64); 7] = [
            (0x3feadbbb5fc7b29a, 0xbfc66ba44eb3a35b, 0xbfc66ba44eb3a35c),
            (0x3fefdd43040fc60f, 0xbf7167f24d39a107, 0xbf7167f24d39a106),
            (0x3fefe0369e739efb, 0xbf6fd93598c3afaf, 0xbf6fd93598c3afae),
            (0x3fefe170e61a4416, 0xbf6e9dba9ec8dd96, 0xbf6e9dba9ec8dd95),
            (0x3fefe17c22914fef, 0xbf6e92736481daa0, 0xbf6e92736481da9f),
            (0x3ff00193bf8e3b48, 0x3f393aba964a825d, 0x3f393aba964a825e),
            (0x3ffeec224043f7a4, 0x3fe515a4c3362a57, 0x3fe515a4c3362a58),
        ];
        for (x, correct, java) in cases {
            check1(exact::log, (x, correct));
            assert_eq!((correct as i64 - java as i64).abs(), 1, "{x:x}");
        }
    }

    /// Arguments whose logarithm lies within 2^-65 of a half-way point between two doubles (the
    /// nearest of about 1.6 million tried, against an 80-digit reference, some taken where the
    /// reduced argument is largest): a result good to 2^-60 would round these either way, so only
    /// the full series settles them.
    #[test]
    fn exact_log_near_a_half_way_point() {
        let cases: [(u64, u64); 28] = [
            (0x400ea6c9c15473c0, 0x3ff57de9d6444efb),
            (0x3540d395cbb12275, 0xc05d9e944bf0eafb),
            (0x3fe0c4b3724da5fd, 0xbfe4ae0392d6539d),
            (0x3715347773c09881, 0xc058894bd6b37b85),
            (0x6705dd33826cbaab, 0x407b1877c830c420),
            (0x401083ea6bbf754b, 0x3ff6b019035375a2),
            (0x4294faad08d7e127, 0x403d621471e8d52e),
            (0x400e0cf8237e2418, 0x3ff52cd2b2e60bd8),
            (0x5a69379ba43f3c00, 0x40725a7fc70ec9bf),
            (0x0df65f8ebc1d4744, 0xc0815175b0d03992),
            (0x3b35b2505194e4ed, 0xc04a2ff39ade0d68),
            (0x1aa83a64505a779e, 0xc079d64d96d77675),
            (0x3fc65b752af3ef33, 0xbffbeb0692d9b9fd),
            (0x3fc5ad34f062142e, 0xbffc69aa91705d26),
            (0x3fe686a172328200, 0xbfd677eebafc8ef7),
            (0x3fd69091a29739ab, 0xbff0ae0f9d7de732),
            (0x4016b4f3719e1215, 0x3ffbc82dd27ea12d),
            (0x4016a2ba00937756, 0x3ffbbb513b53b162),
            (0x4016bb154e484d16, 0x3ffbcc7f6aa1772e),
            (0x40268fd88805e702, 0x4003628a4eb18cb1),
            (0x40168e2ed9c45cd9, 0x3ffbacc532910968),
            (0x3fd67d8a388e3af0, 0xbff0bb937f69f939),
            (0x3fc6c43be6c0a543, 0xbffba0b86fd311b7),
            (0x4016a5de7ed19e63, 0x3ffbbd89bbb55f79),
            (0x400696e038424b87, 0x3ff09bcd1c311724),
            (0x3fd6af8fc9ab0dc4, 0xbff09824c5c75526),
            (0x4006a9fc873e071b, 0x3ff0a9509c1e714b),
            (0x4006a792fa3825af, 0x3ff0a79c8cc08d8e),
        ];
        for case in cases {
            check1(exact::log, case);
            let x = f64::from_bits(case.0);
            assert_eq!(exact::log_paths(x).1.to_bits(), case.1, "{:x}", case.0);
        }
    }

    /// The special values, the powers of two, the subnormals and the ends of the range, as Java 25
    /// returns them.
    #[test]
    fn exact_log_edges() {
        assert!(exact::log(f64::NAN).is_nan() && exact::log(-1.0).is_nan());
        assert!(exact::log(f64::NEG_INFINITY).is_nan());
        assert_eq!(exact::log(0.0), f64::NEG_INFINITY);
        assert_eq!(exact::log(-0.0), f64::NEG_INFINITY);
        assert_eq!(exact::log(f64::INFINITY), f64::INFINITY);
        assert_eq!(exact::log(1.0).to_bits(), 0);
        for case in [
            (f64::MAX.to_bits(), 0x40862e42fefa39ef),
            (f64::MIN_POSITIVE.to_bits(), 0xc086232bdd7abcd2),
            (0x000f_ffff_ffff_ffff, 0xc086232bdd7abcd2),
            (1, 0xc0874385446d71c3),
            (2.0f64.to_bits(), 0x3fe62e42fefa39ef),
            (0.5f64.to_bits(), 0xbfe62e42fefa39ef),
            (std::f64::consts::E.to_bits(), 1.0f64.to_bits()),
            (10.0f64.to_bits(), 0x40026bb1bbb55516),
            (0.1f64.to_bits(), 0xc0026bb1bbb55515),
        ] {
            check1(exact::log, case);
        }
    }

    /// `exp` correctly rounded (200-bit reference), as the Windows
    /// dispatch now computes it instead of Microsoft's libm: ordinary
    /// arguments, both signs of the reduction, the overflow edge, and
    /// subnormal results.
    #[test]
    fn exact_exp_rounds_to_nearest() {
        for case in [
            (0x3ff0_0000_0000_0000, 0x4005_bf0a_8b14_5769), // exp(1)
            (0xbff0_0000_0000_0000, 0x3fd7_8b56_362c_ef38), // exp(-1)
            (0x3fe0_0000_0000_0000, 0x3ffa_6129_8e1e_069c), // exp(0.5)
            (0x4000_0000_0000_0000, 0x401d_8e64_b8d4_ddae), // exp(2)
            (0x4024_0000_0000_0000, 0x40d5_829d_cf95_0560), // exp(10)
            (0xc024_0000_0000_0000, 0x3f07_cd79_b564_7c9b), // exp(-10)
            (0x4059_0000_0000_0000, 0x48f3_494a_9b17_1bf5), // exp(100)
            (0xc059_0000_0000_0000, 0x36ea_8c1f_14e2_af5d), // exp(-100)
            (0x3fd6_2e42_fefa_39ef, 0x3ff6_a09e_667f_3bcc), // exp(ln 2 / 2) = sqrt(2)
            (0x4042_5e4f_7b27_37fa, 0x433f_ffff_ffff_fffa), // exp(36.7368005696771)
            (0xc042_5e4f_7b27_37fa, 0x3ca0_0000_0000_0003), // exp(-36.7368005696771)
            (0x3ff3_c0ca_428c_59dd, 0x400b_7ec1_cd28_eaa6), // exp(1.23456789012345)
            (0xbfef_9add_3c0e_56b8, 0x3fd7_d635_a573_24e6), // exp(-0.987654321)
            (0x407f_4800_0000_0000, 0x6d10_c844_5efe_c68e), // exp(500.5)
            (0xc07f_4800_0000_0000, 0x12ce_8222_ed34_2a1e), // exp(-500.5)
            (0x4085_e000_0000_0000, 0x7f0d_945d_f4f8_ec8e), // exp(700)
            (0xc085_e000_0000_0000, 0x00d1_4f2b_0fb9_307f), // exp(-700)
            // Just under the overflow edge, and the smallest subnormal.
            (0x4086_2e42_fefa_39ef, 0x7fef_ffff_ffff_ff2a), // exp(709.782712893384)
            (0xc087_4385_446d_71c3, 0x0000_0000_0000_0001), // exp(-744.4400719213812)
            (0xc087_4910_d52d_3051, 0x0000_0000_0000_0001), // exp(-745.1332191019411)
            // A subnormal result just past a subnormal half-way point:
            // rounding the 53-bit mantissa first and scaling down would
            // tie to even and land one ulp low (0x...208).
            (0xc086_280c_0d30_7a85, 0x0008_b2c1_0190_1209),
            // Under half the smallest subnormal: +0.
            (0xc087_4d1f_762a_ae1e, 0x0000_0000_0000_0000), // exp(-745.6403621038805)
        ] {
            check1(exact::exp, case);
        }
        assert_eq!(exact::exp(0.0), 1.0);
        assert_eq!(exact::exp(-0.0), 1.0);
        assert_eq!(exact::exp(710.0), f64::INFINITY);
        assert_eq!(exact::exp(f64::INFINITY), f64::INFINITY);
        assert_eq!(exact::exp(-746.0).to_bits(), 0);
        assert_eq!(exact::exp(f64::NEG_INFINITY).to_bits(), 0);
        assert!(exact::exp(f64::NAN).is_nan());
    }

    /// Regression guard for the speed-only changes in `exact`:
    /// `Dd::div` no longer splits its small whole-number denominator
    /// (every fallback series term of `exp`/`log`/`pow` divides
    /// through it), the fast series divide by a small whole number
    /// through `Dd::div_small`'s reciprocal multiply instead of two
    /// `divsd`s in series, and `exp_dd`'s subnormal rounding takes
    /// its floor and parity from a cast instead of the libm
    /// `floor`/`fmod` calls. All claim the same correctly rounded
    /// results as before, so these correctly rounded
    /// values (400-bit reference) pin them: subnormal `exp` results
    /// across the whole scaling range -- the `t < 0` edge, small
    /// `t`, and `t` near 52, with odd and even rounded counts --
    /// plus ordinary `exp`/`log`/`pow` values through the series.
    #[test]
    fn exact_div_and_subnormal_exp_floor_keep_their_bits() {
        for case in [
            (0xc087_4733_3333_3333, 0x0000_0000_0000_0001), // exp(-744.9)
            (0xc087_4800_0000_0000, 0x0000_0000_0000_0001), // exp(-745)
            (0xc087_3a00_0000_0000, 0x0000_0000_0000_0003), // exp(-743.25)
            (0xc087_2400_0000_0000, 0x0000_0000_0000_0033), // exp(-740.5)
            (0xc086_fe00_0000_0000, 0x0000_0000_0000_1738), // exp(-735.75)
            (0xc086_8100_0000_0000, 0x0000_0008_739f_961b), // exp(-720.125)
            (0xc086_3400_0000_0000, 0x0001_f3c9_d0fb_e022), // exp(-710.5)
            (0xc086_2800_0000_0000, 0x0008_bfe5_5de0_2338), // exp(-709)
            (0x3fbf_9add_3739_635f, 0x3ff2_1a38_0e17_ced3), // exp(0.123456789)
            (0xc00d_9999_9999_999a, 0x3f99_511f_c687_1044), // exp(-3.7)
            (0x4031_4000_0000_0000, 0x417d_9429_5464_477b), // exp(17.25)
        ] {
            check1(exact::exp, case);
        }
        for case in [
            (0x3fbf_9add_3739_635f, 0xc000_bc23_3add_5d72), // log(0.123456789)
            (0x400d_9999_9999_999a, 0x3ff4_eeee_650a_e550), // log(3.7)
            (0x40c8_1cd6_c8b4_3958, 0x4022_d795_5979_1e31), // log(12345.678)
        ] {
            check1(exact::log, case);
        }
        for case in [
            (0x3ff3_c083_126e_978d, 0x401b_27ef_9db2_2d0e, 0x4010_b7e4_d1f8_419b),
            (0x3fef_9581_0624_dd2f, 0xc029_0000_0000_0000, 0x3ff2_d7de_8fbc_4f5d),
            (0x405e_dd2f_1a9f_be77, 0x3fe9_3f7c_ed91_6873, 0x4046_5839_8ca9_d814),
        ] {
            check2(exact::pow, case);
        }
    }

    /// `pow` correctly rounded (300-bit reference), as the `Exact`
    /// dispatch now computes it instead of the distrusted platform
    /// libm: the first four are where fdlibm's `pow` (the AArch64
    /// `StrictMath` result) rounds one ulp away from the correctly
    /// rounded value, so they pin the exact kernel rather than any
    /// fdlibm port; then a near-one base with a huge exponent, a
    /// subnormal base and result, and the overflow/underflow ends.
    #[test]
    fn exact_pow_rounds_to_nearest() {
        for case in [
            (0x3fee04c313607ea6, 0xc00fd156138baf96, 0x3ff4a199ac2c8e9b),
            (0x401bb21f8568bd0c, 0xbffeb93d1a2ef904, 0x3f98ecc16a60feed),
            (0x407383ff427dadbd, 0x3ffdc5d178d00264, 0x40e56695c058d703),
            (0x3fe0c95b66dd6030, 0xc00c9cfde259a3e6, 0x4024194449e9dec9),
            (0x4000000000000000, 0x3fe0000000000000, 0x3ff6a09e667f3bcd),
            (0x4024000000000000, 0x4073400000000000, 0x7fe1ccf385ebc8a0),
            (0x4024000000000000, 0xc074000000000000, 0x00000000000007e8),
            (0x3ff8000000000000, 0x4059000000000000, 0x43969194f299cdda),
            (0x3fefffffffffffff, 0x4341c37937e08000, 0x3fd5164a390287e9),
            (0x3ff0000000000001, 0xc341c37937e08000, 0x3fbbcaa1e31bbbdf),
            (0x405edd2f1a9fbe77, 0xc053b9999999999a, 0x1dac230621ddeb9f),
            (0x01a56e1fc2f8f359, 0x3fe0000000000000, 0x20ca2fe76a3f9475),
            (0x0000000000000001, 0xbfe0000000000000, 0x6180000000000000),
            (0x4008000000000000, 0x4084300000000000, 0x7fed906a378b5987),
            (0x3fb999999999999a, 0x3fb999999999999a, 0x3fe96b230bcdc434),
            (0x408f380000000000, 0xc08f380000000000, 0x0000000000000000),
        ] {
            check2(exact::pow, case);
        }
        // A power-of-two base on a rounding half-way point ties to
        // even, and one step above it is the smallest subnormal.
        assert_eq!(exact::pow(2.0, -1075.0).to_bits(), 0);
        assert_eq!(exact::pow(0.5, 1075.0).to_bits(), 0);
        assert_eq!(exact::pow(4.0, -537.5).to_bits(), 0);
        assert_eq!(exact::pow(2.0, -1074.0).to_bits(), 1);
        // A square with a short mantissa can sit exactly on a
        // rounding half-way point: both of these squares are half an
        // ulp above the even neighbour, so ties-to-even is the even
        // one, where the approximate `exp`/`log` path landed on the
        // odd neighbour one ulp up. The single-operation exponents
        // (`2`, `-1`, `0.5`) are that operation, bit for bit.
        check2(
            exact::pow,
            (0x3ff8_0000_0400_0000, 2.0f64.to_bits(), 0x4002_0000_0600_0000),
        );
        check2(
            exact::pow,
            (0x3ffb_ffff_fc00_0000, 2.0f64.to_bits(), 0x4008_7fff_f900_0000),
        );
        // A cube with a short mantissa can sit exactly on a rounding
        // half-way point the same way: these 18-bit mantissas cube
        // into `[4, 8)` half an ulp from both neighbours, so
        // ties-to-even is the even neighbour below/above, where the
        // approximate `exp`/`log` path landed one ulp away on the
        // odd neighbour for about half of such cubes (all four of
        // these included). The double-double cube ties to even, and
        // keeps the sign of a negative base.
        for (x, want) in [
            (0x3ff9_6618_0000_0000, 0x4010_002f_eaf4_642e),
            (0x3ff9_6638_0000_0000, 0x4010_006c_65a2_41cc),
            (0x3ff9_6668_0000_0000, 0x4010_00c7_1ec4_cc6a),
            (0x3ff9_6688_0000_0000, 0x4010_0103_9aef_a8b8),
        ] {
            check2(exact::pow, (x, 3.0f64.to_bits(), want));
            check2(exact::pow, (x | (1 << 63), 3.0f64.to_bits(), want | (1 << 63)));
        }
        // The cube's scaling ends: overflow, a subnormal result
        // rounded once (the smallest subnormal, and `1.5e-107` cubed),
        // and signed zero below half the smallest subnormal.
        assert_eq!(exact::pow(f64::MAX, 3.0), f64::INFINITY);
        assert_eq!(exact::pow(f64::MIN, 3.0), f64::NEG_INFINITY);
        assert_eq!(exact::pow(2.0f64.powi(-358), 3.0).to_bits(), 1);
        check2(exact::pow, (1.5e-107f64.to_bits(), 3.0f64.to_bits(), 0x2ab));
        assert_eq!(exact::pow(f64::from_bits(1), 3.0).to_bits(), 0);
        assert_eq!(
            exact::pow(-f64::from_bits(1), 3.0).to_bits(),
            (-0.0f64).to_bits()
        );
        // A fourth power on a rounding half-way point ties to even
        // the same way: for odd `m`, `x = m / 8192` in this range
        // has `x^4 = m^4 / 2^52` in `[2, 4)` with `m^4` odd, exactly
        // half an ulp above the even neighbour below it
        // (`m^4 == 1 (mod 4)`), where the approximate `exp`/`log`
        // path landed on the odd neighbour one ulp up for about
        // half of these. The double-double square ties to even, and
        // a negative base keeps the same (even-exponent) magnitude.
        for m in (9_743u128..=11_585).step_by(2) {
            let x = m as f64 / 8192.0;
            let want = (1024u64 << 52) | (((m.pow(4) / 2) as u64) - (1u64 << 52));
            assert_eq!(exact::pow(x, 4.0).to_bits(), want, "{x}^4");
            assert_eq!(exact::pow(-x, 4.0).to_bits(), want, "{}^4", -x);
        }
        // The fourth power's scaling ends: overflow from either
        // sign, a subnormal result rounded once (the smallest
        // subnormal, and `2^-268` to the fourth), and signed zero
        // below half the smallest subnormal.
        assert_eq!(exact::pow(f64::MAX, 4.0), f64::INFINITY);
        assert_eq!(exact::pow(f64::MIN, 4.0), f64::INFINITY);
        check2(exact::pow, (1.5e-81f64.to_bits(), 4.0f64.to_bits(), 0x1));
        assert_eq!(exact::pow(2.0f64.powi(-268), 4.0).to_bits(), 4);
        assert_eq!(exact::pow(f64::from_bits(1), 4.0).to_bits(), 0);
        assert_eq!(exact::pow(-f64::from_bits(1), 4.0).to_bits(), 0);
        assert_eq!(exact::pow(-0.0, 4.0).to_bits(), 0);
        assert_eq!(exact::pow(-2.0, 4.0), 16.0);
        // The split mantissa `sqrt(2)` itself: its fourth power is
        // just above 4, past the `[1/4, 4)` the scaling once assumed,
        // so normalizing by one halving left the mantissa at 2 or
        // above and the result came out halved. Scaled by powers of
        // two the same mantissa
        // must keep its magnitude at every exponent.
        let sqrt2 = f64::from_bits(0x3ff6_a09e_667f_3bcd);
        assert_eq!(exact::pow(sqrt2, 4.0).to_bits(), 0x4010_0000_0000_0001);
        assert_eq!(exact::pow(-sqrt2, 4.0).to_bits(), 0x4010_0000_0000_0001);
        assert_eq!(
            exact::pow(f64::from_bits(0x4096_a09e_667f_3bcd), 4.0).to_bits(),
            0x4290_0000_0000_0001
        );
        assert_eq!(
            exact::pow(f64::from_bits(0x4fe6_a09e_667f_3bcd), 4.0).to_bits(),
            0x7fd0_0000_0000_0001
        );
        assert_eq!(
            exact::pow(f64::from_bits(0x2f36_a09e_667f_3bcd), 4.0).to_bits(),
            16
        );
        // A fifth power on a rounding half-way point ties to even
        // the same way: for odd `m`, `x = m / 1024` in this range
        // has `x^5 = m^5 / 2^50` in `[8, 16)` with `m^5` odd,
        // exactly half an ulp from both neighbours, where the
        // approximate `exp`/`log` path landed on the odd neighbour
        // for about half of these (the first swept case,
        // `1.5166015625^5`, included). The double-double fifth
        // power ties to even, and a negative base keeps its sign.
        for m in (1_553u128..=1_781).step_by(2) {
            let x = m as f64 / 1024.0;
            let t = (m.pow(5) - 1) / 2;
            let want = (1026u64 << 52) | ((t as u64) - (1u64 << 52) + (t as u64 & 1));
            assert_eq!(exact::pow(x, 5.0).to_bits(), want, "{x}^5");
            assert_eq!(
                exact::pow(-x, 5.0).to_bits(),
                want | (1 << 63),
                "{}^5",
                -x
            );
        }
        // The fifth power's scaling ends: the split mantissa below
        // `1/4` after raising (`0.75^5`, normalized by 8, not 4),
        // the `sqrt(2)` mantissa above 4, overflow from either
        // sign, a subnormal result rounded once (`2^-214` to the
        // fifth), the half-way tie at `2^-1075` to the even zero,
        // and signed zero below it.
        assert_eq!(exact::pow(0.75, 5.0), 0.237_304_687_5);
        assert_eq!(exact::pow(1.5, 5.0), 7.593_75);
        assert_eq!(exact::pow(sqrt2, 5.0).to_bits(), 0x4016_a09e_667f_3bcf);
        assert_eq!(exact::pow(f64::MAX, 5.0), f64::INFINITY);
        assert_eq!(exact::pow(f64::MIN, 5.0), f64::NEG_INFINITY);
        assert_eq!(exact::pow(2.0f64.powi(-214), 5.0).to_bits(), 16);
        assert_eq!(exact::pow(2.0f64.powi(-215), 5.0).to_bits(), 0);
        assert_eq!(
            exact::pow(-2.0f64.powi(-215), 5.0).to_bits(),
            (-0.0f64).to_bits()
        );
        assert_eq!(exact::pow(f64::from_bits(1), 5.0).to_bits(), 0);
        assert_eq!(
            exact::pow(-f64::from_bits(1), 5.0).to_bits(),
            (-0.0f64).to_bits()
        );
        assert_eq!(exact::pow(-0.0, 5.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(exact::pow(-2.0, 5.0), -32.0);
        for x in [
            0.0,
            -0.0,
            2.5,
            -2.5,
            f64::from_bits(1),
            -f64::from_bits(1),
            f64::MIN_POSITIVE,
            f64::MAX,
            f64::MIN,
        ] {
            assert_eq!(exact::pow(x, 2.0).to_bits(), (x * x).to_bits(), "{x}^2");
            assert_eq!(exact::pow(x, -1.0).to_bits(), (1.0 / x).to_bits(), "{x}^-1");
            assert_eq!(exact::pow(x, 1.0).to_bits(), x.to_bits(), "{x}^1");
            if x > 0.0 {
                assert_eq!(exact::pow(x, 0.5).to_bits(), x.sqrt().to_bits(), "{x}^0.5");
            }
        }
        // The sign of a negative base, and the ends of the range.
        assert_eq!(exact::pow(-2.0, 3.0), -8.0);
        assert_eq!(exact::pow(-2.0, 2.0), 4.0);
        assert_eq!(exact::pow(-1.0, 3.0), -1.0);
        assert_eq!(exact::pow(1.0, 1e308), 1.0);
        assert_eq!(exact::pow(2.0, 1024.0), f64::INFINITY);
        assert_eq!(exact::pow(-2.0, 1025.0), f64::NEG_INFINITY);
        assert_eq!(exact::pow(0.5, 2000.0).to_bits(), 0);
        assert_eq!(exact::pow(1e308, 2.0), f64::INFINITY);
        assert_eq!(exact::pow(1e-308, 2.0).to_bits(), 0);
    }

    /// The `pow` dispatch itself: fdlibm on AArch64, the correctly
    /// rounded kernel on `Exact` targets (never the distrusted
    /// platform libm there), the platform libm only on measured
    /// glibc x86-64.
    #[test]
    fn pow_dispatch_matches_platform_kernel() {
        for (x, y) in [(2.0, 0.5), (1.5, 100.0), (0.1, -3.25), (-2.0, 3.0)] {
            let want = match super::PLATFORM {
                super::Platform::Aarch64 => fdlibm::pow(x, y),
                super::Platform::Exact => exact::pow(x, y),
                super::Platform::Libm => x.powf(y),
            };
            assert_eq!(super::pow(x, y).to_bits(), want.to_bits(), "pow({x}, {y})");
        }
    }

    /// The magic-number rounding that replaced the libm `round` call
    /// in `exact::reduce`/`exp_dd` (a baseline x86-64 build has no
    /// `roundsd`): it must agree with `f64::round` everywhere except
    /// the exact halves, where it ties to even instead of away from
    /// zero -- the one difference neither caller can observe, since
    /// either neighbour leaves the reduced argument in range.
    #[test]
    fn exact_nearest_int_matches_round_except_ties_to_even() {
        for (v, want) in [
            (0.5, 0.0),
            (1.5, 2.0),
            (2.5, 2.0),
            (-0.5, 0.0),
            (-1.5, -2.0),
            (-2.5, -2.0),
            // The ends of the two callers' ranges: a quadrant count
            // for |x| = 2^20 and a `ln 2` multiple at the overflow
            // and subnormal edges.
            (667_000.5, 667_000.0),
            (-667_000.5, -667_000.0),
            (1_023.5, 1_024.0),
            (-1_074.5, -1_074.0),
            (-1_075.5, -1_076.0),
            (0.4, 0.0),
            (-0.4, 0.0),
            (0.0, 0.0),
        ] {
            assert_eq!(exact::nearest_int(v), want, "nearest_int({v})");
        }
        // Deterministic sweep over both callers' ranges: off the
        // halves, the magic number is `f64::round` exactly.
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for i in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let unit = (state >> 11) as f64 / 9_007_199_254_740_992.0;
            let v = if i % 2 == 0 {
                unit * 2_000_000.0 - 1_000_000.0
            } else {
                unit * 2_200.0 - 1_100.0
            };
            if v.fract().abs() == 0.5 {
                continue;
            }
            assert_eq!(exact::nearest_int(v), v.round(), "nearest_int({v})");
        }
    }

    /// The quick path settles the rounding for most arguments, and the full series, which settles
    /// the rest, gives the same result wherever the quick one decides.
    #[test]
    fn exact_log_quick_and_full_series_agree() {
        let (mut state, mut open) = (0x9E37_79B9_7F4A_7C15u64, 0);
        for i in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            // Mantissas anywhere, exponents over the whole range, every tenth one near 1.
            let x = if i % 10 == 0 {
                1.0 + f64::from((state >> 40) as i32 - (1 << 23)) * 2.0f64.powi(-40)
            } else {
                f64::from_bits((state >> 1) & 0x7FEF_FFFF_FFFF_FFFF)
            };
            if !(x > 0.0 && x.is_finite()) {
                continue;
            }
            let (quick, full) = exact::log_paths(x);
            match quick {
                Some(q) => assert_eq!(q.to_bits(), full.to_bits(), "{:x}", x.to_bits()),
                None => open += 1,
            }
        }
        assert!(
            open > 0,
            "no argument left the rounding open: the full series is not exercised"
        );
    }

    fn check1(f: fn(f64) -> f64, (x, expected): (u64, u64)) {
        assert_eq!(f(f64::from_bits(x)).to_bits(), expected, "{x:x}");
    }

    fn check2(f: fn(f64, f64) -> f64, (x, y, expected): (u64, u64, u64)) {
        assert_eq!(
            f(f64::from_bits(x), f64::from_bits(y)).to_bits(),
            expected,
            "{x:x} {y:x}"
        );
    }

    #[test]
    fn matches_hotspot_on_aarch64() {
        // (argument bits, Math result bits) from HotSpot 25 on an Apple M4, each
        // one where glibc rounds differently.
        // sin
        check1(aarch64::sin, (0x3fe63c5ab66b09f0, 0x3fe47d34215b54f7));
        check1(aarch64::sin, (0xc0569150fe105e6f, 0xbfe7bc19d65ab55c));
        check1(aarch64::sin, (0x4072c3f15b47b5d6, 0xbfef32be0f0a9124));
        check1(aarch64::sin, (0x3fee86c6ffce047e, 0x3fea1a47f46cbf28));
        // cos
        check1(aarch64::cos, (0x3fbb10690eeadb00, 0x3fefd24375dbae28));
        check1(aarch64::cos, (0xc0496cc08a65245d, 0x3feab1a44a8022c4));
        check1(aarch64::cos, (0x40099262f89e73f8, 0xbfeff3aa148795ce));
        check1(aarch64::cos, (0x4001ce4e022387bc, 0xbfe37dd512be4d00));
        // log
        check1(fdlibm::log, (0x40569150fe105e6f, 0x401202e102f27b78));
        check1(fdlibm::log, (0x3ff5dec70f518390, 0x3fd4009cda1f8856));
        check1(fdlibm::log, (0x3feb3d17325d493e, 0xbfc49ee8c4866f84));
        check1(fdlibm::log, (0x3fe735a40edf77ba, 0xbfd48e1816b18bf2));
        // log10
        check1(fdlibm::log10, (0x3ff5dec70f518390, 0x3fc15fb52aa5f051));
        check1(fdlibm::log10, (0x3feb3d17325d493e, 0xbfb1e933cae02f5f));
        check1(fdlibm::log10, (0x3fe735a40edf77ba, 0xbfc1da98cbb8974c));
        check1(fdlibm::log10, (0x3fe7febd9ca1bab0, 0xbfc000e8e3b0b56e));
        // cbrt
        check1(fdlibm::cbrt, (0x401bb21f8568bd0c, 0x3ffe7ee30c7a56f9));
        check1(fdlibm::cbrt, (0x3fc59f3a45c8fb80, 0x3fe1b0791e0f8a74));
        check1(fdlibm::cbrt, (0xbfdd73cdc693ddab, 0xbfe8b4a6f43f1b73));
        check1(fdlibm::cbrt, (0xbfeb0715a8425e10, 0xbfee3f99498da6f6));
        // hypot
        check2(
            fdlibm::hypot,
            (0xc0569150fe105e6f, 0xc0056b970bf3b41a, 0x405693db72f461a6),
        );
        check2(
            fdlibm::hypot,
            (0x3fdc5999df9270f4, 0xc006c3ad990f72c0, 0x400709de26a1e40a),
        );
        check2(
            fdlibm::hypot,
            (0x401bb21f8568bd0c, 0xbffeb93d1a2ef904, 0x401cbdbb623d20c3),
        );
        check2(
            fdlibm::hypot,
            (0x4026d31c32ddb50b, 0xc00e7b2771d6867c, 0x40281027bb313aae),
        );
        // pow: the fdlibm port production dispatches to on AArch64,
        // not the `libm` crate's approximation of it.
        check2(
            fdlibm::pow,
            (0x3fee04c313607ea6, 0xc00fd156138baf96, 0x3ff4a199ac2c8e9c),
        );
        check2(
            fdlibm::pow,
            (0x401bb21f8568bd0c, 0xbffeb93d1a2ef904, 0x3f98ecc16a60feee),
        );
        check2(
            fdlibm::pow,
            (0x407383ff427dadbd, 0x3ffdc5d178d00264, 0x40e56695c058d704),
        );
        check2(
            fdlibm::pow,
            (0x3fe0c95b66dd6030, 0xc00c9cfde259a3e6, 0x4024194449e9deca),
        );
        // exp
        check1(fdlibm::exp, (0x3fdc5999df9270f4, 0x3ff8eacc53fdbf56));
        check1(fdlibm::exp, (0x3fcffff502ecbd80, 0x3ff48b5c78bca894));
        check1(fdlibm::exp, (0x3fc59f3a45c8fb80, 0x3ff2f1c6cb35728c));
        check1(fdlibm::exp, (0x4056561bf10ba7f6, 0x47fdd21dc9013084));
        // tan
        check1(fdlibm::tan, (0x40023034f56881f0, 0xbff2e3f762ac9810));
        check1(fdlibm::tan, (0xbfebf862877c88ec, 0xbff31f61e3e8539e));
        check1(fdlibm::tan, (0xc00e37e234490564, 0xbfe79ca6eee66726));
        check1(fdlibm::tan, (0xc075c085c04800b5, 0x3fea18b4a92fcf22));
    }

    #[test]
    fn atan2_matches_strictmath() {
        // (y bits, x bits, Java's `atan2` bits) from HotSpot 25: x < 0 and
        // |y/x| > 2^60, where libm::atan2 rounds one ulp lower,
        check2(
            super::atan2,
            (0x440e8aff5d1e293c, 0xc007e9768e83b37e, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x440c610b44a22b37, 0xbfb07327bcb4c280, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x43eb71600e035874, 0xbfeaff77e5a9ea38, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x440edb2112965d8f, 0xbffaec4345ac33b1, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x3ff0000000000000, 0x8000000000000001, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0xbff0000000000000, 0x8000000000000001, 0xbff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x7fefffffffffffff, 0xbff0000000000000, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0xffefffffffffffff, 0xbff0000000000000, 0xbff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x38fd955bf292fbac, 0xb4f940da66879af2, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0xf8954a6a9b403072, 0xf49292c2e2d50436, 0xbff921fb54442d19),
        );
        check2(
            super::atan2,
            (0x07e155d47eb507f2, 0x83d22629ee8e8471, 0x3ff921fb54442d19),
        );
        check2(
            super::atan2,
            (0xd2471cd599853356, 0xce403e2e72061985, 0xbff921fb54442d19),
        );
        // and the other quadrants and special cases, which it already matched
        check2(
            super::atan2,
            (0x440e8aff5d1e293c, 0x4007e9768e83b37e, 0x3ff921fb54442d18),
        );
        check2(
            super::atan2,
            (0xc40e8aff5d1e293c, 0x4007e9768e83b37e, 0xbff921fb54442d18),
        );
        check2(
            super::atan2,
            (0x0000000000000000, 0xbff0000000000000, 0x400921fb54442d18),
        );
        check2(
            super::atan2,
            (0x8000000000000000, 0xbff0000000000000, 0xc00921fb54442d18),
        );
        check2(
            super::atan2,
            (0x3ff0000000000000, 0x3ff0000000000000, 0x3fe921fb54442d18),
        );
        check2(
            super::atan2,
            (0x3ff0000000000000, 0xc410000000000000, 0x400921fb54442d18),
        );
        check2(
            super::atan2,
            (0x3e7ad7f29abcaf48, 0xc0f86a0000000000, 0x400921fb5444244c),
        );
        check2(
            super::atan2,
            (0x7ff0000000000000, 0xfff0000000000000, 0x4002d97c7f3321d2),
        );
        // NaN payloads may differ, so only NaN-ness is checked.
        assert!(super::atan2(f64::NAN, 1.0).is_nan());
        assert!(super::atan2(1.0, f64::NAN).is_nan());
    }

    #[test]
    fn acos_matches_strictmath_fdlibm_bits() {
        // (argument bits, Java's `acos` bits): fdlibm e_acos.c's results,
        // cross-checked against a 200-bit reference (never more than one
        // ulp off it). The first group is where fdlibm rounds one ulp away
        // from the correctly rounded value glibc/`libm` give, so it pins
        // the fdlibm port rather than any acos: x > 0.5, x < -0.5 and
        // |x| < 0.5 branches all represented.
        for case in [
            (0x3fee_7af6_b1c4_c68c, 0x3fd3_cd8b_5e75_500d),
            (0x3fe2_d71d_0970_298c, 0x3fee_1eea_03d5_ede5),
            (0xbfe4_6efa_9f2c_f122, 0x4002_1b74_487d_233e),
            (0x3fd7_1758_a881_ed14, 0x3ff3_3a0b_382c_212e),
            (0x3fdd_5e76_972e_6cc0, 0x3ff1_813a_c4bf_08be),
            (0x3fc2_b1d3_f940_4268, 0x3ff6_c99b_12d7_31b0),
            (0x3fd5_02f0_810a_3d68, 0x3ff3_c7d6_5870_61a6),
            (0x3fd9_ca7d_94f4_26dc, 0x3ff2_7f10_3115_03f2),
            // Exact points and branch edges: 1, -1, +-0, +-0.5 and the
            // doubles either side of 0.5, near +-1, and tiny arguments
            // under the 2^-56 shortcut.
            (0x3ff0_0000_0000_0000, 0x0000_0000_0000_0000),
            (0xbff0_0000_0000_0000, 0x4009_21fb_5444_2d18),
            (0x0000_0000_0000_0000, 0x3ff9_21fb_5444_2d18),
            (0x8000_0000_0000_0000, 0x3ff9_21fb_5444_2d18),
            (0x3fe0_0000_0000_0000, 0x3ff0_c152_382d_7366),
            (0xbfe0_0000_0000_0000, 0x4000_c152_382d_7366),
            (0x3fdf_ffff_ffff_ffff, 0x3ff0_c152_382d_7366),
            (0x3fe0_0000_0000_0001, 0x3ff0_c152_382d_7365),
            (0x3fef_ffff_ffff_ffff, 0x3e50_0000_0000_0000),
            (0xbfef_ffff_ffff_ffff, 0x4009_21fb_5244_2d18),
            (0x3fe6_3c5a_b66b_09f0, 0x3fe9_ae93_d584_c85f),
            (0xbfe6_3c5a_b66b_09f0, 0x4002_b656_5ee2_fb00),
            (0x3c80_0000_0000_0000, 0x3ff9_21fb_5444_2d18),
            (0x3e80_0000_0000_0000, 0x3ff9_21fb_3444_2d18),
        ] {
            check1(super::acos, case);
        }
        // Out of domain: NaN-ness only, payloads may differ.
        assert!(super::acos(1.000_000_000_000_000_2).is_nan());
        assert!(super::acos(-2.0).is_nan());
        assert!(super::acos(f64::INFINITY).is_nan());
        assert!(super::acos(f64::NAN).is_nan());
    }

    #[test]
    fn hypot_matches_strictmath_fdlibm_bits() {
        // (x bits, y bits, Java's `hypot` bits): fdlibm e_hypot.c's
        // results. The first group is where fdlibm rounds one ulp away
        // from the correctly rounded value (checked against a 200-bit
        // reference; glibc's `hypot` gives the correctly rounded one on
        // these), so it pins the fdlibm port rather than any hypot. The
        // first three have `f32`-widened arguments, the shape
        // `qr_givens` feeds it.
        for case in [
            (0xbafb_5c71_a000_0000, 0xba80_6ac1_a000_0000, 0x3afb_5c85_5363_516c),
            (0xc41e_74fd_e000_0000, 0xc337_83b2_e000_0000, 0x441e_74fd_e091_3c42),
            (0xbd1c_6792_8000_0000, 0xbdf8_ddcd_e000_0000, 0x3df8_ddcd_e103_91c1),
            (0xc10a_0641_4000_0000, 0x40a5_f593_4000_0000, 0x410a_06d5_79fe_2894),
            (0x42c4_f245_8000_0000, 0x446e_4133_4000_0000, 0x446e_4133_4000_0001),
            // Exact points and the scaling ends: no overflow where the
            // naive sqrt(x*x + y*y) overflows, no underflow to zero for
            // subnormal arguments, and overflow only past the range.
            (0x4008_0000_0000_0000, 0x4010_0000_0000_0000, 0x4014_0000_0000_0000),
            (0x7fe1_ccf3_85eb_c8a0, 0x7fe1_ccf3_85eb_c8a0, 0x7fe9_2c80_954c_51f5),
            (0x0000_0000_0000_0001, 0x0000_0000_0000_0001, 0x0000_0000_0000_0001),
            (0x0000_6e2b_1a94_340a, 0x0000_6e2b_1a94_340a, 0x0000_9bcd_3640_f6e9),
            (0x7fef_ffff_ffff_ffff, 0x7fef_ffff_ffff_ffff, 0x7ff0_0000_0000_0000),
            (0x8000_0000_0000_0000, 0x0000_0000_0000_0000, 0x0000_0000_0000_0000),
        ] {
            check2(super::hypot, case);
        }
        // Java's special cases: an infinite argument wins over NaN,
        // either way round; NaN with a finite argument is NaN.
        assert_eq!(super::hypot(f64::INFINITY, f64::NAN), f64::INFINITY);
        assert_eq!(super::hypot(f64::NAN, f64::NEG_INFINITY), f64::INFINITY);
        assert!(super::hypot(f64::NAN, 1.0).is_nan());
        assert!(super::hypot(1.0, f64::NAN).is_nan());
    }
}

#[cfg(test)]
mod floor_tests {
    use super::Floor;

    /// It answers what `x.floor() as i32` answers, for every input: the halves, `-0.0`, the
    /// magnitudes where an f64 stops having a fraction, the saturating ends and NaN.
    #[test]
    fn floor_i32_matches_the_standard_library_everywhere() {
        let samples = [
            0.0,
            -0.0,
            0.5,
            -0.5,
            1.0,
            -1.0,
            1.5,
            -1.5,
            0.499_999_999_999_999_94,
            -0.499_999_999_999_999_94,
            1e-300,
            -1e-300,
            2f64.powi(52),
            -2f64.powi(52),
            2f64.powi(52) + 1.0,
            2f64.powi(53),
            1e300,
            -1e300,
            f64::MAX,
            f64::MIN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            i32::MAX as f64,
            i32::MIN as f64,
            i32::MAX as f64 + 0.5,
            i32::MIN as f64 - 0.5,
            // `i64::MAX as f64` is 2^63; the `f64` just below it is past
            // `i64::MAX`, so `floor_i64` must saturate, not step down.
            i64::MAX as f64,
            i64::MAX as f64 - 1024.0,
            i64::MIN as f64,
            i64::MIN as f64 - 2048.0,
        ];
        for &v in &samples {
            assert_eq!(v.floor_i32(), v.floor() as i32, "floor_i32 {v}");
            assert_eq!(v.floor_i64(), v.floor() as i64, "floor_i64 {v}");
            assert_eq!(v.ceil_i32(), v.ceil() as i32, "ceil_i32 {v}");
        }
        // A deterministic sweep of bit patterns, NaN payloads excluded (they are not
        // `Math.floor`'s business and the two may quiet them differently).
        let mut state = 0x243f_6a88_85a3_08d3u64;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let v = f64::from_bits(state);
            if v.is_nan() {
                continue;
            }
            assert_eq!(v.floor_i32(), v.floor() as i32, "floor_i32 {v:?}");
            assert_eq!(v.floor_i64(), v.floor() as i64, "floor_i64 {v:?}");
            assert_eq!(v.ceil_i32(), v.ceil() as i32, "ceil_i32 {v:?}");
        }
    }
}

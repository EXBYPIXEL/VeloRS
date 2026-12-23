//! Java text conversions (`Integer`/`Long`/`UUID` string parsing)
//! harmonized for Bedrock command, registry, and resource paths.

use crate::java_character;

// Bedrock status (not a phone-proven claim): all six `pub`
// parsers have non-test external callers, so none is demoted;
// demoting any would break a caller in another crate, and each
// family below has a Bedrock production chain whose output it
// changes. `parse_java_long` is called directly throughout
// `src/commands.rs` (command long arguments, replacing the
// ad-hoc `str::parse::<i64>` duplicates there) and by
// `horizon_command` selector/vanilla argument parsing.
// `parse_java_integer` is called by `horizon_command`
// argument/vanilla/block parsing reached from `src/commands.rs`
// (the former ASCII-only `horizon_command::args::java_parse_int`
// duplicate now only delegates here), by vendored horizon-world
// registry JSON, datafix text, and the datafix gamerule-registry
// conversion (whose ASCII-only `parse_int` duplicate rejected
// BMP-digit gamerule values like `randomTickSpeed: "１２"`,
// leaving the unconverted string instead of the clamped int),
// by horizon-assets blockstate binding, and by horizon-world
// `worldgen::block_feature::integer_properties` (reached from
// `src/features.rs`; only canonical `Integer.toString`
// spellings classify as integer properties there, so the
// BMP/`+` spellings accepted here do not classify).
// `parse_java_uuid` runs through `horizon_command::selector` (selector name/UUID,
// reached from `src/commands.rs` through `selector::from_bedrock`),
// `horizon_command` argument/component parsing, SNBT
// `uuid(...)` in `nbt_snbt`, and horizon-world datafix.
// JDK semantics are the harmonization: BMP decimal/hex digits
// are accepted where the ASCII duplicates rejected them, and
// oversized UUID groups mask to their field width instead of
// being rejected or overlapping a neighbouring field. This
// module is the single owner of these Java conversions for the
// callers above; the Bedrock login-claim parser in
// `src/packets.rs` is not a duplicate (it accepts undashed
// 32-hex claims and dashes anywhere, which `UUID.fromString`
// rejects), and ASCII `str::parse` sites for Bedrock-internal
// persistence/config/env formats are not Java conversions.
// Radix forms are live through the decimal wrappers and the
// UUID group parser; directly, `parse_java_integer_radix`
// serves horizon-command's hex-color argument and `TextColor`
// codec validation (command path) plus horizon-assets
// `hex_color`, while `parse_java_long_radix`'s one direct
// external caller is horizon-assets model color (a
// client/resource path, not claimed `src/`-reached; it stays
// `pub` for that caller and as the internal owner under
// `parse_java_long`/`parse_java_uuid`). The former ASCII-only
// hex duplicates there are deleted onto this module, so BMP
// hex digits count per `Character.digit`.
// `parse_java_unsigned_integer_radix` is live through
// horizon-world `environment_attributes`' `ExtraCodecs.hexColor`
// (dimension `visual/cloud_color`, reached from
// `src/dimensions.rs` through `dimension_type` cloud facts);
// the worldgen biome-effects caller of the same codec sits on
// the generator-data path and is not claimed Bedrock-live yet.
// The former ASCII/byte-length duplicates there rejected the
// `+`-signed and fullwidth spellings
// `Integer.parseUnsignedInt` accepts, refusing the dimension
// override instead of reading it.

/// JDK 25 Integer.parseInt decimal semantics, including BMP decimal digits.
#[inline]
pub fn parse_java_integer(text: &str) -> Option<i32> {
    parse_java_integer_radix(text, 10)
}

/// JDK 25 `Integer.parseInt(text, radix)`: radix must be 2..=36
/// (the JDK throws `NumberFormatException` outside it, harmonized
/// to `None`), an optional leading sign, and BMP digits via
/// `Character.digit`. This is the single owner for radix parsing
/// too (e.g. `TextColor`'s `Integer.parseInt(rest, 16)` in
/// horizon-assets/horizon-command color parsing).
#[inline]
pub fn parse_java_integer_radix(text: &str, radix: u32) -> Option<i32> {
    parse_java_radix(text, radix, i32::MAX as u64)
        .and_then(|value| i32::try_from(value).ok())
}

/// JDK 25 Long.parseLong decimal semantics, including BMP decimal digits.
#[inline]
pub fn parse_java_long(text: &str) -> Option<i64> {
    parse_java_long_radix(text, 10)
}

/// JDK 25 `Long.parseLong(text, radix)`; see
/// [`parse_java_integer_radix`] for the shared semantics. The
/// UUID group parser below runs through this at radix 16, exactly
/// as `UUID.fromString` runs each group through `parseLong`.
#[inline]
pub fn parse_java_long_radix(text: &str, radix: u32) -> Option<i64> {
    parse_java_radix(text, radix, i64::MAX as u64)
}

#[inline]
fn parse_java_radix(text: &str, radix: u32, max: u64) -> Option<i64> {
    let (negative, text) = if let Some(text) = text.strip_prefix('-') {
        (true, text)
    } else {
        (false, text.strip_prefix('+').unwrap_or(text))
    };
    let magnitude = parse_java_magnitude(text, radix, max + u64::from(negative))?;
    // The only magnitude past `i64::MAX` is `i64::MAX + 1` on the
    // negative side, whose `as i64` is `i64::MIN` and whose wrapping
    // negation is itself; every other magnitude negates plainly.
    Some(if negative {
        (magnitude as i64).wrapping_neg()
    } else {
        magnitude as i64
    })
}

/// JDK 25 `Integer.parseUnsignedInt(text, radix)`: radix 2..=36, an
/// optional leading `+` (a `-` is never accepted, not even `-0`),
/// BMP digits via `Character.digit`, and the unsigned 32-bit range
/// as the only magnitude limit. Single owner for unsigned parsing
/// (e.g. `ExtraCodecs.hexColor`'s
/// `Integer.parseUnsignedInt(rest, 16)` in horizon-world
/// environment attributes, whose ASCII duplicate rejected the
/// `+`-signed and fullwidth spellings this accepts).
#[inline]
pub fn parse_java_unsigned_integer_radix(text: &str, radix: u32) -> Option<u32> {
    let text = text.strip_prefix('+').unwrap_or(text);
    parse_java_magnitude(text, radix, u64::from(u32::MAX))
        .and_then(|value| u32::try_from(value).ok())
}

/// ASCII digit values for the magnitude fast path: `0..=35`
/// for `0-9`/`a-z`/`A-Z`, `0xff` for every other ASCII byte.
/// One table load replaces the three-range `match` per digit
/// (the same trade [`HEX_NIBBLE`] makes for canonical UUIDs),
/// and validity needs no separate branch: the radix is at
/// most 36, so the `0xff` marker fails the same
/// `digit >= radix` check that bounds real digits. The
/// accepted spelling is unchanged -- a byte is a digit here
/// exactly when `Character.digit`'s ASCII ranges took it,
/// which the exhaustive ASCII test below pins at several
/// radices.
const ASCII_DIGIT: [u8; 128] = {
    let mut table = [0xffu8; 128];
    let mut digit = 0u8;
    while digit < 10 {
        table[(b'0' + digit) as usize] = digit;
        digit += 1;
    }
    let mut digit = 0u8;
    while digit < 26 {
        table[(b'a' + digit) as usize] = digit + 10;
        table[(b'A' + digit) as usize] = digit + 10;
        digit += 1;
    }
    table
};

/// Exact digit count whose largest spelling still fits a
/// `u64` at each radix (`radix^n - 1 <= u64::MAX < radix^(n+1)
/// - 1`), indexed by radix; entries 0/1 are unused (the radix
/// is decided 2..=36 before any lookup) and entry 10 only
/// documents the decimal bound its own path already uses.
/// The non-decimal fast path below previously bounded every
/// radix by 12 digits (16 at radix <= 16), so spellings that
/// still accumulate exactly in a `u64` -- a 32-digit binary
/// `u32::MAX`, a 63-digit binary `i64::MAX`, 21 octal digits,
/// 15 digits at radix 17 -- fell to the general loop and paid
/// `push_digit`'s threshold and limit compares per digit for
/// a limit that only needs comparing once at the end.
const RADIX_U64_DIGITS: [u8; 37] = [
    0, 0, 64, 40, 32, 27, 24, 22, 21, 20, 19, 18, 17, 17, 16, 16, 16, 15, 15,
    15, 14, 14, 14, 14, 13, 13, 13, 13, 13, 13, 13, 12, 12, 12, 12, 12, 12,
];

/// The first eight bytes as an 8-digit decimal value, or
/// `None` when fewer than eight bytes remain or any of them
/// is not an ASCII digit; the caller then rescans those
/// bytes with its scalar loop, which decides an ASCII
/// non-digit (reject) from a non-ASCII byte (the general
/// parser, for a possible BMP digit) exactly as before, so
/// this only ever fast-accepts a spelling the scalar loop
/// would read as the same value. Subtracting `0` from every
/// byte at once leaves 0..=9 in each byte of an all-digit
/// chunk, and adding `0x76` per byte then sets no high bit
/// and carries nowhere (at most `0x7f`); at the first
/// non-digit byte no borrow or carry arrives from the digit
/// bytes before it, so its difference is at least 10, which
/// either already has its high bit set or sets it under the
/// same addition -- the one mask test therefore accepts
/// exactly the all-digit chunks. The digit bytes then fold
/// in parallel lanes (pairs at most 99, quads at most 9999,
/// so no lane carries into the next) instead of an 8-deep
/// multiply chain: the first digit is the least significant
/// byte of the little-endian load, so the even bytes are
/// each pair's tens digit.
#[inline]
fn parse_decimal_8(bytes: &[u8]) -> Option<u64> {
    let chunk = bytes.first_chunk::<8>()?;
    let digits = u64::from_le_bytes(*chunk).wrapping_sub(0x3030_3030_3030_3030);
    if (digits.wrapping_add(0x7676_7676_7676_7676) | digits) & 0x8080_8080_8080_8080 != 0 {
        return None;
    }
    let pairs = (digits & 0x00ff_00ff_00ff_00ff) * 10
        + ((digits >> 8) & 0x00ff_00ff_00ff_00ff);
    let quads = (pairs & 0x0000_ffff_0000_ffff) * 100
        + ((pairs >> 16) & 0x0000_ffff_0000_ffff);
    Some((quads & 0xffff_ffff) * 10_000 + (quads >> 32))
}

/// The digit run shared by the signed and unsigned parsers: the
/// radix must be 2..=36 (the JDK throws `NumberFormatException`
/// outside it, harmonized to `None`), at least one digit, each
/// `Character.digit(c, radix)` (the char overload, so no
/// supplementary scalar is a digit), and the accumulated
/// magnitude never past `limit` (at most `i64::MAX + 1`, so the
/// accumulation is plain checked `u64` arithmetic instead of
/// widening to `i128` per digit).
///
/// Only the two bounded fast paths live in this inlinable body:
/// the general loop (unbounded leading-zero runs in any digit
/// alphabet, BMP digits mid-run) is the cold
/// [`parse_java_magnitude_general`], so a caller with a constant
/// radix/limit -- decimal command arguments, hex colours -- can
/// inline and specialize just the fast path that decides its
/// spelling, instead of the whole zero-run machinery keeping
/// this function too large to inline and every parse paying a
/// generic-radix call. A spelling the fast paths cannot decide
/// (a non-ASCII byte, or past their length bounds) is handed to
/// the general parser unchanged, so no accepted spelling or
/// value changes; the fall-through test below pins each hand-off.
#[inline]
fn parse_java_magnitude(text: &str, radix: u32, limit: u64) -> Option<u64> {
    if !(2..=36).contains(&radix) || text.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    // Decimal fast path: command/registry magnitudes are decimal
    // and at most 19 digits (every `i64` spelling without excess
    // leading zeroes), and 19 digits always fit a `u64`
    // (at most 10^19 - 1), so the exact value accumulates with a
    // wrapping-subtract digit check per byte and the limit is
    // compared once at the end, instead of the general loop's
    // `ASCII_DIGIT` load plus `push_digit`'s threshold and limit
    // compares per digit. An ASCII non-digit is decided here --
    // `Character.digit` rejects it at radix 10 exactly as the
    // general loop's table check does -- while a non-ASCII byte
    // may be a BMP digit, so it falls through to the cold
    // general parser (reparsing at most 19 bytes). Longer
    // spellings (excess leading zeroes, or a magnitude past
    // every limit) keep the general loop and its zero-run
    // skipping.
    if radix == 10 && bytes.len() <= 19 {
        // Past 8 digits the run splits into a high part and an
        // exact 8-digit low part, combined with the constant
        // 10^8. Each 8-digit chunk -- the low part, and the
        // high part's first eight digits at 16+ digits -- folds
        // through `parse_decimal_8`'s parallel lanes instead of
        // an 8-deep multiply chain, leaving at most 7 scalar
        // digits (the high part below 16 digits, or its last
        // 3 at the 19-digit `i64` bound). A chunk the word
        // test cannot accept is rescanned by the same scalar
        // loop in spelling order, so an ASCII non-digit still
        // rejects here and a non-ASCII byte still falls
        // through to the general parser at the same position
        // as the single chain did; the combined value is the
        // same exact magnitude (at most 10^19 - 1).
        let split = bytes.len().saturating_sub(8);
        let mut high = 0u64;
        let mut high_digits = &bytes[..split];
        if split >= 8 {
            if let Some(prefix) = parse_decimal_8(&bytes[..8]) {
                high = prefix;
                high_digits = &bytes[8..split];
            }
        }
        for &byte in high_digits {
            let digit = byte.wrapping_sub(b'0');
            if digit > 9 {
                if byte < 0x80 {
                    return None;
                }
                return parse_java_magnitude_general(text, radix, limit);
            }
            high = high * 10 + u64::from(digit);
        }
        let low = match if bytes.len() >= 8 {
            parse_decimal_8(&bytes[split..])
        } else {
            None
        } {
            Some(value) => value,
            None => {
                let mut low = 0u64;
                for &byte in &bytes[split..] {
                    let digit = byte.wrapping_sub(b'0');
                    if digit > 9 {
                        if byte < 0x80 {
                            return None;
                        }
                        return parse_java_magnitude_general(text, radix, limit);
                    }
                    low = low * 10 + u64::from(digit);
                }
                low
            }
        };
        let value = if split == 0 { low } else { high * 100_000_000 + low };
        return (value <= limit).then_some(value);
    }
    // Small non-decimal fast path: at most 12 digits fit a
    // `u64` at every radix (36^12 - 1 < 2^64), and at most 16
    // digits fit at radix <= 16 (16^16 - 1 == u64::MAX), so
    // the exact value accumulates plainly and the limit is
    // compared once at the end, instead of `push_digit`'s
    // threshold and limit compares per digit -- the hex
    // colour / UUID-group / radix-36 spellings this parser
    // mostly sees are all inside the bound. Past those two
    // cheap bounds the exact per-radix bound
    // (`RADIX_U64_DIGITS`, only consulted for a spelling the
    // cheap bounds already refused, so the common path pays
    // no table load) still accumulates exactly -- up to 64
    // binary or 21 octal digits -- with the same single
    // limit compare; no intermediate can overflow, since a
    // prefix of at most the bound's digits is at most
    // `radix^bound - 1 <= u64::MAX`. An ASCII byte
    // past the radix is decided here exactly as the general
    // loop's table check decides it, while a non-ASCII byte
    // may be a BMP digit, so it falls through to the cold
    // general parser (reparsing at most 64 bytes). Longer
    // spellings keep the general loop and its zero-run
    // skipping, and decimal keeps its own path above.
    if radix != 10
        && (bytes.len() <= 12
            || (radix <= 16 && bytes.len() <= 16)
            || bytes.len() <= usize::from(RADIX_U64_DIGITS[radix as usize]))
    {
        let mut value = 0u64;
        for &byte in bytes {
            if byte >= 0x80 {
                return parse_java_magnitude_general(text, radix, limit);
            }
            let digit = u32::from(ASCII_DIGIT[byte as usize]);
            if digit >= radix {
                return None;
            }
            value = value * u64::from(radix) + u64::from(digit);
        }
        return (value <= limit).then_some(value);
    }
    parse_java_magnitude_general(text, radix, limit)
}

/// Skip the ASCII `0` run starting at `index`, returning the
/// offset of the first byte that is not `0` (or the end of
/// the slice). A zero digit at every radix >= 2, so the run
/// never changes the value or the limit check; this is the
/// single owner of the skip for the general parser and the
/// BMP zero scan, which previously each open-coded an 8-byte
/// chunk loop plus a per-byte tail. A word XORed against
/// `00000000` is zero exactly for eight ASCII zeroes, and in
/// a non-zero word the first differing byte is
/// `trailing_zeros / 8` (the first byte is the least
/// significant in the little-endian load, and a differing
/// byte's set bits all lie inside its own byte), so a
/// partial chunk -- a short ASCII separator between BMP
/// zeroes, the end of a run -- resolves in one load instead
/// of up to seven per-byte steps. Four words stride a long
/// untrusted zero run 32 bytes per loop turn, each checked
/// before the next loads so a short run still costs one
/// load; the tail under 8 bytes keeps the per-byte loop.
/// Bytes past the run are only read inside the checked
/// length, and the returned offset is exactly where the
/// per-byte loop stopped, so no accepted spelling changes.
#[inline]
fn skip_ascii_zeroes(bytes: &[u8], mut index: usize) -> usize {
    const ZEROES: u64 = u64::from_le_bytes(*b"00000000");
    // The word at `index`, XORed with `00000000`. Callers of
    // the closure keep `index + 8` inside the slice, so the
    // conversion cannot fail.
    let differing = |index: usize| {
        u64::from_le_bytes(bytes[index..index + 8].try_into().unwrap()) ^ ZEROES
    };
    while index + 32 <= bytes.len() {
        let word = differing(index);
        if word != 0 {
            return index + (word.trailing_zeros() / 8) as usize;
        }
        let word = differing(index + 8);
        if word != 0 {
            return index + 8 + (word.trailing_zeros() / 8) as usize;
        }
        let word = differing(index + 16);
        if word != 0 {
            return index + 16 + (word.trailing_zeros() / 8) as usize;
        }
        let word = differing(index + 24);
        if word != 0 {
            return index + 24 + (word.trailing_zeros() / 8) as usize;
        }
        index += 32;
    }
    while index + 8 <= bytes.len() {
        let word = differing(index);
        if word != 0 {
            return index + (word.trailing_zeros() / 8) as usize;
        }
        index += 8;
    }
    while index < bytes.len() && bytes[index] == b'0' {
        index += 1;
    }
    index
}

/// The general digit run behind [`parse_java_magnitude`]'s fast
/// paths: spellings past their length bounds, or carrying a
/// non-ASCII byte that may be a BMP digit. Cold and never
/// inlined, so its zero-run machinery stays out of the fast
/// path's instruction footprint at every inlined call site; the
/// caller has already decided the radix is 2..=36 and the text
/// non-empty.
#[cold]
#[inline(never)]
fn parse_java_magnitude_general(text: &str, radix: u32, limit: u64) -> Option<u64> {
    debug_assert!((2..=36).contains(&radix) && !text.is_empty());
    let bytes = text.as_bytes();
    let mut value = 0u64;
    // ASCII fast path: command/selector/registry digits are ASCII
    // in the common case, and `ASCII_DIGIT` holds exactly
    // `Character.digit`'s ASCII ranges, so bytes need neither
    // UTF-8 decoding nor the digit table. A non-ASCII byte hands
    // one char (at a char boundary, after an ASCII prefix) to
    // `char_digit`, then the ASCII run resumes, so ASCII digits
    // after a BMP digit stay on the byte path instead of the
    // digit table.
    // Leading zeroes are the one unbounded run here: the value
    // stays 0, so the per-digit loop would match and `push_digit`
    // (multiply plus limit compare) once per zero in an
    // arbitrarily long untrusted token, where every other
    // overlong spelling exits on overflow or an invalid digit
    // within a few dozen digits. Java accepts any number of
    // leading zeroes, in any digit alphabet `Character.digit`
    // knows, so they cannot be capped. Skip each ASCII zero run
    // through `skip_ascii_zeroes` (a zero digit at any radix
    // >= 2, and it never changes the value or the limit
    // check) and each BMP zero without `push_digit`, looping
    // between them: one BMP
    // zero must not drop the ASCII run after it back to per-char
    // parsing, and a repeated BMP zero skips in 8-repeat chunks
    // of its UTF-8 sequence (below) instead of paying UTF-8
    // decode plus the digit-table search per zero -- an
    // untrusted token of fullwidth zeroes is otherwise the one
    // leading-zero spelling still parsed per char. The same
    // holds for a short cycle of zero alphabets (`０0０0...`,
    // `０٠...`): neither run above repeats, so without the
    // cycle skip below every zero in an arbitrarily long mixed
    // token still paid decode plus digit-table search.
    // `value == 0`
    // is exactly "no significant digit yet" (digits are
    // non-negative), and an all-zero spelling in any mix of
    // alphabets is the value 0. A zero cycle past 8 chars, or
    // zero alphabets in an irregular order, repeats no short
    // pattern for the skip below, so a long run of those still
    // paid UTF-8 decode plus the digit-table search per zero;
    // `scan_leading_zeroes` covers that remainder through a
    // small cache of already-validated zero byte sequences
    // (there are only 36 BMP zero alphabets, so a long run
    // must reuse them), while validation itself stays with
    // `char_digit`. The scan also crosses ASCII zero
    // separators between irregular BMP zeroes, which
    // otherwise kept every BMP zero in such a token on the
    // per-char path: the scan stopped at the separator, and
    // its entry gate required a BMP byte right after the
    // first skipped zero.
    let mut index = 0;
    // Byte offset before which a failed zero-cycle search (below)
    // is not retried, so a long non-repeating mixed zero run
    // pays that search at most once per 64 bytes instead of at
    // every BMP zero.
    let mut zero_cycle_retry_at = 0;
    // Validated BMP zero byte sequences for `scan_leading_zeroes`,
    // zeroed only when a long irregular zero run actually
    // reaches it, so the common ASCII parse never pays for it.
    let mut zero_cache: Option<[u32; 64]> = None;
    loop {
        if value == 0 {
            // Guarded on the byte itself, so a significant or
            // BMP char at the loop top costs no word load.
            if index < bytes.len() && bytes[index] == b'0' {
                index = skip_ascii_zeroes(bytes, index);
            }
            if index == bytes.len() {
                return Some(0);
            }
        }
        while index < bytes.len() && bytes[index] < 0x80 {
            // `ASCII_DIGIT` covers exactly the ASCII bytes
            // this loop admits; its `0xff` marker fails the
            // radix check below like an out-of-radix digit.
            let digit = u32::from(ASCII_DIGIT[bytes[index] as usize]);
            if digit >= radix {
                return None;
            }
            value = push_digit(value, digit, radix, limit)?;
            index += 1;
        }
        if index == bytes.len() {
            break;
        }
        let c = text[index..].chars().next()?;
        let digit = java_character::char_digit(c, radix)?;
        if value == 0 && digit == 0 {
            let (skipped, cycle_search_failed) = skip_repeated_zero(
                &text[index..],
                c.len_utf8(),
                index >= zero_cycle_retry_at,
            );
            if cycle_search_failed {
                zero_cycle_retry_at = index + 64;
            }
            index += skipped;
            // The repeat/cycle skip above covers periodic runs
            // at memcmp speed; what it leaves with a long
            // remainder is an irregular or long-cycle zero run
            // (or a significant/invalid char, which the scan
            // stops at for the loop to decide), so hand the
            // remainder to the cached scan instead of paying
            // decode plus digit-table search per zero. That
            // includes a remainder starting with ASCII zeroes:
            // irregular BMP zeroes separated by ASCII zeroes
            // otherwise never reach the scan, so every BMP zero
            // in the token still paid the per-char path. The
            // ASCII run is skipped here through the same
            // `skip_ascii_zeroes` the loop top uses, and the
            // scan is entered only if a BMP char follows it
            // with a long
            // remainder, so a plain long ASCII zero run after
            // one BMP zero neither zeroes the cache nor
            // rescans. Short remainders keep the plain per-char
            // path: the cache zeroing would not amortize there.
            if index < bytes.len() && bytes.len() - index > 64 {
                if bytes[index] == b'0' {
                    index = skip_ascii_zeroes(bytes, index);
                }
                if index < bytes.len()
                    && bytes[index] >= 0x80
                    && bytes.len() - index > 64
                {
                    index = scan_leading_zeroes(
                        text,
                        index,
                        radix,
                        zero_cache.get_or_insert([0; 64]),
                    );
                }
            }
        } else {
            value = push_digit(value, digit, radix, limit)?;
            index += c.len_utf8();
        }
        if index == bytes.len() {
            break;
        }
    }
    Some(value)
}

/// Bytes covered by repeats of the `zero_len`-byte UTF-8
/// sequence at the start of `text` -- a BMP zero digit, so 2 or
/// 3 bytes -- counting at least the first repeat, plus whether
/// a zero-cycle search was attempted and failed (the caller
/// backs the search off; see [`parse_java_magnitude`]). Eight
/// repeats compare as one slice (the BMP counterpart of the
/// ASCII zero chunk in [`parse_java_magnitude`]), then single
/// repeats finish the run; a partial match at the tail stops
/// the skip so the differing char is handled normally. A match
/// at a char boundary is exactly that zero char, so no accepted
/// spelling changes.
///
/// When at least 32 bytes remain and `search_cycle` allows
/// it, a short cycle of zero alphabets is also tried: a
/// pattern of 2..=8 zero chars (each validated a zero digit
/// here, so a significant digit is never swallowed) that
/// immediately repeats and skips past the single-alphabet run
/// is skipped in the same 8-repeat chunks. That covers the
/// mixed spellings the single-alphabet runs cannot -- `０0`
/// or `０٠` alternating, a few ASCII zeroes per BMP zero --
/// which otherwise stayed per-char for an arbitrarily long
/// token. The cycle search must run even when the first zero
/// repeats within the cycle (`００0`, `０００0`, ...): returning
/// on that short same-alphabet run alone left such a token
/// per-cycle, paying `char_digit` plus this call every few
/// zeroes, while a run already covering a full 8-repeat chunk
/// needs no search. A repeating pattern that does not skip
/// past that run (a divisor pattern inside the run, e.g. `００`
/// in `００００0...`) does not end the search either: a longer
/// pattern may still cover the separator, and its skip scan
/// above was bounded by the run it failed to beat. A cycle
/// past 8 zero chars, a shorter remainder, or a backed-off
/// search keeps the per-char path, so this only ever skips
/// byte-exact repeats of validated zero chars. The second
/// return value reports a search that found no cycle skipping
/// past the run, so the caller backs the search off.
fn skip_repeated_zero(text: &str, zero_len: usize, search_cycle: bool) -> (usize, bool) {
    debug_assert!((2..=3).contains(&zero_len));
    let bytes = text.as_bytes();
    let run = if bytes[zero_len..].starts_with(&bytes[..zero_len]) {
        skip_pattern_repeats(bytes, zero_len)
    } else {
        zero_len
    };
    if run >= zero_len * 8 || !search_cycle || bytes.len() < 32 {
        return (run, false);
    }
    let mut pattern_len = zero_len;
    for next in text[zero_len..].chars().take(7) {
        // Zero is a digit at every radix, so radix 2 decides
        // zero-ness exactly; a supplementary digit has no BMP
        // unit and is not a zero here, as in the caller.
        if next != '0' && java_character::char_digit(next, 2) != Some(0) {
            break;
        }
        pattern_len += next.len_utf8();
        if bytes[pattern_len..].starts_with(&bytes[..pattern_len]) {
            let skipped = skip_pattern_repeats(bytes, pattern_len);
            if skipped > run {
                return (skipped, false);
            }
        }
    }
    (run, true)
}

/// Bytes covered by repeats of the `pattern_len`-byte pattern
/// at the start of `bytes`, which the caller has validated as
/// zero chars and confirmed repeats at least once. The first
/// 8 repeats scan singly, and only a run that actually reaches
/// 8 repeats pays to build the 8-repeat chunk (up to 192 bytes
/// copied) that then compares as one slice: a short run -- a
/// doubled BMP zero before a significant digit, or a divisor
/// pattern inside the cycle search above, which can call this
/// once per candidate pattern -- previously built that chunk
/// to skip as little as two repeats. Single repeats finish
/// the run after the chunk scan, and a partial match at the
/// tail stops the skip so the differing char is handled
/// normally.
fn skip_pattern_repeats(bytes: &[u8], pattern_len: usize) -> usize {
    // At most 8 zero chars of at most 3 bytes each.
    debug_assert!((2..=24).contains(&pattern_len));
    let pattern = &bytes[..pattern_len];
    let mut index = 0;
    for _ in 0..8 {
        if !bytes[index..].starts_with(pattern) {
            return index;
        }
        index += pattern_len;
    }
    let mut chunk = [0u8; 192];
    let chunk_len = pattern_len * 8;
    for repeat in chunk[..chunk_len].chunks_mut(pattern_len) {
        repeat.copy_from_slice(pattern);
    }
    while bytes[index..].starts_with(&chunk[..chunk_len]) {
        index += chunk_len;
    }
    while bytes[index..].starts_with(pattern) {
        index += pattern_len;
    }
    index
}

/// Consume consecutive leading zero digits starting at
/// `index` (a char boundary, value still zero): BMP zero
/// digits and the ASCII zero runs separating them, returning
/// the offset of the first char that is neither -- a non-zero
/// ASCII char (the caller's accumulation path decides it), a
/// significant or invalid BMP char, a supplementary scalar
/// (no BMP unit, so never a zero here), or the end of the
/// text. ASCII runs skip through the same
/// `skip_ascii_zeroes` the caller uses, then BMP probing
/// resumes instead of returning to the per-char path at
/// every separator. Each BMP zero alphabet's
/// UTF-8 sequence (2 or 3 bytes, packed with its length into
/// one `u32` key) is validated once through `char_digit` --
/// the table's single owner, so no zero set is duplicated
/// here -- and then recognised by a hash probe instead of
/// UTF-8 decode plus the digit-table search per zero. Only 36
/// BMP alphabets have a zero digit, so the 64-slot cache
/// cannot fill with validated zeroes and a long irregular run
/// is almost all probes; the probe bound keeps even a
/// hypothetical fuller table correct (validate and consume
/// without inserting) rather than looping. A cache hit is
/// byte-exact for a previously validated zero char and an
/// ASCII `0` is a zero digit at every radix, so no accepted
/// spelling changes.
fn scan_leading_zeroes(text: &str, mut index: usize, radix: u32, cache: &mut [u32; 64]) -> usize {
    let bytes = text.as_bytes();
    while index < bytes.len() {
        let first = bytes[index];
        if first == b'0' {
            index = skip_ascii_zeroes(bytes, index);
            continue;
        }
        if first < 0x80 {
            break;
        }
        // `index` is a char boundary in valid UTF-8, so the
        // lead byte fixes the char length and the whole char
        // is present; a 4-byte lead is supplementary.
        let char_len = if first < 0xe0 {
            2
        } else if first < 0xf0 {
            3
        } else {
            break;
        };
        if index + char_len > bytes.len() {
            break;
        }
        let mut key = ((char_len as u32) << 24)
            | (u32::from(first) << 16)
            | (u32::from(bytes[index + 1]) << 8);
        if char_len == 3 {
            key |= u32::from(bytes[index + 2]);
        }
        let mut slot = (key.wrapping_mul(0x9e37_79b1) >> 26) as usize;
        let mut empty = None;
        let mut hit = false;
        for _ in 0..64 {
            let entry = cache[slot];
            if entry == key {
                hit = true;
                break;
            }
            if entry == 0 {
                empty = Some(slot);
                break;
            }
            slot = (slot + 1) & 63;
        }
        if !hit {
            let Some(c) = text[index..].chars().next() else {
                break;
            };
            if java_character::char_digit(c, radix) != Some(0) {
                break;
            }
            if let Some(slot) = empty {
                cache[slot] = key;
            }
        }
        index += char_len;
    }
    index
}

/// One accumulation step: `value * radix + digit`, or `None` past
/// `limit`. The caller keeps `value <= limit` (at most
/// `i64::MAX + 1`) and `digit < radix <= 36`, so below the
/// constant threshold `(u64::MAX - 35) / 36` the multiply-add
/// cannot overflow `u64` at any radix and the plain limit
/// comparison alone decides -- the per-digit path every
/// command/selector digit takes pays neither checked-overflow
/// branch, and still no per-parse `u64` division to split the
/// limit into quotient/remainder and no `i128` widening. Only
/// a magnitude already past that threshold (reachable solely
/// near the `i64` limit) takes the checked form, where a
/// multiply/add overflowing `u64` is certainly past the limit
/// and one that does not is decided by the same comparison.
fn push_digit(value: u64, digit: u32, radix: u32, limit: u64) -> Option<u64> {
    debug_assert!(radix <= 36 && digit < radix);
    if value <= (u64::MAX - 35) / 36 {
        let next = value * u64::from(radix) + u64::from(digit);
        (next <= limit).then_some(next)
    } else {
        value
            .checked_mul(u64::from(radix))?
            .checked_add(u64::from(digit))
            .filter(|&next| next <= limit)
    }
}

/// JDK 25 `UUID.fromString`: at most 36 UTF-16 units, exactly four
/// dashes (the JDK's dash5 check also rejects a fifth dash signing
/// the last group, e.g. `1-2-3-4--5`, rather than reading it as a
/// negative group), and each group read by
/// `Long.parseLong(group, 16)` then
/// masked to its field width (32/16/16/16/48 bits) before assembly.
/// An oversized group therefore loses its high bits instead of
/// overlapping the preceding field, but a group past `Long.MAX_VALUE`
/// is still rejected by `parseLong` before masking. `parseLong`
/// accepts a leading `+` and BMP hex digits (`Character.digit`), and
/// rejects `_` (underscores are Java source-literal syntax, not
/// string-parsing syntax) and empty groups; a fifth dash anywhere,
/// including a trailing one, is invalid. The canonical 36-byte
/// spelling takes the JDK's nibble fast path below; every other
/// spelling (short/oversized/`+`-signed/BMP-digit groups included)
/// falls through to the general group parser, so the fast path
/// changes no accepted spelling or value. Only the canonical
/// nibble scan is in this inlinable body; the general group
/// parser is cold, so a selector/SNBT call site inlines just
/// the spelling it almost always sees instead of the whole
/// split-and-mask machinery keeping this too large to inline.
#[inline]
pub fn parse_java_uuid(name: &str) -> Option<u128> {
    if let Some(uuid) = parse_canonical_java_uuid(name.as_bytes()) {
        return Some(uuid);
    }
    parse_java_uuid_general(name)
}

/// The general `UUID.fromString` group parser behind
/// [`parse_java_uuid`]'s canonical fast path: every
/// non-canonical spelling (short/oversized/`+`-signed/BMP-digit
/// groups, misplaced dashes, invalid digits). Cold and never
/// inlined, so it stays out of the canonical scan's instruction
/// footprint at every inlined call site.
#[cold]
#[inline(never)]
fn parse_java_uuid_general(name: &str) -> Option<u128> {
    // Bounded count: untrusted selector/SNBT text can be arbitrarily
    // long, and anything past the 36-unit cap is rejected without
    // scanning the rest (the JDK length check is O(1) on a String).
    // The byte length gates the count: a char is at most as many
    // UTF-16 units as UTF-8 bytes (1/1 ASCII, 1 per 2-3 BMP bytes,
    // 2 per 4 supplementary bytes), so a name of at most 36 bytes
    // -- the canonical selector/SNBT spelling -- is within the cap
    // without the encode scan, and only a longer byte string (BMP
    // digits included) needs its units counted.
    if name.len() > 36 && name.encode_utf16().take(37).count() > 36 {
        return None;
    }
    let mut parts = name.split('-');
    let mut values = [0u64; 5];
    for value in &mut values {
        // No group can contain '-': it is the delimiter, so
        // `parseLong(group, 16)` here is never negative.
        *value = u64::try_from(parse_java_long_radix(parts.next()?, 16)?).ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    let most = ((values[0] & 0xffff_ffff) << 32)
        | ((values[1] & 0xffff) << 16)
        | (values[2] & 0xffff);
    let least = ((values[3] & 0xffff) << 48) | (values[4] & 0xffff_ffff_ffff);
    Some((u128::from(most) << 64) | u128::from(least))
}

/// ASCII hex digit values for the canonical UUID fast path:
/// `0..=15` for `0-9`/`a-f`/`A-F`, `0xff` for every other byte.
/// One table load per digit replaces the three-range `match`
/// the compiler fully unrolled over all 32 digits (the
/// selector/SNBT spelling then carried that whole unrolled
/// match in its instruction stream), and the halves below
/// accumulate in `u64` instead of shifting a `u128` per
/// nibble. Validity needs no per-digit branch either: a valid
/// nibble is at most `0x0f` and the invalid marker `0xff` has
/// its high nibble set, so the OR of all 32 nibbles exceeds
/// 15 exactly when some byte was not a hex digit, and one
/// check after both halves decides the spelling. The accepted
/// spelling is unchanged: a byte is a canonical hex digit
/// here exactly when the old match took it, which the
/// exhaustive ASCII test below pins position by position.
const HEX_NIBBLE: [u8; 256] = {
    let mut table = [0xffu8; 256];
    let mut digit = 0u8;
    while digit < 10 {
        table[(b'0' + digit) as usize] = digit;
        digit += 1;
    }
    let mut digit = 0u8;
    while digit < 6 {
        table[(b'a' + digit) as usize] = digit + 10;
        table[(b'A' + digit) as usize] = digit + 10;
        digit += 1;
    }
    table
};

/// The JDK `UUID.fromString` canonical fast path: exactly 36
/// bytes, dashes at 8/13/18/23, and 32 ASCII hex digits, read as
/// nibbles in one pass. Selector/SNBT UUIDs arrive in this
/// spelling, so they skip the general path's split plus five
/// `parseLong` runs (sign handling, limit division, and masking
/// per group). Anything else returns `None` here and is decided
/// by the general parser above -- including a canonical-length
/// spelling whose `+`-signed or BMP-digit group the JDK's
/// `parseLong` fallback accepts, and one whose invalid hex digit
/// it rejects. The first three groups are exactly the most
/// significant 16 nibbles and the last two the least. Each
/// group accumulates on its own shift chain (the 12-digit
/// last group as two 6-digit halves), so no digit waits on a
/// 16-deep chain through its whole half -- the longest chain
/// is the first group's 8 -- and the halves are combined
/// from the group values once validity is decided. An
/// invalid byte no longer exits at its position: its `0xff`
/// marker rides through its group's shift accumulation (at
/// most 8 marker bytes, so nothing overflows) and sets the
/// high nibble of the OR accumulator, which the single check
/// at the end rejects into the general parser; combining
/// only after that check keeps a marker-filled group from
/// overflowing its field shift. That scan is bounded by
/// the 36-byte spelling, and the common valid selector/SNBT
/// spelling pays no branch per digit.
#[inline]
fn parse_canonical_java_uuid(bytes: &[u8]) -> Option<u128> {
    if bytes.len() != 36
        || bytes[8] != b'-'
        || bytes[13] != b'-'
        || bytes[18] != b'-'
        || bytes[23] != b'-'
    {
        return None;
    }
    let mut nibbles_or = 0u8;
    let mut group = |start: usize, end: usize| {
        let mut value = 0u64;
        for &byte in &bytes[start..end] {
            let nibble = HEX_NIBBLE[byte as usize];
            nibbles_or |= nibble;
            value = (value << 4) | u64::from(nibble);
        }
        value
    };
    let first = group(0, 8);
    let second = group(9, 13);
    let third = group(14, 18);
    let fourth = group(19, 23);
    let fifth_high = group(24, 30);
    let fifth_low = group(30, 36);
    if nibbles_or > 15 {
        return None;
    }
    let most = (first << 32) | (second << 16) | third;
    let least = (fourth << 48) | (fifth_high << 24) | fifth_low;
    Some((u128::from(most) << 64) | u128::from(least))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_integer_and_long_boundaries_follow_java() {
        for (text, expected) in [
            ("2147483647", Some(i32::MAX)),
            ("-2147483648", Some(i32::MIN)),
            ("2147483648", None),
            ("-2147483649", None),
            ("+\u{0661}\u{ff12}", Some(12)),
        ] {
            assert_eq!(parse_java_integer(text), expected, "{text}");
        }
        for (text, expected) in [
            ("9223372036854775807", Some(i64::MAX)),
            ("-9223372036854775808", Some(i64::MIN)),
            ("9223372036854775808", None),
            ("-9223372036854775809", None),
            ("+\u{0661}\u{ff12}", Some(12)),
        ] {
            assert_eq!(parse_java_long(text), expected, "{text}");
        }
        for text in [
            "",
            "+",
            "-",
            " 12",
            "12 ",
            "1_2",
            "\u{b2}",
            "\u{2460}",
            "\u{1d7cf}",
            "\u{2212}1",
            "+-1",
            "-+1",
            "++1",
            "--1",
        ] {
            assert_eq!(parse_java_integer(text), None, "{text}");
            assert_eq!(parse_java_long(text), None, "{text}");
        }
        assert_eq!(parse_java_integer("-0"), Some(0));
        assert_eq!(parse_java_long("+0"), Some(0));
        // BMP digits carry the same range checks as ASCII: the
        // fullwidth spelling of each bound is accepted, one past
        // it is not (the deleted ASCII duplicates rejected both).
        assert_eq!(
            parse_java_integer("\u{ff12}\u{ff11}\u{ff14}\u{ff17}\u{ff14}\u{ff18}\u{ff13}\u{ff16}\u{ff14}\u{ff17}"),
            Some(i32::MAX)
        );
        assert_eq!(
            parse_java_integer("\u{ff12}\u{ff11}\u{ff14}\u{ff17}\u{ff14}\u{ff18}\u{ff13}\u{ff16}\u{ff14}\u{ff18}"),
            None
        );
        assert_eq!(
            parse_java_long("-\u{ff19}\u{ff12}\u{ff12}\u{ff13}\u{ff13}\u{ff17}\u{ff12}\u{ff10}\u{ff13}\u{ff16}\u{ff18}\u{ff15}\u{ff14}\u{ff17}\u{ff17}\u{ff15}\u{ff18}\u{ff10}\u{ff18}"),
            Some(i64::MIN)
        );
        assert_eq!(
            parse_java_long("-\u{ff19}\u{ff12}\u{ff12}\u{ff13}\u{ff13}\u{ff17}\u{ff12}\u{ff10}\u{ff13}\u{ff16}\u{ff18}\u{ff15}\u{ff14}\u{ff17}\u{ff17}\u{ff15}\u{ff18}\u{ff10}\u{ff19}"),
            None
        );
        // Leading zeroes do not widen the range.
        assert_eq!(parse_java_integer("0002147483648"), None);
        assert_eq!(parse_java_long("0002147483648"), Some(2_147_483_648));
        let zeroes = format!("{}12", "0".repeat(100));
        assert_eq!(parse_java_integer(&zeroes), Some(12));
        assert_eq!(parse_java_long(&zeroes), Some(12));
        assert_eq!(parse_java_long(&"9".repeat(100)), None);
    }

    #[test]
    fn radix_parsing_follows_java_parse_int_and_parse_long() {
        // Hex color shape: sign and leading zeroes accepted, the
        // signed 32-bit range is the only magnitude limit.
        assert_eq!(parse_java_integer_radix("ffffff", 16), Some(0xff_ffff));
        assert_eq!(parse_java_integer_radix("+0000ff", 16), Some(0xff));
        assert_eq!(parse_java_integer_radix("-1", 16), Some(-1));
        assert_eq!(parse_java_integer_radix("7fffffff", 16), Some(i32::MAX));
        assert_eq!(parse_java_integer_radix("-80000000", 16), Some(i32::MIN));
        assert_eq!(parse_java_integer_radix("80000000", 16), None);
        assert_eq!(parse_java_integer_radix("-80000001", 16), None);
        // BMP hex digits count, as `Character.digit` sees them;
        // the ASCII duplicates this replaces rejected them.
        assert_eq!(parse_java_integer_radix("\u{ff46}\u{ff46}", 16), Some(0xff));
        assert_eq!(parse_java_long_radix("7fffffffffffffff", 16), Some(i64::MAX));
        assert_eq!(parse_java_long_radix("8000000000000000", 16), None);
        assert_eq!(parse_java_long_radix("-8000000000000000", 16), Some(i64::MIN));
        // Other radices and digit alphabets.
        assert_eq!(parse_java_integer_radix("1010", 2), Some(10));
        assert_eq!(parse_java_long_radix("-z", 36), Some(-35));
        // Fullwidth letters are radix digits too (`Character.digit`
        // covers U+FF21..=U+FF3A / U+FF41..=U+FF5A), bounded by radix.
        assert_eq!(parse_java_integer_radix("\u{ff5a}", 36), Some(35));
        assert_eq!(parse_java_integer_radix("\u{ff5a}", 35), None);
        assert_eq!(parse_java_integer_radix("z", 36), Some(35));
        assert_eq!(parse_java_integer_radix("10", 36), Some(36));
        assert_eq!(parse_java_integer_radix("2", 2), None);
        assert_eq!(parse_java_integer_radix("g", 16), None);
        // Radix outside 2..=36 is a NumberFormatException in the JDK.
        for radix in [0, 1, 37, u32::MAX] {
            assert_eq!(parse_java_integer_radix("10", radix), None);
            assert_eq!(parse_java_long_radix("10", radix), None);
        }
        for text in ["", "+", "-", " 1", "1 ", "1_0", "++1", "--1"] {
            assert_eq!(parse_java_integer_radix(text, 16), None, "{text}");
        }
        // Leading zeroes do not widen the range at any radix.
        assert_eq!(
            parse_java_integer_radix(&format!("{}7fffffff", "0".repeat(50)), 16),
            Some(i32::MAX)
        );
        // A sign does not widen the range through zero padding either.
        assert_eq!(
            parse_java_integer_radix(&format!("-{}80000000", "0".repeat(50)), 16),
            Some(i32::MIN)
        );
        assert_eq!(
            parse_java_integer_radix(&format!("-{}80000001", "0".repeat(50)), 16),
            None
        );
        assert_eq!(
            parse_java_long_radix(&format!("+{}7fffffffffffffff", "0".repeat(50)), 16),
            Some(i64::MAX)
        );
    }

    #[test]
    fn unsigned_integer_radix_follows_java_parse_unsigned_int() {
        // The unsigned range is the limit: ARGB spellings past
        // `i32::MAX` parse, one past `u32::MAX` does not.
        assert_eq!(
            parse_java_unsigned_integer_radix("ffffffff", 16),
            Some(u32::MAX)
        );
        assert_eq!(parse_java_unsigned_integer_radix("100000000", 16), None);
        assert_eq!(
            parse_java_unsigned_integer_radix("4294967295", 10),
            Some(u32::MAX)
        );
        assert_eq!(parse_java_unsigned_integer_radix("4294967296", 10), None);
        // A leading `+` is accepted and does not widen the range;
        // a `-` never is, not even `-0` (the signed parser's
        // negative-zero is not an unsigned spelling).
        assert_eq!(parse_java_unsigned_integer_radix("+ff", 16), Some(0xff));
        assert_eq!(parse_java_unsigned_integer_radix("+0", 16), Some(0));
        assert_eq!(parse_java_unsigned_integer_radix("z", 36), Some(35));
        assert_eq!(
            parse_java_unsigned_integer_radix("+ffffffff", 16),
            Some(u32::MAX)
        );
        for text in ["-1", "-0", "", "+", "++1", "+-1", "-+1", " 1", "1 ", "1_0"] {
            assert_eq!(parse_java_unsigned_integer_radix(text, 16), None, "{text}");
        }
        // BMP digits count, as `Character.digit` sees them: the
        // fullwidth hex spelling `ExtraCodecs.hexColor` accepts
        // through this parser (its deleted ASCII duplicate did not).
        assert_eq!(
            parse_java_unsigned_integer_radix("\u{ff43}\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}", 16),
            Some(0xcfff_ffff)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{}ffffffff", "0".repeat(50)), 16),
            Some(u32::MAX)
        );
        for radix in [0, 1, 37, u32::MAX] {
            assert_eq!(parse_java_unsigned_integer_radix("10", radix), None);
        }
        // Quotient/remainder boundary at radix 2: 32 ones reach
        // `u32::MAX` exactly, a 33rd digit of either value passes it.
        assert_eq!(
            parse_java_unsigned_integer_radix(&"1".repeat(32), 2),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{}0", "1".repeat(32)), 2),
            None
        );
    }

    #[test]
    fn uuid_groups_mask_like_jdk25_from_string() {
        // Canonical form is unchanged.
        assert_eq!(
            parse_java_uuid("123e4567-e89b-12d3-a456-426614174000"),
            Some(0x123e_4567_e89b_12d3_a456_4266_1417_4000)
        );
        assert_eq!(
            parse_java_uuid("123E4567-E89B-12D3-A456-426614174000"),
            Some(0x123e_4567_e89b_12d3_a456_4266_1417_4000)
        );
        // Oversized groups are masked to their field width
        // (32/16/16/16/48); high bits never overlap a neighbour.
        for text in [
            "100000000-0-0-0-0",
            "0-10000-0-0-0",
            "0-0-10000-0-0",
            "0-10000-10000-0-0",
            "0-0-0-10000-0",
            "0-0-0-0-1000000000000",
        ] {
            assert_eq!(parse_java_uuid(text), Some(0), "{text}");
        }
        assert_eq!(
            parse_java_uuid("1ffffffff-1-1-1-1"),
            Some(0xffff_ffff_0001_0001_0001_0000_0000_0001)
        );
        assert_eq!(
            parse_java_uuid("7fffffffffffffff-0-0-0-0"),
            Some(0xffff_ffff_0000_0000_0000_0000_0000_0000)
        );
        // Masking happens after `Long.parseLong`, so a group past
        // `Long.MAX_VALUE` is rejected even if its low bits would fit.
        assert_eq!(parse_java_uuid("8000000000000000-0-0-0-0"), None);
        // Exactly four dashes: a fifth, trailing included, is
        // invalid -- including one signing the last group
        // (`1-2-3-4--5`), which the JDK dash5 check rejects
        // instead of masking a negative group.
        let short = Some(0x0000_0001_0002_0003_0004_0000_0000_0005);
        assert_eq!(parse_java_uuid("1-2-3-4-5"), short);
        for text in [
            "",
            "----",
            "1-2-3-4-",
            "1-2-3-4-5-",
            "1-2-3-4-5--",
            "1-2-3-4-5-6",
            "1-2-3-4--5",
            "1-2-3-4--0",
            "-1-2-3-4-5",
            "1-2-3-4-5-+",
        ] {
            assert_eq!(parse_java_uuid(text), None, "{text}");
        }
        // `Long.parseLong(group, 16)` accepts a leading `+` and BMP
        // hex digits (`Character.digit`).
        assert_eq!(parse_java_uuid("+1-+2-+3-+4-+5"), short);
        // The leading `+` does not widen a group: masking still
        // applies after `parseLong`, so a plus-signed oversized
        // group loses its high bits like an unsigned one.
        assert_eq!(parse_java_uuid("+100000000-+10000-0-0-0"), Some(0));
        assert_eq!(
            parse_java_uuid("+1ffffffff-1-1-1-1"),
            Some(0xffff_ffff_0001_0001_0001_0000_0000_0001)
        );
        assert_eq!(
            parse_java_uuid("\u{ff41}-0-0-0-0"),
            Some(0x0000_000a_0000_0000_0000_0000_0000_0000)
        );
        for text in ["++1-1-1-1-1", "+-1-1-1-1", "+-0-0-0-0"] {
            assert_eq!(parse_java_uuid(text), None, "{text}");
        }
        // `_` is source-literal syntax only; string parsing rejects it
        // in every position.
        for text in [
            "1_2-0-0-0-1_0",
            "1__2-0-0-0-1__0",
            "_12-0-0-0-0",
            "12_-0-0-0-0",
            "0-0-0-0-_",
            "0-0-0-0-1_",
        ] {
            assert_eq!(parse_java_uuid(text), None, "{text}");
        }
        // The 36-UTF-16-unit cap applies before parsing: a 37-unit
        // all-zero spelling is rejected even though every group fits.
        assert_eq!(
            parse_java_uuid("00000000-0000-0000-0000-000000000000"),
            Some(0)
        );
        assert_eq!(
            parse_java_uuid("000000000-0000-0000-0000-000000000000"),
            None
        );
        // Far past the cap (bounded count, no full scan needed).
        assert_eq!(parse_java_uuid(&"0".repeat(10_000)), None);
        // The cap is UTF-16 units, not bytes: a canonical-length
        // spelling whose first group is fullwidth digits is 52
        // bytes but 36 units, so it parses (the byte-length gate
        // on the count must not reject it), while one more unit
        // of fullwidth digit is past the cap however few bytes
        // the ASCII spelling of the same length would take.
        assert_eq!(
            parse_java_uuid("\u{ff11}\u{ff12}\u{ff13}\u{ff14}\u{ff15}\u{ff16}\u{ff17}\u{ff18}-1234-1234-1234-123456789012"),
            Some(0x1234_5678_1234_1234_1234_1234_5678_9012)
        );
        assert_eq!(
            parse_java_uuid("\u{ff11}12345678-1234-1234-1234-123456789012"),
            None
        );
        // Supplementary digits have no single UTF-16 unit for
        // `Character.digit(char, 16)`, so they are rejected.
        assert_eq!(parse_java_uuid("\u{1d7cf}-0-0-0-0"), None);
        // Same inside the cap in a later group (two UTF-16 units,
        // still no single-unit digit for `Character.digit(char, 16)`).
        assert_eq!(parse_java_uuid("0-0-0-0-\u{1d7cf}"), None);
    }

    #[test]
    fn canonical_uuid_fast_path_agrees_with_general_group_parser() {
        // The 36-byte canonical spelling is read as nibbles; the
        // extremes and mixed case pin the digit order end to end.
        assert_eq!(
            parse_java_uuid("ffffffff-ffff-ffff-ffff-ffffffffffff"),
            Some(u128::MAX)
        );
        assert_eq!(
            parse_java_uuid("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"),
            Some(u128::MAX)
        );
        assert_eq!(
            parse_java_uuid("00000000-0000-0000-0000-000000000001"),
            Some(1)
        );
        assert_eq!(
            parse_java_uuid("123e4567-E89B-12d3-A456-426614174000"),
            Some(0x123e_4567_e89b_12d3_a456_4266_1417_4000)
        );
        // Each group accumulates on its own chain and is
        // shifted into place only after the validity check,
        // so a saturated group must land exactly in its field
        // (including both 6-digit halves of the last group)
        // and a marker-filled group must reject, not overflow
        // its field shift.
        for (text, expected) in [
            (
                "ffffffff-0000-0000-0000-000000000000",
                0xffff_ffff_0000_0000_0000_0000_0000_0000,
            ),
            (
                "00000000-ffff-0000-0000-000000000000",
                0x0000_0000_ffff_0000_0000_0000_0000_0000,
            ),
            (
                "00000000-0000-ffff-0000-000000000000",
                0x0000_0000_0000_ffff_0000_0000_0000_0000,
            ),
            (
                "00000000-0000-0000-ffff-000000000000",
                0x0000_0000_0000_0000_ffff_0000_0000_0000,
            ),
            (
                "00000000-0000-0000-0000-ffffff000000",
                0x0000_0000_0000_0000_0000_ffff_ff00_0000,
            ),
            (
                "00000000-0000-0000-0000-000000ffffff",
                0x0000_0000_0000_0000_0000_0000_00ff_ffff,
            ),
        ] {
            assert_eq!(parse_java_uuid(text), Some(expected), "{text}");
        }
        for text in [
            "gggggggg-0000-0000-0000-000000000000",
            "00000000-gggg-0000-0000-000000000000",
            "00000000-0000-gggg-0000-000000000000",
            "00000000-0000-0000-gggg-000000000000",
            "00000000-0000-0000-0000-gggggg000000",
            "00000000-0000-0000-0000-000000gggggg",
        ] {
            assert_eq!(parse_java_uuid(text), None, "{text}");
        }
        // Canonical length but not canonical spelling: the fast
        // path must fall through, not decide. A `+`-signed group
        // is still the JDK `parseLong` value (here replacing the
        // leading digit, so the group is one digit shorter), an
        // invalid hex digit is still rejected, and a misplaced
        // dash still reaches the masking group parser.
        assert_eq!(
            parse_java_uuid("+23e4567-e89b-12d3-a456-426614174000"),
            Some(0x023e_4567_e89b_12d3_a456_4266_1417_4000)
        );
        assert_eq!(
            parse_java_uuid("123e4567-+89b-12d3-a456-426614174000"),
            Some(0x123e_4567_089b_12d3_a456_4266_1417_4000)
        );
        assert_eq!(
            parse_java_uuid("123e4567-e89b-12d3-a456-42661417400g"),
            None
        );
        assert_eq!(
            parse_java_uuid("100000000-0000-0000-0000-00000000000"),
            Some(0)
        );
        // The nibble table accepts exactly the ASCII hex digits:
        // every ASCII byte in the first position of the most
        // half and in the last position of the least half parses
        // to its digit value there, or rejects (through the
        // general parser, whose `parseLong` agrees on ASCII).
        for byte in 0u8..0x80 {
            let c = char::from(byte);
            let digit = c.to_digit(16).map(u128::from);
            let most = format!("{c}0000000-0000-0000-0000-000000000000");
            // Position 0 starts a group, so a `+` there is the
            // one non-hex byte the general parser still accepts
            // (the `parseLong` sign), reading the group as 0.
            let expected_most = if byte == b'+' {
                Some(0)
            } else {
                digit.map(|digit| digit << 124)
            };
            assert_eq!(parse_java_uuid(&most), expected_most, "most {byte:#04x}");
            let least = format!("00000000-0000-0000-0000-00000000000{c}");
            assert_eq!(parse_java_uuid(&least), digit, "least {byte:#04x}");
        }
    }

    #[test]
    fn canonical_uuid_invalid_digit_at_any_position_rejects() {
        // Validity is the OR of all 32 nibbles (valid at most
        // `0x0f`, invalid marker `0xff`), checked once after
        // both halves instead of branching per digit. An
        // invalid byte must therefore reject from every digit
        // position in either half -- including the bytes just
        // outside each hex range (`/`/`:` around the digits,
        // `` ` ``/`g` around the lowercase letters, `G` past
        // the uppercase ones) -- while a valid `f`/`F` at the
        // same position still lands in exactly its nibble.
        // The rejected spellings fall through to the general
        // parser, whose `parseLong` agrees on ASCII.
        let base = *b"00000000-0000-0000-0000-000000000000";
        let mut digit_index = 0u32;
        for position in 0..36 {
            if base[position] == b'-' {
                continue;
            }
            for invalid in [b'/', b':', b'`', b'g', b'G'] {
                let mut spelling = base;
                spelling[position] = invalid;
                let spelling = String::from_utf8(spelling.to_vec()).unwrap();
                assert_eq!(parse_java_uuid(&spelling), None, "{spelling}");
            }
            for valid in [b'f', b'F'] {
                let mut spelling = base;
                spelling[position] = valid;
                let spelling = String::from_utf8(spelling.to_vec()).unwrap();
                assert_eq!(
                    parse_java_uuid(&spelling),
                    Some(0xfu128 << ((31 - digit_index) * 4)),
                    "{spelling}"
                );
            }
            digit_index += 1;
        }
        assert_eq!(digit_index, 32);
        // Several invalid bytes at once (both halves) reject
        // the same way, and a `+` still reaches the general
        // parser: accepted signing a group, rejected inside one.
        assert_eq!(
            parse_java_uuid("gggggggg-gggg-gggg-gggg-gggggggggggg"),
            None
        );
        assert_eq!(
            parse_java_uuid("123e4567-e89b-12d3-a456-42661417400+"),
            None
        );
        assert_eq!(
            parse_java_uuid("+0000000-+000-+000-+000-+00000000000"),
            Some(0)
        );
    }

    #[test]
    fn ascii_fast_path_and_bmp_fallback_agree_at_the_limits() {
        // Radix-36 spellings of each bound and one past it: the
        // pre-multiply limit check must accept the bound itself
        // and reject the next digit value, on both signs.
        assert_eq!(parse_java_integer_radix("zik0zj", 36), Some(i32::MAX));
        assert_eq!(parse_java_integer_radix("zik0zk", 36), None);
        assert_eq!(parse_java_integer_radix("-zik0zk", 36), Some(i32::MIN));
        assert_eq!(parse_java_integer_radix("-zik0zl", 36), None);
        assert_eq!(
            parse_java_long_radix("1y2p0ij32e8e7", 36),
            Some(i64::MAX)
        );
        assert_eq!(parse_java_long_radix("1y2p0ij32e8e8", 36), None);
        assert_eq!(
            parse_java_long_radix("-1y2p0ij32e8e8", 36),
            Some(i64::MIN)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix("1z141z3", 36),
            Some(u32::MAX)
        );
        assert_eq!(parse_java_unsigned_integer_radix("1z141z4", 36), None);
        // ASCII letter digits are bounded by the radix on the fast
        // path exactly as `Character.digit` bounds them.
        assert_eq!(parse_java_integer_radix("12A", 16), Some(0x12a));
        assert_eq!(parse_java_integer_radix("12a", 10), None);
        assert_eq!(parse_java_integer_radix("12g", 16), None);
        // A BMP digit after an ASCII prefix continues the same
        // accumulation (and the same limit), and ASCII digits
        // after a BMP digit still parse through the fallback.
        assert_eq!(parse_java_integer("214748364\u{ff17}"), Some(i32::MAX));
        assert_eq!(parse_java_integer("214748364\u{ff18}"), None);
        assert_eq!(parse_java_integer("\u{ff11}2"), Some(12));
        assert_eq!(parse_java_integer("9999999999\u{ff11}"), None);
    }

    #[test]
    fn decimal_fast_path_agrees_at_its_length_and_limit_edges() {
        // At most 19 decimal digits accumulate exactly in a
        // `u64` with the limit compared once, so the 19-digit
        // `i64` bounds and one past them decide the same as the
        // general loop, on both signs and for the unsigned and
        // `i32` limits sharing the magnitude parser.
        assert_eq!(parse_java_long("9223372036854775807"), Some(i64::MAX));
        assert_eq!(parse_java_long("9223372036854775808"), None);
        assert_eq!(parse_java_long("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_java_long("-9223372036854775809"), None);
        assert_eq!(
            parse_java_long("1000000000000000000"),
            Some(1_000_000_000_000_000_000)
        );
        assert_eq!(parse_java_integer("9999999999999999999"), None);
        assert_eq!(
            parse_java_unsigned_integer_radix("4294967295", 10),
            Some(u32::MAX)
        );
        assert_eq!(parse_java_unsigned_integer_radix("4294967296", 10), None);
        // Leading zeroes inside the 19-byte bound stay on the
        // fast path; one more byte hands the same value to the
        // general loop's zero skipping.
        assert_eq!(
            parse_java_integer(&format!("{}123", "0".repeat(16))),
            Some(123)
        );
        assert_eq!(
            parse_java_integer(&format!("{}123", "0".repeat(17))),
            Some(123)
        );
        // An ASCII non-digit inside the bound is rejected here,
        // including a second sign, while a BMP digit byte falls
        // through to the general loop and still parses (and a
        // BMP non-digit still rejects there).
        assert_eq!(parse_java_long("123456789012345678a"), None);
        assert_eq!(parse_java_integer("1+2"), None);
        assert_eq!(parse_java_integer("1-2"), None);
        assert_eq!(parse_java_integer("12\u{ff13}"), Some(123));
        assert_eq!(
            parse_java_long("9999999999999999\u{ff19}"),
            Some(99_999_999_999_999_999)
        );
        assert_eq!(parse_java_integer("\u{ff21}2"), None);
        // Past 8 digits the magnitude accumulates as a high
        // part plus an exact 8-digit low part; the split
        // boundary (8/9 digits), zeroes straddling it, and the
        // 19-digit all-nines magnitude past every limit must
        // combine to the same value the single chain produced.
        assert_eq!(parse_java_long("12345678"), Some(12_345_678));
        assert_eq!(parse_java_long("123456789"), Some(123_456_789));
        assert_eq!(parse_java_long("100000001"), Some(100_000_001));
        assert_eq!(
            parse_java_long("9999999999999999"),
            Some(9_999_999_999_999_999)
        );
        assert_eq!(parse_java_long("9999999999999999999"), None);
        assert_eq!(
            parse_java_long("1000000000000000001"),
            Some(1_000_000_000_000_000_001)
        );
        // An ASCII non-digit rejects in either part, and a BMP
        // digit in either part still falls through to the
        // general parser and parses.
        assert_eq!(parse_java_long("12345678a12345678"), None);
        assert_eq!(parse_java_long("123456789a1234567"), None);
        assert_eq!(parse_java_long("1\u{ff12}3456789"), Some(123_456_789));
        assert_eq!(parse_java_long("12345678\u{ff19}"), Some(123_456_789));
        // Other radices never take the decimal path.
        assert_eq!(parse_java_integer_radix("19", 16), Some(0x19));
    }

    #[test]
    fn decimal_word_chunks_agree_at_every_byte_position() {
        // An 8-digit chunk (the low part, and the high part's
        // first eight digits at 16+ digits) folds as one word;
        // a chunk the word test cannot accept is rescanned
        // scalarly, so an invalid byte at any position of
        // either chunk still rejects, a BMP digit at any
        // position still falls through to the general parser
        // and parses, and the exact chunk values land in
        // place. `/:` is the borrow pair: `/` borrows from
        // the next byte's subtraction, which must not let the
        // `:` behind it pass as the digit 9.
        assert_eq!(parse_java_long("12345678"), Some(12_345_678));
        assert_eq!(parse_java_long("99999999"), Some(99_999_999));
        assert_eq!(parse_java_long("00000001"), Some(1));
        assert_eq!(
            parse_java_long("1234567812345678"),
            Some(1_234_567_812_345_678)
        );
        assert_eq!(parse_java_long("0000000100000000"), Some(100_000_000));
        for text in ["/:345678", "12345678901/:345678", "/:34567812345678"] {
            assert_eq!(parse_java_long(text), None, "{text}");
        }
        for position in 0..8 {
            let place = 10i64.pow(7 - position as u32);
            for invalid in ['/', ':', 'x', '+', '-'] {
                let mut chunk: Vec<char> = "12345678".chars().collect();
                chunk[position] = invalid;
                let chunk: String = chunk.into_iter().collect();
                // A sign at position 0 is the spelling's sign,
                // not a digit-position byte; everywhere else
                // each of these bytes rejects.
                let signed = match (position, invalid) {
                    (0, '+') => Some(2_345_678),
                    (0, '-') => Some(-2_345_678),
                    _ => None,
                };
                assert_eq!(parse_java_long(&chunk), signed, "{chunk}");
                // The same byte in the low chunk of a 19-digit
                // spelling (never a sign position) and the high
                // chunk of a 16-digit one.
                assert_eq!(
                    parse_java_long(&format!("12345678901{chunk}")),
                    None,
                    "{chunk}"
                );
                assert_eq!(
                    parse_java_long(&format!("{chunk}12345678")),
                    match (position, invalid) {
                        (0, '+') => Some(234_567_812_345_678),
                        (0, '-') => Some(-234_567_812_345_678),
                        _ => None,
                    },
                    "{chunk}"
                );
            }
            // A BMP digit in either chunk parses through the
            // general parser at exactly its place value.
            let bmp_chunk = format!(
                "{}\u{ff11}{}",
                "0".repeat(position),
                "0".repeat(7 - position)
            );
            assert_eq!(parse_java_long(&bmp_chunk), Some(place), "{position}");
            assert_eq!(
                parse_java_long(&format!("10000000000{bmp_chunk}")),
                Some(1_000_000_000_000_000_000 + place),
                "{position}"
            );
            assert_eq!(
                parse_java_long(&format!("{bmp_chunk}00000000")),
                Some(place * 100_000_000),
                "{position}"
            );
        }
    }

    #[test]
    fn small_radix_fast_path_agrees_at_its_length_and_limit_edges() {
        // At most 12 digits fit a `u64` at every radix and at
        // most 16 at radix <= 16, so those spellings accumulate
        // exactly with the limit compared once; the bound and
        // one past it must decide the same as the general loop,
        // including where the accumulated value itself passes
        // every signed/unsigned limit.
        assert_eq!(
            parse_java_long_radix("zzzzzzzzzzzz", 36),
            Some(4_738_381_338_321_616_895)
        );
        assert_eq!(parse_java_integer_radix("zzzzzzzzzzzz", 36), None);
        assert_eq!(
            parse_java_unsigned_integer_radix("zzzzzzzzzzzz", 36),
            None
        );
        // One digit past the 12-digit bound is the general
        // loop again, with the same outcome either way.
        assert_eq!(parse_java_long_radix("zzzzzzzzzzzzz", 36), None);
        assert_eq!(
            parse_java_long_radix("1000000000000", 17),
            Some(582_622_237_229_761)
        );
        // The 16-digit hex edge: `i64::MAX`, its magnitude
        // twin on the negative side, and the all-ones value
        // that fills `u64` exactly and passes every limit.
        assert_eq!(
            parse_java_long_radix("7fffffffffffffff", 16),
            Some(i64::MAX)
        );
        assert_eq!(
            parse_java_long_radix("-8000000000000000", 16),
            Some(i64::MIN)
        );
        assert_eq!(parse_java_long_radix("ffffffffffffffff", 16), None);
        assert_eq!(
            parse_java_unsigned_integer_radix("ffffffffffffffff", 16),
            None
        );
        assert_eq!(
            parse_java_unsigned_integer_radix("00000000ffffffff", 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix("0000000100000000", 16),
            None
        );
        // A 17th byte (leading zero) hands the same value to
        // the general loop's zero skipping.
        assert_eq!(
            parse_java_long_radix("07fffffffffffffff", 16),
            Some(i64::MAX)
        );
        // Past the cheap 12/16-digit bounds the exact
        // per-radix `u64` bound still accumulates plainly:
        // 17 binary digits, the 32-digit binary `u32::MAX`,
        // the 63-digit binary `i64::MAX` (64 ones fill a
        // `u64` exactly and pass every limit), 21 octal
        // digits, and 15 digits at radix 17 all decide here
        // with the limit compared once, on both signs. One
        // digit past the exact bound is the general loop
        // again, with the same outcome either way, and an
        // invalid digit at the end of an extended spelling
        // still rejects here.
        assert_eq!(
            parse_java_integer_radix("1111111111111111", 2),
            Some(65_535)
        );
        assert_eq!(
            parse_java_integer_radix("11111111111111111", 2),
            Some(131_071)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&"1".repeat(32), 2),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_long_radix(&"1".repeat(63), 2),
            Some(i64::MAX)
        );
        assert_eq!(parse_java_long_radix(&"1".repeat(64), 2), None);
        assert_eq!(
            parse_java_long_radix(&format!("-1{}", "0".repeat(63)), 2),
            Some(i64::MIN)
        );
        assert_eq!(parse_java_long_radix(&"1".repeat(65), 2), None);
        assert_eq!(
            parse_java_long_radix(&format!("{}1", "0".repeat(64)), 2),
            Some(1)
        );
        assert_eq!(
            parse_java_long_radix(&"7".repeat(21), 8),
            Some(i64::MAX)
        );
        assert_eq!(
            parse_java_long_radix(&"g".repeat(15), 17),
            Some(17i64.pow(15) - 1)
        );
        assert_eq!(
            parse_java_long_radix(&format!("1{}", "0".repeat(12)), 24),
            Some(24i64.pow(12))
        );
        assert_eq!(
            parse_java_long_radix(&format!("{}2", "1".repeat(40)), 2),
            None
        );
        // A BMP digit inside an extended spelling still
        // falls through to the general loop and parses (and
        // a BMP digit past the radix still rejects there).
        assert_eq!(
            parse_java_long_radix(&format!("{}\u{ff11}", "1".repeat(31)), 2),
            Some(4_294_967_295)
        );
        assert_eq!(
            parse_java_long_radix(&format!("{}\u{ff12}", "1".repeat(31)), 2),
            None
        );
        // An ASCII non-digit inside the bound is rejected
        // here, while a BMP digit byte falls through to the
        // general loop and still parses (and a BMP digit past
        // the radix, or a supplementary digit, still rejects
        // there).
        assert_eq!(parse_java_integer_radix("ffg", 16), None);
        assert_eq!(parse_java_integer_radix("12:", 16), None);
        assert_eq!(parse_java_integer_radix("f\u{ff46}", 16), Some(0xff));
        assert_eq!(parse_java_integer_radix("\u{ff47}", 16), None);
        assert_eq!(parse_java_integer_radix("\u{1d7cf}", 16), None);
    }

    #[test]
    fn signs_and_uuid_dashes_are_ascii_only_while_digits_may_be_bmp() {
        // `Character.digit` widens the digit alphabet, not the
        // grammar: the JDK sign check and `UUID.fromString`'s
        // dash search compare against ASCII '+'/'-' only, so a
        // fullwidth sign/dash is an invalid digit/delimiter even
        // though fullwidth digits parse.
        for text in ["\u{ff0b}12", "\u{ff0d}12"] {
            assert_eq!(parse_java_integer(text), None, "{text}");
            assert_eq!(parse_java_long(text), None, "{text}");
            assert_eq!(parse_java_integer_radix(text, 16), None, "{text}");
            assert_eq!(parse_java_long_radix(text, 16), None, "{text}");
            assert_eq!(
                parse_java_unsigned_integer_radix(text, 16),
                None,
                "{text}"
            );
        }
        assert_eq!(
            parse_java_unsigned_integer_radix(
                "\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}\u{ff46}",
                16
            ),
            Some(u32::MAX)
        );
        assert_eq!(parse_java_uuid("1\u{ff0d}2-3-4-5"), None);
        assert_eq!(parse_java_uuid("\u{ff0b}1-2-3-4-5"), None);
        assert_eq!(
            parse_java_uuid("\u{ff11}-\u{ff12}-3-4-5"),
            Some(0x0000_0001_0002_0003_0004_0000_0000_0005)
        );
    }

    /// Encode `value` in `radix` with the ASCII digit alphabet, or
    /// with the fullwidth one `Character.digit` also recognises.
    fn encode_radix(mut value: u128, radix: u32, fullwidth: bool) -> String {
        let mut digits = Vec::new();
        loop {
            let digit = (value % u128::from(radix)) as u32;
            digits.push(match (digit, fullwidth) {
                (0..=9, false) => char::from_digit(digit, 10).unwrap(),
                (10..=35, false) => char::from_u32(u32::from(b'a') + digit - 10).unwrap(),
                (0..=9, true) => char::from_u32(0xff10 + digit).unwrap(),
                _ => char::from_u32(0xff41 + digit - 10).unwrap(),
            });
            value /= u128::from(radix);
            if value == 0 {
                break;
            }
        }
        digits.iter().rev().collect()
    }

    #[test]
    fn every_radix_agrees_at_the_signed_and_unsigned_limits() {
        // The quotient/remainder overflow split is radix-specific,
        // so pin the exact bound and one past it (both signs, and
        // unsigned) at every radix, in both digit alphabets: a
        // split that is off by one at some radix would accept the
        // first out-of-range command/colour value there or refuse
        // the largest legal one.
        for radix in 2..=36 {
            for fullwidth in [false, true] {
                let encode = |value: u128| encode_radix(value, radix, fullwidth);
                let i32_max = encode(i32::MAX as u128);
                let i32_min_magnitude = encode(i32::MAX as u128 + 1);
                assert_eq!(
                    parse_java_integer_radix(&i32_max, radix),
                    Some(i32::MAX),
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_integer_radix(&format!("-{i32_min_magnitude}"), radix),
                    Some(i32::MIN),
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_integer_radix(&i32_min_magnitude, radix),
                    None,
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_integer_radix(
                        &format!("-{}", encode(i32::MAX as u128 + 2)),
                        radix
                    ),
                    None,
                    "radix {radix} fullwidth {fullwidth}"
                );

                let i64_max = encode(i64::MAX as u128);
                let i64_min_magnitude = encode(i64::MAX as u128 + 1);
                assert_eq!(
                    parse_java_long_radix(&i64_max, radix),
                    Some(i64::MAX),
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_long_radix(&format!("-{i64_min_magnitude}"), radix),
                    Some(i64::MIN),
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_long_radix(&i64_min_magnitude, radix),
                    None,
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_long_radix(
                        &format!("-{}", encode(i64::MAX as u128 + 2)),
                        radix
                    ),
                    None,
                    "radix {radix} fullwidth {fullwidth}"
                );

                let u32_max = encode(u32::MAX as u128);
                assert_eq!(
                    parse_java_unsigned_integer_radix(&u32_max, radix),
                    Some(u32::MAX),
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_unsigned_integer_radix(&format!("+{u32_max}"), radix),
                    Some(u32::MAX),
                    "radix {radix} fullwidth {fullwidth}"
                );
                assert_eq!(
                    parse_java_unsigned_integer_radix(
                        &encode(u32::MAX as u128 + 1),
                        radix
                    ),
                    None,
                    "radix {radix} fullwidth {fullwidth}"
                );
            }
            // The largest digit the radix admits parses; the next
            // digit value is not a digit at that radix at all.
            let largest = encode_radix(u128::from(radix - 1), radix, false);
            assert_eq!(
                parse_java_integer_radix(&largest, radix),
                Some((radix - 1) as i32),
                "radix {radix}"
            );
            if radix < 36 {
                let past = encode_radix(u128::from(radix), radix + 1, false);
                assert_eq!(parse_java_integer_radix(&past, radix), None, "radix {radix}");
                assert_eq!(parse_java_long_radix(&past, radix), None, "radix {radix}");
                assert_eq!(
                    parse_java_unsigned_integer_radix(&past, radix),
                    None,
                    "radix {radix}"
                );
            }
        }
    }

    #[test]
    fn uuid_max_group_masks_in_every_field_and_overflow_rejects_in_every_field() {
        // Masking is per field (32/16/16/16/48 bits): a
        // `Long.MAX_VALUE` group saturates exactly its own field
        // wherever it sits, and the first spelling past
        // `Long.MAX_VALUE` is rejected by `parseLong` in every
        // position, not only the first group.
        let widths = [32u32, 16, 16, 16, 48];
        let shifts = [96u32, 80, 64, 48, 0];
        for position in 0..5 {
            for spelling in ["7fffffffffffffff", "+7fffffffffffffff"] {
                let mut groups = ["0"; 5];
                groups[position] = spelling;
                let mask = (1u128 << widths[position]) - 1;
                assert_eq!(
                    parse_java_uuid(&groups.join("-")),
                    Some(mask << shifts[position]),
                    "position {position} spelling {spelling}"
                );
            }
            let mut groups = ["0"; 5];
            groups[position] = "8000000000000000";
            assert_eq!(
                parse_java_uuid(&groups.join("-")),
                None,
                "position {position}"
            );
        }
    }

    #[test]
    fn long_leading_zero_run_keeps_java_semantics() {
        // The chunked leading-zero skip must not change any
        // outcome: an all-zero spelling is 0 (signed included),
        // the bound after the run still parses, one past it and
        // an invalid digit after the run still reject, and a BMP
        // digit after the run still hands over to `char_digit`.
        // Lengths straddle the 8-byte word and 32-byte stride
        // boundaries of `skip_ascii_zeroes`.
        for zeroes in [1usize, 7, 8, 9, 16, 31, 32, 33, 63, 64, 65, 100_000] {
            let run = "0".repeat(zeroes);
            assert_eq!(parse_java_integer(&run), Some(0), "{zeroes}");
            assert_eq!(parse_java_long(&format!("-{run}")), Some(0), "{zeroes}");
            assert_eq!(
                parse_java_unsigned_integer_radix(&format!("+{run}"), 16),
                Some(0),
                "{zeroes}"
            );
            assert_eq!(
                parse_java_integer(&format!("{run}2147483647")),
                Some(i32::MAX),
                "{zeroes}"
            );
            assert_eq!(
                parse_java_integer(&format!("{run}2147483648")),
                None,
                "{zeroes}"
            );
            assert_eq!(
                parse_java_long_radix(&format!("{run}7fffffffffffffff"), 16),
                Some(i64::MAX),
                "{zeroes}"
            );
            assert_eq!(parse_java_integer(&format!("{run}x")), None, "{zeroes}");
            assert_eq!(
                parse_java_integer(&format!("{run}\u{ff11}2")),
                Some(12),
                "{zeroes}"
            );
            // Zeroes after a significant digit are not leading:
            // they still multiply, so this overflows as before.
            assert_eq!(
                parse_java_integer(&format!("1{run}")),
                if zeroes < 10 { Some(10i32.pow(zeroes as u32)) } else { None },
                "{zeroes}"
            );
        }
        // An invalid radix still rejects an all-zero spelling:
        // the radix check runs before the skip.
        assert_eq!(parse_java_integer_radix("00000000", 1), None);
        assert_eq!(parse_java_unsigned_integer_radix("00000000", 37), None);
    }

    #[test]
    fn mixed_script_leading_zero_run_keeps_java_semantics() {
        // Leading zeroes may mix digit alphabets: a BMP zero
        // before or between ASCII zero runs is still just a
        // leading zero (the chunk skip must resume after it),
        // and an all-zero spelling in any mix is 0. The bound
        // after the mixed run still parses, one past it and an
        // invalid digit after it still reject.
        let run = "0".repeat(100_000);
        for text in ["\u{ff10}", "-\u{ff10}", "+\u{0660}"] {
            assert_eq!(parse_java_integer(text), Some(0), "{text}");
        }
        assert_eq!(
            parse_java_integer(&format!("{run}\u{ff10}{run}2147483647")),
            Some(i32::MAX)
        );
        assert_eq!(
            parse_java_integer(&format!("{run}\u{ff10}{run}2147483648")),
            None
        );
        assert_eq!(
            parse_java_integer(&format!("\u{0660}{run}\u{ff11}2")),
            Some(12)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("\u{ff10}{run}ffffffff"), 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("\u{ff10}{run}100000000"), 16),
            None
        );
        for tail in ["x", "_", "\u{ff0b}1"] {
            assert_eq!(
                parse_java_integer(&format!("\u{ff10}{run}{tail}")),
                None,
                "{tail}"
            );
        }
        // An invalid radix still rejects a BMP-zero spelling:
        // the radix check runs before any zero skip.
        assert_eq!(parse_java_integer_radix("\u{ff10}", 1), None);
        assert_eq!(parse_java_unsigned_integer_radix("\u{ff10}", 37), None);
        // Zeroes after a significant BMP digit are not leading:
        // they still multiply through the resumed ASCII run.
        assert_eq!(parse_java_integer("\u{ff11}000"), Some(1000));
        assert_eq!(
            parse_java_integer(&format!("\u{ff11}{}", "0".repeat(10))),
            None
        );
    }

    #[test]
    fn repeated_bmp_zero_run_keeps_java_semantics() {
        // A repeated BMP zero skips in 8-repeat chunks of its
        // UTF-8 sequence: lengths straddle that chunk boundary
        // in both a 3-byte (fullwidth) and a 2-byte
        // (Arabic-Indic) zero, the bound after the run still
        // parses, one past it and an invalid tail still reject,
        // and a differing digit right after the run is read
        // normally rather than swallowed by a partial match.
        for zero in ["\u{ff10}", "\u{0660}"] {
            for zeroes in [1usize, 7, 8, 9, 16, 100_000] {
                let run = zero.repeat(zeroes);
                assert_eq!(parse_java_integer(&run), Some(0), "{zero} {zeroes}");
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483647")),
                    Some(i32::MAX),
                    "{zero} {zeroes}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483648")),
                    None,
                    "{zero} {zeroes}"
                );
                assert_eq!(
                    parse_java_integer(&format!("-{run}2147483648")),
                    Some(i32::MIN),
                    "{zero} {zeroes}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}x")),
                    None,
                    "{zero} {zeroes}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}\u{ff11}2")),
                    Some(12),
                    "{zero} {zeroes}"
                );
            }
        }
        // The chunk skip resumes across an ASCII zero run and
        // back, and the unsigned parser shares it.
        let run = "\u{ff10}".repeat(100_000);
        assert_eq!(
            parse_java_integer(&format!(
                "{run}{}{run}2147483647",
                "0".repeat(100_000)
            )),
            Some(i32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}ffffffff"), 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}100000000"), 16),
            None
        );
        // A supplementary digit after the run is still not a
        // `Character.digit(char, radix)` digit.
        assert_eq!(parse_java_integer(&format!("{run}\u{1d7cf}")), None);
    }

    #[test]
    fn mixed_zero_cycle_run_keeps_java_semantics() {
        // A short cycle of zero alphabets repeats as a pattern
        // even though no single alphabet does: alternating
        // BMP/ASCII and BMP/BMP zeroes, a three-alphabet cycle,
        // and ASCII runs of 3 and 7 zeroes per BMP zero (the
        // 8-zero-char pattern limit). Lengths straddle the
        // 8-repeat chunk boundary; the bound after the run
        // still parses, one past it and an invalid tail still
        // reject, and a partial cycle at the tail is read
        // normally rather than swallowed.
        for cycle in [
            "\u{ff10}0",
            "0\u{ff10}",
            "\u{ff10}\u{0660}",
            "\u{ff10}\u{0660}0",
            "000\u{ff10}",
            "0000000\u{ff10}",
        ] {
            for repeats in [1usize, 7, 8, 9, 20_000] {
                let run = cycle.repeat(repeats);
                assert_eq!(parse_java_integer(&run), Some(0), "{cycle} {repeats}");
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483647")),
                    Some(i32::MAX),
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483648")),
                    None,
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("-{run}2147483648")),
                    Some(i32::MIN),
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}x")),
                    None,
                    "{cycle} {repeats}"
                );
                // A partial cycle then a significant digit is
                // still just leading zeroes before that digit.
                assert_eq!(
                    parse_java_integer(&format!("{run}\u{ff10}1")),
                    Some(1),
                    "{cycle} {repeats}"
                );
            }
        }
        // The unsigned parser shares the cycle skip.
        let run = "\u{ff10}0".repeat(20_000);
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}ffffffff"), 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}100000000"), 16),
            None
        );
        // A significant digit inside the would-be cycle is
        // never skipped as part of a pattern: this is a long
        // alternating 0/1 magnitude and overflows, and a lone
        // significant digit after the cycle still counts.
        assert_eq!(parse_java_integer(&"\u{ff10}1".repeat(20_000)), None);
        assert_eq!(parse_java_integer(&format!("{run}\u{ff11}")), Some(1));
        // A long mixed run with no short cycle (zero alphabets
        // in an irregular order, past the search backoff) keeps
        // the per-char semantics exactly.
        let zeroes = [
            '\u{ff10}', '\u{0660}', '0', '\u{0966}', '\u{0e50}', '\u{06f0}',
            '\u{17e0}', '\u{1040}', '\u{0b66}',
        ];
        let mut run = String::new();
        for i in 0..20_000 {
            run.push(zeroes[(i * 7 + i / 13) % zeroes.len()]);
        }
        assert_eq!(parse_java_integer(&run), Some(0));
        assert_eq!(
            parse_java_integer(&format!("{run}2147483647")),
            Some(i32::MAX)
        );
        assert_eq!(parse_java_integer(&format!("{run}x")), None);
    }

    #[test]
    fn doubled_first_zero_cycle_run_keeps_java_semantics() {
        // A mixed zero cycle whose first alphabet repeats
        // inside the cycle (`００0`, `０００0`, up to seven BMP
        // zeroes per ASCII zero at the 8-char pattern limit)
        // must reach the cycle skip instead of stopping at the
        // short same-alphabet run: lengths straddle the
        // 8-repeat chunk boundary, the bound after the run
        // still parses, one past it and an invalid tail still
        // reject, and a partial cycle at the tail is read
        // normally rather than swallowed.
        let mut cycles = vec![
            "\u{ff10}\u{ff10}0".to_owned(),
            "\u{ff10}\u{ff10}\u{ff10}0".to_owned(),
            "\u{ff10}\u{ff10}\u{ff10}\u{ff10}0".to_owned(),
            "\u{ff10}\u{ff10}\u{0660}".to_owned(),
            "\u{0660}\u{0660}0".to_owned(),
        ];
        cycles.push(format!("{}0", "\u{ff10}".repeat(7)));
        for cycle in &cycles {
            for repeats in [1usize, 7, 8, 9, 20_000] {
                let run = cycle.repeat(repeats);
                assert_eq!(parse_java_integer(&run), Some(0), "{cycle} {repeats}");
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483647")),
                    Some(i32::MAX),
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483648")),
                    None,
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("-{run}2147483648")),
                    Some(i32::MIN),
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}x")),
                    None,
                    "{cycle} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}\u{ff10}\u{ff10}1")),
                    Some(1),
                    "{cycle} {repeats}"
                );
            }
        }
        // The unsigned parser shares the cycle skip.
        let run = "\u{ff10}\u{ff10}0".repeat(20_000);
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}ffffffff"), 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}100000000"), 16),
            None
        );
        // A significant digit inside the would-be cycle is
        // never skipped as part of a pattern: this is a long
        // alternating magnitude and overflows, and a lone
        // significant digit after the cycle still counts.
        assert_eq!(parse_java_integer(&"\u{ff10}\u{ff10}1".repeat(20_000)), None);
        assert_eq!(parse_java_integer(&format!("{run}\u{ff11}")), Some(1));
        // A short doubled run with no cycle after it is still
        // just leading zeroes before a significant digit.
        assert_eq!(parse_java_integer("\u{ff10}\u{ff10}12"), Some(12));
        assert_eq!(parse_java_integer("\u{ff10}\u{ff10}"), Some(0));
    }

    #[test]
    fn pattern_skip_chunk_boundary_keeps_java_semantics() {
        // The pattern skip scans the first 8 repeats singly and
        // only then builds its 8-repeat chunk, so repeat counts
        // straddling that switch (and the next chunk boundary
        // at 16) must skip exactly the same bytes as before:
        // a single BMP zero in both UTF-8 widths, short zero
        // cycles, and the 8-char cycle whose divisor patterns
        // repeat inside the run without beating it. Ending
        // exactly on a boundary is the all-zero value, the
        // bound after the run still parses, one past it and an
        // invalid tail still reject, and a partial pattern
        // before a significant digit is read normally.
        let divisor_cycle = format!("{}0", "\u{ff10}".repeat(7));
        for pattern in [
            "\u{ff10}",
            "\u{0660}",
            "\u{ff10}0",
            "\u{ff10}\u{ff10}0",
            divisor_cycle.as_str(),
        ] {
            for repeats in [2usize, 7, 8, 9, 15, 16, 17, 24, 25] {
                let run = pattern.repeat(repeats);
                assert_eq!(parse_java_integer(&run), Some(0), "{pattern} {repeats}");
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483647")),
                    Some(i32::MAX),
                    "{pattern} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}2147483648")),
                    None,
                    "{pattern} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}x")),
                    None,
                    "{pattern} {repeats}"
                );
                assert_eq!(
                    parse_java_integer(&format!("{run}\u{ff10}1")),
                    Some(1),
                    "{pattern} {repeats}"
                );
            }
        }
        // The unsigned parser shares the skip at the boundary.
        let run = "\u{ff10}0".repeat(16);
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}ffffffff"), 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}100000000"), 16),
            None
        );
    }

    #[test]
    fn accumulation_rejects_both_u64_overflow_and_plain_limit_excess() {
        // The checked accumulation has two rejection paths and
        // both must reject: a multiply that overflows `u64`
        // outright (a further digit after the largest magnitude,
        // where the true product is past `u64::MAX` and so past
        // every limit), and a product that fits `u64` but passes
        // the narrower signed/unsigned limit. The exact limit
        // reached by a final zero digit still parses. Below the
        // `(u64::MAX - 35) / 36` threshold the plain multiply-add
        // path decides by the limit comparison alone, so pin
        // both sides of that threshold (a final digit on a
        // 5e17 prefix takes it, on a 6e17 prefix the checked
        // form) and a plain-path limit excess at each width.
        assert_eq!(parse_java_long("92233720368547758070"), None);
        assert_eq!(parse_java_long_radix("7fffffffffffffff0", 16), None);
        assert_eq!(parse_java_long_radix("-80000000000000000", 16), None);
        assert_eq!(parse_java_long_radix("-8000000000000000", 16), Some(i64::MIN));
        assert_eq!(parse_java_integer_radix("7fffffff0", 16), None);
        assert_eq!(parse_java_integer_radix("-800000000", 16), None);
        assert_eq!(parse_java_integer_radix("-80000000", 16), Some(i32::MIN));
        assert_eq!(parse_java_unsigned_integer_radix("ffffffff0", 16), None);
        assert_eq!(parse_java_unsigned_integer_radix("42949672950", 10), None);
        assert_eq!(
            parse_java_unsigned_integer_radix("fffffffe", 16),
            Some(u32::MAX - 1)
        );
        assert_eq!(
            parse_java_long("5000000000000000009"),
            Some(5_000_000_000_000_000_009)
        );
        assert_eq!(
            parse_java_long("6000000000000000009"),
            Some(6_000_000_000_000_000_009)
        );
        assert_eq!(parse_java_integer("2147483648"), None);
        assert_eq!(parse_java_unsigned_integer_radix("4294967296", 10), None);
    }

    #[test]
    fn irregular_bmp_zero_run_keeps_java_semantics() {
        // The repeat/cycle skip covers periodic zero runs of at
        // most 8 chars; zero alphabets in an irregular order, or
        // a cycle past that limit, reach the cached BMP zero
        // scan instead. It must keep the exact semantics: an
        // all-zero spelling in any alphabet mix is 0, the bound
        // after the run still parses, one past it and an invalid
        // tail still reject, and a significant or supplementary
        // char after the run is decided normally, never
        // swallowed as a cached zero.
        let zeroes = [
            0x0660, 0x06f0, 0x07c0, 0x0966, 0x09e6, 0x0a66, 0x0ae6, 0x0b66,
            0x0be6, 0x0c66, 0x0ce6, 0x0d66, 0x0de6, 0x0e50, 0x0ed0, 0x0f20,
            0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
            0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0,
            0xa9f0, 0xaa50, 0xabf0, 0xff10,
        ];
        // Every BMP zero alphabet, rotated per block so no
        // short cycle repeats (period 36 blocks of 36 chars).
        let mut run = String::new();
        for repeat in 0..2_000 {
            for i in 0..zeroes.len() {
                let zero = zeroes[(i * 13 + repeat * 7) % zeroes.len()];
                run.push(char::from_u32(zero).unwrap());
            }
        }
        assert_eq!(parse_java_integer(&run), Some(0));
        assert_eq!(
            parse_java_integer(&format!("{run}2147483647")),
            Some(i32::MAX)
        );
        assert_eq!(parse_java_integer(&format!("{run}2147483648")), None);
        assert_eq!(
            parse_java_integer(&format!("-{run}2147483648")),
            Some(i32::MIN)
        );
        assert_eq!(parse_java_integer(&format!("{run}x")), None);
        assert_eq!(parse_java_integer(&format!("{run}\u{ff11}2")), Some(12));
        assert_eq!(parse_java_integer(&format!("{run}\u{1d7cf}")), None);
        // An ASCII zero chunk between irregular runs resumes
        // the scan with its cache warm; still just leading
        // zeroes before the bound.
        assert_eq!(
            parse_java_integer(&format!(
                "{run}{}{run}2147483647",
                "0".repeat(100_000)
            )),
            Some(i32::MAX)
        );
        // The unsigned parser shares the scan.
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}ffffffff"), 16),
            Some(u32::MAX)
        );
        assert_eq!(
            parse_java_unsigned_integer_radix(&format!("{run}100000000"), 16),
            None
        );
        // Zeroes after a significant digit are not leading and
        // never reach the scan: they multiply and overflow.
        assert_eq!(parse_java_integer(&format!("1{run}")), None);
        // A fixed 36-alphabet cycle is past the 8-char pattern
        // limit, so it too is decided by the scan.
        let cycle: String = zeroes
            .iter()
            .map(|&zero| char::from_u32(zero).unwrap())
            .collect();
        let run = cycle.repeat(2_000);
        assert_eq!(parse_java_integer(&run), Some(0));
        assert_eq!(
            parse_java_integer(&format!("{run}2147483647")),
            Some(i32::MAX)
        );
        assert_eq!(parse_java_integer(&format!("{run}2147483648")), None);
        assert_eq!(parse_java_integer(&format!("{run}x")), None);
    }

    #[test]
    fn irregular_bmp_zero_run_with_ascii_separators_keeps_java_semantics() {
        // Irregular BMP zero alphabets separated by ASCII
        // zeroes reach neither the repeat/cycle skip (no short
        // pattern repeats) nor, before the cached scan learned
        // to cross ASCII separators, that scan either: the
        // entry gate required a BMP byte after the first zero
        // and the scan stopped at the separator, so every BMP
        // zero paid decode plus the digit-table search.
        // Semantics must stay exact on the scan path: separator
        // runs vary (1..=3, a full 8-byte word, and a full
        // 32-byte stride) so the scan's ASCII zero skip and
        // its resume into BMP
        // probing are both exercised, the bound after the run
        // still parses, one past it and an invalid tail still
        // reject, and a significant or supplementary char
        // after the run is decided normally, never swallowed
        // as a separator.
        let zeroes = [
            0x0660, 0x06f0, 0x07c0, 0x0966, 0x09e6, 0x0a66, 0x0ae6, 0x0b66,
            0x0be6, 0x0c66, 0x0ce6, 0x0d66, 0x0de6, 0x0e50, 0x0ed0, 0x0f20,
            0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
            0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0,
            0xa9f0, 0xaa50, 0xabf0, 0xff10,
        ];
        let mut varying = String::new();
        for i in 0..20_000 {
            varying.push(char::from_u32(zeroes[(i * 13) % zeroes.len()]).unwrap());
            for _ in 0..i % 3 + 1 {
                varying.push('0');
            }
        }
        let mut chunked = String::new();
        for i in 0..5_000 {
            chunked.push(char::from_u32(zeroes[(i * 13) % zeroes.len()]).unwrap());
            chunked.push_str("00000000");
        }
        let mut wide = String::new();
        for i in 0..1_000 {
            wide.push(char::from_u32(zeroes[(i * 13) % zeroes.len()]).unwrap());
            wide.push_str(&"0".repeat(32));
        }
        for run in [&varying, &chunked, &wide] {
            assert_eq!(parse_java_integer(run), Some(0));
            assert_eq!(
                parse_java_integer(&format!("{run}2147483647")),
                Some(i32::MAX)
            );
            assert_eq!(parse_java_integer(&format!("{run}2147483648")), None);
            assert_eq!(
                parse_java_integer(&format!("-{run}2147483648")),
                Some(i32::MIN)
            );
            assert_eq!(parse_java_integer(&format!("{run}1")), Some(1));
            assert_eq!(parse_java_integer(&format!("{run}x")), None);
            assert_eq!(parse_java_integer(&format!("{run}\u{ff11}2")), Some(12));
            assert_eq!(parse_java_integer(&format!("{run}\u{1d7cf}")), None);
            assert_eq!(
                parse_java_unsigned_integer_radix(&format!("{run}ffffffff"), 16),
                Some(u32::MAX)
            );
            assert_eq!(
                parse_java_unsigned_integer_radix(&format!("{run}100000000"), 16),
                None
            );
            // Zeroes after a significant digit are not leading
            // and never reach the scan: they multiply and
            // overflow.
            assert_eq!(parse_java_integer(&format!("1{run}")), None);
        }
    }

    #[test]
    fn ascii_digit_table_agrees_with_character_digit_at_every_radix() {
        // The magnitude fast path reads ASCII digits from the
        // `ASCII_DIGIT` table instead of matching the three
        // `Character.digit` ranges, with the table's `0xff`
        // marker rejected by the same radix check that bounds
        // real digits. Every ASCII byte must therefore behave
        // exactly as the range match did at every radix: a
        // digit byte parses to its value (bounded by the
        // radix), and every other byte -- including the bytes
        // just outside each range (`/`/`:` around the digits,
        // `@`/`[` around the uppercase letters, `` ` ``/`{`
        // around the lowercase ones) and the sign bytes in
        // digit position -- rejects. The byte sits after a
        // significant digit so sign stripping cannot mask it,
        // and the unsigned parser shares the table.
        for radix in 2..=36u32 {
            for byte in 0u8..0x80 {
                let c = char::from(byte);
                let expected = c
                    .to_digit(radix)
                    .map(|digit| (radix + digit) as i32);
                let text = format!("1{c}");
                assert_eq!(
                    parse_java_integer_radix(&text, radix),
                    expected,
                    "radix {radix} byte {byte:#04x}"
                );
                assert_eq!(
                    parse_java_unsigned_integer_radix(&text, radix),
                    expected.map(|value| value as u32),
                    "unsigned radix {radix} byte {byte:#04x}"
                );
            }
        }
    }

    #[test]
    fn fast_paths_hand_undecided_spellings_to_the_cold_general_parsers() {
        // The inlinable bodies decide only their bounded ASCII
        // spellings; everything else is handed to the cold
        // general parsers, which must decide it exactly as the
        // single-body parser did. Decimal: a BMP digit inside
        // the 19-byte bound and a 20-byte leading-zero spelling
        // both leave the fast path, on both signs and limits.
        assert_eq!(parse_java_long("12\u{ff13}"), Some(123));
        assert_eq!(parse_java_long("-12\u{ff13}"), Some(-123));
        assert_eq!(parse_java_integer("\u{ff21}2"), None);
        assert_eq!(parse_java_long("00000000000000000001"), Some(1));
        assert_eq!(parse_java_long("-0009223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_java_long("0009223372036854775808"), None);
        // Small radix: a BMP hex digit inside the bound, and
        // spellings one byte past the 12/16-digit bounds.
        assert_eq!(parse_java_integer_radix("f\u{ff46}", 16), Some(0xff));
        assert_eq!(parse_java_integer_radix("\u{ff47}", 16), None);
        assert_eq!(
            parse_java_long_radix("07fffffffffffffff", 16),
            Some(i64::MAX)
        );
        assert_eq!(
            parse_java_long_radix("0zzzzzzzzzzzz", 36),
            Some(4_738_381_338_321_616_895)
        );
        assert_eq!(parse_java_long_radix("zzzzzzzzzzzzz", 36), None);
        assert_eq!(
            parse_java_unsigned_integer_radix("000000000ffffffff", 16),
            Some(u32::MAX)
        );
        // UUID: canonical length but not canonical spelling
        // (`+`-signed group, invalid digit), and a short
        // spelling, all reach the general group parser.
        assert_eq!(
            parse_java_uuid("+23e4567-e89b-12d3-a456-426614174000"),
            Some(0x023e_4567_e89b_12d3_a456_4266_1417_4000)
        );
        assert_eq!(
            parse_java_uuid("123e4567-e89b-12d3-a456-42661417400g"),
            None
        );
        assert_eq!(
            parse_java_uuid("1-2-3-4-5"),
            Some(0x0000_0001_0002_0003_0004_0000_0000_0005)
        );
        assert_eq!(
            parse_java_uuid("\u{ff11}-2-3-4-5"),
            Some(0x0000_0001_0002_0003_0004_0000_0000_0005)
        );
    }
}

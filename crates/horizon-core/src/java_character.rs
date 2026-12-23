//! Java 25 (Unicode 16) `Character` operations, plus the `StringUtil` /
//! `String.trim` helpers built on them. This module is the single owner of
//! these predicates: callers must not re-derive them from Rust's
//! `char::is_whitespace` / `str::trim`, whose sets differ (see below).
//!
//! Tables come from the public Character API on Temurin 25.0.5, not JDK implementation source.
//! The private `u16` primitives take one UTF-16 code unit and deliberately reject
//! surrogate units, including halves of supplementary letters. The
//! `char_*` wrappers apply the same Java char overload to a Rust `char`,
//! so a supplementary scalar is rejected rather than seen as its halves.
//!
//! Bedrock wiring (honest, not a PASS claim): every production-`pub`
//! function has a production caller whose output it changes (`is_blank`/
//! `trim` included, see below). The vendored-only surface
//! `is_allowed_chat_character`, whose only external caller is
//! horizon-world's datafix text fix (no `src/`-reached entry), is
//! compile-demoted: absent in production, `pub` only under
//! `test`/`test-support` (the datafix caller arm is `#[cfg(test)]`;
//! its URI scan composes the live `char_is_whitespace`/
//! `char_is_space_char` primitives, the exact same union, so
//! production behaviour there is unchanged). The StringUtil union
//! wrapper `char_is_whitespace_or_space` had no caller at all, not
//! even a test-support one (production callers compose the two live
//! primitives), so it is private and `#[cfg(test)]`-only: it pins
//! the union set in this module's tests and exports nothing.
//! `char_is_space_char` deliberately stays `pub`: it is live, not
//! vendored-only — horizon-command's URI scan (`uri.rs`) is reached in
//! production from `src/commands.rs` via
//! `component::bedrock_plain_text` -> `decode` -> click-event
//! `open_url` validation, so a no-break space in a click URL makes the
//! component decode refuse and the command emit the text verbatim.
//! Demoting it would regress that live path.
//! The `u16` primitives with no external caller are private, reachable only through the live wrappers
//! below (compile-enforced: re-adding a caller means re-widening).
//! `is_blank` (hence `is_whitespace`) is called by
//! `src/gameplay.rs::anvil_normalize_name`, reached from the Bedrock anvil
//! in `src/server.rs` (`anvil_rename_plan`): a U+001C..U+001F-only rename
//! now clears the custom name and a U+0085- or no-break-space-only rename
//! is kept, where the deleted Rust `char::is_whitespace` duplicate did
//! the opposite for U+001C..U+001F/U+0085. (`is_space_char` stays live
//! through the URI scans below.)
//! `char_is_letter_or_digit` (hence `is_letter_or_digit`) backs Brigadier
//! `Reader::is_allowed_in_unquoted`/`read_unquoted_string` in
//! horizon-command (selector/argument parsing reached from
//! `src/commands.rs`): non-ASCII BMP letters/digits now read as unquoted
//! strings instead of terminating them, per Java. The `/data`+`/tag`
//! gate in horizon-command's `tree_data.rs` decides its `@s`/`tagname`
//! placeholders through that same `Reader` predicate; its former Rust
//! `char::is_alphanumeric` duplicate also took No/Nl numbers and
//! Other_Alphabetic marks (U+00B2, U+2167, U+093E) that the tree's word
//! argument stops at, so a Bedrock tag/target name holding one was
//! gate-rejected instead of placeholdered. `char_is_space_char`
//! and `char_is_iso_control` back the Java URI scan in
//! horizon-command's `uri.rs` (untrusted-URI component validation).
//! `char_digit`/`digit` run through `text::parse_java_uuid` /
//! `parse_java_integer` / `parse_java_long` (Bedrock command arguments in
//! `src/commands.rs`). `trim` runs through
//! `horizon_command::args::java_parse_double` and
//! `character_names::code_point_of` (SNBT named escapes, reached from
//! `src/plugins.rs::normalize_plugin_nbt` through
//! `horizon_command::snbt::parse_fully` and `nbt::parse_snbt_argument`),
//! which also uses `char_is_iso_control`. `char_is_whitespace` backs
//! Brigadier `Reader::is_java_whitespace`/`skip_whitespace`.
//! `is_allowed_chat_character` backed the datafix click-event check in
//! horizon-world; that arm is now `#[cfg(test)]` (test-support only,
//! see above) and production datafix keeps the event unvalidated —
//! a parked vendored-path limit, not a Bedrock output. Its `valid_uri`
//! control-or-whitespace scan composes `char_is_iso_control`/
//! `char_is_whitespace`/`char_is_space_char` (its former Rust
//! `is_control || is_whitespace` duplicate deleted; the union is the
//! same set, primitives single-owner here). Java `StringUtil.filterText` is deliberately not
//! carried: it strips the section sign, which is live Bedrock formatting
//! in chat/sign/anvil text, so it has no Bedrock counterpart and was
//! deleted rather than left dead.

/// `Character.isLetterOrDigit(char)` for one UTF-16 code unit.
#[inline]
fn is_letter_or_digit(unit: u16) -> bool {
    // ASCII fast path: Brigadier's unquoted-string scan asks this per
    // char, and the ASCII answer is exactly the table's first three
    // ranges, so common command text never touches the fallback bitmap.
    if unit < 0x80 {
        return matches!(unit, 0x0030..=0x0039 | 0x0041..=0x005A | 0x0061..=0x007A);
    }
    // Latin fast path: Latin-1 and Latin Extended letters are the
    // common non-ASCII unquoted-string chars, and below U+0300 the
    // table is exactly these ranges (note the symbol holes at
    // U+00D7/U+00F7), so they never touch the fallback bitmap.
    if unit < 0x0300 {
        return matches!(
            unit,
            0x00AA
                | 0x00B5
                | 0x00BA
                | 0x00C0..=0x00D6
                | 0x00D8..=0x00F6
                | 0x00F8..=0x02C1
                | 0x02C6..=0x02D1
                | 0x02E0..=0x02E4
                | 0x02EC
                | 0x02EE
        );
    }
    // Arabic-block fast path: Persian/Arabic letters and digits are
    // the common unquoted-string chars for those players, and inside
    // U+0600..=U+06FF the table is exactly these ranges (the vowel
    // marks U+064B..U+065F and other holes answer false here, not by
    // falling through), so they never touch the fallback bitmap.
    // Units outside the block pay one wrapping range compare.
    if (0x0600..=0x06FF).contains(&unit) {
        return matches!(
            unit,
            0x0620..=0x064A
                | 0x0660..=0x0669
                | 0x066E..=0x066F
                | 0x0671..=0x06D3
                | 0x06D5
                | 0x06E5..=0x06E6
                | 0x06EE..=0x06FC
                | 0x06FF
        );
    }
    // CJK/Hangul fast path: these three table ranges are verbatim
    // entries below and cover most of the table's units, so the
    // common CJK/Hangul unquoted-string chars answer with range
    // compares instead of a bitmap load. The
    // U+4DC0..U+4DFF gap between the first two ranges (Yijing
    // hexagrams, symbols) is deliberately not covered and falls
    // through to the bitmap, as does everything below U+3400.
    if unit >= 0x3400
        && matches!(
            unit,
            0x3400..=0x4DBF | 0x4E00..=0xA48C | 0xAC00..=0xD7A3
        )
    {
        return true;
    }
    // Fallback for the scripts without a fast path above (Cyrillic,
    // Greek, kana, Devanagari, Thai, Hebrew, ...): one bitmap load
    // and bit test instead of a `partition_point` binary search over
    // the 401 table ranges, whose dependent loads cost several times
    // more per char in Brigadier's unquoted-string scan. The bitmap
    // is built from that same table at compile time (see
    // `LETTER_OR_DIGIT_BITS`), so the two cannot drift apart.
    (LETTER_OR_DIGIT_BITS[(unit >> 6) as usize] >> (unit & 63)) & 1 != 0
}

/// `Character.digit(char, radix)`: the digit value for a radix in 2..=36,
/// or none when the unit is not a digit there (or the radix is out of range).
#[inline]
fn digit(unit: u16, radix: u32) -> Option<u32> {
    if !(2..=36).contains(&radix) {
        return None;
    }
    // ASCII fast path, same reasoning as `is_letter_or_digit`: number
    // and UUID parsing ask this per char, and these are the table's
    // first three ranges verbatim.
    if unit < 0x80 {
        let value = match unit {
            0x0030..=0x0039 => u32::from(unit - 0x0030),
            0x0041..=0x005A => u32::from(unit - 0x0041) + 10,
            0x0061..=0x007A => u32::from(unit - 0x0061) + 10,
            _ => return None,
        };
        return (value < radix).then_some(value);
    }
    // Gap fast path: the next table range after ASCII starts at
    // U+0660, so Latin/Greek/Cyrillic/Hebrew units (the usual
    // non-digit terminators of a number) answer none with one
    // compare instead of the binary search below.
    if unit < 0x0660 {
        return None;
    }
    // Arabic-Indic / Persian digit fast path: number parsing for
    // those players asks this per char, and inside U+0660..=U+06F9
    // the table holds exactly these two ranges, so the gap between
    // them (letters, marks) answers none here instead of paying the
    // binary search below.
    if (0x0660..=0x06F9).contains(&unit) {
        let value = match unit {
            0x0660..=0x0669 => u32::from(unit - 0x0660),
            0x06F0..=0x06F9 => u32::from(unit - 0x06F0),
            _ => return None,
        };
        return (value < radix).then_some(value);
    }
    // Fullwidth fast path, same reasoning: U+FF10 up holds exactly
    // the table's last three ranges and nothing above U+FF5A, so the
    // bracket gaps (U+FF3B..U+FF40) and everything past the table
    // answer none without the binary search.
    if unit >= 0xFF10 {
        let value = match unit {
            0xFF10..=0xFF19 => u32::from(unit - 0xFF10),
            0xFF21..=0xFF3A => u32::from(unit - 0xFF21) + 10,
            0xFF41..=0xFF5A => u32::from(unit - 0xFF41) + 10,
            _ => return None,
        };
        return (value < radix).then_some(value);
    }
    // Gap fast paths, same reasoning: between the Ol Chiki range
    // ending at U+1C59 and the Vai range starting at U+A620, and
    // between the Meetei range ending at U+ABF9 and the fullwidth
    // ranges handled above, the table holds nothing, so kana, CJK
    // and Hangul terminators answer none with one compare instead
    // of the binary search. Fallback-script digits (Devanagari and
    // kin) pay that one compare before the search they already paid.
    if unit > 0xABF9 || (0x1C5A..0xA620).contains(&unit) {
        return None;
    }
    // Manual binary search for the last range starting at or below
    // the unit, instead of `DIGITS.partition_point(...)`: the generic
    // `partition_point` stayed an out-of-line call (with the caller's
    // registers spilled around it) in this fallback, while this loop
    // inlines into `digit`'s callers like the fast paths above. Same
    // table, same lookup; the exhaustive test below pins every unit
    // and radix against the table, so the two cannot drift apart.
    // The fast paths above leave only two reachable segments,
    // U+06FA..=U+1C59 and U+A620..=U+ABF9, so the search starts
    // inside the segment's slice of the table instead of all 41
    // ranges: a low unit is past the U+06F0 range start (index 4)
    // and below the U+A620 start (index 31), a high unit is past
    // the U+1C50 start (index 30) and below the U+FF10 start
    // (index 38), so the narrowed bounds hold the same partition
    // point the full search would find, in fewer dependent loads
    // (26 or 7 ranges instead of 41).
    let (mut lo, mut hi) = if unit < 0xA620 { (5, 31) } else { (31, 38) };
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if DIGITS[mid].0 <= unit {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let &(start, end, first) = DIGITS.get(lo.checked_sub(1)?)?;
    if unit > end {
        return None;
    }
    let value = u32::from(first) + u32::from(unit - start);
    (value < radix).then_some(value)
}

/// `Character.isWhitespace(char)`: the Java whitespace set alone.
///
/// Unlike Rust's `char::is_whitespace` it takes the separators
/// U+001C..U+001F and not NEXT LINE (U+0085), and it excludes the no-break
/// spaces U+00A0, U+2007 and U+202F. Brigadier's reader skips exactly this
/// set, so it must not be widened to `is_whitespace_or_space`.
#[inline]
fn is_whitespace(unit: u16) -> bool {
    // ASCII fast path: Brigadier's skip-whitespace asks this per
    // char of mostly-ASCII command text, and below U+0080 the set
    // is exactly these two ranges, so the common case never walks
    // the sparse non-ASCII ranges below.
    if unit < 0x80 {
        return matches!(unit, 0x0009..=0x000D | 0x001C..=0x0020);
    }
    // Gap fast path: U+1680 is the smallest non-ASCII Java
    // whitespace, so Latin-1 (NEXT LINE, the no-break space),
    // Greek, Cyrillic, Hebrew and Arabic units answer false with
    // one compare instead of walking the sparse ranges below.
    if unit < 0x1680 {
        return false;
    }
    // Likewise U+3000 is the largest Java whitespace, so CJK/Hangul
    // units (the usual non-whitespace terminator after skipped
    // spaces) also answer false with one compare.
    if unit > 0x3000 {
        return false;
    }
    matches!(
        unit,
        0x1680
            | 0x2000..=0x2006
            | 0x2008..=0x200A
            | 0x2028
            | 0x2029
            | 0x205F
            | 0x3000
    )
}

/// `Character.isSpaceChar(char)`: Unicode space/line/paragraph separators,
/// including the no-break spaces U+00A0, U+2007 and U+202F that
/// `is_whitespace` excludes.
#[inline]
fn is_space_char(unit: u16) -> bool {
    // ASCII fast path, same reasoning as `is_whitespace`: the URI
    // scan asks this per char of mostly-ASCII text, and space is
    // the only ASCII space char.
    if unit < 0x80 {
        return unit == 0x0020;
    }
    // Gap fast paths: below U+1680 the no-break space U+00A0 is the
    // only space char, and U+3000 is the largest, so Latin-1, Greek,
    // Arabic and CJK/Hangul units in a URI answer with one compare
    // instead of walking the sparse ranges below.
    if unit < 0x1680 {
        return unit == 0x00A0;
    }
    if unit > 0x3000 {
        return false;
    }
    matches!(
        unit,
        0x00A0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
    )
}

/// `Character.isISOControl(char)`: U+0000..U+001F and U+007F..U+009F.
#[inline]
fn is_iso_control(unit: u16) -> bool {
    matches!(unit, 0x0000..=0x001F | 0x007F..=0x009F)
}

/// Minecraft's `StringUtil.isWhitespace` for one Java char:
/// `Character.isWhitespace(c) || Character.isSpaceChar(c)`.
///
/// The no-break spaces (U+00A0, U+2007, U+202F) are space chars, so they
/// count here even though `is_whitespace` excludes them.
/// Test only: production composes the two primitives at the caller
/// (see `char_is_whitespace_or_space` below).
#[cfg(test)]
#[inline]
fn is_whitespace_or_space(unit: u16) -> bool {
    is_whitespace(unit) || is_space_char(unit)
}

/// The one UTF-16 unit a Java char overload would see, if the scalar is in
/// the BMP at all. Supplementary scalars have no single unit, so the char
/// overloads below reject them instead of inspecting a surrogate half.
#[inline]
fn unit_of(c: char) -> Option<u16> {
    u16::try_from(u32::from(c)).ok()
}

/// `is_letter_or_digit` for a Rust `char` (supplementary scalars: false).
#[inline]
pub fn char_is_letter_or_digit(c: char) -> bool {
    unit_of(c).is_some_and(is_letter_or_digit)
}

/// `digit` for a Rust `char` (supplementary scalars: none).
#[inline]
pub fn char_digit(c: char, radix: u32) -> Option<u32> {
    digit(unit_of(c)?, radix)
}

/// `is_whitespace` for a Rust `char` (supplementary scalars: false).
#[inline]
pub fn char_is_whitespace(c: char) -> bool {
    unit_of(c).is_some_and(is_whitespace)
}

/// `is_space_char` for a Rust `char` (supplementary scalars: false).
#[inline]
pub fn char_is_space_char(c: char) -> bool {
    unit_of(c).is_some_and(is_space_char)
}

/// `is_iso_control` for a Rust `char` (supplementary scalars: false).
#[inline]
pub fn char_is_iso_control(c: char) -> bool {
    unit_of(c).is_some_and(is_iso_control)
}

/// `is_whitespace_or_space` for a Rust `char` (supplementary: false):
/// U+001C..U+001F and the no-break spaces count, U+0085 does not.
/// No caller outside this module's tests (see module header):
/// production callers compose [`char_is_whitespace`] and
/// [`char_is_space_char`] instead, so this stays private and
/// `#[cfg(test)]`-only rather than a dead `test-support` export.
#[cfg(test)]
#[inline]
fn char_is_whitespace_or_space(c: char) -> bool {
    unit_of(c).is_some_and(is_whitespace_or_space)
}

/// Minecraft's `StringUtil.isBlank`: empty, or every UTF-16 unit is
/// `Character.isWhitespace` (`is_whitespace`) — the Horizon body is
/// `string.chars().allMatch(Character::isWhitespace)`, so it does *not*
/// use `StringUtil.isWhitespace` (`is_whitespace_or_space`): the
/// no-break spaces U+00A0/U+2007/U+202F are space chars but not Java
/// whitespace, so a name made only of them is not blank and an anvil
/// rename to it is kept, exactly as in Horizon.
#[inline]
pub fn is_blank(text: &str) -> bool {
    // ASCII fast path: anvil names / command text are usually ASCII,
    // and a byte below 0x80 is its own char and UTF-16 unit, so the
    // common case never decodes UTF-8 or re-encodes UTF-16. The first
    // non-ASCII byte starts a char (everything before it was ASCII),
    // so the remainder can fall back to the char predicate, which
    // rejects supplementary scalars exactly as their surrogate halves
    // are rejected above.
    for (index, &byte) in text.as_bytes().iter().enumerate() {
        if byte >= 0x80 {
            return text[index..].chars().all(char_is_whitespace);
        }
        if !is_whitespace(u16::from(byte)) {
            return false;
        }
    }
    true
}

/// Minecraft's `StringUtil.isAllowedChatCharacter` for one Java char:
/// not the section sign (U+00A7), not below space, not DEL. C1 controls
/// (U+0080..U+009F) and surrogate halves pass, exactly as in Java, where
/// the check runs per UTF-16 unit (`StringUtil.filterText` iterates chars).
///
/// Single owner: horizon-world's datafix click-event check calls this
/// per UTF-16 unit under `#[cfg(test)]` (its former inline `valid_chat`
/// duplicate is deleted). Vendored-only surface (see module header):
/// `pub` only under `test`/`test-support`, absent in production.
/// Bedrock warning: this Java check must never gate Bedrock chat, sign
/// or anvil text, where U+00A7 is live formatting -- the production
/// surfaces above (`is_blank`/`trim`) preserve it, and the test below
/// pins that split so a future re-promotion cannot silently strip it.
#[cfg(any(test, feature = "test-support"))]
#[inline]
pub fn is_allowed_chat_character(unit: u16) -> bool {
    unit != 167 && unit >= 32 && unit != 127
}

/// Java's `String.trim`: drops the chars up to U+0020 at both ends, and no
/// other whitespace (NEXT LINE and the no-break spaces stay).
#[inline]
pub fn trim(text: &str) -> &str {
    // Byte scan, no UTF-8 decode: every char at most U+0020 is a
    // single ASCII byte, and every byte of a multi-byte char is at
    // least 0x80, so trimming bytes at most 0x20 from both ends stops
    // exactly where the char predicate would and can never split a
    // multi-byte char (each trimmed byte is a whole char, so both
    // slice ends stay on char boundaries).
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < bytes.len() && bytes[start] <= 0x20 {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start && bytes[end - 1] <= 0x20 {
        end -= 1;
    }
    &text[start..end]
}

const LETTER_OR_DIGIT: &[(u16, u16)] = &[
    (0x0030, 0x0039),
    (0x0041, 0x005A),
    (0x0061, 0x007A),
    (0x00AA, 0x00AA),
    (0x00B5, 0x00B5),
    (0x00BA, 0x00BA),
    (0x00C0, 0x00D6),
    (0x00D8, 0x00F6),
    (0x00F8, 0x02C1),
    (0x02C6, 0x02D1),
    (0x02E0, 0x02E4),
    (0x02EC, 0x02EC),
    (0x02EE, 0x02EE),
    (0x0370, 0x0374),
    (0x0376, 0x0377),
    (0x037A, 0x037D),
    (0x037F, 0x037F),
    (0x0386, 0x0386),
    (0x0388, 0x038A),
    (0x038C, 0x038C),
    (0x038E, 0x03A1),
    (0x03A3, 0x03F5),
    (0x03F7, 0x0481),
    (0x048A, 0x052F),
    (0x0531, 0x0556),
    (0x0559, 0x0559),
    (0x0560, 0x0588),
    (0x05D0, 0x05EA),
    (0x05EF, 0x05F2),
    (0x0620, 0x064A),
    (0x0660, 0x0669),
    (0x066E, 0x066F),
    (0x0671, 0x06D3),
    (0x06D5, 0x06D5),
    (0x06E5, 0x06E6),
    (0x06EE, 0x06FC),
    (0x06FF, 0x06FF),
    (0x0710, 0x0710),
    (0x0712, 0x072F),
    (0x074D, 0x07A5),
    (0x07B1, 0x07B1),
    (0x07C0, 0x07EA),
    (0x07F4, 0x07F5),
    (0x07FA, 0x07FA),
    (0x0800, 0x0815),
    (0x081A, 0x081A),
    (0x0824, 0x0824),
    (0x0828, 0x0828),
    (0x0840, 0x0858),
    (0x0860, 0x086A),
    (0x0870, 0x0887),
    (0x0889, 0x088E),
    (0x08A0, 0x08C9),
    (0x0904, 0x0939),
    (0x093D, 0x093D),
    (0x0950, 0x0950),
    (0x0958, 0x0961),
    (0x0966, 0x096F),
    (0x0971, 0x0980),
    (0x0985, 0x098C),
    (0x098F, 0x0990),
    (0x0993, 0x09A8),
    (0x09AA, 0x09B0),
    (0x09B2, 0x09B2),
    (0x09B6, 0x09B9),
    (0x09BD, 0x09BD),
    (0x09CE, 0x09CE),
    (0x09DC, 0x09DD),
    (0x09DF, 0x09E1),
    (0x09E6, 0x09F1),
    (0x09FC, 0x09FC),
    (0x0A05, 0x0A0A),
    (0x0A0F, 0x0A10),
    (0x0A13, 0x0A28),
    (0x0A2A, 0x0A30),
    (0x0A32, 0x0A33),
    (0x0A35, 0x0A36),
    (0x0A38, 0x0A39),
    (0x0A59, 0x0A5C),
    (0x0A5E, 0x0A5E),
    (0x0A66, 0x0A6F),
    (0x0A72, 0x0A74),
    (0x0A85, 0x0A8D),
    (0x0A8F, 0x0A91),
    (0x0A93, 0x0AA8),
    (0x0AAA, 0x0AB0),
    (0x0AB2, 0x0AB3),
    (0x0AB5, 0x0AB9),
    (0x0ABD, 0x0ABD),
    (0x0AD0, 0x0AD0),
    (0x0AE0, 0x0AE1),
    (0x0AE6, 0x0AEF),
    (0x0AF9, 0x0AF9),
    (0x0B05, 0x0B0C),
    (0x0B0F, 0x0B10),
    (0x0B13, 0x0B28),
    (0x0B2A, 0x0B30),
    (0x0B32, 0x0B33),
    (0x0B35, 0x0B39),
    (0x0B3D, 0x0B3D),
    (0x0B5C, 0x0B5D),
    (0x0B5F, 0x0B61),
    (0x0B66, 0x0B6F),
    (0x0B71, 0x0B71),
    (0x0B83, 0x0B83),
    (0x0B85, 0x0B8A),
    (0x0B8E, 0x0B90),
    (0x0B92, 0x0B95),
    (0x0B99, 0x0B9A),
    (0x0B9C, 0x0B9C),
    (0x0B9E, 0x0B9F),
    (0x0BA3, 0x0BA4),
    (0x0BA8, 0x0BAA),
    (0x0BAE, 0x0BB9),
    (0x0BD0, 0x0BD0),
    (0x0BE6, 0x0BEF),
    (0x0C05, 0x0C0C),
    (0x0C0E, 0x0C10),
    (0x0C12, 0x0C28),
    (0x0C2A, 0x0C39),
    (0x0C3D, 0x0C3D),
    (0x0C58, 0x0C5A),
    (0x0C5D, 0x0C5D),
    (0x0C60, 0x0C61),
    (0x0C66, 0x0C6F),
    (0x0C80, 0x0C80),
    (0x0C85, 0x0C8C),
    (0x0C8E, 0x0C90),
    (0x0C92, 0x0CA8),
    (0x0CAA, 0x0CB3),
    (0x0CB5, 0x0CB9),
    (0x0CBD, 0x0CBD),
    (0x0CDD, 0x0CDE),
    (0x0CE0, 0x0CE1),
    (0x0CE6, 0x0CEF),
    (0x0CF1, 0x0CF2),
    (0x0D04, 0x0D0C),
    (0x0D0E, 0x0D10),
    (0x0D12, 0x0D3A),
    (0x0D3D, 0x0D3D),
    (0x0D4E, 0x0D4E),
    (0x0D54, 0x0D56),
    (0x0D5F, 0x0D61),
    (0x0D66, 0x0D6F),
    (0x0D7A, 0x0D7F),
    (0x0D85, 0x0D96),
    (0x0D9A, 0x0DB1),
    (0x0DB3, 0x0DBB),
    (0x0DBD, 0x0DBD),
    (0x0DC0, 0x0DC6),
    (0x0DE6, 0x0DEF),
    (0x0E01, 0x0E30),
    (0x0E32, 0x0E33),
    (0x0E40, 0x0E46),
    (0x0E50, 0x0E59),
    (0x0E81, 0x0E82),
    (0x0E84, 0x0E84),
    (0x0E86, 0x0E8A),
    (0x0E8C, 0x0EA3),
    (0x0EA5, 0x0EA5),
    (0x0EA7, 0x0EB0),
    (0x0EB2, 0x0EB3),
    (0x0EBD, 0x0EBD),
    (0x0EC0, 0x0EC4),
    (0x0EC6, 0x0EC6),
    (0x0ED0, 0x0ED9),
    (0x0EDC, 0x0EDF),
    (0x0F00, 0x0F00),
    (0x0F20, 0x0F29),
    (0x0F40, 0x0F47),
    (0x0F49, 0x0F6C),
    (0x0F88, 0x0F8C),
    (0x1000, 0x102A),
    (0x103F, 0x1049),
    (0x1050, 0x1055),
    (0x105A, 0x105D),
    (0x1061, 0x1061),
    (0x1065, 0x1066),
    (0x106E, 0x1070),
    (0x1075, 0x1081),
    (0x108E, 0x108E),
    (0x1090, 0x1099),
    (0x10A0, 0x10C5),
    (0x10C7, 0x10C7),
    (0x10CD, 0x10CD),
    (0x10D0, 0x10FA),
    (0x10FC, 0x1248),
    (0x124A, 0x124D),
    (0x1250, 0x1256),
    (0x1258, 0x1258),
    (0x125A, 0x125D),
    (0x1260, 0x1288),
    (0x128A, 0x128D),
    (0x1290, 0x12B0),
    (0x12B2, 0x12B5),
    (0x12B8, 0x12BE),
    (0x12C0, 0x12C0),
    (0x12C2, 0x12C5),
    (0x12C8, 0x12D6),
    (0x12D8, 0x1310),
    (0x1312, 0x1315),
    (0x1318, 0x135A),
    (0x1380, 0x138F),
    (0x13A0, 0x13F5),
    (0x13F8, 0x13FD),
    (0x1401, 0x166C),
    (0x166F, 0x167F),
    (0x1681, 0x169A),
    (0x16A0, 0x16EA),
    (0x16F1, 0x16F8),
    (0x1700, 0x1711),
    (0x171F, 0x1731),
    (0x1740, 0x1751),
    (0x1760, 0x176C),
    (0x176E, 0x1770),
    (0x1780, 0x17B3),
    (0x17D7, 0x17D7),
    (0x17DC, 0x17DC),
    (0x17E0, 0x17E9),
    (0x1810, 0x1819),
    (0x1820, 0x1878),
    (0x1880, 0x1884),
    (0x1887, 0x18A8),
    (0x18AA, 0x18AA),
    (0x18B0, 0x18F5),
    (0x1900, 0x191E),
    (0x1946, 0x196D),
    (0x1970, 0x1974),
    (0x1980, 0x19AB),
    (0x19B0, 0x19C9),
    (0x19D0, 0x19D9),
    (0x1A00, 0x1A16),
    (0x1A20, 0x1A54),
    (0x1A80, 0x1A89),
    (0x1A90, 0x1A99),
    (0x1AA7, 0x1AA7),
    (0x1B05, 0x1B33),
    (0x1B45, 0x1B4C),
    (0x1B50, 0x1B59),
    (0x1B83, 0x1BA0),
    (0x1BAE, 0x1BE5),
    (0x1C00, 0x1C23),
    (0x1C40, 0x1C49),
    (0x1C4D, 0x1C7D),
    (0x1C80, 0x1C8A),
    (0x1C90, 0x1CBA),
    (0x1CBD, 0x1CBF),
    (0x1CE9, 0x1CEC),
    (0x1CEE, 0x1CF3),
    (0x1CF5, 0x1CF6),
    (0x1CFA, 0x1CFA),
    (0x1D00, 0x1DBF),
    (0x1E00, 0x1F15),
    (0x1F18, 0x1F1D),
    (0x1F20, 0x1F45),
    (0x1F48, 0x1F4D),
    (0x1F50, 0x1F57),
    (0x1F59, 0x1F59),
    (0x1F5B, 0x1F5B),
    (0x1F5D, 0x1F5D),
    (0x1F5F, 0x1F7D),
    (0x1F80, 0x1FB4),
    (0x1FB6, 0x1FBC),
    (0x1FBE, 0x1FBE),
    (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FCC),
    (0x1FD0, 0x1FD3),
    (0x1FD6, 0x1FDB),
    (0x1FE0, 0x1FEC),
    (0x1FF2, 0x1FF4),
    (0x1FF6, 0x1FFC),
    (0x2071, 0x2071),
    (0x207F, 0x207F),
    (0x2090, 0x209C),
    (0x2102, 0x2102),
    (0x2107, 0x2107),
    (0x210A, 0x2113),
    (0x2115, 0x2115),
    (0x2119, 0x211D),
    (0x2124, 0x2124),
    (0x2126, 0x2126),
    (0x2128, 0x2128),
    (0x212A, 0x212D),
    (0x212F, 0x2139),
    (0x213C, 0x213F),
    (0x2145, 0x2149),
    (0x214E, 0x214E),
    (0x2183, 0x2184),
    (0x2C00, 0x2CE4),
    (0x2CEB, 0x2CEE),
    (0x2CF2, 0x2CF3),
    (0x2D00, 0x2D25),
    (0x2D27, 0x2D27),
    (0x2D2D, 0x2D2D),
    (0x2D30, 0x2D67),
    (0x2D6F, 0x2D6F),
    (0x2D80, 0x2D96),
    (0x2DA0, 0x2DA6),
    (0x2DA8, 0x2DAE),
    (0x2DB0, 0x2DB6),
    (0x2DB8, 0x2DBE),
    (0x2DC0, 0x2DC6),
    (0x2DC8, 0x2DCE),
    (0x2DD0, 0x2DD6),
    (0x2DD8, 0x2DDE),
    (0x2E2F, 0x2E2F),
    (0x3005, 0x3006),
    (0x3031, 0x3035),
    (0x303B, 0x303C),
    (0x3041, 0x3096),
    (0x309D, 0x309F),
    (0x30A1, 0x30FA),
    (0x30FC, 0x30FF),
    (0x3105, 0x312F),
    (0x3131, 0x318E),
    (0x31A0, 0x31BF),
    (0x31F0, 0x31FF),
    (0x3400, 0x4DBF),
    (0x4E00, 0xA48C),
    (0xA4D0, 0xA4FD),
    (0xA500, 0xA60C),
    (0xA610, 0xA62B),
    (0xA640, 0xA66E),
    (0xA67F, 0xA69D),
    (0xA6A0, 0xA6E5),
    (0xA717, 0xA71F),
    (0xA722, 0xA788),
    (0xA78B, 0xA7CD),
    (0xA7D0, 0xA7D1),
    (0xA7D3, 0xA7D3),
    (0xA7D5, 0xA7DC),
    (0xA7F2, 0xA801),
    (0xA803, 0xA805),
    (0xA807, 0xA80A),
    (0xA80C, 0xA822),
    (0xA840, 0xA873),
    (0xA882, 0xA8B3),
    (0xA8D0, 0xA8D9),
    (0xA8F2, 0xA8F7),
    (0xA8FB, 0xA8FB),
    (0xA8FD, 0xA8FE),
    (0xA900, 0xA925),
    (0xA930, 0xA946),
    (0xA960, 0xA97C),
    (0xA984, 0xA9B2),
    (0xA9CF, 0xA9D9),
    (0xA9E0, 0xA9E4),
    (0xA9E6, 0xA9FE),
    (0xAA00, 0xAA28),
    (0xAA40, 0xAA42),
    (0xAA44, 0xAA4B),
    (0xAA50, 0xAA59),
    (0xAA60, 0xAA76),
    (0xAA7A, 0xAA7A),
    (0xAA7E, 0xAAAF),
    (0xAAB1, 0xAAB1),
    (0xAAB5, 0xAAB6),
    (0xAAB9, 0xAABD),
    (0xAAC0, 0xAAC0),
    (0xAAC2, 0xAAC2),
    (0xAADB, 0xAADD),
    (0xAAE0, 0xAAEA),
    (0xAAF2, 0xAAF4),
    (0xAB01, 0xAB06),
    (0xAB09, 0xAB0E),
    (0xAB11, 0xAB16),
    (0xAB20, 0xAB26),
    (0xAB28, 0xAB2E),
    (0xAB30, 0xAB5A),
    (0xAB5C, 0xAB69),
    (0xAB70, 0xABE2),
    (0xABF0, 0xABF9),
    (0xAC00, 0xD7A3),
    (0xD7B0, 0xD7C6),
    (0xD7CB, 0xD7FB),
    (0xF900, 0xFA6D),
    (0xFA70, 0xFAD9),
    (0xFB00, 0xFB06),
    (0xFB13, 0xFB17),
    (0xFB1D, 0xFB1D),
    (0xFB1F, 0xFB28),
    (0xFB2A, 0xFB36),
    (0xFB38, 0xFB3C),
    (0xFB3E, 0xFB3E),
    (0xFB40, 0xFB41),
    (0xFB43, 0xFB44),
    (0xFB46, 0xFBB1),
    (0xFBD3, 0xFD3D),
    (0xFD50, 0xFD8F),
    (0xFD92, 0xFDC7),
    (0xFDF0, 0xFDFB),
    (0xFE70, 0xFE74),
    (0xFE76, 0xFEFC),
    (0xFF10, 0xFF19),
    (0xFF21, 0xFF3A),
    (0xFF41, 0xFF5A),
    (0xFF66, 0xFFBE),
    (0xFFC2, 0xFFC7),
    (0xFFCA, 0xFFCF),
    (0xFFD2, 0xFFD7),
    (0xFFDA, 0xFFDC),
];

/// One bit per UTF-16 unit: set exactly where `LETTER_OR_DIGIT`
/// covers the unit. Built from that table at compile time, so there
/// is no second hand-maintained copy to drift; the table stays the
/// single source (and the tests' reference), this is only its
/// 8 KiB lookup form for the `is_letter_or_digit` fallback.
static LETTER_OR_DIGIT_BITS: [u64; 1024] = letter_or_digit_bits();

const fn letter_or_digit_bits() -> [u64; 1024] {
    let mut bits = [0u64; 1024];
    let mut index = 0;
    while index < LETTER_OR_DIGIT.len() {
        let (start, end) = LETTER_OR_DIGIT[index];
        let mut unit = start;
        loop {
            bits[(unit >> 6) as usize] |= 1u64 << (unit & 63);
            if unit == end {
                break;
            }
            unit += 1;
        }
        index += 1;
    }
    bits
}

const DIGITS: &[(u16, u16, u8)] = &[
    (0x0030, 0x0039, 0),
    (0x0041, 0x005A, 10),
    (0x0061, 0x007A, 10),
    (0x0660, 0x0669, 0),
    (0x06F0, 0x06F9, 0),
    (0x07C0, 0x07C9, 0),
    (0x0966, 0x096F, 0),
    (0x09E6, 0x09EF, 0),
    (0x0A66, 0x0A6F, 0),
    (0x0AE6, 0x0AEF, 0),
    (0x0B66, 0x0B6F, 0),
    (0x0BE6, 0x0BEF, 0),
    (0x0C66, 0x0C6F, 0),
    (0x0CE6, 0x0CEF, 0),
    (0x0D66, 0x0D6F, 0),
    (0x0DE6, 0x0DEF, 0),
    (0x0E50, 0x0E59, 0),
    (0x0ED0, 0x0ED9, 0),
    (0x0F20, 0x0F29, 0),
    (0x1040, 0x1049, 0),
    (0x1090, 0x1099, 0),
    (0x17E0, 0x17E9, 0),
    (0x1810, 0x1819, 0),
    (0x1946, 0x194F, 0),
    (0x19D0, 0x19D9, 0),
    (0x1A80, 0x1A89, 0),
    (0x1A90, 0x1A99, 0),
    (0x1B50, 0x1B59, 0),
    (0x1BB0, 0x1BB9, 0),
    (0x1C40, 0x1C49, 0),
    (0x1C50, 0x1C59, 0),
    (0xA620, 0xA629, 0),
    (0xA8D0, 0xA8D9, 0),
    (0xA900, 0xA909, 0),
    (0xA9D0, 0xA9D9, 0),
    (0xA9F0, 0xA9F9, 0),
    (0xAA50, 0xAA59, 0),
    (0xABF0, 0xABF9, 0),
    (0xFF10, 0xFF19, 0),
    (0xFF21, 0xFF3A, 10),
    (0xFF41, 0xFF5A, 10),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::process::Command;

    /// Rust `char::is_alphanumeric` is not `Character.isLetterOrDigit`:
    /// it also takes No/Nl numbers and Other_Alphabetic marks. The
    /// horizon-command `/data`+`/tag` gate once used it to decide
    /// whether a Bedrock tag/target name needed its placeholder, so a
    /// name holding one of these reached the tree's word argument,
    /// which stops there, and was rejected instead of placeholdered.
    #[test]
    fn rust_alphanumeric_extras_are_not_java_letters_or_digits() {
        for c in ['\u{B2}', '\u{BD}', '\u{2167}', '\u{93E}'] {
            assert!(c.is_alphanumeric(), "char {c:?}");
            assert!(!char_is_letter_or_digit(c), "char {c:?}");
        }
    }

    #[test]
    fn known_units_have_java_outcomes() {
        assert_eq!(digit(0x0661, 10), Some(1));
        assert_eq!(digit(0xFF12, 10), Some(2));
        assert_eq!(digit(0xD800, 10), None);
        assert_eq!(digit(u16::from(b'z'), 36), Some(35));
        assert_eq!(digit(u16::from(b'z'), 35), None);
        assert_eq!(digit(u16::from(b'7'), 1), None);
        assert_eq!(digit(u16::from(b'7'), u32::MAX), None);
        assert!(is_letter_or_digit(0x0661));
        assert!(!is_letter_or_digit(0x00B2));
        assert!(!is_letter_or_digit(0xD800));
    }

    /// The ASCII fast paths must agree with the tables they shortcut:
    /// every ASCII unit, every radix.
    #[test]
    fn ascii_fast_paths_match_tables() {
        for unit in 0..0x80u16 {
            let in_table = LETTER_OR_DIGIT
                .iter()
                .any(|&(start, end)| (start..=end).contains(&unit));
            assert_eq!(is_letter_or_digit(unit), in_table, "unit {unit:#06x}");
            for radix in 0..=37u32 {
                let table_value = DIGITS.iter().find_map(|&(start, end, first)| {
                    (start..=end)
                        .contains(&unit)
                        .then(|| u32::from(first) + u32::from(unit - start))
                });
                let expected = table_value
                    .filter(|&value| (2..=36).contains(&radix) && value < radix);
                assert_eq!(
                    digit(unit, radix),
                    expected,
                    "unit {unit:#06x} radix {radix}"
                );
            }
        }
    }

    /// The non-ASCII `digit` fast paths must agree with the table
    /// they shortcut for every unit: the Arabic/Persian guard answers
    /// none for the whole gap between its two ranges and the
    /// fullwidth guard answers none for its bracket gaps and for
    /// everything above the table, so an off-by-one at any of those
    /// edges would silently admit or drop a digit. Checked against
    /// the table lookup itself, at radix edges included.
    #[test]
    fn digit_fast_paths_match_table_for_every_unit() {
        for unit in 0..=u16::MAX {
            let index = DIGITS.partition_point(|&(start, _, _)| start <= unit);
            let table_value = (index != 0 && unit <= DIGITS[index - 1].1)
                .then(|| u32::from(DIGITS[index - 1].2) + u32::from(unit - DIGITS[index - 1].0));
            for radix in [0, 1, 2, 10, 36, 37, u32::MAX] {
                let expected = table_value
                    .filter(|&value| (2..=36).contains(&radix) && value < radix);
                assert_eq!(
                    digit(unit, radix),
                    expected,
                    "unit {unit:#06x} radix {radix}"
                );
            }
        }
        assert_eq!(digit(0x06F1, 10), Some(1));
        assert_eq!(digit(0x066A, 36), None);
        assert_eq!(digit(0x06EF, 36), None);
        assert_eq!(digit(0xFF3B, 36), None);
        assert_eq!(digit(0xFF5B, 36), None);
        assert_eq!(digit(0xFF5A, 36), Some(35));
        // Gap fast-path edges: just below the first non-ASCII range,
        // both ends of the U+1C5A..U+A620 gap, and just past the
        // last non-fullwidth range.
        assert_eq!(digit(0x065F, 36), None);
        assert_eq!(digit(0x1C59, 10), Some(9));
        assert_eq!(digit(0x1C5A, 36), None);
        assert_eq!(digit(0x4E2D, 36), None);
        assert_eq!(digit(0xA619, 36), None);
        assert_eq!(digit(0xA620, 10), Some(0));
        assert_eq!(digit(0xABF9, 10), Some(9));
        assert_eq!(digit(0xABFA, 36), None);
        // Fallback binary-search edges: the first range the search
        // can land on (Nko digits) and the gaps flanking it.
        assert_eq!(digit(0x07BF, 36), None);
        assert_eq!(digit(0x07C0, 10), Some(0));
        assert_eq!(digit(0x07C9, 10), Some(9));
        assert_eq!(digit(0x07CA, 36), None);
        // Narrowed-search segment edges: the first unit the low
        // segment can see (just past the Persian range the fast
        // path owns), the low segment's last range, and the high
        // segment's first/last ranges with the gap after its
        // first range. An off-by-one in either bound (5/31 or
        // 31/38) would drop or invent one of these digits.
        assert_eq!(digit(0x06FA, 36), None);
        assert_eq!(digit(0x1C50, 10), Some(0));
        assert_eq!(digit(0xA629, 10), Some(9));
        assert_eq!(digit(0xA62A, 36), None);
        assert_eq!(digit(0xABF0, 10), Some(0));
    }

    /// The Latin fast path must agree with the table it shortcuts:
    /// every unit below U+0300, including the U+00D7/U+00F7 symbol
    /// holes between Latin-1 letters and the U+02C2..U+02C5 gap.
    #[test]
    fn latin_fast_path_matches_table() {
        for unit in 0x80..0x0300u16 {
            let in_table = LETTER_OR_DIGIT
                .iter()
                .any(|&(start, end)| (start..=end).contains(&unit));
            assert_eq!(is_letter_or_digit(unit), in_table, "unit {unit:#06x}");
        }
        assert!(!is_letter_or_digit(0x00D7));
        assert!(!is_letter_or_digit(0x00F7));
        assert!(is_letter_or_digit(0x00F8));
        assert!(is_letter_or_digit(0x01FE));
    }

    /// The Arabic-block fast path must agree with the table it
    /// shortcuts: every unit in U+0600..=U+06FF, including the vowel
    /// marks and format holes it answers false for directly, plus the
    /// edges just outside the block, which must fall through to the
    /// table (Syriac U+0710 is a letter) rather than answer false.
    /// Persian-specific letters and the Persian digit U+06F1 are
    /// inside the block's ranges.
    #[test]
    fn arabic_fast_path_matches_table() {
        for unit in 0x0600..=0x06FFu16 {
            let in_table = LETTER_OR_DIGIT
                .iter()
                .any(|&(start, end)| (start..=end).contains(&unit));
            assert_eq!(is_letter_or_digit(unit), in_table, "unit {unit:#06x}");
        }
        for unit in [0x067E, 0x0686, 0x0698, 0x06A9, 0x06AF, 0x06CC, 0x06F1] {
            assert!(is_letter_or_digit(unit), "unit {unit:#06x}");
        }
        assert!(!is_letter_or_digit(0x064B));
        assert!(!is_letter_or_digit(0x05FF));
        assert!(!is_letter_or_digit(0x0700));
        assert!(is_letter_or_digit(0x0710));
    }

    /// The CJK/Hangul fast path must agree with the table it
    /// shortcuts: every unit from U+3400 up, checked against the
    /// table lookup itself (not the fast ranges), including the
    /// U+4DC0..U+4DFF symbol gap between the two CJK ranges and the
    /// edges just outside each fast range, which must fall through
    /// to the table rather than answer true.
    #[test]
    fn cjk_hangul_fast_path_matches_table() {
        for unit in 0x3400..=u16::MAX {
            let index = LETTER_OR_DIGIT.partition_point(|&(start, _)| start <= unit);
            let in_table = index != 0 && unit <= LETTER_OR_DIGIT[index - 1].1;
            assert_eq!(is_letter_or_digit(unit), in_table, "unit {unit:#06x}");
        }
        assert!(is_letter_or_digit(0x4DBF));
        assert!(!is_letter_or_digit(0x4DC0));
        assert!(!is_letter_or_digit(0x4DFF));
        assert!(is_letter_or_digit(0x4E00));
        assert!(is_letter_or_digit(0xA48C));
        assert!(!is_letter_or_digit(0xA48D));
        assert!(!is_letter_or_digit(0xABFF));
        assert!(is_letter_or_digit(0xAC00));
        assert!(is_letter_or_digit(0xD7A3));
        assert!(!is_letter_or_digit(0xD7A4));
    }

    /// The fallback bitmap must agree with the table it is built
    /// from for every unit, fast paths included: an off-by-one in
    /// the bit index/shift (or a range edge dropped while building)
    /// would silently flip letters in the scripts without a fast
    /// path (Cyrillic, kana, ...) or admit symbols/surrogates.
    #[test]
    fn bitmap_fallback_matches_table_for_every_unit() {
        for unit in 0..=u16::MAX {
            let index = LETTER_OR_DIGIT.partition_point(|&(start, _)| start <= unit);
            let in_table = index != 0 && unit <= LETTER_OR_DIGIT[index - 1].1;
            let in_bitmap =
                (LETTER_OR_DIGIT_BITS[(unit >> 6) as usize] >> (unit & 63)) & 1 != 0;
            assert_eq!(in_bitmap, in_table, "bitmap unit {unit:#06x}");
            assert_eq!(is_letter_or_digit(unit), in_table, "unit {unit:#06x}");
        }
        // Fallback-script letters in, symbol and surrogate out.
        assert!(is_letter_or_digit(0x0416));
        assert!(is_letter_or_digit(0x30A2));
        assert!(!is_letter_or_digit(0x2603));
        assert!(!is_letter_or_digit(0xD800));
    }

    /// Where `StringUtil.isBlank` and Rust's `trim().is_empty()` part.
    /// Horizon asks `Character.isWhitespace` alone here, not its own
    /// `StringUtil.isWhitespace` union: U+001C..U+001F and U+3000 are
    /// blank, NEXT LINE and the no-break spaces are not.
    #[test]
    fn blank_follows_string_util() {
        assert!(is_blank(""));
        assert!(is_blank(" \t\n"));
        assert!(is_blank("\u{1C}\u{1D}\u{1E}\u{1F}"));
        assert!(is_blank("\u{3000}"));
        assert!(!is_blank("\u{A0}"));
        assert!(!is_blank("\u{2007}"));
        assert!(!is_blank("\u{202F}"));
        assert!(!is_blank(" \u{A0}\t"));
        assert!(!is_blank("\u{85}"));
        assert!(!is_blank("\u{200B}"));
        assert!(!is_blank(" a "));
    }

    /// `StringUtil.isAllowedChatCharacter` edges: section sign, below
    /// space and DEL are out; C1 controls and surrogate halves are in.
    #[test]
    fn allowed_chat_character_follows_string_util() {
        for unit in [0x0020, 0x007E, 0x0080, 0x009F, 0x00A6, 0x00A8, 0xD800, 0xDFFF] {
            assert!(is_allowed_chat_character(unit), "unit {unit:#06x}");
        }
        for unit in [0x0000, 0x001F, 0x007F, 0x00A7] {
            assert!(!is_allowed_chat_character(unit), "unit {unit:#06x}");
        }
    }

    /// Supplementary scalars reach the production callers as UTF-16
    /// surrogate pairs (anvil rename text, datafix click-event value):
    /// neither half is whitespace/space, so such a name is never blank,
    /// and both halves pass `isAllowedChatCharacter`, exactly as the
    /// Java char-at-a-time loops see them. `trim` likewise leaves a
    /// supplementary scalar (above U+0020) in place at both ends.
    #[test]
    fn supplementary_scalars_follow_utf16_units() {
        assert!(!is_blank("\u{10400}"));
        assert!(!is_blank(" \u{1D7CE}\t"));
        assert!("\u{10400}"
            .encode_utf16()
            .all(is_allowed_chat_character));
        assert_eq!(trim(" \u{10400} "), "\u{10400}");
    }

    /// Bedrock split: U+00A7 is live formatting in Bedrock chat/sign/
    /// anvil text, so the production surfaces keep a section-sign-only
    /// name (not blank, not trimmed away), while the vendored Java
    /// `isAllowedChatCharacter` above rejects the same unit. The two
    /// must not be conflated if the vendored check is ever re-promoted.
    /// Non-ASCII BMP letters/digits likewise reach production through
    /// the `char_*` wrappers (Brigadier unquoted strings, Java number
    /// parsing), not only through the private `u16` tables.
    #[test]
    fn bedrock_section_sign_and_bmp_wrappers_keep_production_meaning() {
        assert!(!is_blank("\u{A7}"));
        assert!(!is_blank(" \u{A7}l\t"));
        assert_eq!(trim(" \u{A7}l "), "\u{A7}l");
        assert_eq!(trim("\u{1F}\u{A7}r\u{1F}"), "\u{A7}r");
        assert!(!is_allowed_chat_character(0x00A7));
        assert!(char_is_letter_or_digit('\u{E9}'));
        assert!(char_is_letter_or_digit('\u{663}'));
        assert!(!char_is_letter_or_digit('\u{B2}'));
        assert_eq!(char_digit('\u{663}', 10), Some(3));
        assert_eq!(char_digit('\u{FF12}', 10), Some(2));
        assert_eq!(char_digit('\u{FF5A}', 36), Some(35));
        assert_eq!(char_digit('\u{B2}', 10), None);
    }

    /// JDK 25's `String.trim` on the same edges.
    #[test]
    fn trim_follows_string_trim() {
        assert_eq!(trim("\u{85}x\u{1F} "), "\u{85}x");
        assert_eq!(trim("\u{85}"), "\u{85}");
        assert_eq!(trim(" \u{1F}a\u{A0}"), "a\u{A0}");
    }

    /// The byte-scan `is_blank`/`trim` fast paths must agree with the
    /// char-at-a-time definitions they shortcut, including multi-byte
    /// chars at both ends (whose bytes are all at least 0x80 and must
    /// never be trimmed or read as ASCII whitespace) and non-ASCII
    /// Java whitespace after an ASCII prefix (the fallback arm).
    #[test]
    fn byte_fast_paths_match_char_definitions() {
        for text in [
            "",
            " \t\n",
            "\u{1C}\u{3000} \u{1680}\u{2003}",
            " \u{A0}\t",
            "\u{85}",
            "\u{E9}",
            " \u{E9} \u{20AC}\u{1F} ",
            "\u{1F}\u{10400}\u{0}",
            " \u{A7}l ",
            "\u{3000}x\u{3000}",
            "a",
            "\u{0}\u{1F} \t",
        ] {
            assert_eq!(
                is_blank(text),
                text.encode_utf16().all(is_whitespace),
                "is_blank {text:?}"
            );
            assert_eq!(
                trim(text),
                text.trim_matches(|c: char| c <= ' '),
                "trim {text:?}"
            );
        }
        assert!(is_blank("\t\u{3000} \u{1680}"));
        assert!(!is_blank("\t\u{3000}x"));
    }

    /// The three whitespace/space/control sets differ exactly at the edges
    /// Rust's `char::is_whitespace` would get wrong; pin them (JDK 25).
    #[test]
    fn whitespace_space_and_control_sets_keep_java_edges() {
        // isWhitespace takes U+001C..U+001F, rejects NEXT LINE and no-break spaces.
        for unit in [0x0009, 0x000D, 0x001C, 0x001F, 0x0020, 0x1680, 0x2006, 0x2008, 0x2028, 0x205F, 0x3000] {
            assert!(is_whitespace(unit), "unit {unit:#06x}");
        }
        // 0x167F/0x3001 flank the gap fast paths' U+1680..=U+3000
        // window; 0x4E2D is a CJK terminator above it.
        for unit in [0x0008, 0x000E, 0x0085, 0x00A0, 0x05D0, 0x167F, 0x2007, 0x202F, 0x200B, 0x3001, 0x4E2D, 0xD800] {
            assert!(!is_whitespace(unit), "unit {unit:#06x}");
        }
        // isSpaceChar is the separator set: no-break spaces in, tab/FS out.
        for unit in [0x0020, 0x00A0, 0x1680, 0x2007, 0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000] {
            assert!(is_space_char(unit), "unit {unit:#06x}");
        }
        // 0x00A1/0x167F sit in the below-U+1680 gap (only U+00A0 is
        // a space char there); 0x3001/0x4E2D are above U+3000.
        for unit in [0x0009, 0x001C, 0x0085, 0x00A1, 0x167F, 0x200B, 0x3001, 0x4E2D] {
            assert!(!is_space_char(unit), "unit {unit:#06x}");
        }
        // StringUtil union: both sets, still not NEXT LINE or zero-width space.
        assert!(is_whitespace_or_space(0x001C));
        assert!(is_whitespace_or_space(0x00A0));
        assert!(!is_whitespace_or_space(0x0085));
        assert!(!is_whitespace_or_space(0x200B));
        // isISOControl boundaries.
        for unit in [0x0000, 0x001F, 0x007F, 0x0085, 0x009F] {
            assert!(is_iso_control(unit), "unit {unit:#06x}");
        }
        for unit in [0x0020, 0x007E, 0x00A0] {
            assert!(!is_iso_control(unit), "unit {unit:#06x}");
        }
    }

    /// The ASCII fast paths in `is_whitespace`/`is_space_char` must
    /// agree with the full Java sets for every unit, not only at the
    /// edges pinned above: an off-by-one at U+000E/U+001B/U+0021 (or
    /// a space-char answer widened to tab) would silently change
    /// Brigadier whitespace skipping and the URI scan.
    #[test]
    fn whitespace_space_and_control_match_sets_for_every_unit() {
        for unit in 0..=u16::MAX {
            assert_eq!(
                is_whitespace(unit),
                matches!(
                    unit,
                    0x0009..=0x000D
                        | 0x001C..=0x0020
                        | 0x1680
                        | 0x2000..=0x2006
                        | 0x2008..=0x200A
                        | 0x2028
                        | 0x2029
                        | 0x205F
                        | 0x3000
                ),
                "is_whitespace unit {unit:#06x}"
            );
            assert_eq!(
                is_space_char(unit),
                matches!(
                    unit,
                    0x0020
                        | 0x00A0
                        | 0x1680
                        | 0x2000..=0x200A
                        | 0x2028
                        | 0x2029
                        | 0x202F
                        | 0x205F
                        | 0x3000
                ),
                "is_space_char unit {unit:#06x}"
            );
            assert_eq!(
                is_iso_control(unit),
                matches!(unit, 0x0000..=0x001F | 0x007F..=0x009F),
                "is_iso_control unit {unit:#06x}"
            );
            assert_eq!(
                is_whitespace_or_space(unit),
                is_whitespace(unit) || is_space_char(unit),
                "is_whitespace_or_space unit {unit:#06x}"
            );
        }
    }

    /// Look-alikes Java excludes, pinned so a table regeneration from
    /// block ranges (rather than the Character API) cannot widen the
    /// sets: multiplication/division signs sit between Latin-1 letters
    /// but are symbols, the fullwidth brackets flank the fullwidth
    /// letter ranges, and U+180E (a space separator before Unicode 7)
    /// and U+FEFF are neither Java whitespace nor space chars, so a
    /// name of them alone is not blank. A non-ASCII decimal digit
    /// likewise keeps its radix boundary, like an ASCII one.
    #[test]
    fn look_alike_exclusions_stay_excluded() {
        for unit in [0x00D7, 0x00F7, 0xFF3B, 0xFF5B] {
            assert!(!is_letter_or_digit(unit), "unit {unit:#06x}");
            assert_eq!(digit(unit, 36), None, "unit {unit:#06x}");
        }
        for unit in [0x180E, 0xFEFF] {
            assert!(!is_whitespace(unit), "unit {unit:#06x}");
            assert!(!is_space_char(unit), "unit {unit:#06x}");
            assert!(!is_whitespace_or_space(unit), "unit {unit:#06x}");
        }
        assert!(!is_blank("\u{180E}"));
        assert!(!is_blank("\u{FEFF}"));
        assert_eq!(digit(0x0669, 10), Some(9));
        assert_eq!(digit(0x0669, 9), None);
        // `String.trim` takes NUL too (it is at most U+0020), and a
        // string of nothing else trims to empty.
        assert_eq!(trim("\u{0}x\u{0}"), "x");
        assert_eq!(trim(" \t\u{1F}"), "");
    }

    /// `char_*` wrappers are the Java char overloads: supplementary scalars
    /// (Deseret letter U+10400, mathematical digit U+1D7CE) are rejected,
    /// not seen as surrogate halves.
    #[test]
    fn char_wrappers_reject_supplementary_scalars() {
        assert!(char_is_letter_or_digit('a'));
        assert!(!char_is_letter_or_digit('\u{10400}'));
        assert_eq!(char_digit('7', 10), Some(7));
        assert_eq!(char_digit('\u{1D7CE}', 10), None);
        assert!(char_is_whitespace('\u{1C}'));
        assert!(!char_is_whitespace('\u{A0}'));
        assert!(char_is_space_char('\u{A0}'));
        assert!(char_is_iso_control('\u{85}'));
        assert!(!char_is_iso_control(' '));
        // StringUtil union as a char overload: FS and NBSP in, NEXT
        // LINE and supplementary scalars out (U+0085 is ISO-control
        // only, which is how the URI scan still rejects it).
        assert!(char_is_whitespace_or_space('\u{1C}'));
        assert!(char_is_whitespace_or_space('\u{A0}'));
        assert!(!char_is_whitespace_or_space('\u{85}'));
        assert!(!char_is_whitespace_or_space('\u{10400}'));
    }

    /// Table edges a JDK-free run can pin: combining/vowel signs (Mn/Mc)
    /// are not letters even inside Indic/Thai blocks, the Unicode 16
    /// additions past older Unicode data are letters, fullwidth letters
    /// carry digit values, and both tables stay sorted and
    /// non-overlapping (the `digit` lookup and the tests' table
    /// reference rely on it).
    #[test]
    fn table_edges_and_invariants_hold() {
        for unit in [0x093C, 0x093E, 0x0E31, 0x064B, 0x20D0] {
            assert!(!is_letter_or_digit(unit), "unit {unit:#06x}");
        }
        for unit in [0x1C89, 0x1C8A, 0xA7CB, 0xA7CC, 0xA7CD, 0xA7DA, 0xA7DB, 0xA7DC] {
            assert!(is_letter_or_digit(unit), "unit {unit:#06x}");
        }
        assert_eq!(digit(0xFF21, 36), Some(10));
        assert_eq!(digit(0xFF5A, 36), Some(35));
        assert_eq!(digit(0xFF5A, 35), None);
        for ranges in [
            LETTER_OR_DIGIT
                .iter()
                .map(|&(start, end)| (start, end))
                .collect::<Vec<_>>(),
            DIGITS
                .iter()
                .map(|&(start, end, _)| (start, end))
                .collect::<Vec<_>>(),
        ] {
            assert!(ranges.iter().all(|&(start, end)| start <= end));
            assert!(
                ranges.windows(2).all(|pair| pair[0].1 < pair[1].0),
                "ranges must be sorted and non-overlapping"
            );
        }
    }

    /// Removes the oracle source when dropped. Cleanup used to be an
    /// explicit `remove_file` after the `java` run, so the panic paths
    /// before it (a failed write, or no `java` on PATH) leaked the
    /// source into the shared temp dir; the guard covers those too.
    struct OracleSource {
        path: std::path::PathBuf,
    }

    impl Drop for OracleSource {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// Creates the JDK oracle's source file in the shared temp dir.
    ///
    /// Unique, create-new path: a predictable pid-only name could be
    /// pre-planted as a symlink and `fs::write` would follow it; retry
    /// on collision instead. Owner-only permissions on Unix: the file
    /// is executed by `java` right after it is written, so the default
    /// `0666 & !umask` mode would let another local user rewrite the
    /// oracle between creation and execution whenever the umask is
    /// permissive; the exact `0o600` is set on the open file below,
    /// since the creation mode alone is still masked by the umask.
    /// The returned guard removes the file on drop, so the panic
    /// paths (failed write, no `java` on PATH) cannot leak it.
    fn create_oracle_source() -> (OracleSource, std::fs::File) {
        for attempt in 0..16u32 {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or_default();
            let candidate = std::env::temp_dir().join(format!(
                "JavaCharacterTables-{}-{nonce}-{attempt}.java",
                std::process::id()
            ));
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(0o600);
            }
            match options.open(&candidate) {
                Ok(file) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt as _;
                        // The `mode(0o600)` above is masked by the
                        // umask, so a umask with owner bits set would
                        // leave the source unreadable by the `java`
                        // run; set the exact mode on the open file.
                        // On failure, remove it rather than leak it
                        // into the shared temp dir.
                        if let Err(error) =
                            file.set_permissions(std::fs::Permissions::from_mode(0o600))
                        {
                            drop(file);
                            let _ = std::fs::remove_file(&candidate);
                            panic!("oracle source permissions: {error}");
                        }
                    }
                    return (OracleSource { path: candidate }, file);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("oracle source creates: {error}"),
            }
        }
        panic!("oracle source path is unique")
    }

    /// The oracle source is executed from the shared temp dir, so each
    /// creation must land on a fresh path that only its owner can read
    /// or rewrite (see `create_oracle_source`), and dropping the guard
    /// must remove it: call sites carry no explicit `remove_file`, so
    /// the panic paths cannot leak it.
    #[cfg(unix)]
    #[test]
    fn oracle_source_is_private_unique_and_removed() {
        use std::os::unix::fs::PermissionsExt as _;
        let (first, first_file) = create_oracle_source();
        let (second, second_file) = create_oracle_source();
        assert_ne!(first.path, second.path);
        for (path, file) in [(&first.path, &first_file), (&second.path, &second_file)] {
            let mode = file
                .metadata()
                .expect("oracle source metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "oracle source {path:?} mode {mode:o}");
        }
        let first_path = first.path.clone();
        let second_path = second.path.clone();
        drop(first_file);
        drop(second_file);
        drop(first);
        drop(second);
        assert!(!first_path.exists(), "oracle source {first_path:?} removed");
        assert!(
            !second_path.exists(),
            "oracle source {second_path:?} removed"
        );
    }

    /// Compares every unit and radix with a JDK oracle generated inline
    /// (no checked-in Java file to go missing). Needs a JDK 25 (Unicode
    /// 16) `java` on PATH: an older JDK disagrees on the Unicode 16
    /// additions pinned above, which is the oracle being stale, not the
    /// table.
    #[test]
    #[ignore = "daily; needs JDK 25 java on PATH"]
    fn matches_java_character() {
        let (source, mut source_file) = create_oracle_source();
        use std::io::Write as _;
        source_file
            .write_all(
                b"public class JavaCharacterTables {\n\
             public static void main(String[] args) {\n\
             StringBuilder out = new StringBuilder();\n\
             for (int unit = 0; unit <= 0xFFFF; unit++) {\n\
             char c = (char) unit;\n\
             out.append(unit).append(' ').append(Character.isLetterOrDigit(c));\n\
             out.append(' ').append(Character.isWhitespace(c));\n\
             out.append(' ').append(Character.isSpaceChar(c));\n\
             out.append(' ').append(Character.isISOControl(c));\n\
             for (int radix = 0; radix <= 37; radix++) {\n\
             out.append(' ').append(Character.digit(c, radix));\n\
             }\n\
             out.append(' ').append(Character.digit(c, Integer.MAX_VALUE)).append('\\n');\n\
             }\n\
             System.out.print(out);\n\
             }\n\
             }\n",
            )
            .expect("oracle source writes");
        drop(source_file);
        let dump = Command::new("java")
            .arg(&source.path)
            .output()
            .expect("java starts");
        drop(source);
        assert!(
            dump.status.success(),
            "{}",
            String::from_utf8_lossy(&dump.stderr)
        );
        let dump = String::from_utf8(dump.stdout).expect("utf-8 dump");
        let mut java = HashMap::new();
        for line in dump.lines() {
            let mut fields = line.split(' ');
            let unit: u16 = fields.next().unwrap().parse().unwrap();
            let letter_or_digit = fields.next().unwrap() == "true";
            let whitespace = fields.next().unwrap() == "true";
            let space_char = fields.next().unwrap() == "true";
            let iso_control = fields.next().unwrap() == "true";
            let digits: Vec<i32> = fields.map(|value| value.parse().unwrap()).collect();
            // A line truncated mid-digits must fail here too: the
            // per-radix lookup below would otherwise read the missing
            // tail as `None` and could pass against it.
            assert_eq!(digits.len(), 39, "oracle line for unit {unit:#06x}");
            java.insert(
                unit,
                (letter_or_digit, whitespace, space_char, iso_control, digits),
            );
        }
        // A truncated dump must fail here, not silently default the
        // missing units to false/none and pass against them.
        assert_eq!(java.len(), 0x1_0000, "oracle dump must cover every unit");
        let radices = (0..=37).chain([u32::MAX]).collect::<Vec<_>>();
        for unit in 0..=u16::MAX {
            let (letter_or_digit, whitespace, space_char, iso_control, digits) = java
                .get(&unit)
                .cloned()
                .unwrap_or_else(|| panic!("oracle dump missing unit {unit:#06x}"));
            assert_eq!(
                is_letter_or_digit(unit),
                letter_or_digit,
                "unit {unit:#06x}"
            );
            assert_eq!(is_whitespace(unit), whitespace, "unit {unit:#06x}");
            assert_eq!(is_space_char(unit), space_char, "unit {unit:#06x}");
            assert_eq!(is_iso_control(unit), iso_control, "unit {unit:#06x}");
            for (index, &radix) in radices.iter().enumerate() {
                let expected = digits
                    .get(index)
                    .and_then(|&value| u32::try_from(value).ok());
                assert_eq!(
                    digit(unit, radix),
                    expected,
                    "unit {unit:#06x} radix {radix}"
                );
            }
        }
    }
}

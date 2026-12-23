//! Java 25 character names for SNBT named escapes, using Unicode 16.0.
//!
//! Explicit names come from `unicode_names2` 2.0.0. Range bounds are from
//! https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt; Java's block-name
//! spelling and control names follow the public `Character` API and a JVM oracle.
//!
//! Bedrock wiring (honest, not a PASS claim): visibility is crate-only
//! (`pub(crate)` module and `code_point_of`, its sole public surface);
//! the sole production caller is
//! the `\N{...}` escape in `nbt_snbt` (the single SNBT parser owner),
//! reached from Bedrock `/data` in `src/commands.rs` (`cmd_data` via
//! `horizon_command::snbt::parse_fully`), from plugin SNBT in
//! `src/plugins.rs` (`normalize_plugin_nbt`), and from quoted text
//! components in `src/commands.rs` via
//! `horizon_command::component::bedrock_plain_text` (same
//! `parse_fully`); a resolved name changes the parsed string tag
//! (e.g. `\N{SNOWMAN}` -> U+2603, `\N{LINE FEED (LF)}`
//! -> U+000A) and an unknown name is the `invalid_character_name` command
//! error. No local duplicate name lookup remains: `unicode_names2` is used
//! only here, and the former local SNBT parsers were deleted in favour of
//! `nbt_snbt`. Copied from Horizon first, then harmonised: Java trim and
//! ISO-control checks go through `java_character`, the Hangul loose-match
//! collision and the leading-hyphen underflow in the loose lookup are
//! resolved above it.

/// `Character.codePointOf`: trim as Java `String.trim` does (chars up to
/// U+0020 at both ends, control chars included), uppercase as Java
/// `String.toUpperCase(Locale.ROOT)` does, and match names without
/// Unicode's permissive space/hyphen folding or name aliases. Returns `u32` so
/// named UTF-16 surrogates remain representable.
pub(crate) fn code_point_of(name: &str) -> Option<u32> {
    let name = crate::java_character::trim(name);
    if name.is_empty() {
        return None;
    }
    // No Java name is longer than 88 chars (the longest explicit
    // Unicode 16 name; control and range names are shorter), and
    // every input char contributes at least one folded char at at
    // most two bytes per folded char (`ı`/`ſ` are two bytes for one
    // ASCII letter, `ß` two for two, the FB00..=FB06 ligatures
    // three for two or three). A trimmed name over
    // 176 bytes therefore cannot match, so reject it here instead
    // of scanning it repeatedly and allocating its folded form:
    // the name is untrusted SNBT input of unbounded length.
    if name.len() > 176 {
        return None;
    }
    if name.is_ascii() {
        return code_point_of_ascii(name);
    }
    // Java uppercases before lookup, so the few non-ASCII chars whose
    // root-locale uppercase is plain ASCII still resolve (`ı` -> I,
    // `ſ` -> S, `ß` -> SS, the FB00..=FB06 ligatures -> FF/FI/FL/FFI/
    // FFL/ST/ST): `grınnıng face` and `black ſtar` are Java names.
    // Every other non-ASCII char uppercases to itself or to a
    // non-ASCII form no Java name contains, so it is a plain miss.
    // Build the folded form lazily, only once the first foldable
    // char is seen (copying the ASCII prefix before it in one
    // slice): an invalid non-ASCII char before any foldable one
    // (`snowmané`, a fullwidth letter) then misses without
    // allocating at all, instead of allocating and copying the
    // prefix only to discard it. No expansion is longer in bytes
    // than its source char (`ß` 2 -> 2, ligatures 3 -> 2 or 3,
    // `ı`/`ſ` 2 -> 1), so `name.len()` capacity never reallocates.
    let mut folded: Option<String> = None;
    for (index, c) in name.char_indices() {
        let expansion = match c {
            c if c.is_ascii() => {
                if let Some(folded) = &mut folded {
                    folded.push(c);
                }
                continue;
            }
            '\u{df}' => "SS",
            '\u{131}' => "I",
            '\u{17f}' => "S",
            '\u{fb00}' => "FF",
            '\u{fb01}' => "FI",
            '\u{fb02}' => "FL",
            '\u{fb03}' => "FFI",
            '\u{fb04}' => "FFL",
            '\u{fb05}' | '\u{fb06}' => "ST",
            _ => return None,
        };
        match &mut folded {
            Some(folded) => folded.push_str(expansion),
            None => {
                let mut built = String::with_capacity(name.len());
                built.push_str(&name[..index]);
                built.push_str(expansion);
                folded = Some(built);
            }
        }
    }
    // `folded` is always `Some` here (the name is not ASCII and no
    // invalid char returned above), but fall back to the name
    // itself rather than unwrapping.
    code_point_of_ascii(folded.as_deref().unwrap_or(name))
}

fn code_point_of_ascii(name: &str) -> Option<u32> {
    // ASCII (or folded-to-ASCII) input is one byte per folded char,
    // and no Java name exceeds 88 chars (see the bound in
    // `code_point_of`; control and range names are far shorter), so
    // a longer name is a plain miss here instead of scanning the
    // control table and handing untrusted SNBT input to the loose
    // lookup. This adds no new assumption: the 176-byte pre-fold
    // bound already rests on the same 88-char maximum.
    if name.len() > 88 {
        return None;
    }
    // The shortest Java name is the two-char explicit `OX`
    // (controls start at three chars, `BEL`; ranges at twelve),
    // so a single char -- including a folded `ı`/`ſ` -- is a
    // plain miss here instead of paying for the scan below and
    // the loose lookup, neither of which can match it.
    if name.len() < 2 {
        return None;
    }
    // Every Java name class matched below (control, range, collision
    // and explicit) starts with a letter and otherwise contains only
    // alphanumerics, spaces, hyphens and the control names'
    // parentheses. Reject anything else up front instead of scanning
    // the control table, parsing a range hex suffix and scanning the
    // collisions for a name that cannot match any of them (a
    // digit-start or underscore/tab-bearing SNBT escape, say).
    // Parentheses are only ever valid inside a control name.
    let first = name.as_bytes()[0]; // length gate above: at least two bytes
    if !first.is_ascii_alphabetic() {
        return None;
    }
    // Single scan, also pinning parentheses to the only shape
    // they occur in -- a control name's trailing ` (LF)` /
    // ` (NEL)` suffix, so `(` four or five bytes from the end
    // after a space and `)` last -- and recording them: a
    // parenthesis anywhere else (`SNOWMAN)X`, `LINE (FEED (LF)`)
    // is no Java name in any class and misses at that byte
    // instead of after the whole scan, and a suffix-shaped
    // non-control still misses below, once the control table
    // has had its chance, instead of reaching the range parse
    // or collision scan, neither of which can match it.
    // The same scan rejects separator structure no Java name class
    // has: a doubled space or hyphen, a separator run longer than
    // two, or a trailing separator. The only two-separator runs
    // that do occur are the mixed ones in explicit names, a
    // word-initial hyphen (`TIBETAN LETTER -A`) and a hyphen before
    // a space (`TIBETAN MARK BKA- SHOG YIG MGO`); control, range
    // and collision names use single spaces. Without this, a
    // doubled-separator escape (untrusted SNBT input) paid for the
    // control bucket, the range parse and the collision scan and
    // still reached the loose lookup below, where it could even
    // loose-hit (`BLACK  STAR`) only to fail the strict canonical
    // comparison after it.
    // The scan also records a misplaced digit: one right after a
    // space, or anywhere in the first word. No explicit or
    // collision name has either (explicit digits only occur in a
    // later word, following a hyphen or a letter, as in
    // `DIE FACE-1` and `LINEAR B SYLLABLE B008 A`), so once the
    // control table (`LATIN 1 SUPPLEMENT 84`) and the range parse
    // (`TANGUT 17000`) below have had their chance, such a name
    // can miss immediately instead of paying for the collision
    // scan and the loose lookup (`SNOWMAN 1`, a range-shaped
    // `PRIVATE USE AREA 12345`, or a first-word digit in
    // `FACE-1` / `SNOWMAN1`, whose digit the space check alone
    // would have let through to the loose lookup).
    let len = name.len();
    let mut has_parenthesis = false;
    // No control name and no range name (block name plus hex
    // suffix) contains a hyphen, so a hyphen-bearing name can skip
    // both tables below and go straight to the collision/explicit
    // checks: hyphenated explicit names are common (`DIE FACE-1`,
    // `LEFT-POINTING MAGNIFYING GLASS`, `TIBETAN LETTER -A`, the
    // `HANGUL JUNGSEONG O-E` collision), and each previously paid
    // for its same-length control comparisons and, when it ended
    // in a hex digit, the range split/hex scan, neither of which
    // could ever match it.
    // The scan also counts spaces, hyphens and digits against
    // the maxima over every Java name class, so structural
    // garbage misses here instead of reaching the loose lookup
    // below: explicit Unicode 16 names have at most 14 spaces
    // (the 88-char box-drawing names), 3 hyphens
    // (`MALAYALAM FRACTION ONE ONE-HUNDRED-AND-SIXTIETH`) and
    // 8 digits (`BRAILLE PATTERN DOTS-12345678`), and the
    // control, range and collision classes are below all
    // three caps, so no table below can be starved by them.
    // Counting costs an increment and compare only on the
    // counted byte classes, never on letters.
    let mut spaces = 0u8;
    let mut hyphens = 0u8;
    let mut digits = 0u8;
    let mut has_misplaced_digit = false;
    // Separator-ness of the previous two bytes, tracked as bools
    // so each byte is classified once instead of re-matching
    // `prev`/`prev2` against the separator set on every byte;
    // `prev2` itself is kept for the separator-digit shapes in
    // the digit and space arms below.
    let (mut prev, mut prev2, mut prev_is_sep, mut prev2_is_sep) = (0u8, 0u8, false, false);
    for (index, b) in name.bytes().enumerate() {
        // Classify each byte once, in a single match: letters are
        // the overwhelming majority of every name, and they now
        // cost only the range match instead of an alphanumeric
        // test plus separate separator, hyphen, digit and space
        // tests on every byte. Each arm records exactly the flags
        // the per-byte tests recorded for its class.
        let is_sep = match b {
            b'A'..=b'Z' | b'a'..=b'z' => false,
            b'0'..=b'9' => {
                digits += 1;
                // A digit right after a word-initial hyphen
                // (`BLACK -1`) is no Java name either: the 17
                // explicit ` -` names all continue with a
                // letter (`TIBETAN LETTER -A`), and the other
                // classes have no hyphen at all, so miss here
                // instead of in the loose lookup.
                if digits > 8 || (prev == b'-' && prev2 == b' ') {
                    return None;
                }
                has_misplaced_digit |= prev == b' ' || spaces == 0;
                false
            }
            b' ' => {
                spaces += 1;
                // Likewise a space right after a digit-hyphen
                // (`LINEAR A SIGN A100- VAS`): the only explicit
                // `- ` names have a letter before the hyphen
                // (`TIBETAN MARK BKA- SHOG YIG MGO`).
                if spaces > 14 || (prev == b'-' && prev2.is_ascii_digit()) {
                    return None;
                }
                true
            }
            b'-' => {
                hyphens += 1;
                if hyphens > 3 {
                    return None;
                }
                true
            }
            b'(' => {
                if prev != b' ' || !matches!(len - index, 4 | 5) {
                    return None;
                }
                has_parenthesis = true;
                false
            }
            b')' => {
                if len - index != 1 {
                    return None;
                }
                has_parenthesis = true;
                false
            }
            _ => return None,
        };
        if is_sep && prev_is_sep && (b == prev || prev2_is_sep) {
            return None;
        }
        prev2 = prev;
        prev2_is_sep = prev_is_sep;
        prev_is_sep = is_sep;
        prev = b;
    }
    if prev_is_sep {
        return None;
    }
    // No Java name has exactly thirteen spaces: explicit Unicode 16
    // names jump from twelve (`ARABIC LIGATURE UIGHUR KIRGHIZ YEH
    // WITH HAMZA ABOVE WITH ALEF MAKSURA ISOLATED FORM`) to fourteen
    // (the 88-char box-drawing names), and control, range and
    // collision names have at most five. A thirteen-space escape --
    // a box-drawing name with a word dropped, say -- is therefore a
    // plain miss here, using the space count the scan already
    // recorded, instead of paying for the control bucket, the range
    // parse and the loose lookup below.
    if spaces == 13 {
        return None;
    }
    let has_hyphen = hyphens != 0;
    // The scan has already pinned any `(` to four or five bytes
    // from the end after a space and any `)` to the last byte;
    // what it cannot see yet is a `)` with no `(` (`SNOWMAN)`)
    // or a `(` with no closing `)` (`LINE FEED (LFx`). A
    // parenthesised name of either shape is no Java name in
    // any class, so miss here instead of paying for the
    // same-length control comparisons below first; a
    // suffix-shaped non-control still misses after that table,
    // via `has_parenthesis`.
    if has_parenthesis {
        let bytes = name.as_bytes();
        let suffix_shaped = len >= 6
            && bytes[len - 1] == b')'
            && ((bytes[len - 5] == b' ' && bytes[len - 4] == b'(')
                || (bytes[len - 6] == b' ' && bytes[len - 5] == b'('));
        if !suffix_shaped {
            return None;
        }
    }
    // No Java name without a space is longer than 14 chars: the
    // longest spaceless explicit names are 14 (`SESQUIQUADRATE`,
    // `BREAST-FEEDING`, `JACK-O-LANTERN`), spaceless controls top
    // out at ten (`SUBSTITUTE`), and range and collision names
    // all contain spaces (as do the parenthesised controls
    // handled above). A longer spaceless name -- a run-together
    // escape like `BLACKSTARBLACKSTAR` -- therefore misses here,
    // using the space count the scan already recorded, instead of
    // paying for any same-length control comparisons, the range
    // split when it ends in a hex digit (which would scan the
    // whole name for a space that is not there) and the loose
    // lookup.
    if spaces == 0 && len > 14 {
        return None;
    }
    // Only same-length controls can match (see
    // `control_indices_of_length`): at most seven comparisons, and
    // none at all for the many lengths no control name has or for
    // a hyphen-bearing name (see `has_hyphen` above). Control
    // names also start with only fourteen letters (A B C D E F H
    // I L M N O P R S, `MESSAGE WAITING` the sole M), so a
    // same-length explicit or range name starting with any other
    // letter (`TIBETAN LETTER A`, `GRINNING FACE`, `WATER
    // BUFFALO`) skips the bucket entirely instead of failing each
    // comparison on its first byte. The all-controls tests below
    // pin every control through this gate, so a letter missing
    // from the set fails there.
    let controls = if has_hyphen {
        &[][..]
    } else {
        control_indices_of_length(len)
    };
    if !controls.is_empty()
        && matches!(
            first,
            b'A' | b'a'
                | b'B'
                | b'b'
                | b'C'
                | b'c'
                | b'D'
                | b'd'
                | b'E'
                | b'e'
                | b'F'
                | b'f'
                | b'H'
                | b'h'
                | b'I'
                | b'i'
                | b'L'
                | b'l'
                | b'M'
                | b'm'
                | b'N'
                | b'n'
                | b'O'
                | b'o'
                | b'P'
                | b'p'
                | b'R'
                | b'r'
                | b'S'
                | b's'
        )
    {
        for &index in controls {
            if name.eq_ignore_ascii_case(CONTROLS[index]) {
                return Some(if index < 32 {
                    index as u32
                } else {
                    index as u32 + 95
                });
            }
        }
    }
    if has_parenthesis {
        return None;
    }
    // Range names are 12..=40 chars (`TANGUT 17000` to
    // `CJK UNIFIED IDEOGRAPHS EXTENSION B 20000`; every block's hex
    // width is constant across its range), end in a hex digit and
    // carry a 4..=6 digit hex suffix (U+3400..=U+10FFFD). Gate on
    // the length and the last byte the scan above already recorded
    // (`prev`) before splitting and parsing: a short explicit name
    // (`SNOWMAN`, `CAT FACE`), a long one (the 88-char box-drawing
    // names) or one ending in a non-hex letter (`BLACK STAR`) then
    // skips the split and the hex parse entirely,
    // and a suffix outside 4..=6 digits (`PRIVATE USE AREA E00`,
    // an over-long hex word) never reaches the parser.
    if !has_hyphen
        && (12..=40).contains(&len)
        && prev.is_ascii_hexdigit()
        && let Some((prefix, hex)) = name.rsplit_once(' ')
        && (4..=6).contains(&hex.len())
        && !hex.starts_with('0')
        && let Some(cp) = parse_hex_suffix(hex)
        && let Some(block) = range_name(cp)
        && prefix.eq_ignore_ascii_case(block)
    {
        return Some(cp);
    }
    if has_misplaced_digit {
        return None;
    }
    // The one loose-matching collision among canonical names (the
    // UAX44-LM2 exception): both spellings normalise to the same
    // loose key, and the crate's own disambiguation depends on the
    // hyphen's position in the untrimmed input. Resolve both exact
    // Java names here so strict matching does not rely on that.
    // Both collisions start with `HANGUL`, so a same-length
    // explicit name starting with any other letter skips the
    // comparisons entirely.
    if matches!(len, 19 | 20) && matches!(first, b'H' | b'h') {
        for (canonical, cp) in LOOSE_MATCH_COLLISIONS {
            if name.eq_ignore_ascii_case(canonical) {
                return Some(cp);
            }
        }
    }
    // Explicit canonical names are alphanumeric, spaces and hyphens:
    // the early gate above has already ensured exactly that plus a
    // letter start (so the loose lookup's normaliser, which indexes
    // `bytes[i - 1]` for a hyphen and would underflow on a leading
    // `-` from an SNBT `\N{-...}` escape, never sees one), and
    // parenthesised names already missed above, so no second scan
    // is needed before the loose lookup.
    let character = unicode_names2::character(name)?;
    let cp = character as u32;
    // Unicode uses algorithmic ideograph/Hangul names, unlike Java. Control
    // aliases also differ, and must only be resolved by the table above.
    // Every algorithmic range starts at or above U+3400, so an
    // explicit hit below that (Latin, Greek, symbols, dingbats:
    // most SNBT escapes) skips the nineteen-range match entirely
    // for one comparison.
    if (cp >= 0x3400 && range_name(cp).is_some())
        || crate::java_character::char_is_iso_control(character)
    {
        return None;
    }
    let canonical = unicode_names2::name(character)?;
    // Strict canonical comparison, word by word: the name iterator
    // yields the canonical name's words and separators (concatenating
    // to the full name, with empty words around non-medial hyphens),
    // so each part compares against the matching input slice with
    // one `eq_ignore_ascii_case` instead of pulling every byte
    // through a `flat_map`/`map` iterator pair and uppercasing it.
    // The input is ASCII, so every part length is a char boundary;
    // a part longer than the remaining input, a part that differs,
    // or input left over after the last part (a loose hit whose
    // canonical name is only a prefix of the input) is a miss, as
    // is any alias or loose spelling the lookup resolved.
    let mut rest = name;
    for part in canonical {
        let (head, tail) = rest.split_at_checked(part.len())?;
        if !head.eq_ignore_ascii_case(part) {
            return None;
        }
        rest = tail;
    }
    rest.is_empty().then_some(cp)
}

/// Parse a range name's hex suffix in one scan, validating each
/// digit as it is folded in, instead of scanning the suffix once
/// to validate it (`all(is_ascii_hexdigit)`) and again in
/// `u32::from_str_radix` with its generic radix and overflow
/// checks. The caller gates the suffix to 4..=6 digits with no
/// leading zero, so the value fits a `u32` with room to spare
/// (at most `0xFF_FFFF`) and the shift cannot overflow.
fn parse_hex_suffix(hex: &str) -> Option<u32> {
    let mut cp = 0u32;
    for b in hex.bytes() {
        let digit = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        cp = (cp << 4) | u32::from(digit);
    }
    Some(cp)
}

/// Indices into `CONTROLS` of the control names with exactly `len`
/// chars. Control names have only 24 distinct lengths
/// (3..=39, with gaps: none is 12 or 28..=34 chars, say), and a
/// case-insensitive match must have the same length, so dispatching
/// on length first means an explicit or range name (the common SNBT
/// escape) compares against at most seven same-length controls
/// instead of scanning all 65 entries, and a name whose length no
/// control has skips the table entirely. The dispatch test below
/// pins every control index into its length bucket.
fn control_indices_of_length(len: usize) -> &'static [usize] {
    match len {
        3 => &[7],
        4 => &[0],
        6 => &[24, 27, 32],
        7 => &[5],
        8 => &[15],
        9 => &[8, 14],
        10 => &[26],
        11 => &[3, 6],
        13 => &[2, 25, 36],
        14 => &[10, 12],
        15 => &[11, 38, 50, 51, 54, 57, 63],
        16 => &[1, 16, 22, 47, 53],
        17 => &[33, 34, 46, 61],
        18 => &[17, 18, 48, 52],
        19 => &[4, 20, 43, 56],
        20 => &[9, 13, 19, 21, 35, 40, 44],
        21 => &[37, 45, 49, 55],
        22 => &[39],
        24 => &[41, 62],
        25 => &[23, 30, 31],
        26 => &[28],
        27 => &[29, 59, 60, 64],
        35 => &[58],
        39 => &[42],
        _ => &[],
    }
}

const LOOSE_MATCH_COLLISIONS: [(&str, u32); 2] = [
    ("HANGUL JUNGSEONG OE", 0x116C),
    ("HANGUL JUNGSEONG O-E", 0x1180),
];

fn range_name(cp: u32) -> Option<&'static str> {
    Some(match cp {
        0x3400..=0x4DBF => "CJK UNIFIED IDEOGRAPHS EXTENSION A",
        0x4E00..=0x9FFF => "CJK UNIFIED IDEOGRAPHS",
        0xAC00..=0xD7A3 => "HANGUL SYLLABLES",
        0xD800..=0xDB7F => "HIGH SURROGATES",
        0xDB80..=0xDBFF => "HIGH PRIVATE USE SURROGATES",
        0xDC00..=0xDFFF => "LOW SURROGATES",
        0xE000..=0xF8FF => "PRIVATE USE AREA",
        0x17000..=0x187F7 => "TANGUT",
        0x18D00..=0x18D08 => "TANGUT SUPPLEMENT",
        0x20000..=0x2A6DF => "CJK UNIFIED IDEOGRAPHS EXTENSION B",
        0x2A700..=0x2B739 => "CJK UNIFIED IDEOGRAPHS EXTENSION C",
        0x2B740..=0x2B81D => "CJK UNIFIED IDEOGRAPHS EXTENSION D",
        0x2B820..=0x2CEA1 => "CJK UNIFIED IDEOGRAPHS EXTENSION E",
        0x2CEB0..=0x2EBE0 => "CJK UNIFIED IDEOGRAPHS EXTENSION F",
        0x2EBF0..=0x2EE5D => "CJK UNIFIED IDEOGRAPHS EXTENSION I",
        0x30000..=0x3134A => "CJK UNIFIED IDEOGRAPHS EXTENSION G",
        0x31350..=0x323AF => "CJK UNIFIED IDEOGRAPHS EXTENSION H",
        0xF0000..=0xFFFFD => "SUPPLEMENTARY PRIVATE USE AREA A",
        0x100000..=0x10FFFD => "SUPPLEMENTARY PRIVATE USE AREA B",
        _ => return None,
    })
}

// Java uses UnicodeData's historical control names, not Unicode name aliases.
// U+0084 has no historical name and receives Java's block-plus-hex fallback.
const CONTROLS: [&str; 65] = [
    "NULL",
    "START OF HEADING",
    "START OF TEXT",
    "END OF TEXT",
    "END OF TRANSMISSION",
    "ENQUIRY",
    "ACKNOWLEDGE",
    "BEL",
    "BACKSPACE",
    "CHARACTER TABULATION",
    "LINE FEED (LF)",
    "LINE TABULATION",
    "FORM FEED (FF)",
    "CARRIAGE RETURN (CR)",
    "SHIFT OUT",
    "SHIFT IN",
    "DATA LINK ESCAPE",
    "DEVICE CONTROL ONE",
    "DEVICE CONTROL TWO",
    "DEVICE CONTROL THREE",
    "DEVICE CONTROL FOUR",
    "NEGATIVE ACKNOWLEDGE",
    "SYNCHRONOUS IDLE",
    "END OF TRANSMISSION BLOCK",
    "CANCEL",
    "END OF MEDIUM",
    "SUBSTITUTE",
    "ESCAPE",
    "INFORMATION SEPARATOR FOUR",
    "INFORMATION SEPARATOR THREE",
    "INFORMATION SEPARATOR TWO",
    "INFORMATION SEPARATOR ONE",
    "DELETE",
    "PADDING CHARACTER",
    "HIGH OCTET PRESET",
    "BREAK PERMITTED HERE",
    "NO BREAK HERE",
    "LATIN 1 SUPPLEMENT 84",
    "NEXT LINE (NEL)",
    "START OF SELECTED AREA",
    "END OF SELECTED AREA",
    "CHARACTER TABULATION SET",
    "CHARACTER TABULATION WITH JUSTIFICATION",
    "LINE TABULATION SET",
    "PARTIAL LINE FORWARD",
    "PARTIAL LINE BACKWARD",
    "REVERSE LINE FEED",
    "SINGLE SHIFT TWO",
    "SINGLE SHIFT THREE",
    "DEVICE CONTROL STRING",
    "PRIVATE USE ONE",
    "PRIVATE USE TWO",
    "SET TRANSMIT STATE",
    "CANCEL CHARACTER",
    "MESSAGE WAITING",
    "START OF GUARDED AREA",
    "END OF GUARDED AREA",
    "START OF STRING",
    "SINGLE GRAPHIC CHARACTER INTRODUCER",
    "SINGLE CHARACTER INTRODUCER",
    "CONTROL SEQUENCE INTRODUCER",
    "STRING TERMINATOR",
    "OPERATING SYSTEM COMMAND",
    "PRIVACY MESSAGE",
    "APPLICATION PROGRAM COMMAND",
];

#[cfg(test)]
mod tests {
    use super::{CONTROLS, code_point_of, control_indices_of_length, range_name};

    #[test]
    fn strict_names_and_java_controls() {
        for (name, cp) in [
            ("\0 snowman\t", 0x2603),
            ("BEL", 7),
            // Control-table boundaries, pinned literally: the
            // CONTROLS loop below recomputes the same index formula
            // as the code, so it cannot catch an off-by-one there.
            ("NULL", 0),
            ("INFORMATION SEPARATOR ONE", 0x1F),
            ("DELETE", 0x7F),
            ("APPLICATION PROGRAM COMMAND", 0x9F),
            ("PADDING CHARACTER", 0x80),
            ("HIGH OCTET PRESET", 0x81),
            ("LATIN 1 SUPPLEMENT 84", 0x84),
            ("SINGLE GRAPHIC CHARACTER INTRODUCER", 0x99),
            ("NUSHU CHARACTER-1B170", 0x1B170),
            ("KHITAN SMALL SCRIPT CHARACTER-18B00", 0x18B00),
            ("TANGUT COMPONENT-001", 0x18800),
            // Exact names that collide under Unicode loose matching (the
            // lookup `unicode_names2` performs): the strict canonical check
            // must still resolve each spelling to its own code point, as
            // Java's `Character.codePointOf` does.
            ("HANGUL JUNGSEONG OE", 0x116C),
            ("HANGUL JUNGSEONG O-E", 0x1180),
            ("hangul jungseong o-e", 0x1180),
            ("hangul jungseong oe", 0x116C),
            ("TIBETAN LETTER -A", 0x0F60),
            ("TIBETAN LETTER A", 0x0F68),
            ("TIBETAN SUBJOINED LETTER -A", 0x0FB0),
            ("TIBETAN SUBJOINED LETTER A", 0x0FB8),
            ("ZANABAZAR SQUARE LETTER A", 0x11A00),
            ("ZANABAZAR SQUARE LETTER -A", 0x11A29),
            ("SOYOMBO LETTER A", 0x11A50),
            ("SOYOMBO LETTER -A", 0x11A7A),
            ("MARCHEN LETTER -A", 0x11C88),
            ("MARCHEN LETTER A", 0x11C8F),
            // Word-initial hyphens are not only the `-A` names above:
            // the loose lookup preserves them, so these strict
            // spellings resolve and their hyphen-less forms (below)
            // do not.
            ("TIBETAN MARK GTER YIG MGO -UM RNAM BCAD MA", 0x0F02),
            ("TIBETAN ASTROLOGICAL SIGN -KHYUD PA", 0x0F18),
            ("SOYOMBO FINAL CONSONANT SIGN -A", 0x11A95),
            // Explicit names beside the algorithmic ranges: compatibility
            // ideographs and variation selectors are named in UnicodeData,
            // unlike unified ideographs/Hangul syllables above, so the
            // range rejection must not swallow them.
            ("CJK COMPATIBILITY IDEOGRAPH-F900", 0xF900),
            ("CJK COMPATIBILITY IDEOGRAPH-2F800", 0x2F800),
            ("VARIATION SELECTOR-256", 0xE01EF),
            ("ZERO WIDTH NO-BREAK SPACE", 0xFEFF),
            ("grinning face", 0x1F600),
            // Java uppercases (root locale) before lookup, so chars
            // whose uppercase is plain ASCII resolve inside a name:
            // dotless ı -> I, long ſ -> S, ß -> SS, ligatures expand.
            ("gr\u{131}nn\u{131}ng face", 0x1F600),
            ("black \u{17f}tar", 0x2605),
            ("black \u{fb05}ar", 0x2605),
            ("left-pointing magnifying gla\u{df}", 0x1F50D),
            ("\u{fb01}sh", 0x1F41F),
            ("pr\u{131}vate use area e000", 0xE000),
            // The same root-locale folding reaches the control and
            // range tables, not only explicit names: \u{df} -> SS in a
            // control name and \u{17f} -> S in a range prefix.
            ("me\u{df}age waiting", 0x95),
            ("l\u{131}ne feed (lf)", 0x0A),
            ("private u\u{17f}e area e000", 0xE000),
            // Canonical name distinct from the U+0007 control name above.
            ("BELL", 0x1F514),
            // Range names share the trim/case-insensitive matching.
            ("  private use area e000\t", 0xE000),
            ("cjk unified ideographs 4e00", 0x4E00),
            ("high surrogates d800", 0xD800),
            // Parenthesised control names are case-insensitive too, and
            // digit/hyphen explicit names match in lower case.
            ("line feed (lf)", 0x0A),
            ("tangut component-001", 0x18800),
            // Supplementary private-use range names use a space before
            // the plane letter in Java's spelling, not the block name's
            // hyphen; explicit specials beside them still resolve.
            ("SUPPLEMENTARY PRIVATE USE AREA A F0000", 0xF0000),
            ("supplementary private use area b 10fffd", 0x10FFFD),
            ("OBJECT REPLACEMENT CHARACTER", 0xFFFC),
            // The longest explicit Unicode 16 name (88 chars), and
            // the same name with every I written as dotless ı: the
            // folded form is still 88 chars but the input is 94
            // bytes, so the length bound must not reject it.
            (
                "BOX DRAWINGS LIGHT DIAGONAL UPPER CENTRE TO MIDDLE LEFT AND MIDDLE RIGHT TO LOWER CENTRE",
                0x1FBA8,
            ),
            (
                "BOX DRAW\u{131}NGS L\u{131}GHT D\u{131}AGONAL UPPER CENTRE TO M\u{131}DDLE LEFT AND M\u{131}DDLE R\u{131}GHT TO LOWER CENTRE",
                0x1FBA8,
            ),
            // The other 88-char explicit name, so the length bound is
            // pinned at its exact maximum from both sides.
            (
                "BOX DRAWINGS LIGHT DIAGONAL UPPER CENTRE TO MIDDLE RIGHT AND MIDDLE LEFT TO LOWER CENTRE",
                0x1FBA9,
            ),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        for (index, name) in CONTROLS.iter().enumerate() {
            let cp = if index < 32 { index } else { index + 95 } as u32;
            assert_eq!(code_point_of(name), Some(cp));
        }
        for name in [
            "s n o w m a n",
            "HANGUL JUNGSEONG O E",
            "TIBETAN LETTER-A",
            "LOW-LINE",
            "LOW_LINE",
            "NUL",
            // Name alias of U+FEFF, not its Java `getName` name.
            "BYTE ORDER MARK",
            "LF",
            "LINE FEED",
            "CJK UNIFIED IDEOGRAPH-4E00",
            "HANGUL SYLLABLE GA",
            "BASIC LATIN 41",
            "\u{a0}SNOWMAN",
            "TANGUT 017000",
            "TANGUT 187F8",
            "TANGUT SUPPLEMENT 18D09",
            "CJK UNIFIED IDEOGRAPHS EXTENSION H 323B0",
            "SUPPLEMENTARY PRIVATE USE AREA B 10FFFF",
            "CJK UNIFIED IDEOGRAPHS EXTENSION J 323B0",
            // Leading hyphen (reachable via SNBT `\N{-...}`) must be a
            // plain miss, not an underflow in the loose lookup; likewise
            // parentheses outside the control names and doubled/tabbed
            // separators in range names. No Java name starts with a
            // digit either (digits only occur later, as in
            // TANGUT COMPONENT-001 above), so digit-start names are
            // plain misses before the loose lookup, never a loose hit.
            "-",
            "-A",
            "- SNOWMAN",
            "1SNOWMAN",
            "9",
            "123",
            "(SNOWMAN)",
            "SNOWMAN)",
            // Parentheses outside a control name miss even when the
            // rest is range- or collision-shaped.
            "PRIVATE USE AREA (E000)",
            "HANGUL JUNGSEONG OE (X)",
            "LINE FEED (LF) EXTRA",
            "PRIVATE USE AREA  E000",
            // Doubled separator in a range name and a hex suffix too
            // large for a code point are plain misses, never a loose
            // hit or an overflow panic.
            "TANGUT  17000",
            "PRIVATE USE AREA FFFFFFFFFFFFFFFF",
            "PADDING  CHARACTER",
            "PRIVATE USE AREA\tE000",
            "PRIVATE USE AREA +E000",
            "GREEK AND COPTIC 378",
            "ESC",
            "NEL",
            // Name aliases are not Java `getName` names, even the
            // control/figment ones the loose lookup resolves: Java
            // calls U+0007 BEL, U+0009 CHARACTER TABULATION and
            // U+0084 LATIN 1 SUPPLEMENT 84, and SPACE/SOFT HYPHEN
            // have no abbreviation names. The algorithmic Unicode
            // Tangut name is likewise not Java's TANGUT 17000.
            "ALERT",
            "HORIZONTAL TABULATION",
            "INDEX",
            "SP",
            "SHY",
            // Single-word abbreviation aliases are the ones the loose
            // lookup's alias table can actually reach (its keys are
            // unnormalised, so multi-word aliases never match the
            // normalised query); none of them is a Java `getName`
            // name, for a control or an explicit character alike.
            "TAB",
            "DC1",
            "NBSP",
            "VS256",
            "BOM",
            // Hyphen-less forms of the word-initial-hyphen names
            // above are not Java names either.
            "TIBETAN MARK GTER YIG MGO UM RNAM BCAD MA",
            "TIBETAN ASTROLOGICAL SIGN KHYUD PA",
            "SOYOMBO FINAL CONSONANT SIGN A",
            // The early gate: a digit start or an underscore cannot
            // match any Java name class, range names included.
            "9PRIVATE USE AREA E000",
            "PRIVATE_USE_AREA E000",
            "TANGUT IDEOGRAPH-17000",
            // Unassigned code points inside algorithmic-name ranges
            // have no Java `getName` name, even though their assigned
            // neighbours do (KHITAN SMALL SCRIPT CHARACTER-18B00 and
            // NUSHU CHARACTER-1B170 above): the loose lookup must not
            // synthesise a name for the whole range.
            "KHITAN SMALL SCRIPT CHARACTER-18BFF",
            "NUSHU CHARACTER-1B2FF",
            "CJK COMPATIBILITY IDEOGRAPH-FAFF",
            // Strict spelling: doubled/tabbed separators, a trailing
            // hyphen and a leading-zero range hex are not Java names,
            // even though loose matching would fold some of them; a
            // no-break space is not trimmed and blank names miss.
            "BLACK  STAR",
            "BLACK\tSTAR",
            "SNOWMAN-",
            "PRIVATE USE AREA 0E000",
            "SNOWMAN\u{a0}",
            "  \t ",
            "SUPPLEMENTARY PRIVATE USE AREA-A F0000",
            // Interior NUL is not trimmed away, and DEL (above U+0020)
            // is outside Java `String.trim`, so neither can smuggle a
            // canonical name past the strict byte check.
            "SNOW\0MAN",
            "SNOWMAN\u{7f}",
            // Non-ASCII chars whose Java uppercase is not plain ASCII
            // never match: é stays É and the Kelvin sign stays itself,
            // so neither can stand in for an ASCII letter; the foldable
            // chars alone still are not names.
            "snowman\u{e9}",
            "\u{212a}elvin sign",
            "\u{df}",
            "\u{fb00}",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
        // Far longer than any canonical name: a plain miss through the
        // loose lookup's length cap, never a panic or truncation hit.
        assert_eq!(code_point_of(&"A".repeat(89)), None);
        assert_eq!(code_point_of(&"A".repeat(512)), None);
        assert_eq!(code_point_of(&"SNOWMAN ".repeat(64)), None);
    }

    #[test]
    fn unicode_16_range_names_include_surrogates() {
        // Literal Java block spellings for every range: the endpoint
        // loop below builds its names from `range_name` itself, so on
        // its own it cannot catch a misspelled block name (it would
        // construct the wrong name and then resolve it). These
        // literals pin the spelling independently.
        for (name, cp) in [
            ("CJK UNIFIED IDEOGRAPHS EXTENSION A 3400", 0x3400),
            ("CJK UNIFIED IDEOGRAPHS 4E00", 0x4E00),
            ("HANGUL SYLLABLES AC00", 0xAC00),
            ("HIGH SURROGATES D800", 0xD800),
            ("HIGH PRIVATE USE SURROGATES DB80", 0xDB80),
            ("LOW SURROGATES DC00", 0xDC00),
            ("PRIVATE USE AREA E000", 0xE000),
            ("TANGUT 17000", 0x17000),
            ("TANGUT SUPPLEMENT 18D00", 0x18D00),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION B 20000", 0x20000),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION C 2A700", 0x2A700),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION D 2B740", 0x2B740),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION E 2B820", 0x2B820),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION F 2CEB0", 0x2CEB0),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION I 2EBF0", 0x2EBF0),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION G 30000", 0x30000),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION H 31350", 0x31350),
            ("SUPPLEMENTARY PRIVATE USE AREA A F0000", 0xF0000),
            ("SUPPLEMENTARY PRIVATE USE AREA B 100000", 0x100000),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        for cp in [
            0x3400, 0x4DBF, 0x4E00, 0x9FFF, 0xAC00, 0xD7A3, 0xD800, 0xDB7F, 0xDB80, 0xDBFF, 0xDC00,
            0xDFFF, 0xE000, 0xF8FF, 0x17000, 0x187F7, 0x18D00, 0x18D08, 0x20000, 0x2A6DF, 0x2A700,
            0x2B739, 0x2B740, 0x2B81D, 0x2B820, 0x2CEA1, 0x2CEB0, 0x2EBE0, 0x2EBF0, 0x2EE5D,
            0x30000, 0x3134A, 0x31350, 0x323AF, 0xF0000, 0xFFFFD, 0x100000, 0x10FFFD,
        ] {
            let name = format!("{} {cp:X}", range_name(cp).unwrap());
            assert_eq!(code_point_of(&name), Some(cp), "{name}");
        }
        for cp in [
            0x378, 0xD7A4, 0x187F8, 0x18D09, 0x2EE5E, 0x323B0, 0xFFFFE, 0x10FFFF,
        ] {
            assert_eq!(range_name(cp), None);
        }
    }

    #[test]
    fn unicode_16_and_ligature_fold_names() {
        // Explicit names added in Unicode 16 (Java 25) resolve, as do
        // Yi syllables, whose Unicode names are algorithmic but which
        // Java spells out in full (unlike the block-plus-hex ranges).
        for (name, cp) in [
            ("FACE WITH BAGS UNDER EYES", 0x1FAE9),
            ("GARAY DIGIT ZERO", 0x10D40),
            ("YI SYLLABLE IT", 0xA000),
            // The remaining FB00..=FB06 ligature folds: \u{fb00} -> FF,
            // \u{fb03} -> FFI, \u{fb04} -> FFL, \u{fb06} -> ST.
            ("water bu\u{fb00}alo", 0x1F403),
            ("o\u{fb03}ce building", 0x1F3E2),
            ("wa\u{fb04}e", 0x1F9C7),
            ("black \u{fb06}ar", 0x2605),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Abbreviation aliases are not Java `getName` names, and
        // non-ASCII chars whose root-locale uppercase is not plain
        // ASCII (dotted capital I, fullwidth letters) never fold.
        for name in ["HT", "CR", "snowman\u{130}", "\u{ff53}nowman", ""] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
        // At and past the 176-byte bound: plain misses, never a panic
        // in the fold or the loose lookup.
        assert_eq!(code_point_of(&"\u{131}".repeat(88)), None);
        assert_eq!(code_point_of(&"\u{131}".repeat(89)), None);
    }

    #[test]
    fn control_length_dispatch_covers_every_control() {
        // Every control index sits in its own length bucket exactly
        // once, and resolves in lower case through the dispatch: a
        // bucket typo (wrong length arm, dropped or duplicated
        // index) fails here even for a control no literal above
        // names.
        for (index, name) in CONTROLS.iter().enumerate() {
            let bucket = control_indices_of_length(name.len());
            assert_eq!(bucket.iter().filter(|&&i| i == index).count(), 1, "{name}");
            let cp = if index < 32 { index } else { index + 95 } as u32;
            assert_eq!(code_point_of(&name.to_ascii_lowercase()), Some(cp), "{name}");
        }
        // The distinct-length buckets partition all 65 indices.
        let mut lengths: Vec<usize> = CONTROLS.iter().map(|name| name.len()).collect();
        lengths.sort_unstable();
        lengths.dedup();
        assert_eq!(
            lengths
                .iter()
                .map(|&len| control_indices_of_length(len).len())
                .sum::<usize>(),
            CONTROLS.len()
        );
        // Lengths no control name has dispatch to no comparisons,
        // and explicit names of those lengths still resolve past
        // the (empty) control table.
        for len in [1, 2, 5, 12, 23, 28, 34, 40, 88] {
            assert!(control_indices_of_length(len).is_empty(), "{len}");
        }
        assert_eq!(code_point_of("PILCROW SIGN"), Some(0xB6));
        assert_eq!(code_point_of("BOX DRAWINGS LIGHT HORIZONTAL"), Some(0x2500));
        // Same-length near misses of a control still miss, and the
        // explicit name sharing NULL's length still resolves.
        assert_eq!(code_point_of("NULX"), None);
        assert_eq!(code_point_of("BELL"), Some(0x1F514));
    }

    #[test]
    fn separator_structure_gate_keeps_mixed_runs_only() {
        // The mixed two-separator runs that occur in explicit names
        // still resolve: a word-initial hyphen and a hyphen before
        // a space (both Tibetan spellings, in either case). Single
        // spaces in control and range names are unaffected.
        for (name, cp) in [
            ("TIBETAN LETTER -A", 0x0F60),
            ("TIBETAN MARK BKA- SHOG YIG MGO", 0x0F0A),
            ("tibetan mark bka- shog yig mgo", 0x0F0A),
            ("TIBETAN MARK BSKA- SHOG GI MGO RGYAN", 0x0FD0),
            ("LINE FEED (LF)", 0x0A),
            ("PRIVATE USE AREA E000", 0xE000),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Doubled separators, separator runs longer than two and
        // trailing separators are not Java names in any class,
        // explicit, control, range or collision shaped alike.
        for name in [
            "BLACK   STAR",
            "BLACK--STAR",
            "BLACK - STAR",
            "BLACK- -STAR",
            "BLACK STAR-",
            "BLACK STAR -",
            "TIBETAN LETTER -",
            "TIBETAN MARK BKA-  SHOG YIG MGO",
            "TIBETAN MARK BKA-- SHOG YIG MGO",
            "LINE  FEED (LF)",
            "PRIVATE  USE AREA E000",
            "HANGUL JUNGSEONG  OE",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn misplaced_digit_gate_keeps_control_and_range_names() {
        // The only Java names with a digit right after a space are
        // the U+0084 control name and range names whose hex suffix
        // starts with a digit; both are matched before the gate,
        // in either case. Explicit digits in a later word, after a
        // hyphen or a letter, are unaffected.
        for (name, cp) in [
            ("LATIN 1 SUPPLEMENT 84", 0x84),
            ("latin 1 supplement 84", 0x84),
            ("TANGUT 17000", 0x17000),
            ("tangut 187f7", 0x187F7),
            ("CJK UNIFIED IDEOGRAPHS 4E00", 0x4E00),
            ("DIE FACE-1", 0x2680),
            ("die face-1", 0x2680),
            ("VARIATION SELECTOR-256", 0xE01EF),
            ("LINEAR B SYLLABLE B008 A", 0x10000),
            ("LINEAR A SIGN A100-102", 0x10647),
            ("TANGUT COMPONENT-001", 0x18800),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // A digit right after a space, or anywhere in the first
        // word, is not a Java name in any class, explicit,
        // control-shaped, range-shaped or collision-length alike:
        // a digit-bearing later word does not rescue a first-word
        // digit, and a lone digit-bearing word is never a name.
        for name in [
            "SNOWMAN 1",
            "BLACK STAR 2",
            "LATIN 1 SUPPLEMENT 85",
            "PRIVATE USE AREA 12345",
            "TANGUT 1700G",
            "HANGUL JUNGSEONG O1",
            "FACE-1",
            "face-1",
            "COMPONENT-001",
            "SNOWMAN1",
            "B008",
            "BLACK1 STAR",
            "LATIN1 SUPPLEMENT 84",
            "PRIVATE1 USE AREA E000",
            "HANGUL1 JUNGSEONG OE",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn range_length_gate_and_lazy_fold_boundaries() {
        // Range names at the gate's exact length bounds still
        // resolve: 12 chars (`TANGUT 17000`) and 40 chars
        // (`CJK UNIFIED IDEOGRAPHS EXTENSION B 20000`).
        for (name, cp) in [
            ("TANGUT 17000", 0x17000),
            ("CJK UNIFIED IDEOGRAPHS EXTENSION B 20000", 0x20000),
            // Explicit names just outside the range-length window
            // still resolve past the skipped range parse, including
            // ones ending in a hex letter: 11 chars ending `E`,
            // 41 chars ending in the single hex letter `E`, and a
            // short name whose last word is all hex letters.
            ("DIGIT THREE", 0x33),
            ("LATIN SMALL LETTER CLOSED REVERSED OPEN E", 0x25E),
            ("CAT FACE", 0x1F431),
            // Explicit names at the window's bounds, ending in a
            // hex letter, are not swallowed by the range parse.
            ("ARABIC COMMA", 0x60C),
            ("LATIN CAPITAL LETTER O WITH DOUBLE ACUTE", 0x150),
            // A foldable char at the very start (empty ASCII
            // prefix for the lazy folded form) and one after a
            // separator prefix both resolve.
            ("\u{17f}nowman", 0x2603),
            ("black \u{17f}tar", 0x2605),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Range-shaped names outside the length window or with a
        // hex suffix outside 4..=6 digits are plain misses, as is
        // an invalid non-ASCII char on either side of a foldable
        // one (before it, the lazy form is never built; after it,
        // the built prefix is discarded).
        for name in [
            "TANGUT 1700",
            "CJK UNIFIED IDEOGRAPHS EXTENSION B 200000",
            "PRIVATE USE AREA E00",
            "SUPPLEMENTARY PRIVATE USE AREA A F00000",
            "snowman\u{e9}",
            "\u{e9}\u{17f}nowman",
            "black \u{17f}tar\u{e9}",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn canonical_word_compare_keeps_strict_spelling() {
        // The word-by-word canonical comparison still resolves exact
        // names in any case, including the shapes whose canonical
        // parts are not plain words: a hyphen-digit suffix, a
        // word-initial hyphen (empty canonical word before it) and
        // a hyphen before a space.
        for (name, cp) in [
            ("black star", 0x2605),
            ("BlAcK sTaR", 0x2605),
            ("latin small letter a", 0x61),
            ("die face-1", 0x2680),
            ("tibetan letter -a", 0x0F60),
            ("tibetan mark bka- shog yig mgo", 0x0F0A),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // And it still misses every non-canonical spelling the loose
        // lookup can resolve or nearly resolve: a canonical name
        // that is only a prefix of the input (leftover input after
        // the last part), a truncated name (a part longer than the
        // remaining input), a separator dropped or moved, and an
        // alias shorter than the canonical name.
        for name in [
            "BLACK STARX",
            "SNOWMANX",
            "DIE FACE-12",
            "TIBETAN LETTER -AX",
            "BLACK STA",
            "SNOWMA",
            "BLACKSTAR",
            "BLACK-STAR",
            "TAB",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn hyphen_gate_skips_only_control_and_range_tables() {
        // Hyphen-bearing names skip the control and range tables
        // (neither class contains a hyphen), so every hyphenated
        // class that must still resolve is pinned here: explicit
        // names, a word-initial hyphen, a range-shaped explicit
        // name ending in hex, and the hyphenated loose-match
        // collision. The unhyphenated control and range names the
        // gate must not swallow are pinned alongside them.
        for (name, cp) in [
            ("DIE FACE-1", 0x2680),
            ("left-pointing magnifying glass", 0x1F50D),
            ("TIBETAN LETTER -A", 0x0F60),
            ("CJK COMPATIBILITY IDEOGRAPH-F900", 0xF900),
            ("HANGUL JUNGSEONG O-E", 0x1180),
            ("LINE FEED (LF)", 0x0A),
            ("LATIN 1 SUPPLEMENT 84", 0x84),
            ("PRIVATE USE AREA E000", 0xE000),
            ("TANGUT 17000", 0x17000),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // A hyphen inserted into a control or range name is not a
        // Java name in any class, however the tables are skipped.
        for name in [
            "LINE-FEED (LF)",
            "START-OF HEADING",
            "PRIVATE-USE AREA E000",
            "TANGUT-17000",
            "BLACK-STAR",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn hex_suffix_and_parenthesis_suffix_gates() {
        // Single-scan hex parse: digit-only, letter-led and
        // mixed-case suffixes resolve; a non-hex letter anywhere
        // in the suffix (first or last digit) is a plain miss, as
        // is a leading zero.
        for (name, cp) in [
            ("PRIVATE USE AREA F8FF", 0xF8FF),
            ("private use area e0Ff", 0xE0FF),
            ("TANGUT 187F7", 0x187F7),
            // Both parenthesis suffix widths resolve: ` (LF)`
            // (`(` four bytes from the end) and ` (NEL)` (five).
            ("FORM FEED (FF)", 0x0C),
            ("CARRIAGE RETURN (CR)", 0x0D),
            ("NEXT LINE (NEL)", 0x85),
            ("next line (nel)", 0x85),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        for name in [
            "PRIVATE USE AREA E00G",
            "PRIVATE USE AREA G000",
            "PRIVATE USE AREA 0E000",
            // Misplaced parentheses miss before the control
            // table: no opening parenthesis, text after the
            // closing one, a doubled opening parenthesis, a
            // suffix-shaped name that is not a control name, and
            // an over-long parenthesised suffix.
            "SNOWMAN)",
            "LINE FEED (LF)X",
            "LINE FEED ((LF)",
            "A (LF)",
            "LINE FEED (LFX)",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn shortest_name_and_collision_first_letter_gates() {
        // The shortest Java name resolves in either case; a single
        // char, plain or folded from `ı`/`ſ`, is a plain miss
        // before the scan and the loose lookup.
        assert_eq!(code_point_of("OX"), Some(0x1F402));
        assert_eq!(code_point_of("ox"), Some(0x1F402));
        for name in ["A", "z", "\u{131}", "\u{17f}"] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
        // Same-length explicit names that do not start with `H`
        // skip the collision comparisons and still resolve, an
        // `H`-starting one falls through them, and both collision
        // spellings still resolve through the gate.
        assert_eq!("BUSTS IN SILHOUETTE".len(), 19);
        assert_eq!("FACE WITH OPEN MOUTH".len(), 20);
        assert_eq!("HEAVY DIVISION SIGN".len(), 19);
        for (name, cp) in [
            ("BUSTS IN SILHOUETTE", 0x1F465),
            ("face with open mouth", 0x1F62E),
            ("HEAVY DIVISION SIGN", 0x2797),
            ("HANGUL JUNGSEONG OE", 0x116C),
            ("hangul jungseong o-e", 0x1180),
            // The bool-tracked separator gate keeps exactly the
            // mixed two-separator runs and nothing else.
            ("TIBETAN LETTER -A", 0x0F60),
            ("TIBETAN MARK BKA- SHOG YIG MGO", 0x0F0A),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        for name in [
            "HANGUL JUNGSEONG OEX",
            "BLACK--STAR",
            "BLACK - STAR",
            "BLACK STAR-",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn single_match_scan_and_range_gate_boundaries() {
        // Every byte class of the single-match scan still resolves
        // or misses as before: letters and spaces, a hyphen, a
        // digit in a later word, and a control parenthesis suffix.
        for (name, cp) in [
            ("SNOWMAN", 0x2603),
            ("black star", 0x2605),
            ("DIE FACE-1", 0x2680),
            ("LINE FEED (LF)", 0x0A),
            // Explicit hits on both sides of the U+3400 range
            // gate: below it the range match is skipped, at or
            // above it an explicit name outside every algorithmic
            // range still resolves.
            ("CJK COMPATIBILITY IDEOGRAPH-F900", 0xF900),
            ("GRINNING FACE", 0x1F600),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Bytes outside every class miss in the scan, and an
        // algorithmic-range name above the gate still misses
        // through the range match it now reaches.
        for name in [
            "BLACK+STAR",
            "BLACK_STAR",
            "BLACK\tSTAR",
            "BLACK\u{7f}STAR",
            "HANGUL SYLLABLE GA",
            "CJK UNIFIED IDEOGRAPH-4E00",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn structural_caps_and_parenthesis_position_gates() {
        // Names at each structural cap still resolve: 14 spaces
        // (the 88-char box-drawing name), 3 hyphens and 8 digits,
        // plus the letter-continuing separator shapes the new
        // digit gates must not swallow and both parenthesis
        // suffix widths.
        for (name, cp) in [
            (
                "BOX DRAWINGS LIGHT DIAGONAL UPPER CENTRE TO MIDDLE LEFT AND MIDDLE RIGHT TO LOWER CENTRE",
                0x1FBA8,
            ),
            ("MALAYALAM FRACTION ONE ONE-HUNDRED-AND-SIXTIETH", 0x0D58),
            ("open-circuit-output h-type symbol", 0x238F),
            ("BRAILLE PATTERN DOTS-12345678", 0x28FF),
            ("TIBETAN LETTER -A", 0x0F60),
            ("TIBETAN MARK BKA- SHOG YIG MGO", 0x0F0A),
            ("LINE FEED (LF)", 0x0A),
            ("NEXT LINE (NEL)", 0x85),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // One past each cap, a digit continuing a word-initial
        // hyphen, a space continuing a digit-hyphen, and a
        // parenthesis outside the control suffix shape are not
        // Java names in any class.
        for name in [
            "A B C D E F G H I J K L M N O P",
            "OPEN-CIRCUIT-OUTPUT-H-TYPE SYMBOL",
            "A-B-C-D-E",
            "BRAILLE PATTERN DOTS-123456789",
            "BLACK -1",
            "TIBETAN LETTER -1",
            "LINEAR A SIGN A100- VAS",
            "LINE (FEED (LF)",
            "LINE FEED(LF)",
            "SNOWMAN)X",
            "LINE FEED (LF))",
            "(SNOWMAN)",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn spaceless_length_gate_keeps_longest_spaceless_names() {
        // Spaceless names at the 14-char cap still resolve, in
        // either case and with hyphens, as does the longest
        // spaceless control; spaced names well past the cap are
        // unaffected in every class.
        for (name, cp) in [
            ("SESQUIQUADRATE", 0x26BC),
            ("sesquiquadrate", 0x26BC),
            ("BREAST-FEEDING", 0x1F931),
            ("JACK-O-LANTERN", 0x1F383),
            ("SUBSTITUTE", 0x1A),
            ("LEFT-POINTING MAGNIFYING GLASS", 0x1F50D),
            ("LINE FEED (LF)", 0x0A),
            ("PRIVATE USE AREA E000", 0xE000),
            ("HANGUL JUNGSEONG OE", 0x116C),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // One char past the cap, a spaceless name is not a Java
        // name in any class, however it is shaped: a capped name
        // extended, a hyphenated run-together, or a long spaceless
        // run ending in a hex digit (the shape that would have
        // reached the range split).
        for name in [
            "SESQUIQUADRATEX",
            "BREAST-FEEDINGX",
            "JACK-O-LANTERNX",
            "BLACKSTARBLACKSTAR",
            "LEFT-POINTINGXX",
            "ABCDEFGHIJKLMNE",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn control_first_letter_gate_keeps_every_control_initial() {
        // One control per initial in the gate's fourteen-letter
        // set, in lower case: a letter dropped from the set makes
        // its control miss here (the sole-M, sole-F, sole-H,
        // sole-O and sole-R controls included).
        for (name, cp) in [
            ("acknowledge", 0x06),
            ("bel", 0x07),
            ("cancel", 0x18),
            ("delete", 0x7F),
            ("enquiry", 0x05),
            ("form feed (ff)", 0x0C),
            ("high octet preset", 0x81),
            ("information separator one", 0x1F),
            ("line feed (lf)", 0x0A),
            ("message waiting", 0x95),
            ("null", 0x00),
            ("operating system command", 0x9D),
            ("padding character", 0x80),
            ("reverse line feed", 0x8D),
            ("substitute", 0x1A),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Explicit names starting with a letter no control starts
        // with, at lengths whose control bucket is non-empty, skip
        // the bucket and still resolve in either case.
        assert_eq!("TIBETAN LETTER A".len(), 16);
        assert_eq!("GRINNING FACE".len(), 13);
        assert_eq!("KANGAROO".len(), 8);
        for (name, cp) in [
            ("TIBETAN LETTER A", 0x0F68),
            ("grinning face", 0x1F600),
            ("WATER BUFFALO", 0x1F403),
            ("kangaroo", 0x1F998),
            ("TURKEY", 0x1F983),
            ("violin", 0x1F3BB),
            ("GIRAFFE", 0x1F992),
            ("jellyfish", 0x1FABC),
        ] {
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Near misses on both sides of the gate still miss: a
        // control-shaped name whose initial was changed to a
        // letter outside the set, and explicit-shaped names
        // starting outside the set at bucket lengths.
        for name in [
            "XESSAGE WAITING",
            "GUBSTITUTE",
            "TIBETAN LETTER X",
            "GRINNING FACX",
            "WATER BUFFALX",
            "KANGAROX",
            "TURKEX",
            "VIOLIX",
            "GIRAFFX",
            "JELLYFISX",
        ] {
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }

    #[test]
    fn thirteen_space_gate_keeps_twelve_and_fourteen_space_names() {
        // Explicit names on both sides of the thirteen-space gap
        // still resolve, in either case: twelve spaces (the
        // Arabic ligature names) and fourteen (the 88-char
        // box-drawing names). The space counts are pinned so a
        // respelled literal cannot silently move a case across
        // the gate.
        for (name, cp, spaces) in [
            (
                "ARABIC LIGATURE UIGHUR KIRGHIZ YEH WITH HAMZA ABOVE WITH ALEF MAKSURA ISOLATED FORM",
                0xFBF9,
                12,
            ),
            (
                "arabic ligature uighur kirghiz yeh with hamza above with alef maksura final form",
                0xFBFA,
                12,
            ),
            (
                "BOX DRAWINGS LIGHT DIAGONAL UPPER CENTRE TO MIDDLE LEFT AND MIDDLE RIGHT TO LOWER CENTRE",
                0x1FBA8,
                14,
            ),
            (
                "box drawings light diagonal upper centre to middle right and middle left to lower centre",
                0x1FBA9,
                14,
            ),
        ] {
            assert_eq!(name.matches(' ').count(), spaces, "{name}");
            assert_eq!(code_point_of(name), Some(cp), "{name}");
        }
        // Exactly thirteen spaces is not a Java name in any class:
        // a fourteen-space name with a word dropped, a
        // twelve-space name with a word added, a run of
        // single-letter words, and a range-shaped hex ending.
        for name in [
            "BOX DRAWINGS LIGHT DIAGONAL UPPER CENTRE TO MIDDLE LEFT MIDDLE RIGHT TO LOWER CENTRE",
            "ARABIC LIGATURE UIGHUR KIRGHIZ YEH WITH HAMZA ABOVE WITH ALEF MAKSURA ISOLATED FORM X",
            "A B C D E F G H I J K L M N",
            "A B C D E F G H I J K L PRIVATE E000",
        ] {
            assert_eq!(name.matches(' ').count(), 13, "{name}");
            assert_eq!(code_point_of(name), None, "{name}");
        }
    }
}

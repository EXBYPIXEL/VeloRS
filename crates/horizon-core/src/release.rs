//! Which velors release this build is, harmonized from Horizon's
//! release naming to the Bedrock server. Not Minecraft's version:
//! that is `crate::version` (Java) / `config::MINECRAFT_VERSION`
//! (Bedrock 1.21.50), and this module never feeds the Bedrock wire.
//!
//! Production caller: `config::SOFTWARE_VERSION` in the server
//! crate, via [`version_or`] with the server package version as the
//! source-build fallback, so `--help`, the banner, the console
//! `version` command, the status JSON, crash reports and the
//! rendered `server.properties` header all report the stamped
//! release. [`nightly_label`] reaches `--version` and crash
//! reports through `config::software_version_label`, and in-game
//! `/version` through the command snapshot's `software_version`,
//! which the server crate fills with the software name plus that
//! same label — no bare-name duplicate remains. The StartGame
//! game-version string on the Bedrock wire is Minecraft's
//! version (`config::MINECRAFT_VERSION`, written by the packet
//! builder directly), never this release or the bare software
//! name: `WorldState` carries no software-version field.
//! Horizon's launcher-only installer name (`nightly_version`) and
//! its crate-version `VERSION` constant were dropped in the
//! harmonization: velors has no launcher, and horizon-core's own
//! Cargo version (0.1.0) is not the velors version — the fallback
//! must come from the server package, never from this crate.

/// The release's version (`0.2.3`, no `v`): a release build sets
/// `VELORS_VERSION` from its tag, so there are no version-bump
/// commits. None for a build from source.
const RELEASE: Option<&str> = release_stamp(option_env!("VELORS_VERSION"));

/// A build-time stamp normalized, plus a tag's leading `v` dropped
/// (`v0.2.3` is the
/// tag, `0.2.3` the version): CI stamping the raw tag must not leak
/// the `v` into every version output. Only `v`/`V` before a digit
/// or a `snapshot-<date>` stamp is dropped, so `snapshot-<date>`
/// itself and any other word pass through.
/// A stamp is one token: it ends at the first interior whitespace
/// or control byte, so a malformed stamp (`0.2.3\nkey=value`, an
/// ANSI escape) cannot break out of the `server.properties` header
/// comment, the banner, or the status JSON it is printed into. A
/// stamp that is nothing but such bytes is no stamp at all.
/// Unicode whitespace and invisibles count too: every space
/// `char::is_whitespace` names (no-break, ogham, en/em, narrow
/// no-break, medium mathematical and ideographic included), BOM,
/// zero-width space/joiner/mark, word joiner, soft hyphen,
/// line/paragraph separator, bidi override/isolate, C1 control,
/// Unicode tag character (invisible ASCII) and the whole reserved
/// default-ignorable block around the tags and variation-selector
/// supplement (`U+E0000..=U+E0FFF`), variation selector,
/// combining grapheme joiner, Hangul/halfwidth filler, Mongolian
/// vowel separator and free variation selectors, braille blank,
/// Egyptian hieroglyph full/half blank, musical null notehead,
/// interlinear annotation mark, default-ignorable specials,
/// shorthand/musical format control, the combining joiner,
/// subjoiner, conjoiner, mirror, filler and selector marks
/// (which render as nothing alone and only shape a neighbour),
/// the remaining Unicode
/// format characters (`Cf`: the Arabic/Syriac/Kaithi prepended
/// marks and the Egyptian hieroglyph format controls), a
/// private-use code point (`U+E000..=U+F8FF` and the two
/// supplementary private-use planes, which have no standard
/// glyph — blank/tofu in most fonts, an arbitrary icon in
/// icon fonts), or Unicode noncharacter
/// (U+FDD0..=U+FDEF and every plane's U+*FFFE/U+*FFFF, never
/// interchange text and blank/tofu in most fonts)
/// is not version text and must not reach the banner,
/// properties header or status JSON either (a separator would
/// break the header comment's line as surely as `\n`).
const fn release_stamp(value: Option<&str>) -> Option<&str> {
    let Some(value) = value else {
        return None;
    };
    // No `non_blank` pre-trim: the leading skip below already
    // covers its ASCII-whitespace run (interleaved with
    // invisibles), and the token scan stops at trailing
    // whitespace itself, so pre-trimming only rescanned both
    // ends of every stamp.
    let bytes = value.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        // Every invisible sequence leads with a byte >= 0xC2, so
        // ASCII and UTF-8 continuation bytes skip the table match.
        let skip = if bytes[start] >= 0xC2 {
            invisible_len(bytes, start)
        } else {
            0
        };
        if skip > 0 {
            start += skip;
        } else if matches!(bytes[start], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
            // ASCII whitespace interleaved with leading invisibles
            // (a BOM then a space from CI) is still just leading
            // whitespace: without this the combination was rejected
            // whole while either kind alone was accepted.
            start += 1;
        } else {
            break;
        }
    }
    let mut end = start;
    while end < bytes.len()
        && bytes[end] > b' '
        && bytes[end] != 0x7F
        && (bytes[end] < 0xC2 || invisible_len(bytes, end) == 0)
    {
        end += 1;
    }
    if end == start {
        return None;
    }
    let value = value.split_at(start).1.split_at(end - start).0;
    let bytes = value.as_bytes();
    if bytes.len() > 1
        && (bytes[0] == b'v' || bytes[0] == b'V')
        && ((bytes[1] >= b'0' && bytes[1] <= b'9')
            || snapshot_tag(value.split_at(1).1.as_bytes()))
    {
        Some(value.split_at(1).1)
    } else {
        Some(value)
    }
}

/// Whether `bytes` is a snapshot stamp (`snapshot-<date>`, any
/// case): the prefix plus a visible alphanumeric date start, so
/// a bare `snapshot-` is not one. The single definition both
/// `release_stamp` (dropping a tag's `v` before it) and `kind`
/// (naming the build) go through, so the two cannot drift apart:
/// a stamp `kind` calls Snapshot must not keep its tag `v` in
/// the version output.
const fn snapshot_tag(bytes: &[u8]) -> bool {
    if bytes.len() <= "snapshot-".len()
        || !bytes["snapshot-".len()].is_ascii_alphanumeric()
    {
        return false;
    }
    let mut i = 0;
    while i < "snapshot-".len() {
        let byte = if bytes[i] >= b'A' && bytes[i] <= b'Z' {
            bytes[i] + (b'a' - b'A')
        } else {
            bytes[i]
        };
        if byte != b"snapshot-"[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Length of the Unicode whitespace/invisible/control sequence at
/// `i`, or 0: NBSP, soft hyphen and the C1 controls (`C2 80..=9F`,
/// `C2 A0`, `C2 AD`), the Arabic letter mark (`D8 9C`) and the
/// remaining `Cf` format characters not named elsewhere below —
/// the Arabic prepended marks (`D8 80..=85`, `DB 9D`,
/// `E0 A2 90..=91`, `E0 A3 A2`), the Syriac abbreviation mark
/// (`DC 8F`), the Kaithi number signs (`F0 91 82 BD`,
/// `F0 91 83 8D`), the Egyptian hieroglyph format controls
/// (`F0 93 90 B0..=BF`) and the blank hieroglyphs beside them
/// (`F0 93 91 81/82`, full/half blank) — the ogham
/// space mark (`E1 9A 80`), the Tifinagh consonant joiner
/// (`E2 B5 BF`), the en/em spaces, zero-width
/// space/joiners/marks, line/paragraph separators, bidi
/// overrides/isolates and narrow no-break space (`E2 80 ..`), the
/// medium mathematical space and the whole `U+2060..=U+206F`
/// format block — word joiner, invisible operators/plus,
/// isolates and the deprecated format controls (`E2 81 ..`), the
/// ideographic space (`E3 80 80`),
/// BOM, the combining grapheme joiner (`CD 8F`), the Hangul
/// fillers, Khmer inherent vowels and the Mongolian vowel
/// separator and free variation selectors (`E1 ..`), the braille
/// blank (`E2 A0 80`), the Hangul filler
/// (`E3 85 A4`), variation selectors, the halfwidth Hangul filler,
/// the default-ignorable specials and interlinear annotation
/// marks (`EF ..`), the shorthand and musical format controls
/// and the musical null notehead beside them (`F0 9B B2 ..`,
/// `F0 9D 85 ..`), the combining joiner,
/// subjoiner, conjoiner, mirror, filler and selector marks
/// (`F0 91 81 BF`, `F0 91 A9 87`, `F0 91 AA 99`,
/// `F0 91 BD 82`, `F0 93 91 80`, `F0 96 BF A4`,
/// `F0 9B B2 9D`), and the four-byte
/// `U+E0000..=U+E0FFF` block (`F3 A0 ..`) — language tag, tag
/// characters (invisible ASCII), variation selector supplement
/// and the reserved code points around them, which Unicode
/// classifies default-ignorable as one range — and the noncharacters
/// (`EF B7 90..=AF`, `EF BF BE/BF`, and the plane-ending
/// `F0..=F4 8F/9F/AF/BF BF BE/BF`), and the private-use areas
/// (`EE ..` and `EF 80..=A3 ..` for `U+E000..=U+F8FF`,
/// `F3 B0..=BF ..` and `F4 ..` for the supplementary planes
/// `U+F0000..=U+FFFFD`/`U+100000..=U+10FFFD`, whose plane-ending
/// noncharacters those ranges already include). With the ASCII
/// whitespace/control checks at the call
/// sites that is every `char::is_whitespace` char, so a stamp
/// cannot smuggle a second token past a Unicode space. The
/// single definition of "invisible" for this module: `release_stamp` and `label` both go
/// through it, so the two outputs cannot drift apart.
/// Byte-wise so `release_stamp` stays `const`; every sequence is a
/// whole char, so cuts at its edges land on char boundaries.
const fn invisible_len(bytes: &[u8], i: usize) -> usize {
    match bytes[i] {
        0xC2 if i + 1 < bytes.len()
            && (bytes[i + 1] <= 0x9F || matches!(bytes[i + 1], 0xA0 | 0xAD)) =>
        {
            2
        }
        0xCD if i + 1 < bytes.len() && bytes[i + 1] == 0x8F => 2,
        // U+0600..=U+0605 and U+061C (Arabic format marks).
        0xD8 if i + 1 < bytes.len()
            && matches!(bytes[i + 1], 0x80..=0x85 | 0x9C) =>
        {
            2
        }
        // U+06DD (Arabic end of ayah) and U+070F (Syriac
        // abbreviation mark).
        0xDB if i + 1 < bytes.len() && bytes[i + 1] == 0x9D => 2,
        0xDC if i + 1 < bytes.len() && bytes[i + 1] == 0x8F => 2,
        // U+0890..=U+0891 and U+08E2 (Arabic format marks).
        0xE0 if i + 2 < bytes.len()
            && ((bytes[i + 1] == 0xA2
                && matches!(bytes[i + 2], 0x90 | 0x91))
                || (bytes[i + 1] == 0xA3 && bytes[i + 2] == 0xA2)) =>
        {
            3
        }
        0xE1 if i + 2 < bytes.len()
            && ((bytes[i + 1] == 0x85 && matches!(bytes[i + 2], 0x9F | 0xA0))
                || (bytes[i + 1] == 0x9A && bytes[i + 2] == 0x80)
                || (bytes[i + 1] == 0x9E && matches!(bytes[i + 2], 0xB4 | 0xB5))
                || (bytes[i + 1] == 0xA0 && matches!(bytes[i + 2], 0x8B..=0x8F))) =>
        {
            3
        }
        0xE2 if i + 2 < bytes.len()
            && ((bytes[i + 1] == 0x80
                && matches!(bytes[i + 2], 0x80..=0x8F | 0xA8 | 0xA9 | 0xAA..=0xAF))
                || (bytes[i + 1] == 0x81
                    && matches!(bytes[i + 2], 0x9F | 0xA0..=0xAF))
                || (bytes[i + 1] == 0xA0 && bytes[i + 2] == 0x80)
                // U+2D7F (Tifinagh consonant joiner): a combining
                // format mark, invisible alone like U+034F.
                || (bytes[i + 1] == 0xB5 && bytes[i + 2] == 0xBF)) =>
        {
            3
        }
        0xE3 if i + 2 < bytes.len()
            && ((bytes[i + 1] == 0x80 && bytes[i + 2] == 0x80)
                || (bytes[i + 1] == 0x85 && bytes[i + 2] == 0xA4)) =>
        {
            3
        }
        // U+E000..=U+EFFF, the first half of the BMP private-use
        // area: no standard glyph, so blank/tofu or an arbitrary
        // icon-font glyph, never version text.
        0xEE if i + 2 < bytes.len() => 3,
        0xEF if i + 2 < bytes.len()
            && (matches!(bytes[i + 1], 0x80..=0xA3)
                || (bytes[i + 1] == 0xB7 && matches!(bytes[i + 2], 0x90..=0xAF))
                || (bytes[i + 1] == 0xB8 && matches!(bytes[i + 2], 0x80..=0x8F))
                || (bytes[i + 1] == 0xBB && bytes[i + 2] == 0xBF)
                || (bytes[i + 1] == 0xBE && bytes[i + 2] == 0xA0)
                || (bytes[i + 1] == 0xBF
                    && matches!(bytes[i + 2], 0xB0..=0xBB | 0xBE | 0xBF))) =>
        {
            3
        }
        // U+110BD and U+110CD (Kaithi number signs),
        // U+13430..=U+1343F (Egyptian hieroglyph format
        // controls), U+1BCA0..=U+1BCA3 (shorthand format
        // controls) and U+1D173..=U+1D17A (musical format
        // controls): the four-byte `Cf` ranges, plus
        // U+13441/U+13442, the full/half blank hieroglyphs
        // right after the Egyptian format controls,
        // U+1D159 (musical null notehead: no visible glyph, an
        // NBSP-like base for combining stems/flags, sitting
        // just before the musical format controls in the last
        // sub-arm below), and the
        // combining format marks that render as nothing alone
        // and only shape a neighbour, like the combining
        // grapheme joiner and variation selectors above:
        // U+1107F (Brahmi number joiner), U+11A47/U+11A99
        // (Zanabazar/Soyombo subjoiners), U+11F42 (Kawi
        // conjoiner), U+13440 (Egyptian hieroglyph mirror,
        // the hole between the format controls and the
        // blanks), U+16FE4 (Khitan small script filler) and
        // U+1BC9D (Duployan thick letter selector, right
        // before the shorthand format controls).
        0xF0 if i + 3 < bytes.len()
            && ((bytes[i + 1] == 0x91
                && ((bytes[i + 2] == 0x81 && bytes[i + 3] == 0xBF)
                    || (bytes[i + 2] == 0x82 && bytes[i + 3] == 0xBD)
                    || (bytes[i + 2] == 0x83 && bytes[i + 3] == 0x8D)
                    || (bytes[i + 2] == 0xA9 && bytes[i + 3] == 0x87)
                    || (bytes[i + 2] == 0xAA && bytes[i + 3] == 0x99)
                    || (bytes[i + 2] == 0xBD && bytes[i + 3] == 0x82)))
                || (bytes[i + 1] == 0x93
                    && bytes[i + 2] == 0x90
                    && matches!(bytes[i + 3], 0xB0..=0xBF))
                || (bytes[i + 1] == 0x93
                    && bytes[i + 2] == 0x91
                    && matches!(bytes[i + 3], 0x80..=0x82))
                || (bytes[i + 1] == 0x96
                    && bytes[i + 2] == 0xBF
                    && bytes[i + 3] == 0xA4)
                || (bytes[i + 1] == 0x9B
                    && bytes[i + 2] == 0xB2
                    && matches!(bytes[i + 3], 0x9D | 0xA0..=0xA3))
                || (bytes[i + 1] == 0x9D
                    && bytes[i + 2] == 0x85
                    && matches!(bytes[i + 3], 0x99 | 0xB3..=0xBA))) =>
        {
            4
        }
        // U+E0000..=U+E0FFF as one range: U+E0001 (language tag),
        // U+E0020..=U+E007F (tag chars) and U+E0100..=U+E01EF
        // (variation selector supplement), plus the reserved
        // code points between and around them (U+E0000,
        // U+E0002..=U+E001F, U+E0080..=U+E00FF,
        // U+E01F0..=U+E0FFF). Unicode's
        // Default_Ignorable_Code_Point covers the whole block,
        // so the reserved points render as nothing exactly like
        // the assigned ones and must not pass either; matching
        // the block whole is also fewer branches than enumerating
        // the assigned sub-ranges. The second byte `A0` alone
        // delimits the block (`U+E1000` starts `F3 A1`); `B0..=BF`
        // beside it is the supplementary private-use plane
        // `U+F0000..=U+FFFFD` plus its ending noncharacters.
        0xF3 if i + 3 < bytes.len()
            && matches!(bytes[i + 1], 0xA0 | 0xB0..=0xBF)
            && matches!(bytes[i + 2], 0x80..=0xBF) =>
        {
            4
        }
        // U+100000..=U+10FFFF: the second supplementary
        // private-use plane (`U+100000..=U+10FFFD`) plus its
        // ending noncharacters, which the arm below also names.
        0xF4 if i + 3 < bytes.len()
            && matches!(bytes[i + 1], 0x80..=0x8F) =>
        {
            4
        }
        // Plane-ending noncharacters U+*FFFE/U+*FFFF: the low
        // sixteen bits are all ones but the last, so the second
        // byte ends in `1111` and the last two are `BF BE/BF`.
        // (Overlong spellings of U+FFFE/U+FFFF cannot occur in a
        // valid `&str`, so matching them too is harmless.)
        0xF0..=0xF4 if i + 3 < bytes.len()
            && matches!(bytes[i + 1], 0x8F | 0x9F | 0xAF | 0xBF)
            && bytes[i + 2] == 0xBF
            && matches!(bytes[i + 3], 0xBE | 0xBF) =>
        {
            4
        }
        _ => 0,
    }
}

/// A build-time env value with surrounding ASCII whitespace removed, or None when nothing but
/// whitespace was set: a blank `VELORS_VERSION`/`VELORS_NIGHTLY` (a stray space or newline
/// from CI) is a build from source, not a version named `" "`.
const fn non_blank(value: Option<&str>) -> Option<&str> {
    let Some(value) = value else {
        return None;
    };
    let bytes = value.as_bytes();
    let mut start = 0;
    while start < bytes.len()
        && matches!(bytes[start], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
    {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start
        && matches!(bytes[end - 1], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
    {
        end -= 1;
    }
    if start == end {
        None
    } else {
        // ASCII whitespace is one byte, so both cuts land on char boundaries.
        Some(value.split_at(start).1.split_at(end - start).0)
    }
}

/// The release stamp, or `fallback` (the server package's Cargo.toml
/// version) for a build from source: what `--version`, user agents
/// and reports say. The fallback is a parameter, not this crate's
/// `CARGO_PKG_VERSION`, so the reported version is always velors'.
/// It goes through the same stamp normalization, so a fallback
/// carrying a tag `v` or stray whitespace cannot leak either; a
/// blank fallback passes through untouched rather than inventing
/// a version. A fallback normalization rejects outright (a
/// leading control byte, invisible-only) yields empty instead:
/// returning it untouched would leak exactly the bytes
/// `release_stamp` refused into the banner, properties header
/// and status JSON.
pub const fn version_or(fallback: &'static str) -> &'static str {
    version_from(RELEASE, fallback)
}

/// [`version_or`] over an explicit release stamp, so the
/// fallback rules are testable whether or not this build was
/// stamped.
const fn version_from(
    release: Option<&'static str>,
    fallback: &'static str,
) -> &'static str {
    match release {
        Some(version) => version,
        None => match release_stamp(Some(fallback)) {
            Some(version) => version,
            // `non_blank` is None only for an empty or
            // ASCII-whitespace-only fallback: that blank passes
            // through, anything else was rejected for its bytes.
            None => match non_blank(Some(fallback)) {
                None => fallback,
                Some(_) => "",
            },
        },
    }
}

/// A nightly's date and commit (`2026-12-17 0c02067`): a nightly
/// build sets `VELORS_NIGHTLY`, and a snapshot the same way, with
/// `VELORS_VERSION` set to `snapshot-<date>`. None for a release
/// or a build from source.
const NIGHTLY: Option<&str> = non_blank(option_env!("VELORS_NIGHTLY"));

/// How a nightly or a snapshot names itself where operators read
/// it, so their reports say which build they come from:
/// `Nightly 2026-12-17 · 0c02067`, `Snapshot 2026-12-17 · 0c02067`.
/// None for any other build.
pub fn nightly_label() -> Option<String> {
    label_for(RELEASE, NIGHTLY)
}

/// [`nightly_label`] over explicit stamps, Horizon's `kind`
/// semantics copied as-is: nightly metadata present means this is
/// a nightly-channel build — `Snapshot` when `VELORS_VERSION` was
/// stamped `snapshot-<date>`, else `Nightly` — whatever else the
/// release stamp says. Only the nightly workflow sets
/// `VELORS_NIGHTLY`, so its presence, not the release stamp, is
/// the channel signal; no local release-wins override.
fn label_for(release: Option<&str>, nightly: Option<&str>) -> Option<String> {
    nightly.and_then(|nightly| label(kind(release), nightly))
}

/// Which nightly-channel build this is: `Snapshot` when it was
/// built as one (`VELORS_VERSION` stamped `snapshot-<date>`),
/// else `Nightly`.
fn kind(release: Option<&str>) -> &'static str {
    // Case-insensitive and `v`-tolerant like `release_stamp`: a CI
    // stamp of `Snapshot-<date>`/`vsnapshot-<date>` is still a
    // snapshot, and a bare `snapshot-` with no date is not.
    let snapshot = release.is_some_and(|version| {
        let version = version
            .strip_prefix(['v', 'V'])
            .unwrap_or(version);
        snapshot_tag(version.as_bytes())
    });
    if snapshot {
        "Snapshot"
    } else {
        "Nightly"
    }
}

fn label(kind: &str, nightly: &str) -> Option<String> {
    // Control bytes inside a token (an ANSI escape in the commit
    // field) must not reach `--version`/crash reports either, and
    // neither may the invisibles `invisible_len` names: they would
    // spoof the printed label invisibly. Whitespace controls and
    // the separator invisibles (NEL, NBSP, the Unicode spaces,
    // line/paragraph separator) become a plain space instead of
    // vanishing, so a tab- or separator-joined date/commit stays
    // two tokens rather
    // than gluing into one. A stamp with no visible token at all
    // (blank, NBSP- or control-only) is no nightly metadata, so the
    // caller falls back to the version instead of printing a bare
    // `Nightly`.
    let bytes = nightly.as_bytes();
    // Fast path for the stamp CI actually emits: printable ASCII
    // tokens joined by single spaces, nothing to clean. Build it
    // with slice copies in one exact allocation, widening only
    // the first space to ` \u{b7} `, instead of classifying and
    // pushing every byte in the general path below. Anything
    // else (controls, invisibles, doubled/edge spaces,
    // non-ASCII) falls through to that path unchanged.
    let mut first_space = None;
    let mut prev_space = true;
    let mut clean = !bytes.is_empty();
    for (idx, &byte) in bytes.iter().enumerate() {
        if byte == b' ' {
            if prev_space {
                clean = false;
                break;
            }
            prev_space = true;
            if first_space.is_none() {
                first_space = Some(idx);
            }
        } else if (0x21..=0x7E).contains(&byte) {
            prev_space = false;
        } else {
            clean = false;
            break;
        }
    }
    if clean && !prev_space {
        // ` \u{b7} ` is 4 bytes replacing the 1-byte first space.
        let widened = if first_space.is_some() { 3 } else { 0 };
        let mut out = String::with_capacity(kind.len() + 1 + nightly.len() + widened);
        out.push_str(kind);
        out.push(' ');
        match first_space {
            Some(idx) => {
                out.push_str(&nightly[..idx]);
                out.push_str(" \u{b7} ");
                out.push_str(&nightly[idx + 1..]);
            }
            None => out.push_str(nightly),
        }
        return Some(out);
    }
    // General path, one pass into the output buffer itself: the
    // old shape first built a cleaned copy, converted it to a
    // String, re-scanned it with `split_whitespace`, then built
    // a second String re-joining the tokens (two allocations,
    // three passes). Token boundaries are known while cleaning,
    // so emit them directly: a separator (space, whitespace
    // control, separator invisible) ends the current token and
    // runs of separators collapse, while a removed control or
    // invisible does not, so it glues its neighbours exactly as
    // deleting it from the cleaned copy did. Every Unicode
    // whitespace char is a separator here, so no whitespace can
    // survive into a token and this matches the old
    // `split_whitespace` tokens. Capacity is the same upper
    // bound as before (kind, a space, the tokens, and the 3
    // extra bytes ` \u{b7} ` adds over a plain space), so the
    // single allocation never reallocates.
    let mut out = Vec::with_capacity(kind.len() + 4 + bytes.len());
    out.extend_from_slice(kind.as_bytes());
    out.push(b' ');
    let mut tokens = 0usize;
    let mut in_token = false;
    let mut i = 0;
    while i < bytes.len() {
        let skip = if bytes[i] >= 0xC2 {
            invisible_len(bytes, i)
        } else {
            0
        };
        if skip > 0 {
            if matches!(
                &bytes[i..i + skip],
                &[0xC2, 0x85]
                    | &[0xC2, 0xA0]
                    | &[0xE1, 0x9A, 0x80]
                    | &[0xE2, 0x80, 0x80..=0x8A]
                    | &[0xE2, 0x80, 0xA8]
                    | &[0xE2, 0x80, 0xA9]
                    | &[0xE2, 0x80, 0xAF]
                    | &[0xE1, 0x85, 0x9F]
                    | &[0xE1, 0x85, 0xA0]
                    | &[0xE1, 0xA0, 0x8E]
                    | &[0xE2, 0x81, 0x9F]
                    | &[0xE2, 0xA0, 0x80]
                    | &[0xE3, 0x80, 0x80]
                    | &[0xE3, 0x85, 0xA4]
                    | &[0xEF, 0xBE, 0xA0]
                    | &[0xF0, 0x93, 0x91, 0x81 | 0x82]
                    | &[0xF0, 0x9D, 0x85, 0x99]
            ) {
                in_token = false;
            }
            i += skip;
            continue;
        }
        let byte = bytes[i];
        if byte == b' '
            || matches!(byte, b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
        {
            in_token = false;
            i += 1;
            continue;
        }
        if byte < b' ' || byte == 0x7F {
            // A removed control glues, like a removed invisible.
            i += 1;
            continue;
        }
        if !in_token {
            if tokens == 1 {
                out.extend_from_slice(" \u{b7} ".as_bytes());
            } else if tokens > 1 {
                out.push(b' ');
            }
            tokens += 1;
            in_token = true;
        }
        out.push(byte);
        i += 1;
    }
    if tokens == 0 {
        return None;
    }
    // Only whole chars (invisible sequences, ASCII controls) were
    // cut from a valid `&str` and the rest copied byte for byte,
    // so this cannot actually fail; the fallback just yields no
    // label rather than panicking.
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_nightly_names_its_date_and_commit() {
        assert_eq!(
            super::label("Nightly", "2026-12-17 0c02067"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17"),
            Some("Nightly 2026-12-17".to_owned())
        );
        // Extra clean tokens stay space-joined after the commit.
        assert_eq!(
            super::label("Nightly", "2026-12-17 0c02067 dirty"),
            Some("Nightly 2026-12-17 \u{b7} 0c02067 dirty".to_owned())
        );
        // Dirty stamps take the cleaning path: extra tokens past
        // the commit stay space-joined there too, and a lone
        // dirty token gets no separator.
        assert_eq!(
            super::label("Nightly", "2026-12-17\t0c02067 dirty extra"),
            Some("Nightly 2026-12-17 \u{b7} 0c02067 dirty extra".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "\t2026-12-17\u{202e}"),
            Some("Nightly 2026-12-17".to_owned())
        );
        // Doubled/trailing whitespace from CI must not leak into the label.
        assert_eq!(
            super::label("Nightly", " 2026-12-17  0c02067 "),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17 "),
            Some("Nightly 2026-12-17".to_owned())
        );
        assert_eq!(
            super::nightly_label(),
            super::label_for(super::RELEASE, super::NIGHTLY)
        );
    }

    #[test]
    fn a_dirty_label_keeps_its_token_boundaries() {
        // The general path emits tokens while cleaning instead of
        // re-splitting a cleaned copy: separator runs collapse
        // (only the date/commit gap widens to ` · `), removed
        // controls/invisibles glue their neighbours, and a
        // removed invisible between separators starts no token.
        assert_eq!(
            super::label(
                "Nightly",
                "\u{feff} 2026-12-17\u{a0}\u{202e}0c02067\u{200b}dirty\t\textra\u{1b} "
            ),
            Some("Nightly 2026-12-17 \u{b7} 0c02067dirty extra".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17 0c02067\u{3000}\u{2028} dirty"),
            Some("Nightly 2026-12-17 \u{b7} 0c02067 dirty".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17 \u{feff} 0c\u{1b}\u{7f}02067"),
            Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
        );
        // A lone dirty token gets no separator, visible non-ASCII
        // survives byte for byte, and separator/removed-only
        // stamps are still no label at all.
        assert_eq!(
            super::label("Nightly", "\u{3000}2026-12-17\u{a0}"),
            Some("Nightly 2026-12-17".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17\u{a0}caf\u{e9}\u{200b}dirty"),
            Some("Nightly 2026-12-17 \u{b7} caf\u{e9}dirty".to_owned())
        );
        assert_eq!(super::label("Nightly", "\u{a0}\u{feff}\t\u{1b}"), None);
    }

    #[test]
    fn a_snapshot_names_itself_a_snapshot() {
        assert_eq!(
            super::label_for(Some("snapshot-2026-12-17"), Some("2026-12-17 0c02067")),
            Some("Snapshot 2026-12-17 · 0c02067".to_owned())
        );
        assert_eq!(
            super::label_for(None, Some("2026-12-17 0c02067")),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        // No nightly metadata, no label: the caller falls back to
        // the stamped (snapshot) version itself.
        assert_eq!(super::label_for(Some("snapshot-2026-12-17"), None), None);
        assert_eq!(super::label_for(None, None), None);
    }

    #[test]
    fn nightly_metadata_is_the_channel_signal() {
        // Horizon's kind(): only a snapshot stamp names itself
        // Snapshot; any other stamp (or none) with nightly
        // metadata is a Nightly, release stamp included.
        assert_eq!(super::kind(Some("snapshot-2026-12-17")), "Snapshot");
        assert_eq!(super::kind(Some("nightly-2026-12-17")), "Nightly");
        assert_eq!(super::kind(Some("0.2.3")), "Nightly");
        assert_eq!(super::kind(None), "Nightly");
        assert_eq!(super::kind(Some("Snapshot-2026-12-17")), "Snapshot");
        assert_eq!(super::kind(Some("vsnapshot-2026-12-17")), "Snapshot");
        assert_eq!(super::kind(Some("snapshot-")), "Nightly");
        assert_eq!(
            super::label("Nightly", "2026-12-17 \u{1b}[31m0c02067"),
            Some("Nightly 2026-12-17 · [31m0c02067".to_owned())
        );
        assert_eq!(
            super::label_for(Some("0.2.3"), Some("2026-12-17 0c02067")),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        assert_eq!(
            super::label_for(Some("nightly-2026-12-17"), Some("2026-12-17 0c02067")),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
    }

    #[test]
    fn a_snapshot_tag_loses_its_v_like_a_release_tag() {
        // `kind` already treated `vsnapshot-<date>` as a snapshot
        // stamp, but `release_stamp` dropped a tag `v` only
        // before a digit, so the version output kept the `v`
        // the label had already discounted. Both now share
        // `snapshot_tag`, so they cannot drift apart again.
        assert_eq!(
            super::release_stamp(Some("vsnapshot-2026-12-17")),
            Some("snapshot-2026-12-17")
        );
        assert_eq!(
            super::release_stamp(Some("VSnapshot-2026-12-17")),
            Some("Snapshot-2026-12-17")
        );
        assert_eq!(
            super::release_stamp(Some(" \u{feff}vsnapshot-2026-12-17\n")),
            Some("snapshot-2026-12-17")
        );
        assert_eq!(
            super::version_from(None, "vsnapshot-2026-12-17"),
            "snapshot-2026-12-17"
        );
        assert_eq!(
            super::kind(super::release_stamp(Some("vsnapshot-2026-12-17"))),
            "Snapshot"
        );
        // No date, no snapshot stamp: the `v` is just a word's,
        // exactly as `kind` already judged these Nightly.
        assert_eq!(
            super::release_stamp(Some("vsnapshot-")),
            Some("vsnapshot-")
        );
        assert_eq!(
            super::release_stamp(Some("vsnapshot-_")),
            Some("vsnapshot-_")
        );
        assert_eq!(
            super::release_stamp(Some("vsnapshots-2026-12-17")),
            Some("vsnapshots-2026-12-17")
        );
    }

    #[test]
    fn a_blank_build_env_value_is_no_release_at_all() {
        assert_eq!(super::non_blank(None), None);
        assert_eq!(super::non_blank(Some("")), None);
        assert_eq!(super::non_blank(Some("  \t\n")), None);
        assert_eq!(super::non_blank(Some("\u{b}\u{c}")), None);
        assert_eq!(super::non_blank(Some(" 0.2.3\n")), Some("0.2.3"));
        assert_eq!(
            super::non_blank(Some("\tsnapshot-2026-12-17 ")),
            Some("snapshot-2026-12-17")
        );
    }

    #[test]
    fn the_version_is_the_release_or_the_callers_fallback() {
        assert_eq!(
            super::RELEASE,
            super::release_stamp(option_env!("VELORS_VERSION"))
        );
        // A raw tag stamp loses its `v`; words keep theirs.
        assert_eq!(super::release_stamp(Some("v0.2.3")), Some("0.2.3"));
        assert_eq!(super::release_stamp(Some("V0.2.3")), Some("0.2.3"));
        assert_eq!(super::release_stamp(Some(" v0.2.3\n")), Some("0.2.3"));
        assert_eq!(
            super::release_stamp(Some("snapshot-2026-12-17")),
            Some("snapshot-2026-12-17")
        );
        assert_eq!(super::release_stamp(Some("velors")), Some("velors"));
        assert_eq!(super::release_stamp(Some("  ")), None);
        // One token only: interior whitespace/control ends the
        // stamp instead of leaking into properties/banner/JSON.
        assert_eq!(
            super::release_stamp(Some("0.2.3\nkey=value")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("0.2.3 beta")), Some("0.2.3"));
        assert_eq!(super::release_stamp(Some("\u{1b}[31m0.2.3")), None);
        assert_eq!(super::release_stamp(Some("v0.2.3\u{7f}")), Some("0.2.3"));
        // The fallback is the caller's (server package) version,
        // never horizon-core's own Cargo version.
        assert_eq!(
            super::version_or("0.0.0-beta"),
            super::RELEASE.unwrap_or("0.0.0-beta")
        );
        assert!(!super::version_or("0.0.0-beta").starts_with('v'));
        // An unstamped build normalizes its fallback the same way.
        if super::RELEASE.is_none() {
            assert_eq!(super::version_or(" v9.9.9\n"), "9.9.9");
            assert_eq!(super::version_or("  "), "  ");
        }
    }

    #[test]
    fn a_rejected_fallback_does_not_leak_its_bytes() {
        // `release_stamp` rejects these fallbacks whole (leading
        // control, invisible-only); `version_or` used to return
        // them untouched, leaking the refused bytes into every
        // version output. Empty is the safe no-version.
        assert_eq!(super::version_from(None, "\u{1b}[31m9.9.9"), "");
        assert_eq!(super::version_from(None, "\u{a0}"), "");
        assert_eq!(super::version_from(None, " \u{feff} "), "");
        // A genuinely blank fallback still passes through rather
        // than inventing a version, a normal one still
        // normalizes, and a stamped release still wins outright.
        assert_eq!(super::version_from(None, "  "), "  ");
        assert_eq!(super::version_from(None, ""), "");
        assert_eq!(super::version_from(None, " v9.9.9\n"), "9.9.9");
        assert_eq!(
            super::version_from(Some("0.2.3"), "\u{1b}[31m9.9.9"),
            "0.2.3"
        );
    }

    #[test]
    fn unicode_invisibles_are_not_version_text() {
        // NBSP/BOM-only stamps are blank; leading invisibles are
        // skipped, interior ones end the token like `\n` does.
        assert_eq!(super::release_stamp(Some("\u{a0}")), None);
        assert_eq!(super::release_stamp(Some("\u{feff}")), None);
        assert_eq!(super::release_stamp(Some("\u{feff}v0.2.3")), Some("0.2.3"));
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{2028}key=value")),
            Some("0.2.3")
        );
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{202e}evil")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{85}0.2.3")), Some("0.2.3"));
        // A snapshot stamp needs a visible date after the prefix.
        assert_eq!(super::kind(Some("snapshot-\u{2028}")), "Nightly");
        // Invisible-only nightly metadata is no label at all, and
        // bidi overrides never reach the printed label.
        assert_eq!(super::label_for(None, Some("\u{a0}")), None);
        assert_eq!(super::label_for(None, Some("\u{1b}\u{202e}")), None);
        assert_eq!(
            super::label("Nightly", "2026-12-17 \u{202e}0c02067\u{202c}"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        // Marks/joiners/soft hyphen end a stamp token and never
        // reach the label, same as the bidi overrides above.
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{200e}evil")),
            Some("0.2.3")
        );
        assert_eq!(
            super::release_stamp(Some("\u{2060}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17 \u{200f}0c\u{ad}02067\u{2060}"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        // Whitespace controls/separators separate date and commit;
        // they must not vanish and glue the two tokens together.
        assert_eq!(
            super::label("Nightly", "2026-12-17\t0c02067"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17\u{2028}0c02067"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        // Unicode spaces are whitespace too: they end a stamp
        // token, are skipped before it, and separate date/commit
        // in the label instead of gluing or leaking through.
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{3000}key=value")),
            Some("0.2.3")
        );
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{202f}beta")),
            Some("0.2.3")
        );
        assert_eq!(
            super::release_stamp(Some("\u{2003}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{1680}")), None);
        assert_eq!(super::label_for(None, Some("\u{3000}")), None);
        assert_eq!(
            super::label("Nightly", "2026-12-17\u{3000}0c02067"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17\u{205f}0c02067"),
            Some("Nightly 2026-12-17 · 0c02067".to_owned())
        );
    }

    #[test]
    fn invisible_operators_and_deprecated_formats_are_not_version_text() {
        // U+2061..=U+2063 (invisible function application/times/
        // separator) and U+206A..=U+206F (deprecated format
        // controls) sit between the already-stripped word joiner,
        // invisible plus and isolates; they must not smuggle a
        // second token into a stamp or reach the printed label.
        for invisible in ['\u{2061}', '\u{2062}', '\u{2063}', '\u{206a}', '\u{206f}'] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 · 0c02067".to_owned())
            );
        }
        assert_eq!(super::release_stamp(Some("\u{2062}")), None);
        assert_eq!(super::label_for(None, Some("\u{206b}")), None);
    }

    #[test]
    fn tag_fillers_and_variation_selectors_are_not_version_text() {
        // Unicode tag characters (U+E0001, U+E0020..=U+E007F) spell
        // invisible ASCII, variation selectors (U+FE00..=U+FE0F,
        // U+E0100..=U+E01EF) and the combining grapheme joiner /
        // Khmer inherent vowels render as nothing, and the Hangul /
        // halfwidth fillers, Mongolian vowel separator, braille
        // blank and interlinear annotation marks look blank: none
        // may smuggle a second token into a stamp or reach the
        // printed label, same as the zero-width formats above.
        for invisible in [
            '\u{34f}',
            '\u{115f}',
            '\u{1160}',
            '\u{17b4}',
            '\u{17b5}',
            '\u{180e}',
            '\u{2800}',
            '\u{3164}',
            '\u{fe0f}',
            '\u{ffa0}',
            '\u{fff9}',
            '\u{e0001}',
            '\u{e0065}',
            '\u{e007f}',
            '\u{e0100}',
            '\u{e01ef}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            // Blank-looking ones separate like a space in the
            // label; pure formats vanish without splitting.
            let commit = if matches!(
                invisible,
                '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
            ) {
                "0c 02067"
            } else {
                "0c02067"
            };
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some(format!("Nightly 2026-12-17 \u{b7} {commit}"))
            );
        }
        // Blank-looking separators keep date and commit two tokens
        // instead of gluing them, like the Unicode spaces above.
        for separator in ['\u{180e}', '\u{2800}', '\u{3164}'] {
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17{separator}0c02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{e0065}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{e0065}\u{e0076}")), None);
        assert_eq!(super::label_for(None, Some("\u{fe0f}")), None);
    }

    #[test]
    fn mongolian_free_variation_selectors_are_not_version_text() {
        // U+180B..=U+180D and U+180F sit either side of the
        // already-stripped Mongolian vowel separator U+180E and
        // render as nothing; they must not smuggle a second token
        // into a stamp or reach the printed label either. Unlike
        // U+180E they are not blank-looking, so in the label they
        // vanish instead of separating date and commit.
        for invisible in ['\u{180b}', '\u{180c}', '\u{180d}', '\u{180f}'] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{180b}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{180d}")), None);
        assert_eq!(super::label_for(None, Some("\u{180f}")), None);
        // U+180E between date and commit still separates them.
        assert_eq!(
            super::label("Nightly", "2026-12-17\u{180e}0c02067"),
            Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
        );
    }

    #[test]
    fn remaining_default_ignorables_are_not_version_text() {
        // U+FFF0..=U+FFF8 (default-ignorable specials, beside the
        // already-stripped annotation marks), U+1BCA0..=U+1BCA3
        // (shorthand format controls) and U+1D173..=U+1D17A
        // (musical format controls) render as nothing; they must
        // not smuggle a second token into a stamp or reach the
        // printed label. They are pure formats, not blank-looking,
        // so in the label they vanish instead of separating.
        for invisible in [
            '\u{fff0}', '\u{fff8}', '\u{1bca0}', '\u{1bca3}', '\u{1d173}', '\u{1d17a}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{1d173}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{fff0}")), None);
        assert_eq!(super::label_for(None, Some("\u{1bca0}")), None);
        // Neighbours outside the ranges are visible text and stay.
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{fffc}evil")),
            Some("0.2.3\u{fffc}evil")
        );
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{1d17b}evil")),
            Some("0.2.3\u{1d17b}evil")
        );
    }

    #[test]
    fn noncharacters_are_not_version_text() {
        // U+FDD0..=U+FDEF and every plane's U+*FFFE/U+*FFFF are
        // noncharacters: never interchange text, blank or tofu in
        // most fonts, and U+FFFE reads as a byte-swapped BOM to
        // some parsers. They must not smuggle a second token into
        // a stamp or reach the printed label. Pure non-text, not
        // blank-looking separators, so in the label they vanish.
        for invisible in [
            '\u{fdd0}',
            '\u{fdef}',
            '\u{fffe}',
            '\u{ffff}',
            '\u{1fffe}',
            '\u{1ffff}',
            '\u{10fffe}',
            '\u{10ffff}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(super::release_stamp(Some("\u{fffe}v0.2.3")), Some("0.2.3"));
        assert_eq!(super::release_stamp(Some("\u{fdd0}\u{10ffff}")), None);
        assert_eq!(super::label_for(None, Some("\u{ffff}")), None);
        // Visible neighbours stay: U+FDFD (bismillah ligature,
        // just past U+FDEF) and U+FFFD (replacement character,
        // just before U+FFFE).
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{fdfd}evil")),
            Some("0.2.3\u{fdfd}evil")
        );
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{fffd}evil")),
            Some("0.2.3\u{fffd}evil")
        );
    }

    #[test]
    fn reserved_default_ignorable_block_is_not_version_text() {
        // U+E0000..=U+E0FFF is default-ignorable as one Unicode
        // range, not only its assigned tag/variation-selector
        // points: the reserved U+E0000, U+E0002..=U+E001F,
        // U+E0080..=U+E00FF and U+E01F0..=U+E0FFF render as
        // nothing too, so they must not smuggle a second token
        // into a stamp or reach the printed label. Pure formats,
        // not blank-looking separators, so in the label they
        // vanish instead of separating date and commit.
        for invisible in [
            '\u{e0000}',
            '\u{e0002}',
            '\u{e001f}',
            '\u{e0080}',
            '\u{e00ff}',
            '\u{e01f0}',
            '\u{e0fff}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{e0080}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{e0000}\u{e0fff}")), None);
        assert_eq!(super::label_for(None, Some("\u{e01f0}")), None);
    }

    #[test]
    fn leading_invisibles_and_ascii_whitespace_mix() {
        // Either kind of leading whitespace alone was already
        // accepted; interleaved (BOM/NBSP plus a space or tab
        // from CI) it used to reject the whole stamp, because
        // `non_blank` trims only the outer ASCII run and the
        // invisible skip then stopped at the ASCII byte.
        assert_eq!(super::release_stamp(Some("\u{feff} v0.2.3")), Some("0.2.3"));
        assert_eq!(super::release_stamp(Some("\u{a0}\t0.2.3")), Some("0.2.3"));
        assert_eq!(
            super::release_stamp(Some(" \u{a0} \u{feff} 0.2.3")),
            Some("0.2.3")
        );
        // Nothing but the mix is still no stamp at all, and a
        // leading control still rejects rather than being skipped.
        assert_eq!(super::release_stamp(Some("\u{feff} \u{a0}\t")), None);
        assert_eq!(
            super::release_stamp(Some("\u{feff} \u{1b}[31m0.2.3")),
            None
        );
    }

    #[test]
    fn remaining_format_characters_are_not_version_text() {
        // The `Cf` format characters outside the default-ignorable
        // set — U+0600..=U+0605, U+06DD, U+070F,
        // U+0890..=U+0891, U+08E2 (Arabic/Syriac prepended
        // marks), U+110BD and U+110CD (Kaithi number signs) and
        // U+13430..=U+1343F (Egyptian hieroglyph format
        // controls) — used to pass `invisible_len`, so they could
        // smuggle a second token into a stamp and reach the
        // printed label. Pure formats, not blank-looking
        // separators, so in the label they vanish instead of
        // separating date and commit.
        for invisible in [
            '\u{600}', '\u{605}', '\u{6dd}', '\u{70f}', '\u{890}', '\u{891}',
            '\u{8e2}', '\u{110bd}', '\u{110cd}', '\u{13430}', '\u{1343f}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(super::release_stamp(Some("\u{600}v0.2.3")), Some("0.2.3"));
        assert_eq!(
            super::release_stamp(Some("\u{13430}\u{110bd}")),
            None
        );
        assert_eq!(super::label_for(None, Some("\u{70f}")), None);
        // Visible neighbours outside the ranges stay: U+0606
        // (cube root), U+0710 (Syriac letter), U+110BC (Kaithi
        // enumeration sign) and U+1342F (hieroglyph).
        for visible in ['\u{606}', '\u{710}', '\u{110bc}', '\u{1342f}'] {
            let stamp = format!("0.2.3{visible}evil");
            assert_eq!(
                super::release_stamp(Some(&stamp)),
                Some(stamp.as_str())
            );
        }
    }

    #[test]
    fn blank_hieroglyphs_are_not_version_text() {
        // U+13441/U+13442 (Egyptian hieroglyph full/half blank)
        // sit right after the already-stripped Egyptian format
        // controls U+13430..=U+1343F and look blank like the
        // braille blank and Hangul fillers; they used to pass
        // `invisible_len`, so they could smuggle a second token
        // into a stamp and reach the printed label. Blank-looking,
        // so in the label they separate like a space instead of
        // gluing date and commit together.
        for blank in ['\u{13441}', '\u{13442}'] {
            let stamp = format!("0.2.3{blank}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17{blank}0c02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{blank}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c 02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{13441}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{13441}\u{13442}")), None);
        assert_eq!(super::label_for(None, Some("\u{13442}")), None);
        // The visible neighbour past the blanks stays: U+13443
        // (lost sign) is a shaded box, not blank text.
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{13443}evil")),
            Some("0.2.3\u{13443}evil")
        );
    }

    #[test]
    fn private_use_areas_are_not_version_text() {
        // U+E000..=U+F8FF and the supplementary private-use
        // planes U+F0000..=U+FFFFD/U+100000..=U+10FFFD have no
        // standard glyph: blank/tofu in most fonts, an arbitrary
        // icon in icon fonts. Like the noncharacters above they
        // must not smuggle a second token into a stamp or reach
        // the printed label; pure non-text, not blank-looking
        // separators, so in the label they vanish instead of
        // separating date and commit.
        for invisible in [
            '\u{e000}',
            '\u{f8ff}',
            '\u{f0000}',
            '\u{ffffd}',
            '\u{100000}',
            '\u{10fffd}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{e000}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{f0000}\u{10fffd}")), None);
        assert_eq!(super::label_for(None, Some("\u{f8ff}")), None);
        // Visible neighbours past the BMP area stay: U+F900 (CJK
        // compatibility ideograph, right after U+F8FF) and
        // U+2F800 (its supplementary-plane counterpart).
        for visible in ['\u{f900}', '\u{2f800}'] {
            let stamp = format!("0.2.3{visible}evil");
            assert_eq!(
                super::release_stamp(Some(&stamp)),
                Some(stamp.as_str())
            );
        }
    }

    #[test]
    fn combining_format_marks_are_not_version_text() {
        // The combining joiner/subjoiner/conjoiner, mirror,
        // filler and selector marks — U+2D7F (Tifinagh
        // consonant joiner), U+1107F (Brahmi number joiner),
        // U+11A47/U+11A99 (Zanabazar/Soyombo subjoiners),
        // U+11F42 (Kawi conjoiner), U+13440 (Egyptian
        // hieroglyph mirror, between the already-stripped
        // format controls and blank hieroglyphs), U+16FE4
        // (Khitan small script filler) and U+1BC9D (Duployan
        // thick letter selector) — render as nothing alone
        // and only shape a neighbour, like the combining
        // grapheme joiner and variation selectors already
        // stripped; they used to pass `invisible_len`, so
        // they could smuggle a second token into a stamp and
        // reach the printed label. Pure formats, not
        // blank-looking separators (unlike the U+13441/U+13442
        // blanks beside U+13440), so in the label they vanish
        // instead of separating date and commit.
        for invisible in [
            '\u{2d7f}',
            '\u{1107f}',
            '\u{11a47}',
            '\u{11a99}',
            '\u{11f42}',
            '\u{13440}',
            '\u{16fe4}',
            '\u{1bc9d}',
        ] {
            let stamp = format!("0.2.3{invisible}evil");
            assert_eq!(super::release_stamp(Some(&stamp)), Some("0.2.3"));
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17 0c{invisible}02067")),
                Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
            );
            // Vanishing, not separating: with no real space it
            // glues date and commit into one token, unlike the
            // blank hieroglyphs beside U+13440.
            assert_eq!(
                super::label("Nightly", &format!("2026-12-17{invisible}0c02067")),
                Some("Nightly 2026-12-170c02067".to_owned())
            );
        }
        assert_eq!(
            super::release_stamp(Some("\u{13440}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{2d7f}\u{16fe4}")), None);
        assert_eq!(super::label_for(None, Some("\u{11f42}")), None);
        // Visible neighbours outside the marks stay: U+2D80
        // (Ethiopic syllable), U+11A46 (Zanabazar head mark),
        // U+11F43 (Kawi danda), U+13443 (lost sign, past the
        // blanks), U+16FE3 (iteration mark) and U+1BC9C
        // (Duployan sign).
        for visible in [
            '\u{2d80}',
            '\u{11a46}',
            '\u{11f43}',
            '\u{13443}',
            '\u{16fe3}',
            '\u{1bc9c}',
        ] {
            let stamp = format!("0.2.3{visible}evil");
            assert_eq!(
                super::release_stamp(Some(&stamp)),
                Some(stamp.as_str())
            );
        }
    }

    #[test]
    fn musical_null_notehead_is_not_version_text() {
        // U+1D159 (musical null notehead) has no visible glyph:
        // it is an NBSP-like base for combining stems/flags, not
        // default-ignorable only because it is `So`, like the
        // braille blank and blank hieroglyphs already stripped.
        // It used to pass `invisible_len`, so it could smuggle a
        // second token into a stamp and reach the printed label.
        // Blank-looking, so in the label it separates like a
        // space instead of gluing date and commit together.
        assert_eq!(
            super::release_stamp(Some("0.2.3\u{1d159}evil")),
            Some("0.2.3")
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17\u{1d159}0c02067"),
            Some("Nightly 2026-12-17 \u{b7} 0c02067".to_owned())
        );
        assert_eq!(
            super::label("Nightly", "2026-12-17 0c\u{1d159}02067"),
            Some("Nightly 2026-12-17 \u{b7} 0c 02067".to_owned())
        );
        assert_eq!(
            super::release_stamp(Some("\u{1d159}v0.2.3")),
            Some("0.2.3")
        );
        assert_eq!(super::release_stamp(Some("\u{1d159}")), None);
        assert_eq!(super::label_for(None, Some("\u{1d159}")), None);
        // Visible neighbours stay: U+1D158 (notehead black,
        // just before it) and U+1D15A (stem, just after it).
        for visible in ['\u{1d158}', '\u{1d15a}'] {
            let stamp = format!("0.2.3{visible}evil");
            assert_eq!(
                super::release_stamp(Some(&stamp)),
                Some(stamp.as_str())
            );
        }
    }
}

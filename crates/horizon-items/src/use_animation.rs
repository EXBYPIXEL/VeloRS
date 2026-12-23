//! The use animation a `consumable` component names.
//!
//! Bedrock status (wired, not phone-proven, not a whole-module
//! live claim): the only externally visible entry is
//! `bedrock_held_use_animation`, called directly by
//! `src/items.rs` (`item_use_animation`), which
//! `src/server.rs` (`classify_use`, the held-use classifier
//! behind pose/cue selection) calls instead of the deleted
//! local `animations::use_kind_for_item` item table; the
//! decoded animation therefore decides the `UseKind` a use
//! starts with; the vanilla-identity slice of that decision
//! is owned here too, not restated as a caller-side item
//! table. `consumable_animation` is `pub(crate)`: its sole
//! caller is this crate's consumable decoder
//! (`items::parse_consumable`), reached in production via
//! `src/items.rs`'s `consumable_plan` and via
//! `item_use_animation`'s consumable projection
//! (`horizon_consumable`). `animation_name` is a private
//! helper of `consumable_animation` with no caller outside
//! this file (older comments elsewhere naming it as an
//! external entry are stale). The name
//! table itself is owned by
//! `horizon_core::use_animation::UseAnimation` (`ALL`/`name`);
//! the duplicate table that used to live here is deleted.
//! No vanilla Bedrock 766 item carries a spear, but a stack or
//! prototype with Horizon's kinetic-weapon timing is mapped
//! to `Spear` by `item_use_animation`, so that decoded value
//! also reaches the same held-use classifier. Bedrock's
//! `minecraft:use_animation` also names `camera`, which has
//! no Horizon `ItemUseAnimation` variant and no caller here
//! supplies it; it folds to `None` like any unknown name
//! rather than inventing a pose.

use horizon_core::use_animation::UseAnimation;

// Byte length of the longest `ItemUseAnimation.CODEC` name
// (`toot_horn`). Every codec name is ASCII, so a longer
// byte string cannot name an animation however it starts:
// `consumable_animation` folds it to `UseAnimation::None`
// by length alone instead of feeding a crafted long name
// through the UTF-16 encode and the core lookup. Pinned
// against the codec table in tests, so a longer core name
// fails there instead of silently folding here.
const MAX_ANIMATION_NAME_LEN: usize = "toot_horn".len();

/// `ItemUseAnimation.CODEC`'s names; a consumable naming no
/// animation eats (the codec's `EAT` default). A present but
/// non-string `animation` is malformed data, not an absent
/// field: it folds to `UseAnimation::None`, the same fold an
/// unknown name gets, instead of inventing the eat default.
/// A name longer than every codec name is unknown by length
/// alone and gets that fold without the lookup.
/// A non-object component is malformed the same way (it is
/// not an object with the field absent), so it also folds to
/// `UseAnimation::None` rather than eating.
#[must_use]
pub(crate) fn consumable_animation(v: &serde_json::Value) -> UseAnimation {
    let Some(component) = v.as_object() else {
        return UseAnimation::None;
    };
    match component.get("animation") {
        None => UseAnimation::Eat,
        Some(name) => name
            .as_str()
            .map_or(UseAnimation::None, |name| {
                if name.len() > MAX_ANIMATION_NAME_LEN {
                    UseAnimation::None
                } else {
                    animation_name(name.encode_utf16())
                }
            }),
    }
}

/// Decode an animation name without allocating a UTF-8 copy of an NBT
/// string. Unknown names fold to `UseAnimation::None` (which is also
/// what the literal name `"none"` decodes to).
#[must_use]
fn animation_name(name: impl Iterator<Item = u16> + Clone) -> UseAnimation {
    // Strict lookup is owned by horizon-core; only the
    // unknown-name fold to `None` lives here.
    UseAnimation::from_name_utf16(name).unwrap_or(UseAnimation::None)
}

/// The held-use animation a vanilla Bedrock item identity
/// carries by its Horizon subclass (`BowItem` and friends),
/// for the items whose animation no consumable component
/// declares. Only the vanilla namespace classifies by
/// identity — bare, empty-namespace (`:bow`, Horizon's
/// `Identifier.bySeparator` form), or `minecraft:` — so an
/// addon item that merely shares a short name (`custom:bow`,
/// `custom:red_bundle`) reads as Horizon's plain `Item`
/// (`UseAnimation::None`) instead of acquiring the vanilla
/// pose, matching `item_use_catalog`'s duration identity
/// rule. Dyed bundles classify with the bundle only under
/// one of the sixteen dye spellings (`red_bundle`,
/// `light_gray_bundle`, ...), the same exact set
/// `bundle::bedrock_weight_divisor` weighs as a bundle: a
/// suffix lookalike (`minecraft:fake_bundle`,
/// `minecraft:silver_bundle` — Bedrock has no legacy silver
/// bundle) is a plain `Item`, not a `BundleItem`, and must
/// not acquire the bundle pose. An embedded `[state]` suffix
/// is dropped before the namespace split, the same spelling
/// this crate's other vanilla identity gate
/// (`items::bedrock_vanilla_short`, behind the tool/weapon/
/// craft-remainder tables) accepts: a registry-form name
/// (`minecraft:bow[foo=bar]`, bare
/// `bow[minecraft:direction=2]` — the colon inside the state
/// must not be read as the namespace separator) is the same
/// vanilla item, not a plain `Item` with no held-use pose.
/// Only a well-formed suffix is dropped, though: an unclosed
/// or empty bracket, a second bracketed group, or trailing
/// junk after the closing bracket (`minecraft:bow[`,
/// `minecraft:bow[]`, `minecraft:bow[foo]junk`) is not a
/// registry spelling of the item, so it stays a plain `Item`
/// instead of acquiring the vanilla pose by prefix. The
/// bracketed content must be well-formed too — comma-separated
/// `key=value` segments with non-empty key and value (the
/// registry form, plus Bedrock's quoted-key/value spelling):
/// `minecraft:bow[ ]`, `minecraft:bow[foo]`,
/// `minecraft:bow[=bar]`, and `minecraft:bow[foo=bar,,]` name
/// no state at all, so they are not the registry spelling
/// either and likewise stay a plain `Item`. Punctuation-only
/// sides (`[...=---]`, `[" "=" "]`) and a non-identifier key
/// (`[123=bar]`, `[a:b:c=bar]`) name no state either.
/// Consumable and kinetic-weapon animations are the caller's
/// earlier arms; this table is the single owner of the
/// identity slice, so no caller restates it.
#[must_use]
pub fn bedrock_held_use_animation(item_name: &str) -> UseAnimation {
    // Drop only a single well-formed `[state]` suffix: the
    // blind `split('[')` prefix read also classified malformed
    // names (`minecraft:bow[`, `minecraft:bow[foo]junk`,
    // `minecraft:bow[foo][bar]`) as the vanilla item, giving a
    // crafted/plain item the held-use pose by prefix alone.
    // Bracket shape alone is not well-formed, though: the
    // content must be `key=value` state segments, or
    // `minecraft:bow[ ]` / `minecraft:bow[foo]` /
    // `minecraft:bow[foo=bar,,]` acquire the pose by prefix
    // with no state named at all. Classify the head first and
    // validate the suffix only for a candidate identity: a
    // foreign or non-candidate head is `None` whatever its
    // suffix says, so validating a long crafted suffix for
    // it in `well_formed_state` is wasted work on the
    // held-use path.
    // Only scan for `[` where a candidate head could end:
    // the longest candidate head is
    // `minecraft:light_blue_bundle` (27 bytes;
    // `light_gray_bundle` ties), so a `[` past byte 27 — or
    // no `[` within it in a longer name — means the head is
    // longer than every candidate below and cannot classify,
    // however long the crafted tail is. Scanning the whole
    // name for `[` first made rejecting such names cost
    // O(name length) on the held-use path. `[` is ASCII, so
    // its byte index is a char boundary on both sides.
    const MAX_CANDIDATE_HEAD: usize =
        "minecraft:light_blue_bundle".len();
    let bytes = item_name.as_bytes();
    let scan = &bytes[..bytes.len().min(MAX_CANDIDATE_HEAD + 1)];
    let (head, state) = match scan.iter().position(|&b| b == b'[') {
        Some(open) => (&item_name[..open], Some(&item_name[open + 1..])),
        None if item_name.len() <= MAX_CANDIDATE_HEAD => {
            (item_name, None)
        }
        None => return UseAnimation::None,
    };
    let (namespace, short) = match head.split_once(':') {
        Some((namespace, short)) => (Some(namespace), short),
        None => (None, head),
    };
    if !matches!(namespace, None | Some("" | "minecraft")) {
        return UseAnimation::None;
    }
    let animation = match short {
        "bow" => UseAnimation::Bow,
        "crossbow" => UseAnimation::Crossbow,
        "trident" => UseAnimation::Trident,
        "shield" => UseAnimation::Block,
        "spyglass" => UseAnimation::Spyglass,
        "goat_horn" => UseAnimation::TootHorn,
        "brush" => UseAnimation::Brush,
        "bundle" => UseAnimation::Bundle,
        // Dyed form needs a real dye prefix, not any
        // `*_bundle` suffix: bare `_bundle`, `fake_bundle`,
        // and `silver_bundle` are not bundles (the exact
        // sixteen-colour rule `bundle.rs` applies), so they
        // must not acquire the bundle pose here while bundle
        // identity elsewhere rejects them. The dye set is
        // the crate's existing `DyeColor` table, not a copy.
        _ if short.strip_suffix("_bundle").is_some_and(|colour| {
            crate::firework::DYE_FIREWORK_COLORS
                .iter()
                .any(|(dye, _)| *dye == colour)
        }) =>
        {
            UseAnimation::Bundle
        }
        _ => return UseAnimation::None,
    };
    if state.is_some_and(|state| !well_formed_state(state)) {
        return UseAnimation::None;
    }
    animation
}

// Byte classes for the `well_formed_state` walk. A long
// crafted side is walked byte by byte, and each byte used
// to pay several predicates (`is_ascii_alphanumeric` for
// the identifier shape and again for the named-side rule,
// the punctuation set, `is_ascii_alphabetic` after a key
// colon, the bracket/control set inside a quoted value).
// The table folds those into one lookup plus bit tests;
// it is built from the very predicates it replaces, so
// every verdict is unchanged (pinned per byte in tests).
const CLASS_IDENT: u8 = 1;
const CLASS_ALNUM: u8 = 2;
const CLASS_ALPHA_UNDERSCORE: u8 = 4;
const CLASS_QUOTED_BAD: u8 = 8;
const BYTE_CLASS: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut index = 0;
    while index < 256 {
        let byte = index as u8;
        let mut class = 0;
        if byte.is_ascii_alphanumeric() {
            class |= CLASS_IDENT | CLASS_ALNUM;
        }
        if matches!(byte, b'_' | b':' | b'.' | b'-') {
            class |= CLASS_IDENT;
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            class |= CLASS_ALPHA_UNDERSCORE;
        }
        if matches!(byte, b'[' | b']' | 0x00..=0x1f | 0x7f) {
            class |= CLASS_QUOTED_BAD;
        }
        table[index] = class;
        index += 1;
    }
    table
};

// SWAR masks for the quoted-value walk in
// `well_formed_state`: a long quoted value was walked
// byte by byte (table lookup, C1 pair test, `named`
// fold per byte) even when a whole 8-byte chunk held
// nothing the walk could act on. `chunk_has_byte` is
// the classic zero-byte test on the xor with the
// broadcast byte: the mask is nonzero iff some lane
// equals `byte` (a borrow can set a spurious bit in
// the lane after a match, but only when a lane already
// matched, so the chunk verdict is exact).
// `chunk_has_below` is the same shape for
// `byte < bound` (`bound <= 0x7f`): a lane below the
// bound always sets its mask bit (the subtraction
// wraps it to at least `0x80` and its own high bit is
// clear), while borrows may set spurious bits in later
// lanes — a false alarm only sends that chunk back to
// the byte walk, never skips a byte the walk would
// have rejected. Both are pinned per byte in tests.
#[inline]
fn chunk_has_byte(chunk: u64, byte: u8) -> u64 {
    let lanes = chunk ^ u64::from_ne_bytes([byte; 8]);
    lanes.wrapping_sub(0x0101_0101_0101_0101)
        & !lanes
        & 0x8080_8080_8080_8080
}

#[inline]
fn chunk_has_below(chunk: u64, bound: u8) -> u64 {
    chunk.wrapping_sub(u64::from_ne_bytes([bound; 8]))
        & !chunk
        & 0x8080_8080_8080_8080
}

// Whether every lane of `chunk` is a word byte
// (`[0-9A-Za-z_]`), for the unquoted key/value walks in
// `well_formed_state`: a long well-formed side was walked
// byte by byte even when a whole 8-byte chunk held
// nothing the walk could act on, the asymmetry the
// quoted-value chunk skip already removed there. The
// ASCII guard makes every lane of `y` lie in
// `0x80..=0xff`, so subtracting a bound below `0x80`
// never borrows between lanes and the result's high bit
// is set exactly in the lanes at or past the bound; a
// range is `ge(lo) & !ge(hi + 1)`. The guard is
// load-bearing: without it a lane at or past `0x80`
// keeps its own value in `y`, and subtracting the upper
// bound can clear its high bit and read it as in range.
// The four ranges together mark every lane iff the chunk
// is all word; pinned per byte in tests.
#[inline]
fn chunk_is_word(chunk: u64) -> bool {
    const HI: u64 = 0x8080_8080_8080_8080;
    if chunk & HI != 0 {
        return false;
    }
    let y = chunk | HI;
    let ge = |bound: u8| {
        y.wrapping_sub(u64::from_ne_bytes([bound; 8])) & HI
    };
    let word = (ge(b'0') & !ge(b'9' + 1))
        | (ge(b'A') & !ge(b'Z' + 1))
        | (ge(b'a') & !ge(b'z' + 1))
        | (ge(b'_') & !ge(b'_' + 1));
    word == HI
}

// Skip the ASCII-space padding around a state side. The
// key/value/quoted walks above skip clean 8-byte chunks,
// but padding was still walked byte by byte, so a long
// space run — well-formed (`[foo =<long run> bar]`) or
// crafted (`[<long run>!...]`, rejected only after the
// run) — paid a bounds-checked `get` per space on the
// held-use path. A whole chunk of spaces is one exact
// equality test, so skip those at once and byte-walk
// only the tail. The chunk test is gated on a second
// space: the no-padding and single-space (`, `) paths
// are byte-for-byte the old loop, with no chunk load
// added to the common spelling. Only `b' '` is padding:
// a tab or a multibyte whitespace byte stops both the
// chunk test and the tail walk where it stands, and the
// caller rejects it exactly as before.
#[inline]
fn skip_spaces(bytes: &[u8], mut i: usize) -> usize {
    if bytes.get(i) != Some(&b' ') {
        return i;
    }
    i += 1;
    if bytes.get(i) != Some(&b' ') {
        return i;
    }
    i += 1;
    while i + 8 <= bytes.len()
        && u64::from_le_bytes(
            bytes[i..i + 8].try_into().expect("8-byte chunk"),
        ) == u64::from_ne_bytes([b' '; 8])
    {
        i += 8;
    }
    while bytes.get(i) == Some(&b' ') {
        i += 1;
    }
    i
}

/// Whether `state` (the text after the `[`, closing bracket
/// included) is a well-formed registry state suffix:
/// comma-separated `key=value` segments, each key and value
/// non-empty, with no nested brackets, control characters, or
/// empty segments. Keys may be namespaced
/// (`minecraft:direction=2`) and either side may use Bedrock's
/// quoted spelling (`"minecraft:cardinal_direction"="north"`);
/// unquoted keys/values are identifier-shaped (letters, digits,
/// `_`, `:`, `.`, `-`), so whitespace or a second `=` inside a
/// segment is malformed, not a state. A comma inside a quoted
/// value is string content, not a segment separator — the
/// same arbitrary content (spaces, a second `=`) a quoted
/// value already carries — so `foo="a,b"` is one segment.
/// Either side must name something: a punctuation/blank-only
/// side (`...`, `---`, `" "`) is not a state, however
/// well-bracketed. A key is an identifier (optionally one
/// namespace colon, each side starting with a letter or `_`),
/// quoted or not, so `123=bar` and `a:b:c=bar` name no state
/// either. A value is an identifier/number-shaped token (a
/// leading `-` only before a digit, no leading/trailing
/// `:`/`.`, no trailing `-`, at most one colon) or a
/// double-quoted string with no quote, bracket, or control
/// character inside.
fn well_formed_state(state: &str) -> bool {
    let Some(inner) = state.strip_suffix(']') else {
        return false;
    };
    if inner.is_empty() {
        return false;
    }
    // Each segment is walked once, left to right, and the
    // walk stops at the first byte no valid token could
    // contain. The previous shape searched for the `=` and
    // then for the segment-ending comma without looking at
    // the bytes in between, so a crafted name whose second
    // key byte (or second value byte, or an early quoted-
    // value control/bracket) was already invalid still paid
    // a scan of the whole long tail before the token check
    // rejected the token it had delimited: `a!<long
    // tail>=bar`, `foo=a!<long tail>`, `foo="a\u{1}<long
    // tail>"`, and junk after a closing quote (`foo="a"<long
    // tail>`) all scanned to the end. The walk below only
    // advances over bytes the token on that side could still
    // contain — identifier bytes for an unquoted side (a
    // quoted key keeps that shape), any
    // non-bracket/non-control byte inside a quoted value,
    // ASCII-space padding around a side — and rejects on the
    // spot at anything else, including a space followed by
    // more token (`a b=bar`, `foo=a b` are interior spaces,
    // not padding). Only ASCII-space padding (the `, `
    // separator spelling) is dropped: `str::trim` also strips
    // Unicode whitespace (NBSP, em space, ...), none of which
    // is a control character, so a crafted name like
    // `minecraft:bow[\u{a0}foo=bar]` used to pass as the
    // registry spelling and acquire the pose; a multibyte
    // byte is in neither side's charset, so the walk rejects
    // it where it stands.
    //
    // The token-shape rules (named side, colon count and
    // position, leading/trailing bytes) are decided during
    // that same walk, not by re-scanning each delimited token
    // afterwards: a long well-formed side was previously
    // scanned twice, once to delimit it and once to validate
    // it. Fusing the checks also rejects some crafted sides
    // where they stand instead of after their whole tail: a
    // quoted key not starting with a letter or `_`
    // (`"1<long tail>"=bar`), a key colon not followed by a
    // letter or `_` (`a:1<long tail>=bar`), a second colon
    // on either side, and a value starting with `:`/`.` or
    // with `-` not before a digit (`foo=:<long tail>`,
    // `foo=-<long tail>`). Every verdict is the one the
    // separate token check gave; only the second scan and
    // those tail scans are gone.
    let bytes = inner.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        // Key: optional padding, then a quoted identifier
        // or an unquoted one starting with a letter or `_`
        // (a digit/punctuation first byte rejects before
        // the tail is scanned, as the old peek did). A
        // quoted key keeps the identifier shape, so its
        // first inner byte is held to the same rule.
        let mut i = skip_spaces(bytes, start);
        if !matches!(bytes.get(i), Some(byte)
            if byte.is_ascii_alphabetic()
                || matches!(byte, b'_' | b'"'))
        {
            return false;
        }
        let quoted_key = bytes[i] == b'"';
        if quoted_key {
            i += 1;
            if !matches!(bytes.get(i), Some(byte)
                if byte.is_ascii_alphabetic() || *byte == b'_')
            {
                return false;
            }
        }
        // `named` accumulates the class bits of the side;
        // the side names something iff `CLASS_ALNUM` is set.
        let mut named = 0u8;
        let mut seen_colon = false;
        let mut prev = 0u8;
        // A whole chunk of word bytes (`chunk_is_word`)
        // holds no colon, punctuation, or terminator, so
        // the byte walk over it could only fold `named`
        // and advance `prev`: skip it at once, as the
        // quoted-value walk skips clean chunks. An
        // all-underscore chunk names nothing, so it does
        // not set `named`. The skip never starts right
        // after a colon unless the chunk's first byte is
        // a letter or `_`: a digit there must reject
        // where it stands, not be jumped over. A chunk
        // that is not all word (it holds the colon, the
        // closing quote, a terminator, ...) is
        // plain-walked for its 8 bytes before the next
        // chunk test, so it does not pay a chunk test
        // per byte.
        let mut plain = 0usize;
        while i < bytes.len() {
            if plain == 0 {
                while i + 8 <= bytes.len()
                    && (prev != b':'
                        || BYTE_CLASS[bytes[i] as usize]
                            & CLASS_ALPHA_UNDERSCORE
                            != 0)
                {
                    let chunk = u64::from_le_bytes(
                        bytes[i..i + 8]
                            .try_into()
                            .expect("8-byte chunk"),
                    );
                    if !chunk_is_word(chunk) {
                        break;
                    }
                    if chunk
                        != u64::from_ne_bytes([b'_'; 8])
                    {
                        named |= CLASS_ALNUM;
                    }
                    prev = bytes[i + 7];
                    i += 8;
                }
                plain = 8;
            }
            if i >= bytes.len() {
                break;
            }
            let byte = bytes[i];
            let class = BYTE_CLASS[byte as usize];
            if class & CLASS_IDENT == 0 {
                break;
            }
            if prev == b':'
                && class & CLASS_ALPHA_UNDERSCORE == 0
            {
                return false;
            }
            if byte == b':' {
                if seen_colon {
                    return false;
                }
                seen_colon = true;
            }
            named |= class;
            prev = byte;
            i += 1;
            plain -= 1;
        }
        // The peek above guarantees the first key byte is
        // identifier-shaped, so the walk consumed at least
        // one byte and `bytes[i - 1]` is the key's last.
        let mut last = bytes[i - 1];
        if quoted_key {
            if bytes.get(i) != Some(&b'"') {
                return false;
            }
            i += 1;
        }
        // The key must name something and not end in
        // punctuation; checked before the value is scanned,
        // as the separate token check was.
        if named & CLASS_ALNUM == 0
            || matches!(last, b':' | b'.' | b'-')
        {
            return false;
        }
        i = skip_spaces(bytes, i);
        // The `=` separates key from value; a comma or the
        // end first is a segment with no `=` at all, which
        // also covers a comma inside a quoted key — no
        // identifier key contains one, so that verdict is
        // the same.
        if bytes.get(i) != Some(&b'=') {
            return false;
        }
        // Value: optional padding, then a quoted string
        // (arbitrary content bar quote/bracket/control, so
        // a comma inside stays content) or an unquoted
        // identifier/number token. A first byte neither
        // could start with rejects without scanning the
        // value tail, as the old peek did; a leading
        // `:`/`.` or a `-` not before a digit is such a
        // byte, not a token the tail scan must delimit
        // before rejecting.
        i += 1;
        i = skip_spaces(bytes, i);
        if !matches!(bytes.get(i), Some(byte)
            if byte.is_ascii_alphanumeric()
                || matches!(byte, b'_' | b'-' | b'"'))
        {
            return false;
        }
        if bytes[i] == b'-'
            && !bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
        {
            return false;
        }
        named = 0;
        if bytes[i] == b'"' {
            i += 1;
            // The C1 controls U+0080..=U+009F are the two
            // bytes `0xC2 0x80..=0x9F`: `0xC2` is only ever
            // a lead byte, never a continuation, and
            // `0xC2 0xA0..` is U+00A0.., not a control.
            // ASCII bytes likewise never occur inside a
            // multibyte sequence, so this byte verdict is
            // the char verdict, without decoding every char
            // of a long crafted quoted value. Rejecting a
            // control here is what stops the walk at an
            // early control instead of after the whole
            // quoted tail. `named` folds in here too: a
            // quoted value naming nothing in ASCII is
            // malformed however long it is.
            let mut prev = 0u8;
            // Once the value names something, whole
            // 8-byte chunks with no quote, bracket,
            // control, DEL, or `0xC2` lane are skipped
            // at once: nothing in such a chunk can end
            // or reject the value, and `named` is
            // already proven, so the skip needs no
            // alphanumeric test of its own. The skip
            // never starts right after a `0xC2`
            // (`prev`): the byte after it may be the
            // C1 continuation the byte walk must
            // reject, and a chunk starting there could
            // otherwise jump over it. A chunk that
            // does hold such a lane (a multibyte-heavy
            // value, say) is plain-walked for its 8
            // bytes before the next chunk check, so it
            // does not pay a chunk test per byte; a
            // tail shorter than a chunk is plain-walked
            // to the end the same way.
            let mut plain = 0usize;
            loop {
                if plain == 0
                    && named & CLASS_ALNUM != 0
                    && prev != 0xc2
                {
                    if i + 8 > bytes.len() {
                        plain = bytes.len();
                    } else {
                        while i + 8 <= bytes.len() {
                            let chunk = u64::from_le_bytes(
                                bytes[i..i + 8]
                                    .try_into()
                                    .expect("8-byte chunk"),
                            );
                            let interesting =
                                chunk_has_byte(chunk, b'"')
                                    | chunk_has_byte(chunk, b'[')
                                    | chunk_has_byte(chunk, b']')
                                    | chunk_has_byte(chunk, 0x7f)
                                    | chunk_has_byte(chunk, 0xc2)
                                    | chunk_has_below(chunk, 0x20);
                            if interesting != 0 {
                                break;
                            }
                            prev = bytes[i + 7];
                            i += 8;
                        }
                        plain = 8;
                    }
                }
                if i >= bytes.len() {
                    return false;
                }
                let byte = bytes[i];
                if byte == b'"' {
                    i += 1;
                    break;
                }
                let class = BYTE_CLASS[byte as usize];
                if class & CLASS_QUOTED_BAD != 0
                    || (prev == 0xc2
                        && (0x80..=0x9f).contains(&byte))
                {
                    return false;
                }
                named |= class;
                prev = byte;
                i += 1;
                plain = plain.saturating_sub(1);
            }
            last = 0;
        } else {
            seen_colon = false;
            // The same word-chunk skip as the key walk:
            // no colon or terminator hides in such a
            // chunk, and an all-underscore chunk does
            // not name the value.
            let mut plain = 0usize;
            while i < bytes.len() {
                if plain == 0 {
                    while i + 8 <= bytes.len() {
                        let chunk = u64::from_le_bytes(
                            bytes[i..i + 8]
                                .try_into()
                                .expect("8-byte chunk"),
                        );
                        if !chunk_is_word(chunk) {
                            break;
                        }
                        if chunk
                            != u64::from_ne_bytes([b'_'; 8])
                        {
                            named |= CLASS_ALNUM;
                        }
                        i += 8;
                    }
                    plain = 8;
                }
                if i >= bytes.len() {
                    break;
                }
                let byte = bytes[i];
                let class = BYTE_CLASS[byte as usize];
                if class & CLASS_IDENT == 0 {
                    break;
                }
                if byte == b':' {
                    if seen_colon {
                        return false;
                    }
                    seen_colon = true;
                }
                named |= class;
                i += 1;
                plain -= 1;
            }
            // As with the key, the value peek guarantees a
            // first identifier byte, so `bytes[i - 1]` is
            // the value's last byte.
            last = bytes[i - 1];
        }
        // The value must name something and not end in
        // punctuation (a quoted value's `last` stays 0:
        // its content shape is the loop above).
        if named & CLASS_ALNUM == 0
            || matches!(last, b':' | b'.' | b'-')
        {
            return false;
        }
        i = skip_spaces(bytes, i);
        // Only the segment-ending comma or the end may
        // follow a value; anything else (junk after a
        // closing quote, a second `=`, a stray quote in an
        // unquoted token) rejects where it stands.
        let end = i;
        if !matches!(bytes.get(end), None | Some(&b',')) {
            return false;
        }
        if end == bytes.len() {
            return true;
        }
        start = end + 1;
    }
    // A trailing comma leaves an empty final segment.
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_class_table_matches_the_predicates_it_replaces() {
        // The walk's verdicts are only unchanged if every
        // table bit is exactly the predicate it folded in;
        // pin all 256 bytes, not just the spellings the
        // identity test below happens to exercise.
        for byte in 0..=255u8 {
            let class = BYTE_CLASS[byte as usize];
            assert_eq!(
                class & CLASS_IDENT != 0,
                byte.is_ascii_alphanumeric()
                    || matches!(byte, b'_' | b':' | b'.' | b'-'),
                "{byte:#04x}"
            );
            assert_eq!(
                class & CLASS_ALNUM != 0,
                byte.is_ascii_alphanumeric(),
                "{byte:#04x}"
            );
            assert_eq!(
                class & CLASS_ALPHA_UNDERSCORE != 0,
                byte.is_ascii_alphabetic() || byte == b'_',
                "{byte:#04x}"
            );
            assert_eq!(
                class & CLASS_QUOTED_BAD != 0,
                matches!(byte, b'[' | b']' | 0x00..=0x1f | 0x7f),
                "{byte:#04x}"
            );
        }
    }

    #[test]
    fn chunk_masks_never_miss_the_lane_they_test_for() {
        // The quoted walk skips a chunk only when every
        // mask is clear, so a missed lane would skip a
        // byte the byte walk rejects (or the closing
        // quote). Pin the load-bearing direction for
        // every byte at every lane, in a clean and a
        // high-byte neighbourhood: `chunk_has_byte` is
        // exact there, and `chunk_has_below` must at
        // least fire for every byte under the bound.
        for neighbour in [b'x', 0xff] {
            for offset in 0..8 {
                for byte in 0..=255u8 {
                    let mut lanes = [neighbour; 8];
                    lanes[offset] = byte;
                    let chunk = u64::from_le_bytes(lanes);
                    for target in [b'"', b'[', b']', 0x7f, 0xc2] {
                        assert_eq!(
                            chunk_has_byte(chunk, target) != 0,
                            byte == target || neighbour == target,
                            "{byte:#04x} at {offset} vs {target:#04x}"
                        );
                    }
                    if byte < 0x20 {
                        assert_ne!(
                            chunk_has_below(chunk, 0x20),
                            0,
                            "{byte:#04x} at {offset}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn chunk_is_word_marks_exactly_the_word_lanes() {
        // The unquoted walks skip a chunk only when this
        // holds, so a lane wrongly marked word would jump
        // a colon, terminator, or invalid byte the byte
        // walk acts on. Pin every byte at every lane, in
        // word, underscore, colon, and high-byte
        // neighbourhoods.
        for neighbour in [b'x', b'_', b':', 0xff] {
            for offset in 0..8 {
                for byte in 0..=255u8 {
                    let mut lanes = [neighbour; 8];
                    lanes[offset] = byte;
                    assert_eq!(
                        chunk_is_word(u64::from_le_bytes(lanes)),
                        lanes.iter().all(|lane| {
                            lane.is_ascii_alphanumeric()
                                || *lane == b'_'
                        }),
                        "{byte:#04x} at {offset} in {neighbour:#04x}"
                    );
                }
            }
        }
    }

    #[test]
    fn animation_name_decodes_codec_names_and_folds_unknown() {
        let decode = |s: &str| animation_name(s.encode_utf16());
        assert_eq!(decode("eat"), UseAnimation::Eat);
        assert_eq!(decode("toot_horn"), UseAnimation::TootHorn);
        assert_eq!(decode("spear"), UseAnimation::Spear);
        assert_eq!(decode("none"), UseAnimation::None);
        assert_eq!(decode("bogus"), UseAnimation::None);
        // Bedrock-only `camera` has no Horizon variant: fold,
        // never invent a held-use pose for it.
        assert_eq!(decode("camera"), UseAnimation::None);
        assert_eq!(decode(""), UseAnimation::None);
        // Codec names are exact: case, whitespace, namespace,
        // prefixes/suffixes, and non-ASCII lookalikes do not
        // acquire a held-use animation by fuzzy matching.
        for near_miss in [
            "Eat",
            " eat",
            "eat ",
            "minecraft:eat",
            "ea",
            "eats",
            "toot-horn",
            "toot_horns",
            "éat",
            "eat\0",
        ] {
            assert_eq!(decode(near_miss), UseAnimation::None, "{near_miss:?}");
        }
        assert_eq!(
            consumable_animation(&serde_json::json!({})),
            UseAnimation::Eat
        );
        assert_eq!(
            consumable_animation(&serde_json::json!({"animation": "drink"})),
            UseAnimation::Drink
        );
        // Present-but-malformed is not absent: no invented eat.
        for malformed in [
            serde_json::Value::Null,
            serde_json::json!("eat"),
            serde_json::json!(["eat"]),
            serde_json::json!(3),
            serde_json::json!({"animation": null}),
            serde_json::json!({"animation": 3}),
            serde_json::json!({"animation": true}),
            serde_json::json!({"animation": ["drink"]}),
            serde_json::json!({"animation": {"name": "drink"}}),
            serde_json::json!({"animation": "bogus"}),
        ] {
            assert_eq!(consumable_animation(&malformed), UseAnimation::None);
        }
        // A name longer than every codec name folds by
        // length alone, without the UTF-16 lookup: a valid
        // prefix with a crafted tail, one byte past the
        // longest name, and a multibyte string whose byte
        // length alone rules it out all stay `None`, while
        // the longest name itself still decodes below.
        for long_name in [
            format!("eat{}", "x".repeat(4096)),
            "toot_hornx".to_string(),
            "é".repeat(64),
        ] {
            assert!(long_name.len() > MAX_ANIMATION_NAME_LEN);
            let long_name = long_name.as_str();
            assert_eq!(
                consumable_animation(&serde_json::json!({
                    "animation": long_name
                })),
                UseAnimation::None,
                "{long_name:.40}..."
            );
        }
        // Pin Horizon's codec table explicitly, in declaration
        // order: a round-trip through `ALL`/`name` alone would
        // still pass if two spellings were swapped in the core
        // table, silently changing which held-use pose a
        // consumable (or `item_use_animation`) starts in
        // production. Both entry points must agree per name.
        let codec_table = [
            ("none", UseAnimation::None),
            ("eat", UseAnimation::Eat),
            ("drink", UseAnimation::Drink),
            ("block", UseAnimation::Block),
            ("bow", UseAnimation::Bow),
            ("trident", UseAnimation::Trident),
            ("crossbow", UseAnimation::Crossbow),
            ("spyglass", UseAnimation::Spyglass),
            ("toot_horn", UseAnimation::TootHorn),
            ("brush", UseAnimation::Brush),
            ("bundle", UseAnimation::Bundle),
            ("spear", UseAnimation::Spear),
        ];
        assert_eq!(codec_table.len(), UseAnimation::ALL.len());
        // The length guard is exactly the longest codec
        // name: a longer core name must fail here, not fold
        // to `None` in `consumable_animation`.
        assert_eq!(
            codec_table.iter().map(|(name, _)| name.len()).max(),
            Some(MAX_ANIMATION_NAME_LEN)
        );
        for (index, (name, animation)) in
            codec_table.into_iter().enumerate()
        {
            assert_eq!(UseAnimation::ALL[index], animation);
            assert_eq!(animation.name(), name);
            assert_eq!(decode(name), animation);
            assert_eq!(
                consumable_animation(&serde_json::json!({
                    "animation": name
                })),
                animation
            );
        }
    }

    #[test]
    fn bedrock_identity_animation_is_vanilla_namespace_only() {
        for (item, animation) in [
            ("bow", UseAnimation::Bow),
            (":bow", UseAnimation::Bow),
            ("minecraft:crossbow", UseAnimation::Crossbow),
            ("minecraft:trident", UseAnimation::Trident),
            ("minecraft:shield", UseAnimation::Block),
            ("minecraft:spyglass", UseAnimation::Spyglass),
            ("minecraft:goat_horn", UseAnimation::TootHorn),
            ("minecraft:brush", UseAnimation::Brush),
            ("minecraft:bundle", UseAnimation::Bundle),
            ("minecraft:red_bundle", UseAnimation::Bundle),
            ("minecraft:light_blue_bundle", UseAnimation::Bundle),
            ("minecraft:light_gray_bundle", UseAnimation::Bundle),
            // Empty dye prefix is not a dyed bundle.
            ("_bundle", UseAnimation::None),
            (":_bundle", UseAnimation::None),
            ("minecraft:_bundle", UseAnimation::None),
            // Neither is a non-dye suffix lookalike: only the
            // sixteen dye spellings are dyed bundles, and
            // Bedrock has no legacy `silver_bundle`.
            ("minecraft:fake_bundle", UseAnimation::None),
            ("fake_bundle", UseAnimation::None),
            ("minecraft:silver_bundle", UseAnimation::None),
            ("minecraft:evil_bundle", UseAnimation::None),
            ("minecraft:stone", UseAnimation::None),
            // An addon item sharing a vanilla short name is a
            // plain Horizon `Item`: no vanilla pose by suffix.
            ("custom:bow", UseAnimation::None),
            ("custom:shield", UseAnimation::None),
            ("custom:red_bundle", UseAnimation::None),
            ("custom:goat_horn", UseAnimation::None),
            // Identity is exact, like the codec names.
            ("minecraft:Bow", UseAnimation::None),
            ("minecraft:bow:extra", UseAnimation::None),
            ("", UseAnimation::None),
            // A `[state]` suffix is the registry spelling of
            // the same vanilla item (the form
            // `bedrock_vanilla_short` accepts for the other
            // identity tables), including a colon inside the
            // state, which is not a namespace separator.
            ("minecraft:bow[foo=bar]", UseAnimation::Bow),
            ("bow[minecraft:direction=2]", UseAnimation::Bow),
            (":shield[foo=bar]", UseAnimation::Block),
            ("minecraft:red_bundle[foo=bar]", UseAnimation::Bundle),
            // The state drop does not widen identity: a
            // foreign namespace or a fake dyed bundle stays a
            // plain `Item` in registry spelling too.
            ("custom:bow[foo=bar]", UseAnimation::None),
            ("minecraft:fake_bundle[foo=bar]", UseAnimation::None),
            ("minecraft:bow:extra[foo=bar]", UseAnimation::None),
            // A malformed bracket suffix is not the registry
            // spelling: unclosed, empty, doubled, or followed
            // by junk must not acquire the pose by prefix.
            ("minecraft:bow[", UseAnimation::None),
            ("minecraft:bow[]", UseAnimation::None),
            ("minecraft:bow[foo=bar", UseAnimation::None),
            ("minecraft:bow[foo=bar]junk", UseAnimation::None),
            ("minecraft:bow[foo=bar][baz=1]", UseAnimation::None),
            ("minecraft:red_bundle[foo=bar]junk", UseAnimation::None),
            (":shield[foo=bar", UseAnimation::None),
            // Bracket shape alone is not a state: content that
            // names no `key=value` segment (blank, key-only,
            // empty key/value, doubled `=`, empty segment) is
            // not the registry spelling either.
            ("minecraft:bow[ ]", UseAnimation::None),
            ("minecraft:bow[foo]", UseAnimation::None),
            ("minecraft:bow[=bar]", UseAnimation::None),
            ("minecraft:bow[foo=]", UseAnimation::None),
            ("minecraft:bow[foo==bar]", UseAnimation::None),
            ("minecraft:bow[foo=bar,]", UseAnimation::None),
            ("minecraft:bow[,foo=bar]", UseAnimation::None),
            ("minecraft:bow[foo=bar,,baz=1]", UseAnimation::None),
            ("minecraft:bow[foo bar=baz]", UseAnimation::None),
            ("minecraft:bow[foo=bar baz]", UseAnimation::None),
            // Unicode whitespace is not the ASCII-space
            // padding of the `, ` spelling: NBSP/em-space
            // around a key, value, or `=` is not a registry
            // state, however invisible it looks. (Unicode
            // `trim` used to strip it and hand out the pose.)
            ("minecraft:bow[\u{a0}foo=bar]", UseAnimation::None),
            ("minecraft:bow[foo=bar\u{a0}]", UseAnimation::None),
            ("minecraft:bow[foo\u{2003}=bar]", UseAnimation::None),
            ("minecraft:bow[foo=\u{a0}bar]", UseAnimation::None),
            // Punctuation/blank-only sides and a
            // non-identifier key name no state either, quoted
            // or not; neither does a doubled namespace colon.
            ("minecraft:bow[...=---]", UseAnimation::None),
            ("minecraft:bow[:::=:::]", UseAnimation::None),
            ("minecraft:bow[\" \"=\" \"]", UseAnimation::None),
            ("minecraft:bow[123=bar]", UseAnimation::None),
            ("minecraft:bow[a:b:c=bar]", UseAnimation::None),
            ("minecraft:bow[:foo=bar]", UseAnimation::None),
            ("minecraft:bow[foo:=bar]", UseAnimation::None),
            ("minecraft:bow[.foo=bar]", UseAnimation::None),
            ("minecraft:bow[foo=bar.]", UseAnimation::None),
            ("minecraft:bow[foo=-bar]", UseAnimation::None),
            // A well-formed suffix does not widen identity:
            // a non-candidate head stays plain (and is now
            // classified without validating its suffix).
            ("minecraft:stone[foo=bar]", UseAnimation::None),
            // Real registry/Bedrock state spellings still drop:
            // several segments, a namespaced key, and the
            // quoted key/value form.
            (
                "minecraft:bow[foo=bar,baz=1]",
                UseAnimation::Bow,
            ),
            // ASCII-space padding after the comma stays the
            // same registry spelling (only Unicode whitespace
            // above is rejected).
            (
                "minecraft:bow[foo=bar, baz=1]",
                UseAnimation::Bow,
            ),
            (
                "minecraft:shield[\"minecraft:cardinal_direction\"=\"north\"]",
                UseAnimation::Block,
            ),
            // Number-shaped values stay well-formed.
            ("minecraft:bow[foo=-1]", UseAnimation::Bow),
            ("minecraft:bow[foo=1.5]", UseAnimation::Bow),
            ("minecraft:bow[foo=bar-baz]", UseAnimation::Bow),
            // The longest candidate heads (`minecraft:` plus
            // a dyed bundle, 27 bytes) still classify in
            // registry spelling: the bounded `[` scan must
            // not cut them off. One byte longer is no
            // candidate at all.
            (
                "minecraft:light_blue_bundle[foo=bar]",
                UseAnimation::Bundle,
            ),
            (
                "minecraft:light_gray_bundle[foo=bar]",
                UseAnimation::Bundle,
            ),
            (
                "minecraft:light_blue_bundlex[foo=bar]",
                UseAnimation::None,
            ),
            // A quoted value keeps arbitrary string content
            // (spaces, a second `=`), but a bracket or control
            // character inside it — C1 controls included — is
            // not a state. These used to be caught by a
            // whole-suffix pre-scan; the quoted-value check
            // itself must keep catching them now that the
            // pre-scan is gone.
            ("minecraft:bow[foo=\"a b=c\"]", UseAnimation::Bow),
            // A comma inside a quoted value is string
            // content, not a segment separator (the plain
            // `split(',')` segmentation used to cut the
            // value in half and reject the registry
            // spelling); segments after it still parse.
            // Junk after the closing quote, an unclosed
            // quote swallowing the comma, and a comma inside
            // a quoted key (no identifier key contains one)
            // stay malformed.
            ("minecraft:bow[foo=\"a,b\"]", UseAnimation::Bow),
            ("minecraft:bow[foo=\"a,,b\"]", UseAnimation::Bow),
            (
                "minecraft:bow[foo=\"a,b\",baz=1]",
                UseAnimation::Bow,
            ),
            ("minecraft:bow[foo=\"a,b\"=c]", UseAnimation::None),
            ("minecraft:bow[foo=\"a,b]", UseAnimation::None),
            ("minecraft:bow[\"a,b\"=bar]", UseAnimation::None),
            ("minecraft:bow[foo=\"a[b\"]", UseAnimation::None),
            ("minecraft:bow[foo=\"a]b\"]", UseAnimation::None),
            ("minecraft:bow[foo=\"a\u{1}b\"]", UseAnimation::None),
            ("minecraft:bow[foo=\"a\u{7f}b\"]", UseAnimation::None),
            ("minecraft:bow[foo=\"a\u{85}b\"]", UseAnimation::None),
            // The quoted-value scan is byte-wise now: pin the
            // C1 boundaries it must still reject (`0xC2`
            // followed by `0x80..=0x9F`) and the first
            // non-control neighbours it must still accept
            // (NBSP is `0xC2 0xA0`, just past the C1 range),
            // plus multibyte content around the ASCII
            // alphanumeric that names the value. A quoted
            // value naming nothing in ASCII stays malformed
            // however many multibyte letters it carries.
            ("minecraft:bow[foo=\"a\u{80}b\"]", UseAnimation::None),
            ("minecraft:bow[foo=\"a\u{9f}b\"]", UseAnimation::None),
            ("minecraft:bow[foo=\"a\u{a0}b\"]", UseAnimation::Bow),
            (
                "minecraft:bow[foo=\"é\u{1f600}1\"]",
                UseAnimation::Bow,
            ),
            ("minecraft:bow[foo=\"é\"]", UseAnimation::None),
            ("minecraft:bow[\"a[b\"=bar]", UseAnimation::None),
            ("minecraft:bow[foo\u{85}=bar]", UseAnimation::None),
            // The segment walk now stops at the first byte
            // no valid token could contain instead of
            // scanning to the `=`/comma first: an invalid
            // byte mid-key or mid-value, an interior space
            // (padding only counts around a side), and junk
            // after a closing quote all stay malformed, and
            // the padding spellings around sides, `=`, and
            // the comma that the trim-based check accepted
            // still classify.
            ("minecraft:bow[a!b=bar]", UseAnimation::None),
            ("minecraft:bow[a b=bar]", UseAnimation::None),
            ("minecraft:bow[\"foo\"junk=bar]", UseAnimation::None),
            ("minecraft:bow[foo=a!b]", UseAnimation::None),
            ("minecraft:bow[foo=a b]", UseAnimation::None),
            ("minecraft:bow[foo=\"a\"junk]", UseAnimation::None),
            ("minecraft:bow[foo=a\"b]", UseAnimation::None),
            (
                "minecraft:bow[ foo = bar , baz = 1 ]",
                UseAnimation::Bow,
            ),
            (
                "minecraft:bow[\"foo\" = \"a,b\" , baz=1]",
                UseAnimation::Bow,
            ),
            // The token-shape rules are decided during the
            // segment walk now, not by re-scanning each
            // delimited token: pin every rule the fused walk
            // carries — a quoted key's first byte and colon
            // position, a side naming nothing, a value's
            // leading `:`/`.`/`-` and second colon — plus
            // the neighbours that stay well-formed (a key
            // colon before `_`, a value colon before a
            // digit), so the fusion cannot widen or narrow
            // the registry spelling.
            ("minecraft:bow[\"123\"=bar]", UseAnimation::None),
            ("minecraft:bow[\"a:1\"=bar]", UseAnimation::None),
            ("minecraft:bow[a:1=bar]", UseAnimation::None),
            ("minecraft:bow[a:_b=bar]", UseAnimation::Bow),
            ("minecraft:bow[_=bar]", UseAnimation::None),
            ("minecraft:bow[\"_\"=bar]", UseAnimation::None),
            ("minecraft:bow[foo=_]", UseAnimation::None),
            ("minecraft:bow[foo=\"---\"]", UseAnimation::None),
            ("minecraft:bow[foo=a:b:c]", UseAnimation::None),
            ("minecraft:bow[foo=a:1]", UseAnimation::Bow),
            ("minecraft:bow[foo=:bar]", UseAnimation::None),
            ("minecraft:bow[foo=.5]", UseAnimation::None),
            ("minecraft:bow[foo=-]", UseAnimation::None),
            ("minecraft:bow[foo=--1]", UseAnimation::None),
        ] {
            assert_eq!(bedrock_held_use_animation(item), animation, "{item}");
        }
        // All sixteen dye spellings, spelled literally: the
        // code reads the firework dye table, so deriving the
        // expectation from that table would pin nothing.
        for dye in [
            "white",
            "orange",
            "magenta",
            "light_blue",
            "yellow",
            "lime",
            "pink",
            "gray",
            "light_gray",
            "cyan",
            "purple",
            "blue",
            "brown",
            "green",
            "red",
            "black",
        ] {
            let item = format!("minecraft:{dye}_bundle");
            assert_eq!(
                bedrock_held_use_animation(&item),
                UseAnimation::Bundle,
                "{item}"
            );
        }
        // Crafted long names: a head longer than every
        // candidate, a foreign head, and a candidate whose
        // first state segment is already malformed all stay
        // plain however long the tail is — and now reject
        // without scanning that tail (bounded head scan,
        // short-circuiting segment check). A long well-formed
        // state on a candidate, longest head included, still
        // classifies. The results are pinned here; the scan
        // bound itself is the `MAX_CANDIDATE_HEAD` cut.
        let long_tail = "x".repeat(4096);
        for item in [
            format!("minecraft:stone{long_tail}"),
            format!("minecraft:stone[{long_tail}=bar]"),
            format!("custom:bow[{long_tail}]"),
            format!("minecraft:bow[foo,{long_tail}=bar]"),
            format!("minecraft:bow[!={long_tail}]"),
            // A first byte neither side could start with
            // rejects before the tail is scanned (key peek
            // before the `=` search, value peek before the
            // segment-end scan); results pinned here.
            format!("minecraft:bow[!{long_tail}=bar]"),
            format!("minecraft:bow[foo=!{long_tail}]"),
            // An invalid byte after a valid first byte also
            // rejects where it stands now, not after a scan
            // of the tail to the `=`/segment end: mid-key,
            // mid-value, an interior space, junk after a
            // closing quote, and an early control inside a
            // quoted value. Results pinned here; the early
            // stop itself is the single-pass walk.
            format!("minecraft:bow[a!{long_tail}=bar]"),
            format!("minecraft:bow[foo=a!{long_tail}]"),
            format!("minecraft:bow[a {long_tail}=bar]"),
            format!("minecraft:bow[foo=a {long_tail}]"),
            format!("minecraft:bow[foo=\"a\"{long_tail}]"),
            format!("minecraft:bow[foo=\"a\u{1}{long_tail}\"]"),
            // The fused token checks also reject where they
            // stand: a quoted key starting with a digit, a
            // key colon before a digit, a second value
            // colon, and a value leading with `:` or `-`
            // not before a digit no longer scan the tail
            // to delimit the token first. Results pinned
            // here; the early stop is the fused walk.
            format!("minecraft:bow[\"1{long_tail}\"=bar]"),
            format!("minecraft:bow[a:1{long_tail}=bar]"),
            format!("minecraft:bow[foo=a:b:{long_tail}]"),
            format!("minecraft:bow[foo=:{long_tail}]"),
            format!("minecraft:bow[foo=-{long_tail}]"),
        ] {
            assert_eq!(
                bedrock_held_use_animation(&item),
                UseAnimation::None,
                "{item:.40}..."
            );
        }
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo={long_tail}]"
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:light_blue_bundle[foo={long_tail}]"
            )),
            UseAnimation::Bundle
        );
        // A long quoted value still classifies (its scan is
        // the byte pass above, not a per-char decode), and a
        // C1 control at the very end of one still rejects.
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"{long_tail}\"]"
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"{long_tail}\u{9f}\"]"
            )),
            UseAnimation::None
        );
        // A comma deep inside a long quoted value is still
        // content, and the segment after it still parses.
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"{long_tail},x\",baz=1]"
            )),
            UseAnimation::Bow
        );
        // The quoted walk now skips clean 8-byte chunks
        // once the value names something: a closing
        // quote or an interesting byte (bracket, control,
        // DEL, C1) at every chunk-boundary offset still
        // decides the verdict, and a bracket/control/C1
        // after a long clean run still rejects — the
        // skip must not jump the byte, or the `0xC2`
        // pair, that the byte walk would have caught.
        for offset in [0usize, 1, 7, 8, 9, 15, 16, 17, 24] {
            let run = "x".repeat(offset);
            assert_eq!(
                bedrock_held_use_animation(&format!(
                    "minecraft:bow[foo=\"a{run}\"]"
                )),
                UseAnimation::Bow,
                "offset {offset}"
            );
            for bad in ["[", "]", "\u{1}", "\u{7f}", "\u{85}"] {
                assert_eq!(
                    bedrock_held_use_animation(&format!(
                        "minecraft:bow[foo=\"a{run}{bad}b\"]"
                    )),
                    UseAnimation::None,
                    "offset {offset} bad {bad:?}"
                );
            }
        }
        for bad in ["[", "]", "\u{1}", "\u{85}"] {
            assert_eq!(
                bedrock_held_use_animation(&format!(
                    "minecraft:bow[foo=\"{long_tail}{bad}\"]"
                )),
                UseAnimation::None,
                "long run bad {bad:?}"
            );
        }
        // Naming late still names (the chunk skip only
        // starts once it does), naming never still
        // rejects however long the value, and the
        // multibyte-heavy values that keep falling back
        // to the byte walk — NBSP pairs carry a `0xC2`
        // in every chunk — classify and reject by the
        // same rules as short ones.
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"---{long_tail}\"]"
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"{}\"]",
                "-".repeat(4096)
            )),
            UseAnimation::None
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"a{}\"]",
                "\u{a0}".repeat(2048)
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"{}\"]",
                "\u{a0}".repeat(2048)
            )),
            UseAnimation::None
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"a{}\"]",
                "é".repeat(2048)
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=\"{}\"]",
                "é".repeat(2048)
            )),
            UseAnimation::None
        );
        // The unquoted key/value walks now skip whole
        // word chunks: an invalid byte, a second colon, a
        // digit after a key colon, or trailing
        // punctuation at every chunk-boundary offset
        // still decides the verdict, a long well-formed
        // key classifies like the long value above, and
        // an underscore-only side still names nothing
        // however many chunks it spans.
        for offset in [0usize, 1, 7, 8, 9, 15, 16, 17, 24] {
            let run = "x".repeat(offset);
            for (item, animation) in [
                (
                    format!("minecraft:bow[a{run}=bar]"),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[foo=a{run}]"),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[a{run}!=bar]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=a{run}!]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[a{run}:b:c=bar]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=a{run}:b:c]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[a{run}:1=bar]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[a{run}.=bar]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=a{run}.]"),
                    UseAnimation::None,
                ),
            ] {
                assert_eq!(
                    bedrock_held_use_animation(&item),
                    animation,
                    "offset {offset}: {item}"
                );
            }
        }
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[{long_tail}=bar]"
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[_{long_tail}=bar]"
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo=_{long_tail}]"
            )),
            UseAnimation::Bow
        );
        let underscores = "_".repeat(4096);
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[{underscores}=bar]"
            )),
            UseAnimation::None
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[foo={underscores}]"
            )),
            UseAnimation::None
        );
        // ASCII-space padding around a side is skipped a
        // whole all-space chunk at a time now, not byte by
        // byte: padding at every chunk-boundary offset, at
        // each of the four padding positions (before the
        // key, around `=`, after the value, after the
        // comma), still classifies, and what follows the
        // padding still decides the verdict — junk, an
        // interior space, a trailing comma, or a tab/NBSP
        // the skip must stop at all stay malformed however
        // long the run before them is.
        for offset in [0usize, 1, 2, 7, 8, 9, 15, 16, 17, 24] {
            let pad = " ".repeat(offset);
            for (item, animation) in [
                (
                    format!("minecraft:bow[{pad}foo=bar]"),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[foo{pad}=bar]"),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[foo={pad}bar]"),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[foo=bar{pad}]"),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[foo=bar,{pad}baz=1]"),
                    UseAnimation::Bow,
                ),
                (
                    format!(
                        "minecraft:bow[\"foo\"{pad}={pad}\"a,b\"{pad},{pad}baz=1]"
                    ),
                    UseAnimation::Bow,
                ),
                (
                    format!("minecraft:bow[{pad}!foo=bar]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo{pad} bar=baz]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo={pad}]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=bar{pad} junk]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=bar{pad},]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=bar,{pad}]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[{pad}\tfoo=bar]"),
                    UseAnimation::None,
                ),
                (
                    format!("minecraft:bow[foo=bar{pad}\u{a0}]"),
                    UseAnimation::None,
                ),
            ] {
                assert_eq!(
                    bedrock_held_use_animation(&item),
                    animation,
                    "offset {offset}: {item}"
                );
            }
        }
        let long_pad = " ".repeat(4096);
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[{long_pad}foo{long_pad}={long_pad}bar{long_pad}]"
            )),
            UseAnimation::Bow
        );
        assert_eq!(
            bedrock_held_use_animation(&format!(
                "minecraft:bow[{long_pad}!foo=bar]"
            )),
            UseAnimation::None
        );
    }
}

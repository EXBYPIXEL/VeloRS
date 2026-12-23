//! Validated resource identifiers (`Identifier`), with Java hashing and
//! path-first ordering. Copy-first from vanilla: the constructor validation
//! (`validNamespaceChar`/`validPathChar` under
//! `isValidNamespace`/`isValidPath`, including the lone `..` namespace
//! refusal and empty namespace/path being valid), `parse`/`tryParse`
//! defaulting a missing or empty namespace to `minecraft`,
//! `withDefaultNamespace`, `bySeparator`, `hashCode`
//! (`31 * namespace.hashCode() + path.hashCode()`) and `compareTo`
//! (path first, then namespace) match vanilla; only the Rust surface
//! (`Result`/`Option` instead of throwing/`null`, `parse_namespaced` for
//! Bedrock callers that require an explicit namespace) is harmonized.
//!
//! Bedrock status: live through `parse_namespaced` (the Bedrock
//! registry gate: explicit namespace/path and no empty, dot-only,
//! trailing-dot, Windows-device or over-255-byte segment, stricter
//! than vanilla `parse`; also the gate for
//! horizon-protocol custom-component install, horizon-world carrier
//! cells and horizon-mod-runtime registry keys)/`from_parts` in `src/`,
//! `parse` (`by_separator` with `:`, via the single-pass borrowed
//! split)/`parse_or_keep`/`try_parse`
//! in vendored crates, and horizon-client-core's `parse_identifier`/
//! `normalize_id`, which now delegate here (their local validator copy is
//! deleted, so command/entity id canonicalisation is this module's
//! output). `by_separator` is live in production through scoreboard
//! `criteria_by_name` (its local `bySeparator` validator copy deleted),
//! reached from horizon-command's `ArgType::Criteria` argument parsing,
//! so canonical criteria names / invalid-criteria refusal are this
//! module's output. `with_default_namespace` is reached via
//! `by_separator`; `hash_code`/`heap_bytes` are test-only (the
//! `JavaKey` impl reads the stored hash directly). horizon-assets' `json::identifier`
//! validator copy is likewise deleted (delegates to `parse`, so asset
//! model/blockstate/component id canonicalisation — and refusal of
//! `..:x`/`a:`/`:` — is this module's output). horizon-command's
//! component validator copy is likewise deleted (delegates to `parse`,
//! keeping only the data-fixer-upper refusal message). horizon-world
//! datafix `identifier` delegates to `try_parse` (so datafix
//! `ensureNamespaced` canonicalisation — and refusal of `..:x`/`a:` —
//! is this module's output) and horizon-assets
//! `item_model::identifier`/`is_canonical_identifier` delegate to
//! `parse` (so item-model id canonicalisation/refusal is this module's
//! output). horizon-world `attributes::Modifier::new` likewise delegates
//! to `parse` plus the `JavaKey` hash (its local charset/hash copy is
//! deleted, so modifier-id canonicalisation — and refusal of
//! `..:x`/`a:`/`:` — is this module's output, reached in production
//! through effect attribute templates). The last charset copies are
//! likewise deleted, each keeping only its extra local constraint:
//! horizon-world datafix `fixes_a::by_separator` delegates to
//! `by_separator` (keeping its refusal of an empty text or a trailing
//! first dot, where vanilla `bySeparator("a.", '.')` is
//! `minecraft:a.`), horizon-world `conditions::feature_id` delegates
//! to `try_parse` plus a nonempty path, `src/live48/router.rs`
//! root-name validation delegates to `try_parse` plus a nonempty path
//! (keeping its pre-existing acceptance of a lone `..` namespace into
//! the registry lookup, via `is_valid_path`), and the borrowed UTF-16
//! variants in horizon-items (`properties::resolvable`, ingredient
//! equality) delegate to `validated_utf16_parts` /
//! `canonical_utf16_units`, which validate/canonicalise Java strings
//! without decoding, with `parse`'s trailing-`:` refusal (`a:`/`:` are
//! refused, never an empty path, and a lone `:` never canonicalises
//! to `minecraft:`). horizon-items `properties::same_item_id` /
//! `item_matches` likewise delegate their borrowed parse split to
//! `borrowed_parse_parts` (their local `identifier_parts` copy is
//! deleted), so anvil repair-material matching — reached in
//! production from `src/items.rs::is_repair_material` — compares the
//! namespace/path this module splits and validates. horizon-gameplay
//! `stats::valid_canonical` likewise delegates to
//! `is_valid_namespace`/`is_valid_path` (keeping
//! only its nonempty namespace/path constraint), so which stat
//! type/key ids `Stats::add`/`reset`/`set_received` accept — reached
//! in production from `src/player.rs` — is this module's output. The
//! live48 charset copies are likewise deleted: `generator_decoration`
//! `canonical_feature_name` delegates to `try_parse` plus a nonempty
//! path, `cave::valid_recorded_id` to `parse_namespaced` plus its
//! path-segment constraint, and `biome_predicate`
//! `canonical_required_tag` to `try_parse` plus its path-segment
//! constraint (so a lone `..` namespace is now refused in the first
//! two as vanilla refuses it). Vanilla `isAllowedInIdentifier` likewise
//! lives here (`is_allowed_in_identifier`/`_byte`): horizon-command's
//! `is_id_char`/`read_identifier` delegate to it, their local charset
//! copy deleted, so which characters a production Bedrock command id
//! token consumes is this module's output.
//! `src/plugins.rs::normalize_item_id` likewise delegates its
//! split/charset copy to `borrowed_parse_parts` (keeping only
//! its Bedrock plugin-API constraints: no `/` path, no leading
//! or trailing `:`), so which plugin block/item ids canonicalise
//! into item payloads and block/item arguments — and refusal of
//! `..:x` — is this module's output. `src/live48/biome_source.rs`
//! `bare_minecraft_name` likewise delegates its split/charset copy to
//! `borrowed_parse_parts` (keeping only its `minecraft`-namespace and
//! nonempty-path constraints), so which biome/preset/tag spellings
//! resolve to a Bedrock biome id or canonicalise in a decoded
//! definition is this module's output. Storage is one boxed canonical
//! `namespace:path` string (namespace/path are slices of it) and the
//! Java hash is the `31 * namespace.hashCode() + path.hashCode()` fold
//! over the validated ASCII bytes (each byte is its own UTF-16 unit,
//! so no UTF-8 decode/`encode_utf16` pass): every constructor
//! (`parse`/`parse_namespaced`, `from_parts`/`with_default_namespace`
//! and `by_separator`, whose ASCII pass folds the segment hashes it
//! splits on and whose non-ASCII form routes through the fused
//! `from_parts`) folds it inside its validation pass instead of
//! rescanning both parts afterwards through
//! `java_hash_map::java_string_hash_utf16`, the crate's one
//! `String.hashCode` owner, a defaulted namespace takes the
//! compile-time `DEFAULT_NAMESPACE_HASH` instead of refolding the
//! constant `minecraft` on every bare id (an explicit
//! `minecraft:` prefix in `borrowed_parse_parts`/`parse`/
//! `parse_namespaced` takes that same constant behind one prefix
//! compare, scanning only the path), and regression tests pin
//! the fused folds and that
//! constant against that owner.
//! Rust `Hash` and `Eq` cover the canonical string only
//! (`namespace_len` and the Java hash derive from it; hashing or
//! comparing all three was redundant work per registry lookup), and
//! `Eq` first takes the `Arc` identity fast path `Ord` already had,
//! so comparing a clone with its source does not rescan that string.
//! `Debug` is the canonical id (vanilla `toString`), not the storage
//! layout, and `parse_or_keep` canonicalises from borrowed parts
//! without building an owned `Identifier` per loot/query id. The
//! three charset predicates (namespace/path/`isAllowedInIdentifier`)
//! read one compile-time flags table generated from the vanilla
//! charset definition, instead of each re-running its range checks
//! on every byte of every parse/validation/command-token scan.
//!
//! Visibility audit (grep over `src/` and `crates/`, this file
//! excluded): no `pub` surface here is demotable from this file alone.
//! Direct non-test `src/` callers keep `Identifier`,
//! `DEFAULT_NAMESPACE`, `borrowed_parse_parts`, `from_parts`, `parse`
//! (also `mod_api::Identifier::parse` in `src/plugins.rs`:
//! horizon-mod-vocab re-exports this type, so plugin item-id
//! normalisation is this module's output), `parse_namespaced`,
//! `try_parse`, `is_valid_path`, `namespace` and
//! `path` public. The remaining surfaces have non-test callers in
//! separate crates — `IdentifierError` in horizon-command (and
//! same-crate `level_key`), `is_allowed_in_identifier`/
//! `is_allowed_in_identifier_byte` in horizon-command,
//! `is_valid_namespace` in horizon-world, horizon-gameplay and
//! horizon-items (and same-crate `level_id`), `validated_utf16_parts` and
//! `canonical_utf16_units` in horizon-items, `by_separator` in
//! horizon-world and horizon-client-core, and `parse_or_keep` in
//! horizon-world and horizon-items — that second group has no direct
//! `src/` caller, but its callers are non-test code in separate crates
//! whose normal (non-dev) horizon-core dependency does not enable
//! `test-support`, so `pub(crate)`, `#[cfg(test)]` or `test-support`
//! gating here would break their non-test builds. Read
//! `pub` on that second group as cross-crate reachability, not by
//! itself as proof of a Bedrock production path; compile-enforced
//! demotion first requires deleting or gating those callers. Already
//! demoted: `valid_namespace_char`, `valid_path_char`, `hash_code`
//! and `heap_bytes` are `#[cfg(test)]` (production reads the stored
//! hash and the byte charset directly); the UTF-16 validators are
//! likewise `#[cfg(test)]` (production `validated_utf16_parts`
//! fuses their checks into its split pass) and
//! `with_default_namespace` is private.
use crate::java_hash_map::JavaKey;
#[cfg(test)]
use crate::java_hash_map::java_string_hash_utf16;
use std::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};
/// One boxed canonical `namespace:path` string (the vanilla `toString`
/// form) plus the namespace length, instead of two boxed parts: parsing
/// allocates the `Arc` and this string only, and `Display` is a single
/// `pad` of the stored form. The namespace/path slices are split
/// at the one `:` the validators guarantee (neither part may contain
/// another).
struct Data {
    canonical: Box<str>,
    namespace_len: usize,
    hash: i32,
}
/// Hash and compare the canonical string only: `namespace_len` and
/// the stored Java hash are both derived from it, so the derived
/// impls hashed and compared three values that can never disagree
/// between equal identifiers — pure extra work on every
/// registry-map lookup, where `Hash` already covered the canonical
/// string alone but derived `Eq` still compared the derived fields
/// after it. Equal canonical strings still hash equal, as `Eq`
/// requires, and `Ord` (path, then namespace) is `Equal` exactly
/// when the canonical strings are.
impl PartialEq for Data {
    fn eq(&self, other: &Self) -> bool {
        self.canonical == other.canonical
    }
}
impl Eq for Data {}
impl Hash for Data {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.canonical.hash(state);
    }
}
#[derive(Clone, Hash)]
pub struct Identifier(Arc<Data>);
/// Equality is the canonical string alone (see `Data`), with the
/// same clone fast path `Ord` takes: clones share the one immutable
/// `Data`, so they are the same identifier and rescanning the
/// canonical string to prove it — as the derived `Arc` equality
/// did on every hash-map/`contains` comparison against a cloned
/// registry key — is pure extra work. Distinct allocations first
/// compare the stored Java hash (derived from the canonical string,
/// so a mismatch proves inequality in O(1) instead of rescanning a
/// long shared prefix such as `minecraft:` to the first differing
/// byte), then the canonical strings, so equal identifiers hash
/// equal (the derived `Hash` covers that string through `Data`)
/// and `Eq` agrees with `Ord` being `Equal` exactly for them.
impl PartialEq for Identifier {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || (self.0.hash == other.0.hash && self.0.canonical == other.0.canonical)
    }
}
impl Eq for Identifier {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentifierError {
    Namespace,
    Path,
}
impl fmt::Display for IdentifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `pad`, not `write_str`: the latter ignores the formatter's
        // width/alignment/fill/precision, so `{:>30}` on an error (or
        // an identifier below) silently produced unpadded output.
        f.pad(match self {
            Self::Namespace => "invalid identifier namespace",
            Self::Path => "invalid identifier path",
        })
    }
}
impl std::error::Error for IdentifierError {}
/// The three vanilla charsets as one compile-time flags table, the
/// single charset owner every predicate below reads: bit 0 is
/// `validNamespaceChar` (`[a-z0-9_.-]`), bit 1 `validPathChar`
/// (namespace plus `/`), bit 2 `isAllowedInIdentifier` (path plus
/// `:`). The range-check form compiled to two range tests and a
/// bit-test branch per byte, and these predicates run on every
/// byte of every fused parse/validation pass and command-token
/// scan; the table is one load and a mask, branchless, for 256
/// bytes of rodata. The exhaustive test below pins all 256 bytes
/// against the explicit charsets, so a generation typo here cannot
/// drift from vanilla.
const CHARSET_FLAGS: [u8; 256] = {
    let mut flags = [0u8; 256];
    let mut byte = 0usize;
    while byte < 256 {
        let c = byte as u8;
        let namespace = matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-');
        let path = namespace || c == b'/';
        let allowed = path || c == b':';
        flags[byte] =
            (namespace as u8) | ((path as u8) << 1) | ((allowed as u8) << 2);
        byte += 1;
    }
    flags
};

#[inline]
fn valid_namespace_byte(c: u8) -> bool {
    CHARSET_FLAGS[c as usize] & 0b001 != 0
}

#[inline]
fn valid_path_byte(c: u8) -> bool {
    CHARSET_FLAGS[c as usize] & 0b010 != 0
}

#[inline]
fn allowed_in_identifier_byte(c: u8) -> bool {
    CHARSET_FLAGS[c as usize] & 0b100 != 0
}

/// Vanilla `splitOn`: split at the first `separator` only when
/// something follows it; a trailing separator (or none) is no split,
/// leaving the whole text as the path under `minecraft`, for
/// `by_separator` with a non-ASCII separator (the ASCII form is
/// fused into `by_separator`'s single pass, as `borrowed_parse_parts`
/// is the single-pass `:` equivalent `parse` is built on). Both are
/// pinned exhaustively in the tests against the
/// `split_on`+`from_parts` reference model so the
/// trailing-separator refusal cannot drift.
#[inline]
fn split_on(text: &str, separator: char) -> Option<(&str, &str)> {
    match text.find(separator) {
        Some(index) if index + separator.len_utf8() < text.len() => {
            Some((&text[..index], &text[index + separator.len_utf8()..]))
        }
        _ => None,
    }
}

/// The canonical `namespace:path` string, built once here for
/// `from_parts` (which boxes it) and `parse_or_keep` (which returns
/// it), instead of each restating the capacity/push sequence.
fn canonical_string(namespace: &str, path: &str) -> String {
    let mut canonical = String::with_capacity(namespace.len() + 1 + path.len());
    canonical.push_str(namespace);
    canonical.push(':');
    canonical.push_str(path);
    canonical
}

/// Index of the first `:` unit in a borrowed Java string, shared by
/// the two UTF-16 split/canonicalise surfaces below.
#[inline]
fn utf16_colon(value: &[u16]) -> Option<usize> {
    value.iter().position(|&c| c == u16::from(b':'))
}
impl Identifier {
    /// Vanilla `Identifier.DEFAULT_NAMESPACE`.
    pub const DEFAULT_NAMESPACE: &'static str = "minecraft";

    /// Java `String.hashCode` of `DEFAULT_NAMESPACE`, folded at
    /// compile time: a missing/empty namespace is the common bare-id
    /// form, and refolding the constant `minecraft` through
    /// `java_string_hash_utf16` on every such parse/construction was
    /// pure repeated work. The regression test below pins this
    /// against that owner, so the constant cannot drift from it.
    const DEFAULT_NAMESPACE_HASH: i32 = {
        let bytes = Self::DEFAULT_NAMESPACE.as_bytes();
        let mut hash = 0i32;
        let mut index = 0;
        while index < bytes.len() {
            hash = hash.wrapping_mul(31).wrapping_add(bytes[index] as i32);
            index += 1;
        }
        hash
    };

    /// Vanilla `validNamespaceChar`: `[a-z0-9_.-]`. This is a per-character
    /// predicate only; `is_valid_namespace` additionally refuses the lone
    /// `..` namespace even though `.` itself is a valid namespace char.
    #[cfg(test)]
    fn valid_namespace_char(c: char) -> bool {
        u8::try_from(c).is_ok_and(valid_namespace_byte)
    }

    /// Vanilla `validPathChar`: `[a-z0-9/._-]`, the namespace charset plus
    /// `/`. Test-only name: production validators delegate to
    /// `valid_path_byte` and `is_allowed_in_identifier` to its byte
    /// surface, so no second char-charset copy is compiled in.
    #[cfg(test)]
    fn valid_path_char(c: char) -> bool {
        u8::try_from(c).is_ok_and(valid_path_byte)
    }

    /// Vanilla `isValidNamespace`: every character in `[a-z0-9_.-]`
    /// (the empty namespace is valid; the constructor stores it as
    /// `minecraft`), except the lone `..`, which is refused.
    #[must_use]
    #[inline]
    pub fn is_valid_namespace(namespace: &str) -> bool {
        namespace != ".." && namespace.bytes().all(valid_namespace_byte)
    }

    /// Vanilla `isValidPath`: every character in `[a-z0-9/._-]`
    /// (the empty path, and `..` as a path, are valid).
    #[must_use]
    #[inline]
    pub fn is_valid_path(path: &str) -> bool {
        path.bytes().all(valid_path_byte)
    }

    /// Vanilla `isAllowedInIdentifier`: the characters `Identifier.read`
    /// consumes — `[a-z0-9_:/.-]`, the union of the namespace and path
    /// charsets plus the `:` separator. Live in production through
    /// horizon-command's `is_id_char`/`read_identifier` (its local
    /// charset copy is deleted), so which characters a Bedrock command
    /// id token consumes — and where it stops — is this module's output.
    #[must_use]
    #[inline]
    pub fn is_allowed_in_identifier(c: char) -> bool {
        // One union-charset owner (the byte surface below), not a
        // char restatement of it: non-ASCII is never allowed.
        u8::try_from(c).is_ok_and(Self::is_allowed_in_identifier_byte)
    }

    /// `is_allowed_in_identifier` over a raw byte, for byte-wise readers
    /// scanning a UTF-8 command line without decoding it.
    #[must_use]
    #[inline]
    pub fn is_allowed_in_identifier_byte(b: u8) -> bool {
        allowed_in_identifier_byte(b)
    }

    /// `is_valid_namespace` over a borrowed Java (UTF-16) string, without
    /// decoding it: a unit outside ASCII `[a-z0-9_.-]` (a surrogate
    /// included) is invalid, as is the lone `..`. Test-only reference
    /// form: production `validated_utf16_parts` fuses this check into
    /// its single split pass instead of rescanning the namespace.
    #[cfg(test)]
    fn is_valid_namespace_utf16(namespace: &[u16]) -> bool {
        namespace != [u16::from(b'.'); 2]
            && namespace
                .iter()
                .all(|&c| u8::try_from(c).is_ok_and(valid_namespace_byte))
    }

    /// `is_valid_path` over a borrowed Java (UTF-16) string, without
    /// decoding it: a unit outside ASCII `[a-z0-9/._-]` is invalid.
    /// Test-only reference form, as `is_valid_namespace_utf16` above.
    #[cfg(test)]
    fn is_valid_path_utf16(path: &[u16]) -> bool {
        path.iter()
            .all(|&c| u8::try_from(c).is_ok_and(valid_path_byte))
    }

    /// Borrowed `parse` (`bySeparator` with `:`) parts over a Java
    /// string, without decoding it: split at the first `:` only when
    /// something follows it, so a trailing `:` leaves the whole text
    /// as the path and is refused (`:` is no path character), exactly
    /// as `borrowed_parse_parts`/`parse` refuse `a:` and `:`. A
    /// missing or empty namespace is `None`, i.e. `minecraft`; the
    /// empty string is `minecraft:` with an empty path. `None` when
    /// either part fails namespace/path validation. Live in
    /// production through horizon-items `properties::resolvable`
    /// (`Identifier.CODEC` over NBT strings, holder-set tag names and
    /// resolvable provider keys), so which of those spellings decode
    /// at all is this split's output.
    pub fn validated_utf16_parts(value: &[u16]) -> Option<(Option<&[u16]>, &[u16])> {
        // One pass instead of `utf16_colon` scanning to the `:` and
        // the two UTF-16 validators then rescanning both parts (the
        // namespace twice) on every NBT id, as `borrowed_parse_parts`
        // already fused the `&str` split: every unit must be a path
        // unit or the one `:`; a `/` before that `:` is the only path
        // unit the namespace charset refuses, and the lone `..`
        // namespace is refused at the `:`, so this accepts exactly
        // what the split-then-validate form accepted. The exhaustive
        // reference test below pins that equivalence.
        let mut colon = None;
        let mut namespace_has_slash = false;
        for (index, &unit) in value.iter().enumerate() {
            if unit == u16::from(b':') {
                // A namespace the charset refuses (`/` in it, or the
                // lone `..`) dooms the split at the `:` itself: `:`
                // is no path unit, so the whole-text fallback cannot
                // validate either, and scanning the path suffix
                // before refusing was wasted work on every such id.
                if colon.is_some()
                    || namespace_has_slash
                    || &value[..index] == [u16::from(b'.'); 2]
                {
                    return None;
                }
                colon = Some(index);
            } else if u8::try_from(unit).is_ok_and(valid_path_byte) {
                namespace_has_slash |= unit == u16::from(b'/') && colon.is_none();
            } else {
                return None;
            }
        }
        match colon {
            // Trailing `:`: no split, the whole text is the path and
            // `:` is no path character, as `parse` refuses it.
            Some(index) if index + 1 == value.len() => None,
            Some(index) => {
                let namespace = &value[..index];
                Some(((!namespace.is_empty()).then_some(namespace), &value[index + 1..]))
            }
            None => Some((None, value)),
        }
    }

    /// The canonical units of a borrowed Java string for equality only,
    /// without validation or decoding: a missing namespace, or an
    /// empty one before a nonempty path, gains `minecraft:` (the
    /// empty string included, as `parse("")` is `minecraft:`); an
    /// explicit namespace is kept as written, and so is a lone `:`,
    /// which `bySeparator` leaves as the whole path and `parse`
    /// refuses — it must not compare equal to `minecraft:`/`""`.
    /// Other invalid spellings canonicalise the same way instead of
    /// being refused.
    #[inline]
    pub fn canonical_utf16_units(value: &[u16]) -> impl Iterator<Item = u16> + '_ {
        // The default prefix as prebuilt UTF-16 units, generated
        // from `DEFAULT_NAMESPACE` at compile time: the `&str` form
        // ran `encode_utf16` over `minecraft:` on every defaulted
        // id, re-decoding its UTF-8 byte by byte (with a surrogate
        // branch per unit) to yield the same ten units, and its
        // inexact `size_hint` hid the canonical length from
        // equality/collect callers. Two copied slices chain with an
        // exact `size_hint` and no decode at all.
        static DEFAULT_PREFIX: [u16; 10] = {
            let bytes = Identifier::DEFAULT_NAMESPACE.as_bytes();
            let mut units = [0u16; 10];
            let mut index = 0;
            while index < bytes.len() {
                units[index] = bytes[index] as u16;
                index += 1;
            }
            units[bytes.len()] = b':' as u16;
            units
        };
        let (prefix, path): (&[u16], &[u16]) = match utf16_colon(value) {
            Some(0) if value.len() > 1 => (&DEFAULT_PREFIX, &value[1..]),
            None => (&DEFAULT_PREFIX, value),
            Some(_) => (&[], value),
        };
        prefix.iter().copied().chain(path.iter().copied())
    }

    /// Borrowed `parse` (`bySeparator` with `:`) parts, without
    /// building an owned `Identifier`: split at the first `:` only
    /// when something follows it, so a trailing `:` leaves the whole
    /// text as the path and is refused (`:` is no path character); a
    /// missing/empty namespace defaults to `minecraft`. `None` exactly
    /// when `parse` refuses. Live in production through horizon-items
    /// `properties::same_item_id`/`item_matches` (their local
    /// `identifier_parts` split copy is deleted), reached from
    /// `src/items.rs::is_repair_material`, so which repair materials
    /// the anvil gate accepts is decided by these parts.
    #[inline]
    pub fn borrowed_parse_parts(text: &str) -> Option<(&str, &str)> {
        Self::borrowed_parse_parts_impl::<false>(text)
            .map(|(namespace, path, _hash)| (namespace, path))
    }

    /// `borrowed_parse_parts`, optionally also accumulating the
    /// vanilla Java hash (`31 * namespace.hashCode() +
    /// path.hashCode()`, each part the `h = 31 * h + unit` fold of
    /// `java_hash_map::java_string_hash_utf16` over the validated
    /// ASCII bytes, each byte its own UTF-16 unit) in the same
    /// pass, for `parse`: constructing the owned `Identifier` used
    /// to rescan both parts solely to fold that hash after this
    /// pass had already visited every byte. `HASH = false`
    /// (borrowed callers, which never read the hash) monomorphises
    /// the fold away, so they pay nothing for it. The segment fold
    /// restarts at the `:` — before it the bytes are the namespace
    /// (or, with no `:` at all, the whole path under the default
    /// namespace), after it they are the path — and a defaulted
    /// namespace takes the compile-time `DEFAULT_NAMESPACE_HASH`
    /// instead of refolding the constant `minecraft` per bare id.
    /// An explicit `minecraft:` prefix takes that same constant
    /// (see the fast path below), so the common fully-qualified
    /// form likewise never refolds it. The regression tests below
    /// pin the fused hash and that constant against the Java-hash
    /// owner and `from_parts`.
    #[inline]
    fn borrowed_parse_parts_impl<const HASH: bool>(
        text: &str,
    ) -> Option<(&str, &str, i32)> {
        // Explicit-`minecraft:` fast path: that prefix is a known
        // valid namespace and its hash is the compile-time
        // `DEFAULT_NAMESPACE_HASH`, so one `strip_prefix` compare
        // replaces ten iterations of the byte pass below (charset
        // table load, `:`/slash branches and, for `parse`, the
        // serial `31 * h + byte` fold) on the common
        // fully-qualified id; only the path is scanned, exactly as
        // the general pass scans it after the `:`. A trailing `:`
        // (empty path) and any second `:`/invalid path byte refuse
        // here, as the general pass refuses them. Text that merely
        // starts with `minecraft` (`minecraft` alone, the
        // `minecraftx:` namespace) falls through to that pass
        // unchanged, paying only the failed prefix compare.
        if let Some(path) = text
            .strip_prefix(Self::DEFAULT_NAMESPACE)
            .and_then(|rest| rest.strip_prefix(':'))
        {
            if path.is_empty() {
                return None;
            }
            let mut path_hash = 0i32;
            for &byte in path.as_bytes() {
                if !valid_path_byte(byte) {
                    return None;
                }
                if HASH {
                    path_hash = path_hash
                        .wrapping_mul(31)
                        .wrapping_add(i32::from(byte));
                }
            }
            return Some((
                Self::DEFAULT_NAMESPACE,
                path,
                if HASH {
                    Self::DEFAULT_NAMESPACE_HASH
                        .wrapping_mul(31)
                        .wrapping_add(path_hash)
                } else {
                    0
                },
            ));
        }
        // One byte pass instead of `split_on` (scan to the `:`) plus
        // `is_valid_namespace`/`is_valid_path` rescanning both parts:
        // the namespace was scanned twice on every loot/query/anvil
        // id. Every byte must be a path byte or the one `:`; a `/`
        // before that `:` is the only path byte the namespace
        // charset refuses, and the lone `..` namespace is refused
        // at the `:`, so this accepts exactly what `parse` accepts.
        let bytes = text.as_bytes();
        let mut colon = None;
        let mut namespace_has_slash = false;
        let mut namespace_hash = 0i32;
        let mut segment_hash = 0i32;
        for (index, &byte) in bytes.iter().enumerate() {
            if byte == b':' {
                // As `validated_utf16_parts`: a refused namespace
                // (`/` in it, or the lone `..`) is doomed at the
                // `:` — no whole-text fallback can validate with a
                // `:` in it — so refuse there instead of scanning
                // the whole path suffix first.
                if colon.is_some() || namespace_has_slash || &text[..index] == ".." {
                    return None;
                }
                colon = Some(index);
                if HASH {
                    namespace_hash = segment_hash;
                    segment_hash = 0;
                }
            } else if valid_path_byte(byte) {
                namespace_has_slash |= byte == b'/' && colon.is_none();
                if HASH {
                    segment_hash = segment_hash
                        .wrapping_mul(31)
                        .wrapping_add(i32::from(byte));
                }
            } else {
                return None;
            }
        }
        match colon {
            // Trailing `:`: no split, the whole text is the path and
            // `:` is no path character, as `parse` refuses it.
            Some(index) if index + 1 == bytes.len() => None,
            Some(index) => {
                let namespace = &text[..index];
                let (namespace, namespace_hash) = if namespace.is_empty() {
                    (
                        Self::DEFAULT_NAMESPACE,
                        if HASH {
                            Self::DEFAULT_NAMESPACE_HASH
                        } else {
                            0
                        },
                    )
                } else {
                    (namespace, namespace_hash)
                };
                Some((
                    namespace,
                    &text[index + 1..],
                    if HASH {
                        namespace_hash
                            .wrapping_mul(31)
                            .wrapping_add(segment_hash)
                    } else {
                        0
                    },
                ))
            }
            None => Some((
                Self::DEFAULT_NAMESPACE,
                text,
                if HASH {
                    Self::DEFAULT_NAMESPACE_HASH
                        .wrapping_mul(31)
                        .wrapping_add(segment_hash)
                } else {
                    0
                },
            )),
        }
    }

    /// Vanilla's constructor (`fromNamespaceAndPath`): an empty namespace
    /// is stored as `minecraft`, so `from_parts("", "x")` and
    /// `parse(":x")` are the same identifier, hash included. An empty
    /// path is valid here; callers needing a nonempty path (Bedrock
    /// registry ids) use `parse_namespaced`. Validation and the
    /// vanilla Java hash fold in one pass per part, as `parse`'s
    /// fused pass does: validating both parts and then rescanning
    /// both solely to fold that hash afterwards was
    /// two extra traversals per construction. Error precedence is
    /// unchanged — the namespace (the lone `..` included) is refused
    /// before the path is scanned at all.
    pub fn from_parts(namespace: &str, path: &str) -> Result<Self, IdentifierError> {
        if namespace == ".." {
            return Err(IdentifierError::Namespace);
        }
        let mut namespace_hash = 0i32;
        for &byte in namespace.as_bytes() {
            if !valid_namespace_byte(byte) {
                return Err(IdentifierError::Namespace);
            }
            namespace_hash = namespace_hash
                .wrapping_mul(31)
                .wrapping_add(i32::from(byte));
        }
        let mut path_hash = 0i32;
        for &byte in path.as_bytes() {
            if !valid_path_byte(byte) {
                return Err(IdentifierError::Path);
            }
            path_hash = path_hash.wrapping_mul(31).wrapping_add(i32::from(byte));
        }
        let (namespace, namespace_hash) = if namespace.is_empty() {
            (Self::DEFAULT_NAMESPACE, Self::DEFAULT_NAMESPACE_HASH)
        } else {
            (namespace, namespace_hash)
        };
        Ok(Self::from_validated_parts_with_hash(
            namespace,
            path,
            namespace_hash.wrapping_mul(31).wrapping_add(path_hash),
        ))
    }

    /// Construction for parts a validator in this module has already
    /// accepted, with the namespace already defaulted (never empty)
    /// and the vanilla Java hash already folded by that validator's
    /// pass (`parse` via `borrowed_parse_parts_impl::<true>`,
    /// `parse_namespaced`/`by_separator` in their segment pass,
    /// `from_parts`/`with_default_namespace` in their charset
    /// pass), so neither part is rescanned to validate or fold it.
    /// Callers must guarantee `is_valid_namespace(namespace)`,
    /// `!namespace.is_empty()` and `is_valid_path(path)`; each
    /// caller establishes exactly that, and the exhaustive
    /// reference tests below pin the composed behaviour (hash
    /// included, since `Eq` alone would not catch a wrong fold)
    /// against the `split_on`+`from_parts` model.
    fn from_validated_parts_with_hash(namespace: &str, path: &str, hash: i32) -> Self {
        Self(Arc::new(Data {
            canonical: canonical_string(namespace, path).into_boxed_str(),
            namespace_len: namespace.len(),
            hash,
        }))
    }

    /// Construction when the validated input already *is* the
    /// canonical `namespace:path` string (an explicit namespace in
    /// `parse`/`by_separator(':')`, and every `parse_namespaced`
    /// input): box that one slice directly — one exact allocation
    /// and one copy — instead of rebuilding the identical bytes
    /// through `canonical_string`'s three `push_str` capacity
    /// checks and segment copies plus `into_boxed_str`. Callers
    /// must guarantee `canonical[..namespace_len]` is a valid
    /// nonempty namespace, `canonical.as_bytes()[namespace_len]`
    /// is `:` and the remainder is a valid path, with `hash` the
    /// fold their validation pass already computed.
    fn from_canonical_with_hash(canonical: &str, namespace_len: usize, hash: i32) -> Self {
        Self(Arc::new(Data {
            canonical: canonical.into(),
            namespace_len,
            hash,
        }))
    }

    /// Vanilla `withDefaultNamespace`: only the path needs checking,
    /// the default namespace is valid by construction. Its charset
    /// check and Java hash fold in one pass (with the default
    /// namespace's hash the compile-time constant), instead of
    /// validating the path and then rescanning it to fold that
    /// hash — and refolding `minecraft` — afterwards.
    #[inline]
    fn with_default_namespace(path: &str) -> Result<Self, IdentifierError> {
        let mut path_hash = 0i32;
        for &byte in path.as_bytes() {
            if !valid_path_byte(byte) {
                return Err(IdentifierError::Path);
            }
            path_hash = path_hash.wrapping_mul(31).wrapping_add(i32::from(byte));
        }
        Ok(Self::from_validated_parts_with_hash(
            Self::DEFAULT_NAMESPACE,
            path,
            Self::DEFAULT_NAMESPACE_HASH
                .wrapping_mul(31)
                .wrapping_add(path_hash),
        ))
    }

    /// Vanilla `bySeparator`/`splitOn`: split at the first `separator`
    /// only when something follows it. A trailing separator (or none)
    /// leaves the whole text as the path under `minecraft`, so
    /// `parse("a:")` is refused (`:` is not a path character) instead of
    /// yielding namespace `a` with an empty path, while
    /// `by_separator("a.", '.')` is `minecraft:a.`. A split whose
    /// namespace is invalid is likewise no split at all (`splitOn`
    /// returns empty unless `isValidNamespace` holds, and
    /// `bySeparator` then falls back to the whole text as the path
    /// under `minecraft`): `by_separator("a/b.c", '.')` is
    /// `minecraft:a/b.c`, not a refusal, since `/` is a path
    /// character and the `.` is part of the path, not a namespace
    /// separator. When the whole text is not a valid path either,
    /// that fallback's path error is the refusal, so
    /// `parse("..:x")` and `parse("a/b:x")` refuse as path errors
    /// (`:` is no path character), never namespace errors; only
    /// `from_parts` reports the namespace itself. A valid namespace
    /// with an invalid path is a split, and its path error stands
    /// with no fallback, as vanilla's constructor throws inside
    /// `splitOn`.
    #[inline]
    pub fn by_separator(text: &str, separator: char) -> Result<Self, IdentifierError> {
        if separator.is_ascii() {
            // One byte pass for an ASCII separator (every production
            // caller: `.` for scoreboard criteria / datafix names),
            // instead of `split_on` scanning to the separator and
            // `is_valid_namespace`/`is_valid_path` then rescanning
            // both parts (the namespace twice), as
            // `borrowed_parse_parts` already fused the `:` split:
            // every byte must be a path byte or the separator; a
            // byte that is neither refuses at once, since it is
            // invalid in the namespace, the path and the whole-text
            // fallback alike, so the refusal is the path error on
            // every route. A `/` before the separator is the only
            // path byte the namespace charset refuses, and the lone
            // `..` namespace is refused at the separator or below,
            // so this accepts exactly what the split-then-validate
            // form accepted.
            // A repeated separator is a path byte only when the
            // separator itself is one (`.`/`/`/`_`/…); a repeated
            // `:`/`A`/` ` refuses, as the split's path (and the
            // fallback whole text) contains it. The reference-model
            // tests below pin that equivalence, the non-ASCII
            // separator form included.
            // The vanilla Java hash folds in the same pass, as in
            // `borrowed_parse_parts_impl::<true>`: the segment fold
            // restarts at the first separator, so afterwards
            // `namespace_hash`/`segment_hash` are the split parts'
            // hashes (a repeated path-byte separator folds into
            // the path segment), and construction no longer
            // rescans both parts through the Java-hash owner.
            // Only the invalid-namespace fallback needs the whole
            // text's hash, composed below from those segment
            // hashes instead of a second fold per byte.
            let sep = separator as u8;
            let sep_is_path = valid_path_byte(sep);
            let bytes = text.as_bytes();
            let mut split = None;
            let mut namespace_has_slash = false;
            let mut namespace_hash = 0i32;
            let mut segment_hash = 0i32;
            for (index, &byte) in bytes.iter().enumerate() {
                if byte == sep {
                    if split.is_some() {
                        if !sep_is_path {
                            return Err(IdentifierError::Path);
                        }
                        segment_hash = segment_hash
                            .wrapping_mul(31)
                            .wrapping_add(i32::from(byte));
                    } else if !sep_is_path
                        && (namespace_has_slash || &text[..index] == "..")
                    {
                        // A refused namespace with a separator that
                        // is no path byte (`:`/`A`/` `) is doomed at
                        // the separator: the whole-text fallback
                        // contains that separator, so it cannot
                        // validate as a path either, and scanning
                        // the suffix before refusing was wasted
                        // work. A path-byte separator (`.`/`-`/`_`)
                        // keeps the fallback below, which can still
                        // succeed on the whole text.
                        return Err(IdentifierError::Path);
                    } else {
                        split = Some(index);
                        namespace_hash = segment_hash;
                        segment_hash = 0;
                    }
                } else if valid_path_byte(byte) {
                    namespace_has_slash |= byte == b'/' && split.is_none();
                    segment_hash = segment_hash
                        .wrapping_mul(31)
                        .wrapping_add(i32::from(byte));
                } else {
                    return Err(IdentifierError::Path);
                }
            }
            return match split {
                Some(index) if index + 1 < bytes.len() => {
                    let namespace = &text[..index];
                    if namespace_has_slash || namespace == ".." {
                        // No split at all: the whole text is the
                        // path, already validated byte by byte
                        // above, so it stands exactly when the
                        // separator itself is a path byte. Its
                        // hash composes from the segment folds:
                        // folding `namespace`, the separator and
                        // then the path segment is
                        // `((namespace_hash * 31 + sep) *
                        // 31^path_len) + segment_hash` in wrapping
                        // arithmetic, with the power by squaring
                        // (log path_len multiplies) instead of
                        // rescanning the whole text to refold it.
                        if sep_is_path {
                            let mut pow31 = 1i32;
                            let mut base = 31i32;
                            let mut exp = bytes.len() - index - 1;
                            while exp > 0 {
                                if exp & 1 == 1 {
                                    pow31 = pow31.wrapping_mul(base);
                                }
                                base = base.wrapping_mul(base);
                                exp >>= 1;
                            }
                            let whole_hash = namespace_hash
                                .wrapping_mul(31)
                                .wrapping_add(i32::from(sep))
                                .wrapping_mul(pow31)
                                .wrapping_add(segment_hash);
                            Ok(Self::from_validated_parts_with_hash(
                                Self::DEFAULT_NAMESPACE,
                                text,
                                Self::DEFAULT_NAMESPACE_HASH
                                    .wrapping_mul(31)
                                    .wrapping_add(whole_hash),
                            ))
                        } else {
                            Err(IdentifierError::Path)
                        }
                    } else if sep == b':' && !namespace.is_empty() {
                        // The input already is the canonical form.
                        Ok(Self::from_canonical_with_hash(
                            text,
                            index,
                            namespace_hash
                                .wrapping_mul(31)
                                .wrapping_add(segment_hash),
                        ))
                    } else {
                        let (namespace, namespace_hash) = if namespace.is_empty() {
                            (Self::DEFAULT_NAMESPACE, Self::DEFAULT_NAMESPACE_HASH)
                        } else {
                            (namespace, namespace_hash)
                        };
                        Ok(Self::from_validated_parts_with_hash(
                            namespace,
                            &text[index + 1..],
                            namespace_hash
                                .wrapping_mul(31)
                                .wrapping_add(segment_hash),
                        ))
                    }
                }
                // No separator, or a trailing one: no split, the
                // whole text is the path, as above. With no
                // separator the segment fold is the whole text's
                // hash; with a trailing one it is the prefix fold
                // plus that separator.
                _ if split.is_none() || sep_is_path => {
                    let whole_hash = if split.is_none() {
                        segment_hash
                    } else {
                        namespace_hash
                            .wrapping_mul(31)
                            .wrapping_add(i32::from(sep))
                    };
                    Ok(Self::from_validated_parts_with_hash(
                        Self::DEFAULT_NAMESPACE,
                        text,
                        Self::DEFAULT_NAMESPACE_HASH
                            .wrapping_mul(31)
                            .wrapping_add(whole_hash),
                    ))
                }
                _ => Err(IdentifierError::Path),
            };
        }
        match split_on(text, separator) {
            // A split, through the fused `from_parts`: its
            // validation pass folds the Java hash as it checks
            // both parts, instead of `is_valid_namespace`/
            // `is_valid_path` scanning them here and construction
            // then rescanning both to fold that hash. The error
            // mapping is exact: a valid namespace with an invalid
            // path is the split's path error, and an invalid
            // namespace (the lone `..` included) means no split,
            // so the whole-text fallback contains this non-ASCII
            // separator — never a path character — and cannot
            // validate either, so that refusal is the path error
            // too, without rescanning the whole text as a path to
            // rediscover it. An empty namespace defaults inside
            // `from_parts`, hash included.
            Some((namespace, path)) => {
                Self::from_parts(namespace, path).map_err(|_| IdentifierError::Path)
            }
            // No split: whole text is the path, as above.
            None => Self::with_default_namespace(text),
        }
    }
    /// A fully qualified Bedrock registry identifier: explicit nonempty
    /// namespace and path, with no empty or dot-only path segment, no
    /// dot-only namespace, and no namespace or path segment ending in
    /// `.`, naming a Windows device, or over 255 bytes. Vanilla's
    /// constructor accepts those degenerate spellings
    /// (`a:..`, `a:/`, `.:x`, `a:x.`, `a:con`, `aux:x` — `parse`/
    /// `from_parts` keep that copy-first behaviour), but no Bedrock
    /// registry resolves them: a trailing dot is silently stripped by
    /// Windows, a Bedrock platform velors ships for, so `a:x.` would
    /// alias `a:x` wherever the id names a pack file/folder, and a
    /// device stem (`con`, `aux.txt`, `com1`) or a segment over the
    /// 255-byte ext4/NTFS component limit cannot name one there at
    /// all — the same folder-safety holes `level_id::safe_segment`
    /// closes for level folders, with the device table still owned
    /// by `level_id::is_windows_device_name`, not restated here. This
    /// gate refuses them instead of letting each caller restate the
    /// segment constraint (as `src/live48/cave.rs` had to). Ordinary
    /// dotted/slashed ids (`my.mod:dir/item.v2`) are unaffected, as
    /// are near-miss stems (`console`, `com10`, `auxiliary`) that are
    /// no device name.
    pub fn parse_namespaced(text: &str) -> Option<Self> {
        // One byte pass instead of `split_once` (scan to the `:`),
        // `path.split('/')` (rescan for the segment boundaries) and
        // `from_parts` (rescan both parts to validate their
        // charsets): the pass locates the one `:`, validates every
        // byte and closes each segment at its `:`/`/`/end, where the
        // degenerate test runs on that segment alone. A `/` before
        // the `:` is the only path byte the namespace charset
        // refuses and a second `:` is no path byte; an empty
        // namespace/path needs no separate check, as the empty
        // string is itself a degenerate segment (an empty path
        // closes as one at the end), and a dot-only
        // namespace/segment ends in `.`, so the trailing-dot test
        // refuses those spellings too. This accepts exactly what
        // the split-then-`from_parts` form accepted; the
        // reference-model test below pins that equivalence. The
        // vanilla Java hash folds in the same pass (segment fold
        // restarting at the `:`, `/` path bytes included), as in
        // `borrowed_parse_parts_impl::<true>`, instead of
        // construction rescanning both parts to fold it
        // after this pass had visited every byte; the namespace
        // here is always explicit and nonempty, so no defaulted
        // namespace hash is needed. A segment is refused at its
        // 256th byte, not at its close: past the 255-byte limit it
        // is degenerate however it ends, so scanning (and hashing)
        // the rest of an overlong namespace/path segment before
        // refusing was wasted work proportional to its length.
        // An explicit `minecraft:` prefix (the common registry
        // form, as in `borrowed_parse_parts_impl`) starts the pass
        // already past the `:`: that namespace is known valid and
        // non-degenerate and its hash is the compile-time
        // `DEFAULT_NAMESPACE_HASH`, so one prefix compare replaces
        // ten iterations of the byte pass (match, charset load,
        // overlong compare and the serial hash fold) and only the
        // path segments are scanned, with `segment_start`/
        // `overlong_at` offset past the prefix so the degenerate
        // and 255-byte segment tests run on the path exactly as
        // the general pass runs them. Text that merely starts
        // with `minecraft` (`minecraft` alone, the `minecraftx:`
        // namespace) falls through to that pass unchanged, paying
        // only the failed prefix compare.
        let degenerate = |segment: &str| {
            // The full device check rescans the segment (backwards
            // for a separator, then for a dots/spaces-only tail)
            // before it ever reaches the stem table, on every
            // namespace and path segment of every registry id.
            // Only a segment already validated by the pass below
            // reaches here -- lowercase ASCII path bytes, no `/`,
            // `:` or space -- and every device stem the owner
            // accepts (`con`/`prn`/`aux`/`nul`, `com`/`lpt` plus a
            // digit or superscript, `conin$`/`conout$`/`clock$`)
            // opens with one of these three-byte prefixes, so any
            // other segment (`minecraft`, `stone`, `dir`) cannot
            // be a device name and skips that rescan; a segment
            // that can be one still takes the owner's full check,
            // which stays the one device-table owner. The
            // reference-model test below pins the equivalence,
            // device stems and near misses alike.
            let could_be_device = matches!(
                segment.as_bytes(),
                [b'c', b'o', b'n', ..]
                    | [b'p', b'r', b'n', ..]
                    | [b'a', b'u', b'x', ..]
                    | [b'n', b'u', b'l', ..]
                    | [b'c', b'o', b'm', ..]
                    | [b'l', b'p', b't', ..]
                    | [b'c', b'l', b'o', ..]
            );
            segment.is_empty()
                || segment.ends_with('.')
                || segment.len() > 255
                || (could_be_device && crate::level_id::is_windows_device_name(segment))
        };
        let bytes = text.as_bytes();
        // `overlong_at` is the index of the current segment's
        // 256th byte: an ordinary byte there makes the segment
        // overlong (see above), so refuse instead of waiting for
        // its `:`/`/`/end close. Reset at every segment boundary,
        // so the limit stays per segment, never cumulative over
        // the whole path.
        let (start, mut colon, mut segment_start, mut overlong_at, mut namespace_hash) =
            if text
                .strip_prefix(Self::DEFAULT_NAMESPACE)
                .and_then(|rest| rest.strip_prefix(':'))
                .is_some()
            {
                let start = Self::DEFAULT_NAMESPACE.len() + 1;
                (
                    start,
                    Some(Self::DEFAULT_NAMESPACE.len()),
                    start,
                    start + 255,
                    Self::DEFAULT_NAMESPACE_HASH,
                )
            } else {
                (0, None, 0, 255, 0)
            };
        let mut segment_hash = 0i32;
        for (offset, &byte) in bytes[start..].iter().enumerate() {
            let index = start + offset;
            match byte {
                b':' if colon.is_none() => {
                    if degenerate(&text[segment_start..index]) {
                        return None;
                    }
                    colon = Some(index);
                    segment_start = index + 1;
                    overlong_at = segment_start + 255;
                    namespace_hash = segment_hash;
                    segment_hash = 0;
                }
                b'/' => {
                    if colon.is_none() || degenerate(&text[segment_start..index]) {
                        return None;
                    }
                    segment_start = index + 1;
                    overlong_at = segment_start + 255;
                    segment_hash = segment_hash
                        .wrapping_mul(31)
                        .wrapping_add(i32::from(byte));
                }
                _ if valid_path_byte(byte) => {
                    if index >= overlong_at {
                        return None;
                    }
                    segment_hash = segment_hash
                        .wrapping_mul(31)
                        .wrapping_add(i32::from(byte));
                }
                _ => return None,
            }
        }
        let colon = colon?;
        if degenerate(&text[segment_start..]) {
            return None;
        }
        // Explicit namespace and path are required above, so the
        // input already is the canonical form.
        Some(Self::from_canonical_with_hash(
            text,
            colon,
            namespace_hash
                .wrapping_mul(31)
                .wrapping_add(segment_hash),
        ))
    }
    /// Vanilla `parse`: `by_separator` with `:` (a missing or empty
    /// namespace defaults to `minecraft`; a trailing `:` is refused),
    /// through the single-pass borrowed split (one scan that splits,
    /// validates and folds the vanilla Java hash together) instead
    /// of `split_on` scanning to the `:` and `from_parts` then
    /// scanning both parts again to validate them and once more to
    /// fold that hash — this runs per loot/query/command id.
    /// Refusal is always the path error, exactly as `by_separator`
    /// yields for `:`: an invalid namespace means no split, so the
    /// whole text is the fallback path and its `:` is no path
    /// character, and a valid namespace with an invalid path is the
    /// split's path error. The exhaustive reference test below pins
    /// this against the `split_on`+`from_parts` model, since
    /// `borrowed_parse_parts` agreeing with `parse` is no longer an
    /// independent check once `parse` is built on it.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, IdentifierError> {
        match Self::borrowed_parse_parts_impl::<true>(text) {
            // Length equality proves an explicit namespace (as in
            // `parse_or_keep`), so the input already is the
            // canonical form and is boxed directly; a defaulted
            // namespace (`stone`, `:stone`, ``) is shorter than
            // `minecraft:path` and still goes through the parts.
            Some((namespace, path, hash))
                if text.len() == namespace.len() + 1 + path.len() =>
            {
                Ok(Self::from_canonical_with_hash(
                    text,
                    namespace.len(),
                    hash,
                ))
            }
            Some((namespace, path, hash)) => Ok(Self::from_validated_parts_with_hash(
                namespace, path, hash,
            )),
            None => Err(IdentifierError::Path),
        }
    }

    /// Vanilla `tryParse`: `parse`, with refusal as `None`.
    #[inline]
    pub fn try_parse(text: &str) -> Option<Self> {
        Self::parse(text).ok()
    }
    /// Vanilla `getNamespace`: never empty (empty is stored as
    /// `minecraft`).
    #[must_use]
    #[inline]
    pub fn namespace(&self) -> &str {
        &self.0.canonical[..self.0.namespace_len]
    }
    /// Vanilla `getPath`: may be empty (only from `parse("")` /
    /// `from_parts(_, "")`; `parse_namespaced` refuses that form).
    #[must_use]
    #[inline]
    pub fn path(&self) -> &str {
        &self.0.canonical[self.0.namespace_len + 1..]
    }
    /// Vanilla `hashCode`, test-only name: the production `JavaKey`
    /// impl reads the stored hash directly.
    #[cfg(test)]
    fn hash_code(&self) -> i32 {
        self.0.hash
    }
    /// Retained storage, charging the shared allocation in full for each owner.
    /// Test-only: no production caller charges identifier storage.
    #[cfg(test)]
    fn heap_bytes(&self) -> usize {
        // Arc's strong and weak counts, its payload and the boxed
        // canonical string (namespace, `:` and path).
        2 * size_of::<usize>() + size_of::<Data>() + self.0.canonical.len()
    }
}
/// `Identifier.parse` on an id read from a file: one written without a
/// namespace, or with an empty one, is `minecraft`'s. Text that is not an
/// identifier is returned as written. Borrowed parts only: the owned
/// `Identifier` (its `Arc` plus canonical string, then a second string
/// for the result) is never built, so an already-canonical or invalid
/// id costs the one returned allocation and a defaulted namespace one
/// `namespace:path` allocation — this runs per loot stack/query id.
#[inline]
pub fn parse_or_keep(text: &str) -> String {
    match Identifier::borrowed_parse_parts(text) {
        // Already canonical (`namespace:path` exactly as written):
        // length equality alone proves it, since an explicit
        // namespace makes the text exactly `namespace:path`, while a
        // defaulted one (`stone`, `:stone`) is shorter than
        // `minecraft:path` by the default namespace's length.
        Some((namespace, path)) if text.len() == namespace.len() + 1 + path.len() => {
            text.to_owned()
        }
        Some((namespace, path)) => canonical_string(namespace, path),
        None => text.to_owned(),
    }
}
impl Ord for Identifier {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        // Clones share the one immutable `Data`, so they are the same
        // identifier: comparing their path and namespace strings again
        // (as a sort/`BTreeMap` lookup over cloned registry keys, and
        // `JavaKey::tie_break` on an equal pair, both do) is pure
        // rescanning. Distinct allocations still take the vanilla
        // path-first comparison below.
        if Arc::ptr_eq(&self.0, &other.0) {
            return Ordering::Equal;
        }
        self.path()
            .cmp(other.path())
            .then_with(|| self.namespace().cmp(other.namespace()))
    }
}
impl PartialOrd for Identifier {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `pad`, not `write_str`, so width/alignment/fill/precision in
        // the format spec are honoured as they are for `str`; `Debug`
        // delegates here and inherits the same behaviour.
        f.pad(&self.0.canonical)
    }
}
/// Debug is the canonical id, as vanilla `toString` (and this crate's
/// `LevelKey`): a derived Debug leaked the storage (`Data { canonical,
/// namespace_len, hash }`) into every diagnostic that formats an
/// identifier or a map/struct holding one; `Data` likewise carries
/// no `Debug` derive to leak it through.
impl fmt::Debug for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl JavaKey for Identifier {
    #[inline]
    fn java_hash(&self) -> i32 {
        self.0.hash
    }
    #[inline]
    fn comparable_compare(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
    #[inline]
    fn tie_break(&self, other: &Self) -> std::cmp::Ordering {
        // JavaKey contract: never Equal. Same class, so vanilla falls to
        // identity hashes (not reproducible); `cmp` is the deterministic
        // stand-in, and equal identifiers break to Less, as equal identity
        // hashes do. Only reached from `goes_left` when `comparable_compare`
        // is Equal, i.e. for equal identifiers, where this yields Less.
        self.cmp(other).then(Ordering::Less)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Identifier.isValidNamespace` rejects the namespace `..` and nothing else that has valid
    /// characters: `.`, `...` and `a.b` stay valid, and `..` stays valid as a path.
    #[test]
    fn only_the_namespace_dot_dot_is_refused() {
        assert_eq!(
            Identifier::from_parts("..", "x"),
            Err(IdentifierError::Namespace)
        );
        // `parse` is `bySeparator`: the invalid namespace means no
        // split, so the whole `..:x` is the fallback path and `:`
        // makes it a path error, not a namespace error.
        assert_eq!(Identifier::parse("..:x"), Err(IdentifierError::Path));
        assert_eq!(Identifier::parse_namespaced("..:x"), None);
        for namespace in [".", "...", "a.b", "..a", "a..", "minecraft"] {
            let id = Identifier::from_parts(namespace, "x").expect(namespace);
            assert_eq!(id.to_string(), format!("{namespace}:x"));
        }
        assert_eq!(
            Identifier::from_parts("a", "..").map(|id| id.to_string()),
            Ok("a:..".to_owned())
        );
    }

    /// A character outside `[a-z0-9_.-]` is refused in the namespace; `/` only in the path.
    #[test]
    fn invalid_characters_are_still_refused() {
        assert_eq!(
            Identifier::from_parts("A", "x"),
            Err(IdentifierError::Namespace)
        );
        assert_eq!(
            Identifier::from_parts("a/b", "x"),
            Err(IdentifierError::Namespace)
        );
        assert_eq!(
            Identifier::from_parts("a", "x y"),
            Err(IdentifierError::Path)
        );
        assert!(Identifier::from_parts("a", "x/y").is_ok());
    }

    /// Vanilla `splitOn` splits only when text follows the separator, and
    /// the constructor stores an empty namespace as `minecraft`.
    #[test]
    fn trailing_separator_and_empty_namespace_match_vanilla() {
        assert_eq!(Identifier::parse("a:"), Err(IdentifierError::Path));
        assert_eq!(Identifier::parse(":"), Err(IdentifierError::Path));
        assert_eq!(Identifier::try_parse("a:"), None);
        assert_eq!(
            Identifier::parse("").map(|id| id.to_string()),
            Ok("minecraft:".to_owned())
        );
        assert_eq!(
            Identifier::from_parts("", "stone"),
            Identifier::parse(":stone")
        );
        assert_eq!(
            Identifier::from_parts("", "stone").unwrap().hash_code(),
            Identifier::parse("minecraft:stone").unwrap().hash_code()
        );
        assert_eq!(
            Identifier::by_separator("a.", '.').map(|id| id.to_string()),
            Ok("minecraft:a.".to_owned())
        );
        assert_eq!(
            Identifier::by_separator(".a", '.').map(|id| id.to_string()),
            Ok("minecraft:a".to_owned())
        );
        assert_eq!(
            Identifier::by_separator("a.b.c", '.').map(|id| id.to_string()),
            Ok("a:b.c".to_owned())
        );
        assert_eq!(
            Identifier::with_default_namespace("stone"),
            Identifier::parse("stone")
        );
    }

    /// A `by_separator` split whose namespace is invalid is no split
    /// at all: the whole text is the path under `minecraft`. When
    /// that whole text is not a valid path either, the fallback's
    /// path error is the refusal, never a namespace error.
    #[test]
    fn by_separator_falls_back_when_only_the_split_namespace_is_invalid() {
        assert_eq!(
            Identifier::by_separator("a/b.c", '.').map(|id| id.to_string()),
            Ok("minecraft:a/b.c".to_owned())
        );
        assert_eq!(
            Identifier::by_separator("a/b.c/d", '.').map(|id| id.to_string()),
            Ok("minecraft:a/b.c/d".to_owned())
        );
        // The lone `..` namespace likewise falls back when the whole
        // text is a valid path.
        assert_eq!(
            Identifier::by_separator(".._x", '_').map(|id| id.to_string()),
            Ok("minecraft:.._x".to_owned())
        );
        // The fallback still runs when the whole text is not a
        // valid path, and its path error stands, `parse` included:
        // vanilla `splitOn` yields empty on an invalid namespace and
        // `withDefaultNamespace(whole)` throws on the path.
        assert_eq!(
            Identifier::by_separator("a/b:x", ':'),
            Err(IdentifierError::Path)
        );
        assert_eq!(Identifier::parse("a/b:x"), Err(IdentifierError::Path));
        assert_eq!(
            Identifier::by_separator("UPPER.lower", '.'),
            Err(IdentifierError::Path)
        );
        assert_eq!(
            Identifier::by_separator("a/b.C", '.'),
            Err(IdentifierError::Path)
        );
        // A valid namespace with an invalid path is a real split:
        // its path error stands with no whole-text fallback.
        assert_eq!(
            Identifier::by_separator("a.B/c", '.'),
            Err(IdentifierError::Path)
        );
        assert_eq!(Identifier::parse("a:B"), Err(IdentifierError::Path));
    }

    /// Regression for the fused single-pass ASCII `by_separator`:
    /// a repeated separator is a path byte only when the separator
    /// itself is one, a `/`-only or lone-`..` namespace still falls
    /// back to the whole text exactly when that separator is a path
    /// byte, a trailing separator is no split, and a non-ASCII
    /// separator keeps the `split_on` form (its UTF-8 bytes are no
    /// path bytes, so the byte pass must not claim it). The sweep
    /// pins all of that against the `split_on`+`from_parts`
    /// reference model over separators the earlier sweep did not
    /// cover (digit, `-`, space, non-ASCII).
    #[test]
    fn by_separator_ascii_single_pass_boundaries() {
        let shown = |text: &str, separator: char| {
            Identifier::by_separator(text, separator).map(|id| id.to_string())
        };
        assert_eq!(shown("a/b.c/d", '.'), Ok("minecraft:a/b.c/d".to_owned()));
        assert_eq!(shown(".._x", '_'), Ok("minecraft:.._x".to_owned()));
        assert_eq!(shown("a/bAx", 'A'), Err(IdentifierError::Path));
        assert_eq!(shown("aAbA", 'A'), Err(IdentifierError::Path));
        assert_eq!(shown("a1b1c", '1'), Ok("a:b1c".to_owned()));
        assert_eq!(shown("banana", 'a'), Ok("b:nana".to_owned()));
        assert_eq!(shown("a/b/c", '/'), Ok("a:b/c".to_owned()));
        assert_eq!(shown("/a", '/'), Ok("minecraft:a".to_owned()));
        assert_eq!(shown("a/", '/'), Ok("minecraft:a/".to_owned()));
        assert_eq!(shown("a.", '.'), Ok("minecraft:a.".to_owned()));
        assert_eq!(shown("a:", ':'), Err(IdentifierError::Path));
        assert_eq!(shown("", '.'), Ok("minecraft:".to_owned()));
        assert_eq!(shown("aéb", 'é'), Ok("a:b".to_owned()));
        assert_eq!(shown("éb", 'é'), Ok("minecraft:b".to_owned()));
        assert_eq!(shown("aé", 'é'), Err(IdentifierError::Path));
        assert_eq!(shown("a/béc", 'é'), Err(IdentifierError::Path));

        fn reference(text: &str, separator: char) -> Result<Identifier, IdentifierError> {
            match split_on(text, separator) {
                Some((namespace, path)) => match Identifier::from_parts(namespace, path) {
                    Ok(id) => Ok(id),
                    Err(IdentifierError::Namespace) => Identifier::with_default_namespace(text),
                    Err(error) => Err(error),
                },
                None => Identifier::with_default_namespace(text),
            }
        }
        let alphabet = ['a', '/', '.', '1', 'A', ' ', 'é'];
        let mut texts = vec![String::new()];
        for length in 0..=4 {
            if length > 0 {
                texts = texts
                    .iter()
                    .flat_map(|prefix| alphabet.iter().map(move |c| format!("{prefix}{c}")))
                    .collect();
            }
            for text in &texts {
                for separator in ['.', '/', ':', '1', '-', ' ', 'A', 'é'] {
                    assert_eq!(
                        Identifier::by_separator(text, separator),
                        reference(text, separator),
                        "by_separator {text:?} {separator:?}"
                    );
                }
            }
        }
    }

    /// Regression for the fused `by_separator` hash fold: the
    /// ASCII pass now folds the segment hashes it splits on (and
    /// composes the invalid-namespace fallback's whole-text hash
    /// from them by `31^path_len`), and the non-ASCII form routes
    /// through the fused `from_parts`, instead of construction
    /// rescanning both parts through the Java-hash owner. `Eq`
    /// covers only the canonical string, so the existing
    /// reference sweeps would not catch a wrong fold: pin the
    /// stored hash as well as the canonical form against the
    /// `split_on`+`from_parts` reference model over every short
    /// text/separator, and against the owner directly for the
    /// split, repeated-separator, empty-namespace, fallback,
    /// trailing-separator, no-separator, non-ASCII and long
    /// (wrapping-overflow) forms.
    #[test]
    fn by_separator_fused_hash_matches_the_reference_model() {
        fn reference(text: &str, separator: char) -> Result<Identifier, IdentifierError> {
            match split_on(text, separator) {
                Some((namespace, path)) => match Identifier::from_parts(namespace, path) {
                    Ok(id) => Ok(id),
                    Err(IdentifierError::Namespace) => Identifier::with_default_namespace(text),
                    Err(error) => Err(error),
                },
                None => Identifier::with_default_namespace(text),
            }
        }
        let shown = |result: Result<Identifier, IdentifierError>| {
            result.map(|id| (id.to_string(), id.hash_code()))
        };
        let alphabet = ['a', '/', '.', '1', 'A', ' ', 'é'];
        let mut texts = vec![String::new()];
        for length in 0..=4 {
            if length > 0 {
                texts = texts
                    .iter()
                    .flat_map(|prefix| alphabet.iter().map(move |c| format!("{prefix}{c}")))
                    .collect();
            }
            for text in &texts {
                for separator in ['.', '/', ':', '1', '-', ' ', 'A', 'a', 'é'] {
                    assert_eq!(
                        shown(Identifier::by_separator(text, separator)),
                        shown(reference(text, separator)),
                        "by_separator {text:?} {separator:?}"
                    );
                }
            }
        }
        let owner_hash = |namespace: &str, path: &str| {
            crate::java_hash_map::java_string_hash(namespace)
                .wrapping_mul(31)
                .wrapping_add(crate::java_hash_map::java_string_hash(path))
        };
        let long_suffix = "x".repeat(4096);
        for (text, separator, namespace, path) in [
            ("example.dir/item.v2".to_owned(), '.', "example", "dir/item.v2".to_owned()),
            ("a.b.c".to_owned(), '.', "a", "b.c".to_owned()),
            ("banana".to_owned(), 'a', "b", "nana".to_owned()),
            (".stone".to_owned(), '.', "minecraft", "stone".to_owned()),
            ("a/b.c/d".to_owned(), '.', "minecraft", "a/b.c/d".to_owned()),
            (".._x_y".to_owned(), '_', "minecraft", ".._x_y".to_owned()),
            ("a.".to_owned(), '.', "minecraft", "a.".to_owned()),
            ("stone".to_owned(), '.', "minecraft", "stone".to_owned()),
            ("aéb".to_owned(), 'é', "a", "b".to_owned()),
            ("éb".to_owned(), 'é', "minecraft", "b".to_owned()),
            (
                format!("a/b.{long_suffix}"),
                '.',
                "minecraft",
                format!("a/b.{long_suffix}"),
            ),
            (
                format!(".._{long_suffix}"),
                '_',
                "minecraft",
                format!(".._{long_suffix}"),
            ),
            (
                format!("example.{long_suffix}"),
                '.',
                "example",
                long_suffix.clone(),
            ),
            (
                format!("{long_suffix}."),
                '.',
                "minecraft",
                format!("{long_suffix}."),
            ),
        ] {
            let id = Identifier::by_separator(&text, separator).unwrap();
            assert_eq!(
                (id.namespace(), id.path()),
                (namespace, path.as_str()),
                "{text} {separator:?}"
            );
            assert_eq!(id.hash_code(), owner_hash(namespace, &path), "{text}");
            assert_eq!(id.java_hash(), id.hash_code(), "{text}");
        }
        for (text, separator) in [("..éx", 'é'), ("a/béc", 'é'), ("aé", 'é')] {
            assert_eq!(
                Identifier::by_separator(text, separator),
                Err(IdentifierError::Path),
                "{text} {separator:?}"
            );
        }
    }

    /// Regression for refusing a doomed namespace at the separator:
    /// a `/`-carrying or lone-`..` namespace before a separator
    /// that is no path character (`:`/`A`, or any non-ASCII
    /// separator) refuses whatever the suffix — valid, invalid,
    /// empty or long — because the whole-text fallback contains
    /// that separator and cannot validate either. The early
    /// refusal must not swallow the fallback that can still
    /// succeed: a path-character separator (`.`/`-`/`_`) keeps
    /// the whole text as the path, and a `/` or `..` after a
    /// valid namespace is ordinary path.
    #[test]
    fn doomed_namespace_refuses_at_the_separator_not_after_the_suffix() {
        let long_suffix = "x".repeat(4096);
        for text in [
            "a/b:valid/path".to_owned(),
            "..:valid".to_owned(),
            "a/b:".to_owned(),
            "..:".to_owned(),
            "a/b:NOT VALID".to_owned(),
            format!("a/b:{long_suffix}"),
            format!("..:{long_suffix}"),
        ] {
            assert_eq!(Identifier::borrowed_parse_parts(&text), None, "{text}");
            assert_eq!(Identifier::parse(&text), Err(IdentifierError::Path), "{text}");
            let units: Vec<u16> = text.encode_utf16().collect();
            assert_eq!(Identifier::validated_utf16_parts(&units), None, "{text}");
        }
        assert_eq!(
            Identifier::borrowed_parse_parts("a:../x"),
            Some(("a", "../x"))
        );
        assert_eq!(
            Identifier::borrowed_parse_parts("a:.."),
            Some(("a", ".."))
        );
        let shown = |text: &str, separator: char| {
            Identifier::by_separator(text, separator).map(|id| id.to_string())
        };
        assert_eq!(shown("a/bAx", 'A'), Err(IdentifierError::Path));
        assert_eq!(shown("..Ax", 'A'), Err(IdentifierError::Path));
        assert_eq!(shown("a/béc", 'é'), Err(IdentifierError::Path));
        assert_eq!(shown("..éx", 'é'), Err(IdentifierError::Path));
        assert_eq!(shown("aéb", 'é'), Ok("a:b".to_owned()));
        // Path-character separators keep the whole-text fallback.
        assert_eq!(shown("a/b.c", '.'), Ok("minecraft:a/b.c".to_owned()));
        assert_eq!(shown("a/b-x", '-'), Ok("minecraft:a/b-x".to_owned()));
        assert_eq!(shown(".._x", '_'), Ok("minecraft:.._x".to_owned()));
    }

    /// `JavaKey::tie_break` must never return Equal, even for equal
    /// identifiers (the only case `goes_left` reaches it in, since
    /// `comparable_compare` is `cmp`); equal breaks to Less.
    #[test]
    fn tie_break_never_returns_equal() {
        let a = Identifier::parse("minecraft:stone").unwrap();
        let same = Identifier::parse("minecraft:stone").unwrap();
        let other = Identifier::parse("minecraft:dirt").unwrap();
        assert_eq!(a.tie_break(&same), Ordering::Less);
        assert_eq!(a.tie_break(&a.clone()), Ordering::Less);
        assert_eq!(a.tie_break(&other), a.cmp(&other));
        assert_eq!(other.tie_break(&a), other.cmp(&a));
        assert_ne!(a.tie_break(&other), Ordering::Equal);
    }

    /// Vanilla `compareTo` is path-first: namespace only breaks a path
    /// tie, so `z:a` sorts before `a:b` despite its namespace.
    #[test]
    fn ordering_is_path_first_then_namespace() {
        let z_a = Identifier::parse("z:a").unwrap();
        let a_b = Identifier::parse("a:b").unwrap();
        let a_a = Identifier::parse("a:a").unwrap();
        assert!(z_a < a_b);
        assert!(a_a < z_a);
        assert_eq!(z_a.cmp(&z_a.clone()), Ordering::Equal);
        let mut ids = vec![a_b, z_a, a_a];
        ids.sort();
        assert_eq!(
            ids.iter().map(Identifier::to_string).collect::<Vec<_>>(),
            ["a:a", "z:a", "a:b"]
        );
    }

    /// Regression for the `Ord` clone fast path: a clone shares the
    /// immutable `Data`, so `cmp` is `Equal` (and `tie_break` still
    /// breaks that equality to `Less`, never `Equal`), while a
    /// distinct allocation of the same id and the path-first order
    /// of different ids are unchanged.
    #[test]
    fn ordering_clone_fast_path_keeps_path_first_order() {
        let id = Identifier::parse("example:dir/stone-1.2_x").unwrap();
        let clone = id.clone();
        assert!(Arc::ptr_eq(&id.0, &clone.0));
        assert_eq!(id.cmp(&clone), Ordering::Equal);
        assert_eq!(clone.cmp(&id), Ordering::Equal);
        assert_eq!(id.tie_break(&clone), Ordering::Less);
        let distinct = Identifier::parse("example:dir/stone-1.2_x").unwrap();
        assert!(!Arc::ptr_eq(&id.0, &distinct.0));
        assert_eq!(id.cmp(&distinct), Ordering::Equal);
        assert_eq!(
            Identifier::parse("z:a").unwrap().cmp(&clone),
            Ordering::Less
        );
        assert_eq!(
            clone.cmp(&Identifier::parse("z:a").unwrap()),
            Ordering::Greater
        );
    }

    /// Regression for the `Eq` clone fast path: a clone shares the
    /// immutable `Data`, so it is equal to its source without the
    /// canonical-string rescan the derived `Arc` equality paid,
    /// while a distinct allocation of the same id still compares
    /// equal by that string (and hashes equal, as `Eq` requires)
    /// and a different namespace or path still compares unequal —
    /// the fast path must not widen equality beyond the canonical
    /// string, nor narrow it to pointer identity alone.
    #[test]
    fn equality_clone_fast_path_keeps_canonical_equality() {
        use std::collections::hash_map::DefaultHasher;
        let hashed = |id: &Identifier| {
            let mut hasher = DefaultHasher::new();
            id.hash(&mut hasher);
            hasher.finish()
        };
        let id = Identifier::parse("example:dir/stone-1.2_x").unwrap();
        let clone = id.clone();
        assert!(Arc::ptr_eq(&id.0, &clone.0));
        assert_eq!(id, clone);
        assert_eq!(clone, id);
        let distinct = Identifier::parse("example:dir/stone-1.2_x").unwrap();
        assert!(!Arc::ptr_eq(&id.0, &distinct.0));
        assert_eq!(id, distinct);
        assert_eq!(hashed(&id), hashed(&distinct));
        assert_ne!(id, Identifier::parse("other:dir/stone-1.2_x").unwrap());
        assert_ne!(id, Identifier::parse("example:dir/stone-1.2_y").unwrap());
        assert_ne!(clone, Identifier::parse("example:dir/stone").unwrap());
    }

    /// Vanilla `hashCode` is `31 * namespace.hashCode() + path.hashCode()`
    /// over Java `String.hashCode`; pinned to the computed Java value so a
    /// Rust-side hash change cannot silently drift from it.
    #[test]
    fn hash_code_matches_java() {
        assert_eq!(
            Identifier::parse("minecraft:stone").unwrap().hash_code(),
            182_203_480
        );
        assert_eq!(
            Identifier::parse("stone").unwrap().java_hash(),
            182_203_480
        );
        // The constructor folds the validated ASCII bytes as UTF-16
        // units; pin that against the owner's `&str` form (which
        // decodes via `encode_utf16`) over every charset class, so
        // the byte shortcut cannot drift from `String.hashCode`.
        for (namespace, path) in [
            ("minecraft", "blocks/oak_log"),
            ("my.mod-1_2", "dir/item.v2-3_4"),
            ("a", ""),
            ("0", "9"),
        ] {
            let id = Identifier::from_parts(namespace, path).unwrap();
            assert_eq!(
                id.hash_code(),
                crate::java_hash_map::java_string_hash(namespace)
                    .wrapping_mul(31)
                    .wrapping_add(crate::java_hash_map::java_string_hash(path)),
                "{namespace}:{path}"
            );
        }
    }

    /// Regression for the fused hash fold: `parse` and
    /// `parse_namespaced` accumulate the vanilla Java hash inside
    /// their validation pass instead of rescanning both parts
    /// afterwards, so pin that fold against the
    /// Java-hash owner and the `from_parts` route for
    /// an explicit, empty and missing namespace (the defaulted
    /// forms take the compile-time `minecraft` hash constant), a
    /// slashed/dotted path and a long path, and pin that the
    /// refusals around the fold are unchanged.
    #[test]
    fn parse_fused_hash_matches_the_java_hash_owner() {
        let owner_hash = |namespace: &str, path: &str| {
            crate::java_hash_map::java_string_hash(namespace)
                .wrapping_mul(31)
                .wrapping_add(crate::java_hash_map::java_string_hash(path))
        };
        let long_path = format!("{}stone", "dir/".repeat(64));
        for (text, namespace, path) in [
            ("minecraft:stone", "minecraft", "stone"),
            ("stone", "minecraft", "stone"),
            (":stone", "minecraft", "stone"),
            ("", "minecraft", ""),
            ("..", "minecraft", ".."),
            ("a:..", "a", ".."),
            ("my.mod-1_2:dir/item.v2-3_4", "my.mod-1_2", "dir/item.v2-3_4"),
        ] {
            let id = Identifier::parse(text).unwrap();
            assert_eq!((id.namespace(), id.path()), (namespace, path), "{text}");
            assert_eq!(id.hash_code(), owner_hash(namespace, path), "{text}");
            assert_eq!(
                id.hash_code(),
                Identifier::from_parts(namespace, path)
                    .unwrap()
                    .hash_code(),
                "{text}"
            );
            assert_eq!(
                Identifier::borrowed_parse_parts(text),
                Some((namespace, path)),
                "{text}"
            );
        }
        let long_text = format!("example:{long_path}");
        let id = Identifier::parse(&long_text).unwrap();
        assert_eq!(id.hash_code(), owner_hash("example", &long_path));
        for text in [
            "minecraft:stone",
            "my.mod:dir/item.v2",
            long_text.as_str(),
        ] {
            let id = Identifier::parse_namespaced(text).unwrap();
            assert_eq!(
                id.hash_code(),
                owner_hash(id.namespace(), id.path()),
                "{text}"
            );
            assert_eq!(id, Identifier::parse(text).unwrap(), "{text}");
            assert_eq!(
                id.hash_code(),
                Identifier::parse(text).unwrap().hash_code(),
                "{text}"
            );
        }
        for text in ["..:x", "a/b:x", "a:", ":", "a:B", "a:b:c"] {
            assert_eq!(Identifier::parse(text), Err(IdentifierError::Path), "{text}");
            assert_eq!(Identifier::borrowed_parse_parts(text), None, "{text}");
        }
        for text in ["a:con", "a:x.", ":x", "a:", "stone"] {
            assert_eq!(Identifier::parse_namespaced(text), None, "{text}");
        }
    }

    /// Regression for the explicit-`minecraft:` fast paths in
    /// `borrowed_parse_parts_impl` and `parse_namespaced`: they
    /// must accept exactly what the general byte pass accepted —
    /// ordinary, slashed and degenerate-but-vanilla paths (`..`,
    /// `/x`, `con`) with the `from_parts` hash — and refuse a
    /// trailing `:`, a second `:` and an invalid path byte,
    /// while text that merely starts with `minecraft` (the bare
    /// path, a longer namespace) still falls through to the
    /// general pass. The registry gate's fast path starts past
    /// the prefix, so its degenerate-segment and per-segment
    /// 255-byte tests must still run on the path alone.
    #[test]
    fn explicit_minecraft_prefix_fast_path_matches_the_general_pass() {
        for path in ["stone", "blocks/oak_log", "..", "/x", "con", "dir/item.v2-3_4"] {
            let text = format!("minecraft:{path}");
            let id = Identifier::parse(&text).unwrap();
            assert_eq!((id.namespace(), id.path()), ("minecraft", path), "{text}");
            assert_eq!(
                id.hash_code(),
                Identifier::from_parts("minecraft", path).unwrap().hash_code(),
                "{text}"
            );
            assert_eq!(
                Identifier::borrowed_parse_parts(&text),
                Some(("minecraft", path)),
                "{text}"
            );
            assert_eq!(parse_or_keep(&text), text);
        }
        for text in ["minecraft:", "minecraft:a:b", "minecraft:BAD", "minecraft:a b"] {
            assert_eq!(Identifier::parse(text), Err(IdentifierError::Path), "{text}");
            assert_eq!(Identifier::borrowed_parse_parts(text), None, "{text}");
            assert_eq!(parse_or_keep(text), text);
        }
        // The registry gate takes the same prefix fast path:
        // ordinary paths agree with `parse`/`from_parts` (hash
        // included), while degenerate path segments, a trailing
        // or second `:` and an invalid byte still refuse there
        // even though vanilla `parse` accepts the degenerate
        // spellings.
        for path in ["stone", "blocks/oak_log", "dir/item.v2-3_4"] {
            let text = format!("minecraft:{path}");
            let id = Identifier::parse_namespaced(&text).unwrap();
            assert_eq!((id.namespace(), id.path()), ("minecraft", path), "{text}");
            assert_eq!(id, Identifier::parse(&text).unwrap(), "{text}");
            assert_eq!(
                id.hash_code(),
                Identifier::from_parts("minecraft", path).unwrap().hash_code(),
                "{text}"
            );
        }
        for text in [
            "minecraft:",
            "minecraft:..",
            "minecraft:/x",
            "minecraft:x/",
            "minecraft:x//y",
            "minecraft:x.",
            "minecraft:con",
            "minecraft:dir/aux.txt",
            "minecraft:com1",
            "minecraft:a:b",
            "minecraft:BAD",
            "minecraft:a b",
        ] {
            assert_eq!(Identifier::parse_namespaced(text), None, "{text}");
        }
        // The 255-byte deadline is offset past the prefix, so it
        // stays per path segment: exactly 255 passes, 256 refuses.
        assert!(
            Identifier::parse_namespaced(&format!("minecraft:{}", "a".repeat(255))).is_some()
        );
        assert_eq!(
            Identifier::parse_namespaced(&format!("minecraft:{}", "a".repeat(256))),
            None
        );
        assert!(
            Identifier::parse_namespaced(&format!(
                "minecraft:{}/{}",
                "a".repeat(255),
                "b".repeat(255)
            ))
            .is_some()
        );
        // Fall-through forms keep their general-pass meaning.
        assert_eq!(Identifier::parse_namespaced("minecraft"), None);
        assert_eq!(
            Identifier::parse_namespaced("minecraftx:stone")
                .map(|id| (id.namespace().to_owned(), id.path().to_owned())),
            Some(("minecraftx".to_owned(), "stone".to_owned()))
        );
        assert_eq!(
            Identifier::borrowed_parse_parts("minecraft"),
            Some(("minecraft", "minecraft"))
        );
        assert_eq!(
            Identifier::borrowed_parse_parts("minecraftx:stone"),
            Some(("minecraftx", "stone"))
        );
        assert_eq!(
            Identifier::parse("minecraftx:stone").unwrap().hash_code(),
            Identifier::from_parts("minecraftx", "stone")
                .unwrap()
                .hash_code()
        );
    }

    /// Regression for the fused `from_parts`/`with_default_namespace`
    /// validation+hash pass and the compile-time default-namespace
    /// hash: the constant must equal the Java-hash owner's fold of
    /// `minecraft`, the fused constructors must hash exactly as that
    /// owner does (empty namespace defaulting included) and agree
    /// with `parse`, and fusing must not move error precedence —
    /// an invalid namespace (the lone `..`, or a `/` that is a path
    /// byte but no namespace byte) is still refused before an
    /// invalid path is even scanned, while an empty namespace
    /// still defaults and lets the path error stand. The
    /// `by_separator` forms that reach the constant (no split,
    /// empty namespace, invalid-namespace fallback, explicit
    /// `minecraft`) hash the same.
    #[test]
    fn from_parts_fused_hash_and_default_namespace_constant_match_the_owner() {
        let owner_hash = |namespace: &str, path: &str| {
            crate::java_hash_map::java_string_hash(namespace)
                .wrapping_mul(31)
                .wrapping_add(crate::java_hash_map::java_string_hash(path))
        };
        assert_eq!(
            Identifier::DEFAULT_NAMESPACE_HASH,
            crate::java_hash_map::java_string_hash(Identifier::DEFAULT_NAMESPACE)
        );
        assert_eq!(
            Identifier::DEFAULT_NAMESPACE_HASH,
            java_string_hash_utf16(Identifier::DEFAULT_NAMESPACE.bytes().map(u16::from))
        );
        let long_path = format!("{}stone", "dir/".repeat(64));
        for (namespace, path, stored_namespace) in [
            ("", "stone", "minecraft"),
            ("minecraft", "stone", "minecraft"),
            ("my.mod-1_2", "dir/item.v2-3_4", "my.mod-1_2"),
            ("a", "", "a"),
            ("", "", "minecraft"),
            ("example", long_path.as_str(), "example"),
        ] {
            let id = Identifier::from_parts(namespace, path).unwrap();
            assert_eq!(
                (id.namespace(), id.path()),
                (stored_namespace, path),
                "{namespace}:{path}"
            );
            assert_eq!(
                id.hash_code(),
                owner_hash(stored_namespace, path),
                "{namespace}:{path}"
            );
            // An empty path has no `parse` spelling (`a:` is a
            // trailing separator and refused); pin its canonical
            // form directly there.
            if path.is_empty() {
                assert_eq!(id.to_string(), format!("{stored_namespace}:"), "{namespace}:");
            } else {
                assert_eq!(
                    id,
                    Identifier::parse(&format!("{stored_namespace}:{path}")).unwrap(),
                    "{namespace}:{path}"
                );
            }
        }
        for (namespace, path, error) in [
            ("..", "BAD PATH", IdentifierError::Namespace),
            ("a/b", "BAD PATH", IdentifierError::Namespace),
            ("A", "x y", IdentifierError::Namespace),
            ("a", "x:y", IdentifierError::Path),
            ("", "BAD PATH", IdentifierError::Path),
        ] {
            assert_eq!(
                Identifier::from_parts(namespace, path),
                Err(error),
                "{namespace}:{path}"
            );
        }
        for path in ["stone", "", "dir/item.v2-3_4", long_path.as_str()] {
            let id = Identifier::with_default_namespace(path).unwrap();
            assert_eq!(id.namespace(), "minecraft", "{path}");
            assert_eq!(id.hash_code(), owner_hash("minecraft", path), "{path}");
            assert_eq!(id, Identifier::parse(path).unwrap(), "{path}");
        }
        for path in ["BAD PATH", "a:b"] {
            assert_eq!(
                Identifier::with_default_namespace(path),
                Err(IdentifierError::Path),
                "{path}"
            );
        }
        for (text, separator, path) in [
            ("stone", '.', "stone"),
            (".stone", '.', "stone"),
            ("a/b.c", '.', "a/b.c"),
            ("minecraft.stone", '.', "stone"),
        ] {
            let id = Identifier::by_separator(text, separator).unwrap();
            assert_eq!(
                (id.namespace(), id.path()),
                ("minecraft", path),
                "{text}"
            );
            assert_eq!(id.hash_code(), owner_hash("minecraft", path), "{text}");
        }
    }

    /// `parse_or_keep` canonicalises a valid id (defaulting the namespace)
    /// and returns invalid text exactly as written, for loot-table ids.
    #[test]
    fn parse_or_keep_canonicalises_only_valid_ids() {
        assert_eq!(parse_or_keep("stone"), "minecraft:stone");
        assert_eq!(parse_or_keep(":stone"), "minecraft:stone");
        assert_eq!(parse_or_keep("example:dir/stone"), "example:dir/stone");
        assert_eq!(parse_or_keep("..:x"), "..:x");
        assert_eq!(parse_or_keep("a:"), "a:");
        assert_eq!(parse_or_keep("Not An Id"), "Not An Id");
        // Borrowed-parts rewrite boundaries: already-canonical text is
        // kept byte-for-byte, the empty text defaults to `minecraft:`,
        // a bare `..` path defaults, and a trailing `:` after the
        // default namespace is still refused (kept as written).
        assert_eq!(parse_or_keep("minecraft:stone"), "minecraft:stone");
        assert_eq!(parse_or_keep(""), "minecraft:");
        assert_eq!(parse_or_keep(".."), "minecraft:..");
        assert_eq!(parse_or_keep("minecraft:"), "minecraft:");
        assert_eq!(parse_or_keep("a:b:c"), "a:b:c");
    }

    /// Debug is the canonical id (vanilla `toString`), never the storage
    /// layout a derived Debug exposed.
    #[test]
    fn debug_is_the_canonical_id() {
        let id = Identifier::parse("example:dir/stone").unwrap();
        assert_eq!(format!("{id:?}"), "example:dir/stone");
        assert_eq!(format!("{:?}", vec![id]), "[example:dir/stone]");
    }

    /// `Display`/`Debug` honour the format spec's width, alignment,
    /// fill and precision, as `str` formatting does: a bare
    /// `write_str` ignored all of them, so `{:>20}` on an identifier
    /// (17 chars here) came out unpadded. The error type's `Display`
    /// had the same defect.
    #[test]
    fn display_and_debug_honour_formatter_width_and_precision() {
        let id = Identifier::parse("example:dir/stone").unwrap();
        assert_eq!(format!("{id:>20}"), "   example:dir/stone");
        assert_eq!(format!("{id:<20}|"), "example:dir/stone   |");
        assert_eq!(format!("{id:*>20}"), "***example:dir/stone");
        assert_eq!(format!("{id:.7}"), "example");
        assert_eq!(format!("{id:>20?}"), "   example:dir/stone");
        assert_eq!(
            format!("{:>30}", IdentifierError::Namespace),
            "  invalid identifier namespace"
        );
        assert_eq!(format!("{:.7}", IdentifierError::Path), "invalid");
    }

    /// The vanilla validators agree with the constructor on every
    /// boundary: empty namespace/path valid, `..` refused only as a
    /// namespace, `/` allowed only in the path.
    #[test]
    fn validators_match_the_constructor() {
        for namespace in ["", ".", "...", "a.b-c_d0", "minecraft"] {
            assert!(Identifier::is_valid_namespace(namespace), "{namespace}");
            assert!(Identifier::from_parts(namespace, "x").is_ok());
        }
        for namespace in ["..", "A", "a/b", "a:b", "a b", "é"] {
            assert!(!Identifier::is_valid_namespace(namespace), "{namespace}");
            assert_eq!(
                Identifier::from_parts(namespace, "x"),
                Err(IdentifierError::Namespace)
            );
        }
        for path in ["", "..", "a/b-c_d.e0", "/"] {
            assert!(Identifier::is_valid_path(path), "{path}");
            assert!(Identifier::from_parts("a", path).is_ok());
        }
        for path in ["A", "a:b", "a b", "é", "a\\b"] {
            assert!(!Identifier::is_valid_path(path), "{path}");
            assert_eq!(
                Identifier::from_parts("a", path),
                Err(IdentifierError::Path)
            );
        }
    }

    /// Vanilla `validNamespaceChar`/`validPathChar` are the one charset
    /// owner: `/` is path-only, `:` is allowed only by the identifier
    /// reader, and `.` is a valid namespace char even though the lone
    /// `..` namespace is refused by `isValidNamespace`.
    #[test]
    fn valid_char_predicates_match_vanilla_charsets() {
        for c in "az09_.-".chars() {
            assert!(Identifier::valid_namespace_char(c), "{c}");
            assert!(Identifier::valid_path_char(c), "{c}");
        }
        assert!(!Identifier::valid_namespace_char('/'));
        assert!(Identifier::valid_path_char('/'));
        for c in ['A', 'Z', ':', ' ', '#', '*', '?', 'é', '\\', '"'] {
            assert!(!Identifier::valid_namespace_char(c), "{c}");
            assert!(!Identifier::valid_path_char(c), "{c}");
        }
        assert!(Identifier::valid_namespace_char('.'));
        assert!(!Identifier::is_valid_namespace(".."));
        assert!(Identifier::is_allowed_in_identifier(':'));
        assert!(!Identifier::valid_path_char(':'));
    }

    /// The UTF-16 validators agree with the `&str` ones, surrogates and
    /// non-ASCII units included, and `validated_utf16_parts` is the
    /// borrowed `parse` split: a trailing `:` is refused, as `parse`
    /// refuses it, not kept as an empty path.
    #[test]
    fn utf16_parts_match_the_constructor_split() {
        let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        for namespace in ["", ".", "...", "a.b-c_d0", "minecraft"] {
            assert!(Identifier::is_valid_namespace_utf16(&units(namespace)));
        }
        for namespace in ["..", "A", "a/b", "é"] {
            assert!(!Identifier::is_valid_namespace_utf16(&units(namespace)));
        }
        assert!(!Identifier::is_valid_namespace_utf16(&[0xd800]));
        assert!(Identifier::is_valid_path_utf16(&units("a/b-c_d.e0")));
        assert!(!Identifier::is_valid_path_utf16(&units("a:b")));
        assert!(!Identifier::is_valid_path_utf16(&[0xd800]));

        let stone = units("stone");
        assert_eq!(
            Identifier::validated_utf16_parts(&stone),
            Some((None, stone.as_slice()))
        );
        // A trailing `:` is no empty path: `bySeparator` leaves the
        // whole text as the path, where `:` is invalid, so the UTF-16
        // split refuses exactly what `parse` refuses.
        for trailing in ["a:", ":", "minecraft:"] {
            assert_eq!(
                Identifier::validated_utf16_parts(&units(trailing)),
                None,
                "{trailing}"
            );
            assert!(Identifier::parse(trailing).is_err(), "{trailing}");
        }
        let empty_namespace = units(":stone");
        assert_eq!(
            Identifier::validated_utf16_parts(&empty_namespace),
            Some((None, &empty_namespace[1..]))
        );
        assert_eq!(Identifier::validated_utf16_parts(&[]), Some((None, &[][..])));
        for invalid in ["..:x", "UPPER:x", "a:b:c", "a:bad path"] {
            assert_eq!(Identifier::validated_utf16_parts(&units(invalid)), None);
        }
    }

    /// The fused single-pass `validated_utf16_parts` must agree with
    /// the split-then-validate form it replaced — `utf16_colon`, then
    /// the two UTF-16 validators over both parts — on every short
    /// unit string over an alphabet hitting each branch (valid unit,
    /// `/` path-only before/after the colon, `.` for the lone `..`
    /// namespace, `:` split/trailing/second, invalid upper-case,
    /// non-ASCII and a lone surrogate). This is the independent
    /// oracle for the fused pass, whose early refusal on a second
    /// `:` or an invalid unit must refuse exactly where the composed
    /// form refused.
    #[test]
    fn validated_utf16_parts_match_the_split_reference_model() {
        fn reference(value: &[u16]) -> Option<(Option<&[u16]>, &[u16])> {
            let (namespace, path) = match utf16_colon(value) {
                Some(colon) if colon + 1 < value.len() => (&value[..colon], &value[colon + 1..]),
                _ => (&[][..], value),
            };
            (Identifier::is_valid_namespace_utf16(namespace)
                && Identifier::is_valid_path_utf16(path))
            .then_some(((!namespace.is_empty()).then_some(namespace), path))
        }
        let alphabet = [
            u16::from(b'a'),
            u16::from(b'/'),
            u16::from(b'.'),
            u16::from(b':'),
            u16::from(b'A'),
            0x00e9,
            0xd800,
        ];
        let mut values = vec![Vec::new()];
        for length in 0..=4 {
            if length > 0 {
                values = values
                    .iter()
                    .flat_map(|prefix| {
                        alphabet.iter().map(move |&unit| {
                            let mut value = prefix.clone();
                            value.push(unit);
                            value
                        })
                    })
                    .collect();
            }
            for value in &values {
                assert_eq!(
                    Identifier::validated_utf16_parts(value),
                    reference(value),
                    "{value:?}"
                );
            }
        }
    }

    /// Canonical UTF-16 units default only a missing namespace, or an
    /// empty one before a nonempty path, and never refuse: `a:` stays
    /// `a:`, a lone `:` stays `:` (never `minecraft:`, which `parse`
    /// refuses it as), invalid spellings still compare.
    #[test]
    fn canonical_utf16_units_default_without_validating() {
        let canonical = |s: &str| {
            Identifier::canonical_utf16_units(&s.encode_utf16().collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert_eq!(canonical("stone"), units("minecraft:stone"));
        assert_eq!(canonical(":stone"), units("minecraft:stone"));
        assert_eq!(canonical(""), units("minecraft:"));
        assert_eq!(canonical(":"), units(":"));
        assert_ne!(canonical(":"), canonical(""));
        assert_eq!(canonical("a:"), units("a:"));
        assert_eq!(canonical("UPPER"), units("minecraft:UPPER"));
        assert_eq!(canonical("..:x"), units("..:x"));
        // The prebuilt default prefix chains as copied slices, so
        // the canonical length is exact in `size_hint` on both the
        // defaulted and the as-written route (the `encode_utf16`
        // form could only bound it).
        for (text, len) in [("stone", 15), (":stone", 15), ("", 10), (":", 1), ("a:b", 3)] {
            let value = units(text);
            assert_eq!(
                Identifier::canonical_utf16_units(&value).size_hint(),
                (len, Some(len)),
                "{text}"
            );
        }
    }

    /// Borrowed parse parts agree with owned `parse` on every
    /// boundary: a missing/empty namespace defaults, the empty text
    /// is `minecraft:` with an empty path, and a trailing/second `:`,
    /// a lone `..` namespace, or upper-case text is refused.
    #[test]
    fn borrowed_parse_parts_match_parse() {
        for text in [
            "",
            "stone",
            ":stone",
            "minecraft:stone",
            "example:dir/stone",
            "../diamond",
        ] {
            let id = Identifier::parse(text).unwrap();
            assert_eq!(
                Identifier::borrowed_parse_parts(text),
                Some((id.namespace(), id.path())),
                "{text}"
            );
        }
        assert_eq!(
            Identifier::borrowed_parse_parts(""),
            Some(("minecraft", ""))
        );
        for text in [":", "a:", "a:b:c", "..:x", "Diamond", "minecraft:Diamond"] {
            assert_eq!(Identifier::borrowed_parse_parts(text), None, "{text}");
            assert!(Identifier::parse(text).is_err(), "{text}");
        }
        // The single-pass scanner must agree with `parse` on every
        // short string over an alphabet hitting each branch: a valid
        // namespace/path byte, `/` (path-only, before/after the
        // colon), `.` (the lone `..` namespace), `:` (split,
        // trailing and second) and invalid bytes (upper-case and
        // non-ASCII). Lengths 1..=4 cover those orderings; the empty
        // text is pinned above. `parse` is built on this scanner, so
        // this only pins their composition; the independent oracle
        // is the `split_on`+`from_parts` reference model in
        // `parse_and_by_separator_match_the_split_on_reference_model`.
        let alphabet = ['a', '/', '.', ':', 'A', 'é'];
        let mut texts = vec![String::new()];
        for _ in 0..4 {
            texts = texts
                .iter()
                .flat_map(|prefix| alphabet.iter().map(move |c| format!("{prefix}{c}")))
                .collect();
            for text in &texts {
                let expected = Identifier::parse(text).ok();
                assert_eq!(
                    Identifier::borrowed_parse_parts(text),
                    expected.as_ref().map(|id| (id.namespace(), id.path())),
                    "{text}"
                );
            }
        }
    }

    /// `parse` (single-pass borrowed split) and `by_separator`
    /// (validate-then-construct) must agree with the reference model
    /// they replaced — `split_on`, then `from_parts` on the split,
    /// falling back to the whole text as the path exactly when the
    /// split namespace is invalid — on every short string over an
    /// alphabet hitting each branch (valid byte, `/` path-only, `.`
    /// for the lone `..` namespace, `:`/`_` separators, invalid
    /// upper-case and non-ASCII), for separators that are a path
    /// character, a namespace character, the path-only `/` and the
    /// invalid upper-case. This is the independent oracle for the
    /// trailing-separator refusal and the always-path-error refusal
    /// of `parse`, which `borrowed_parse_parts` vs `parse` can no
    /// longer pin once `parse` is built on the borrowed split.
    #[test]
    fn parse_and_by_separator_match_the_split_on_reference_model() {
        fn reference(text: &str, separator: char) -> Result<Identifier, IdentifierError> {
            match split_on(text, separator) {
                Some((namespace, path)) => match Identifier::from_parts(namespace, path) {
                    Ok(id) => Ok(id),
                    Err(IdentifierError::Namespace) => Identifier::with_default_namespace(text),
                    Err(error) => Err(error),
                },
                None => Identifier::with_default_namespace(text),
            }
        }
        let alphabet = ['a', '/', '.', ':', '_', 'A', 'é'];
        let mut texts = vec![String::new()];
        for length in 0..=4 {
            if length > 0 {
                texts = texts
                    .iter()
                    .flat_map(|prefix| alphabet.iter().map(move |c| format!("{prefix}{c}")))
                    .collect();
            }
            for text in &texts {
                assert_eq!(Identifier::parse(text), reference(text, ':'), "parse {text:?}");
                for separator in [':', '.', '_', '/', 'A'] {
                    assert_eq!(
                        Identifier::by_separator(text, separator),
                        reference(text, separator),
                        "by_separator {text:?} {separator:?}"
                    );
                }
            }
        }
    }

    /// Vanilla `isAllowedInIdentifier` is exactly the union charset
    /// `Identifier.read` consumes: namespace/path characters plus `:`,
    /// and nothing else (upper-case and non-ASCII stop the read).
    #[test]
    fn allowed_in_identifier_matches_vanilla_read_charset() {
        for c in "az09_:/.-".chars() {
            assert!(Identifier::is_allowed_in_identifier(c), "{c}");
            assert!(Identifier::is_allowed_in_identifier_byte(c as u8), "{c}");
        }
        for c in ['A', 'Z', ' ', '#', '*', '?', 'é', '\\', '"'] {
            assert!(!Identifier::is_allowed_in_identifier(c), "{c}");
        }
        for b in [b'A', b' ', b'#', 0x80, 0xff] {
            assert!(!Identifier::is_allowed_in_identifier_byte(b), "{b}");
        }
        // Every character of a valid identifier is allowed, separator included.
        assert!("example:dir/stone-1.2_x"
            .chars()
            .all(Identifier::is_allowed_in_identifier));
    }

    /// Namespace/path are slices of the one stored canonical string:
    /// they split at its sole `:` even when the path carries `/`, `.`
    /// and `-`, and an empty namespace slices as the stored `minecraft`.
    #[test]
    fn namespace_and_path_slice_the_canonical_string() {
        let id = Identifier::parse("example:dir/stone-1.2_x").unwrap();
        assert_eq!(id.namespace(), "example");
        assert_eq!(id.path(), "dir/stone-1.2_x");
        assert_eq!(id.to_string(), "example:dir/stone-1.2_x");
        let defaulted = Identifier::parse(":stone").unwrap();
        assert_eq!(defaulted.namespace(), "minecraft");
        assert_eq!(defaulted.path(), "stone");
        let empty_path = Identifier::parse("").unwrap();
        assert_eq!(empty_path.namespace(), "minecraft");
        assert_eq!(empty_path.path(), "");
        assert_eq!(empty_path.to_string(), "minecraft:");
    }

    /// The Bedrock registry gate refuses degenerate segments vanilla
    /// `parse` accepts, while ordinary dotted/slashed ids pass and the
    /// vanilla surface itself stays copy-first lax.
    #[test]
    fn parse_namespaced_refuses_degenerate_segments() {
        for degenerate in [
            "a:..", "a:.", "a:/", "a://x", "a:x/", "a:x//y", "a:x/./y", "a:x/../y", ".:x",
            "...:x",
            // A trailing dot aliases the dot-less id on Windows
            // (Bedrock platform), in the namespace or any segment.
            "a.:x", "a:x.", "a:x./y", "a:x/y.",
            // A Windows device stem cannot name a pack file/folder
            // there at all, with or without an extension, in the
            // namespace or any path segment.
            "con:x", "aux.mod:x", "a:con", "a:dir/aux.txt", "a:com1",
            "a:lpt9", "a:nul", "a:prn.txt",
        ] {
            assert_eq!(Identifier::parse_namespaced(degenerate), None, "{degenerate}");
            assert!(Identifier::parse(degenerate).is_ok(), "{degenerate}");
        }
        for ordinary in [
            "minecraft:stone",
            "my.mod:dir/item.v2",
            "a:b-c_d0",
            // Near-miss stems are no device name.
            "console:x",
            "a:com10",
            "a:auxiliary",
            "a:conifer",
        ] {
            assert_eq!(
                Identifier::parse_namespaced(ordinary).map(|id| id.to_string()),
                Some(ordinary.to_owned()),
                "{ordinary}"
            );
        }
        // A segment over the 255-byte component limit cannot name a
        // pack file/folder; exactly 255 still can, in either part.
        let longest = "a".repeat(255);
        let overlong = "a".repeat(256);
        assert!(Identifier::parse_namespaced(&format!("{longest}:x")).is_some());
        assert!(Identifier::parse_namespaced(&format!("a:{longest}")).is_some());
        assert_eq!(
            Identifier::parse_namespaced(&format!("{overlong}:x")),
            None
        );
        assert_eq!(
            Identifier::parse_namespaced(&format!("a:dir/{overlong}")),
            None
        );
        assert!(Identifier::parse(&format!("a:{overlong}")).is_ok());
        // Explicit namespace/path are still required, unlike `parse`.
        assert_eq!(Identifier::parse_namespaced("stone"), None);
        assert_eq!(Identifier::parse_namespaced(":stone"), None);
        assert_eq!(Identifier::parse_namespaced("a:"), None);
    }

    /// The overlong-segment refusal fires at a segment's 256th
    /// byte instead of its close, so the 255 limit must stay
    /// exactly per segment: 255-byte segments pass back to back
    /// (the deadline resets at the `:` and at each `/`, never
    /// accumulating over the whole id), while a 256th byte refuses
    /// in the namespace, in any path segment and at the end —
    /// however long the segment runs past the limit.
    #[test]
    fn parse_namespaced_overlong_segment_refusal_is_per_segment() {
        let longest = "a".repeat(255);
        let overlong = "a".repeat(256);
        assert!(
            Identifier::parse_namespaced(&format!("{longest}:{longest}/{longest}"))
                .is_some()
        );
        for text in [
            format!("{overlong}:x"),
            format!("a:{overlong}/x"),
            format!("a:dir/{overlong}/x"),
            format!("a:dir/{overlong}"),
            // The 256th byte need not be a letter: a `.` there is
            // overlong before it is a trailing dot.
            format!("a:{longest}."),
            format!("a:{}", "a".repeat(100_000)),
            format!("{}:x", "a".repeat(100_000)),
        ] {
            assert_eq!(Identifier::parse_namespaced(&text), None, "{:.40}", text);
        }
    }

    /// The fused single-pass `parse_namespaced` must agree with the
    /// split-then-`from_parts` form it replaced — `split_once`, the
    /// degenerate test over `path.split('/')`, then the constructor
    /// charset checks — on every short string over an alphabet
    /// hitting each branch (valid byte, `.` for trailing/dot-only
    /// segments, `/` segment boundary and namespace refusal, `:`
    /// split/second/trailing, invalid upper-case and non-ASCII).
    /// This is the independent oracle for the fused pass: segment
    /// boundaries, the lone `..` namespace and empty segments must
    /// refuse exactly where the composed form refused.
    #[test]
    fn parse_namespaced_matches_the_split_reference_model() {
        fn reference(text: &str) -> Option<Identifier> {
            let (namespace, path) = text.split_once(':')?;
            let degenerate = |segment: &str| {
                segment.is_empty()
                    || segment.ends_with('.')
                    || segment.len() > 255
                    || crate::level_id::is_windows_device_name(segment)
            };
            if degenerate(namespace) || path.split('/').any(degenerate) {
                return None;
            }
            Identifier::from_parts(namespace, path).ok()
        }
        // Device stems and overlong segments cannot appear in the
        // short-string sweep; pin their positions around the fused
        // pass's segment boundaries explicitly.
        for text in [
            "con:x",
            "a:con",
            "a:dir/con",
            "a:con/dir",
            "aux.txt:x",
            "a:aux.txt/y",
            "con",
            "a/con:x",
            "a:con/",
            "a:/con",
            "a::con",
            "console:x",
            "a:com10",
            // The device-prefix prefilter must neither miss a
            // device stem (`com0`/`lpt0` included) nor refuse a
            // near miss that merely opens with a device prefix.
            "a:com0",
            "a:lpt0.txt",
            "a:prn",
            "a:nul.txt",
            "a:com",
            "a:lpt",
            "a:clock",
            "clock:x",
            "a:conin",
            "a:conout",
            "a:auxiliary/x",
        ] {
            assert_eq!(
                Identifier::parse_namespaced(text),
                reference(text),
                "{text}"
            );
        }
        let longest = "a".repeat(255);
        let overlong = "a".repeat(256);
        for text in [
            format!("{longest}:x"),
            format!("{overlong}:x"),
            format!("a:{longest}"),
            format!("a:dir/{overlong}"),
            format!("a:{overlong}/dir"),
        ] {
            assert_eq!(
                Identifier::parse_namespaced(&text),
                reference(&text),
                "{text}"
            );
        }
        let alphabet = ['a', '.', '/', ':', 'A', 'é'];
        let mut texts = vec![String::new()];
        for length in 0..=5 {
            if length > 0 {
                texts = texts
                    .iter()
                    .flat_map(|prefix| alphabet.iter().map(move |c| format!("{prefix}{c}")))
                    .collect();
            }
            for text in &texts {
                assert_eq!(
                    Identifier::parse_namespaced(text),
                    reference(text),
                    "{text:?}"
                );
            }
        }
    }

    /// Rust `Hash` and `Eq` are the canonical string alone: the
    /// derived fields (`namespace_len`, Java hash) must not perturb
    /// either, and equal identifiers hash equal.
    #[test]
    fn hash_and_eq_cover_only_the_canonical_string() {
        use std::collections::hash_map::DefaultHasher;
        let hashed = |data: &Data| {
            let mut hasher = DefaultHasher::new();
            data.hash(&mut hasher);
            hasher.finish()
        };
        let a = Data {
            canonical: "minecraft:stone".into(),
            namespace_len: 9,
            hash: 182_203_480,
        };
        let derived_fields_differ = Data {
            canonical: "minecraft:stone".into(),
            namespace_len: 0,
            hash: -1,
        };
        assert_eq!(hashed(&a), hashed(&derived_fields_differ));
        // `assert!`, not `assert_eq!`: `Data` deliberately carries
        // no `Debug` derive (it would leak the storage layout), and
        // `assert_eq!` requires `Debug` on both sides.
        assert!(a == derived_fields_differ);
        let id = Identifier::parse("minecraft:stone").unwrap();
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        assert_eq!(hasher.finish(), hashed(&a));
    }

    /// The byte and char charset surfaces agree on every byte value,
    /// not just the sampled characters above: the command reader scans
    /// bytes while other callers scan chars, so a drift between the
    /// two would split which ids each accepts. Each byte is also
    /// pinned against the explicit vanilla charsets, not only against
    /// the other surface (which delegates to the same flags table),
    /// so a table-generation typo cannot pass by agreeing with
    /// itself.
    #[test]
    fn byte_and_char_charsets_agree_on_every_byte() {
        for b in 0..=u8::MAX {
            let namespace = matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-');
            assert_eq!(valid_namespace_byte(b), namespace, "byte {b}");
            assert_eq!(valid_path_byte(b), namespace || b == b'/', "byte {b}");
            assert_eq!(
                Identifier::is_allowed_in_identifier_byte(b),
                namespace || b == b'/' || b == b':',
                "byte {b}"
            );
            let c = char::from(b);
            assert_eq!(
                Identifier::is_allowed_in_identifier_byte(b),
                Identifier::is_allowed_in_identifier(c),
                "byte {b}"
            );
            assert_eq!(
                valid_namespace_byte(b),
                Identifier::valid_namespace_char(c),
                "byte {b}"
            );
            assert_eq!(
                valid_path_byte(b),
                Identifier::valid_path_char(c),
                "byte {b}"
            );
            assert_eq!(
                Identifier::is_valid_namespace(&c.to_string()),
                valid_namespace_byte(b),
                "byte {b}"
            );
            assert_eq!(
                Identifier::is_valid_path(&c.to_string()),
                valid_path_byte(b),
                "byte {b}"
            );
        }
    }

    /// Regression for boxing an already-canonical input directly
    /// (`from_canonical_with_hash`) and for the `Eq` stored-hash
    /// precheck: explicit-namespace `parse`/`by_separator(':')`
    /// and every `parse_namespaced` input are already
    /// `namespace:path`, while a missing/empty namespace and a
    /// non-`:` separator still rebuild through the parts — all
    /// routes must agree with `from_parts` on namespace/path
    /// slicing, canonical form and Java hash. A hash mismatch
    /// proves inequality, but a hash *match* must still fall
    /// through to the canonical comparison (distinct ids can
    /// collide), never widen equality to the hash alone.
    #[test]
    fn canonical_input_is_boxed_directly_and_eq_hash_precheck_is_exact() {
        for (namespace, path) in [
            ("minecraft", "stone"),
            ("example", "dir/stone-1.2_x"),
            ("a", "b"),
        ] {
            let expected = Identifier::from_parts(namespace, path).unwrap();
            let text = format!("{namespace}:{path}");
            for id in [
                Identifier::parse(&text).unwrap(),
                Identifier::by_separator(&text, ':').unwrap(),
                Identifier::parse_namespaced(&text).unwrap(),
            ] {
                assert_eq!(id, expected, "{text}");
                assert_eq!((id.namespace(), id.path()), (namespace, path), "{text}");
                assert_eq!(id.to_string(), text, "{text}");
                assert_eq!(id.hash_code(), expected.hash_code(), "{text}");
            }
        }
        // Defaulted / separator-replaced forms are not canonical
        // input and must still gain `minecraft:` / the `:`.
        for id in [
            Identifier::parse("stone").unwrap(),
            Identifier::parse(":stone").unwrap(),
            Identifier::by_separator(":stone", ':').unwrap(),
            Identifier::by_separator("example.stone", '.').unwrap(),
        ] {
            assert_eq!(id.path(), "stone");
            assert_eq!(
                id.hash_code(),
                Identifier::from_parts(id.namespace(), "stone")
                    .unwrap()
                    .hash_code()
            );
        }
        assert_eq!(
            Identifier::by_separator("example.stone", '.')
                .unwrap()
                .to_string(),
            "example:stone"
        );
        // Long shared prefix, differing tail: unequal (hash
        // precheck), and the equal distinct allocation still equal.
        let stone = Identifier::parse("minecraft:stone").unwrap();
        assert_ne!(stone, Identifier::parse("minecraft:stona").unwrap());
        assert_eq!(stone, Identifier::parse("minecraft:stone").unwrap());
        // Same stored hash, different canonical string: the
        // precheck must not decide equality on its own.
        let colliding = Identifier(Arc::new(Data {
            canonical: "minecraft:dirt".into(),
            namespace_len: 9,
            hash: stone.hash_code(),
        }));
        assert_ne!(stone, colliding);
        assert_ne!(colliding, stone);
    }

    #[test]
    fn heap_bytes_charges_the_shared_allocation() {
        let id = Identifier::parse("minecraft:stone").unwrap();
        assert!(id.heap_bytes() > "minecraft".len() + "stone".len());
        assert_eq!(id.hash_code(), Identifier::parse("minecraft:stone").unwrap().hash_code());
    }
}

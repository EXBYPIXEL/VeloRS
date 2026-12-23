//! Stack property calculations (Java/Horizon component semantics).
//!
//! Bedrock status (honest demotion, not a whole-module live claim):
//! four slices are live in `src/`: `repairable`, via
//! `src/items.rs::is_repair_material`, called from the `src/server.rs`
//! anvil material gate; `Weapon::to_tag` (with its `pub` fields, the
//! struct literal `src/items.rs::weapon_component` builds; the
//! hand-built duplicate tag there is deleted), feeding the live
//! catalog prototype's `weapon_damage`/`minecraft:weapon` component
//! through `weapon_hit_wear_catalog_free` and the catalog-miss
//! fallback of `shield_disable_ticks` (server axe-vs-shield
//! cooldown); `unbreakable_from_stack_nbt`, via
//! `src/inventory.rs::Inventory::damage_ref` (the one wear path for
//! held/armor/offhand stacks) refusing wear when the stack's Bedrock
//! LE-NBT root carries unbreakable (Bedrock's legacy `Unbreakable`
//! byte, or `minecraft:unbreakable` on converted stacks), the same
//! root shape `minecraft:item_lock`/`keep_on_death` ride in (Bedrock 1.21.50
//! has no native unbreakable component and its `/give` components
//! JSON rejects the name, so in practice it arrives on stacks
//! created by plugins, creative-client NBT, or restored data --
//! the `attack_range` submodule's seam exactly); and the
//! `attack_range` submodule (`AttackRange::from_stack_nbt` in
//! `src/player.rs`, `allows_attack` in `src/entities.rs`/
//! `src/gameplay.rs`). Those four are the only unconditional `pub`
//! surfaces in this file, each kept `pub` by a named production
//! `src/` caller above.
//!
//! Everything else is demoted, compile-enforced.
//! `damage_bar`/`ItemBar` are test-only private below (no
//! production caller anywhere; Bedrock clients render the
//! durability bar from the wire damage/max values, so there is no
//! genuine seam to wire it into) and `ItemRarity` (zero callers in
//! the whole tree).
//! Crate-internal-only surfaces (`damageable`, serving
//! `durability::stack_max_damage` inside this crate, plus
//! `foil`/`item_foil`/`item_matches`/`component_int`/
//! `component_float` and the `resolvable`
//! submodule, serving `repairable` here plus
//! `item_data`/`enchant`/`bundle`/`durability` inside this crate)
//! are `pub(crate)`. Vendored-external surfaces
//! are public only under `test-support` for horizon-command's Java
//! codec tests (that crate enables the feature only as a
//! dev-dependency, and its call arms are `#[cfg(test)]`): the
//! `pet_variants`/`swing_animation`/`tooltip_display` submodules
//! (crate-private in production; no `src/` caller, also serving
//! `item_data` inside this crate) and `Weapon::from_tag` (whose
//! only other caller is this crate's `#[cfg(test)]` `item_data`
//! equality, so it does not exist in a production build at all --
//! the former `pub(crate)` production copy had no caller and
//! warned as dead code in every check). Nothing here is
//! phone-proven.
use horizon_core::{identifier::Identifier, nbt::Tag};
#[cfg(test)]
use horizon_core::color::hsv_to_argb;

pub mod attack_range;
// Vendored-only submodules (no `src/` caller; only horizon-command's
// Java component codec, itself not driven by a Bedrock dispatcher):
// crate-private in production, public only for that codec's tests
// via the `test-support` feature, compile-enforced.
#[cfg(any(test, feature = "test-support"))]
pub mod pet_variants;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) mod pet_variants;
pub(crate) mod resolvable;
#[cfg(any(test, feature = "test-support"))]
pub mod swing_animation;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) mod swing_animation;
#[cfg(any(test, feature = "test-support"))]
pub mod tooltip_display;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) mod tooltip_display;

/// The effective rarity of an item stack, after its enchantment upgrade.
/// Zero callers in `src/` or any vendored crate, so test-only until a
/// rarity display path actually reads it.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemRarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

#[cfg(test)]
impl ItemRarity {
    /// `ItemStack.getRarity`: enchantments upgrade common/uncommon to rare and rare to epic.
    fn of(base: &str, enchanted: bool) -> Self {
        match (base, enchanted) {
            ("epic", _) | ("rare", true) => Self::Epic,
            ("rare", false) | (_, true) => Self::Rare,
            ("uncommon", false) => Self::Uncommon,
            _ => Self::Common,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Epic => "epic",
        }
    }
}

/// A visible item bar: its width out of thirteen pixels and its RGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Test-only drawing value; nothing outside this module constructs it.
#[cfg(test)]
struct ItemBar {
    width: i32,
    color: u32,
}

/// `ItemStack.isDamageableItem`, using effective component presence.
/// Crate-private: `durability::stack_max_damage` in this crate is
/// the caller (the separate `unbreakable_from_stack_nbt` seam is
/// the `src/` wear path; see module header).
pub(crate) fn damageable(mut has: impl FnMut(&str) -> bool) -> bool {
    has("minecraft:max_damage") && !has("minecraft:unbreakable") && has("minecraft:damage")
}

/// Does this Bedrock stack carry unbreakable in its LE-NBT root
/// compound (`ItemStack.nbt`)? Two keys assert it. Bedrock's own
/// item format stores the legacy `Unbreakable` byte beside the
/// `Damage`/`ench` keys this root already carries -- the shape a
/// Bedrock creative client, structure, or restored stack actually
/// sends, since Bedrock's `/give` components JSON has no
/// unbreakable component to produce the other key. That other key,
/// `minecraft:unbreakable`, arrives on Java-converted or plugin
/// stacks: Java/Horizon's value is `Unit`, whose codec
/// (`MapCodec.unitCodec`, as `durability::stack_max_damage` in
/// this crate and horizon-command's component validator both
/// read it) requires a map and ignores its fields -- so any
/// compound counts, the pre-tooltip-display
/// `{show_in_tooltip:…}` shape included, not only the empty
/// compound current datafix strips it to -- and the Bedrock
/// boolean-component encoding this root already uses for
/// `minecraft:keep_on_death` is a nonzero byte, so those two
/// shapes count. Anything else under either key (a zero byte, a
/// string) is not a value either format
/// would have produced: fail closed, never a guessed exemption
/// from wear, and a zero/junk value is no assertion from its key,
/// so it cannot veto the other key's valid one. Absent,
/// malformed, or trailing-byte NBT likewise counts as no
/// component.
///
/// This runs on every wear hit (`damage_ref`, the MineBlock
/// report), and most stacks carrying NBT at all (enchanted,
/// renamed) carry neither key: materialising the whole tag tree
/// -- a `BTreeMap` and a UTF-16 string per entry -- just to
/// answer "absent" was the hot cost. A root entry in Bedrock
/// LE-NBT is a type byte, a `u16`-LE name length, then the
/// name's raw UTF-8 bytes, so a key that can assert anything
/// here appears verbatim behind exactly that header: type 1
/// (byte) for the legacy key, type 1 or 10 (compound) for the
/// component, and its own length (11 / 21). When neither
/// header+key pattern occurs anywhere with a payload that
/// counts -- a byte payload of zero asserts nothing under
/// either key, so that pattern alone is pruned too, per
/// candidate, never as a veto over the other key -- neither
/// key can sit in the root asserting and the parse is
/// skipped -- a renamed stack whose name merely mentions
/// `Unbreakable`, or a longer key containing it, no longer
/// pays a full parse on every wear hit. The pattern only
/// gates the exact parse below, never decides: the same bytes
/// inside a byte array, a nested compound's entry (whose
/// header is identical), or malformed bytes still fail closed
/// through the parse, exactly as before.
pub fn unbreakable_from_stack_nbt(nbt: Option<&[u8]>) -> bool {
    let Some(nbt) = nbt else {
        return false;
    };
    // The shortest root that can assert anything is the legacy
    // entry alone: named-compound header (type + empty name,
    // 3) + entry header/key/byte (3 + 11 + 1) + compound end
    // (1) = 19 bytes (the component key needs 29). Shorter NBT
    // -- a `Damage`-only stack is 17 -- cannot carry either
    // key, so it skips the candidate scan below entirely
    // instead of walking its words to answer "absent".
    if nbt.len() < 19 {
        return false;
    }
    // Word-at-a-time (SWAR) candidate scan: only `U`/`m`
    // positions can start either key, and only behind its entry
    // header (type byte + `u16`-LE length, see above) -- checked
    // before the key compare, so the `m` of every other
    // `minecraft:` key is pruned by its length byte alone. The
    // has-byte mask can also flag the byte after a true match
    // (the classic borrow false positive, `T`/`l` here);
    // `candidate` re-reads the actual byte, so a false flag
    // costs only that one check and never decides, exactly as
    // the gate itself never decides over the parse below. The
    // byte-at-a-time scan this replaces walked every byte of a
    // renamed/enchanted stack's NBT on every wear hit just to
    // answer "absent".
    let candidate = |index: usize| {
        let (key, types): (&[u8], &[u8]) = match nbt[index] {
            b'U' => (b"Unbreakable", &[1]),
            b'm' => (b"minecraft:unbreakable", &[1, 10]),
            _ => return false,
        };
        // Length bytes first, type byte last: the length is
        // the discriminating check (11/21 prunes the `m` of
        // every other `minecraft:` key in one compare), while
        // `types.contains` is up to two compares and often
        // true (byte/compound component entries) -- checking
        // it first paid both on candidates the length alone
        // rejects. The index floor is 6, not the 3 the header
        // alone needs: a root entry's key starts after the
        // named-compound header (type + name length + name,
        // at least 3) plus its own entry header (3), so a
        // candidate before 6 can only be the root's own name
        // spelling a key (`minecraft:unbreakable` behind the
        // compound type byte and its 21 length) -- not an
        // entry, and it no longer pays a full parse to learn
        // that.
        // Per-key tail bound, checked before the key compare:
        // an asserting entry needs its key plus at least a
        // one-byte payload (byte, or a compound's end) plus
        // the root compound's end after the key start -- 13
        // bytes for the legacy key, 23 for the component key.
        // The scan window below is sized by the legacy key,
        // so a component header+key pattern buried or
        // truncated in the last ten bytes of that window
        // cannot assert anything, yet it used to pass this
        // gate and pay the full parse on every wear hit to
        // learn so. The bound is tight at both keys: the
        // minimal roots (19/29 bytes, key start 6) sit exactly
        // on it and still assert, pinned in the tests below.
        // The payload byte is read last, behind the key
        // compare, so the absent case never pays for it: a
        // type-1 payload of zero asserts nothing under either
        // key (the parse below reads it as no component), yet
        // its header+key pattern alone used to pass this gate
        // and pay the full parse on every wear hit -- an
        // explicitly breakable stack (`Unbreakable: 0` from a
        // plugin or creative client toggling it off) is the
        // live shape. Pruning is per candidate: the scan
        // continues past a zero entry to the other key's
        // asserting one, exactly as a zero value cannot veto
        // it in the parse. A compound payload is never pruned
        // this way: its first byte is its end when empty, and
        // the empty compound asserts. The tail bound above
        // guarantees the payload byte exists.
        index >= 6
            && nbt[index - 2] == key.len() as u8
            && nbt[index - 1] == 0
            && types.contains(&nbt[index - 3])
            && index + key.len() + 2 <= nbt.len()
            && nbt[index..].starts_with(key)
            && (nbt[index - 3] != 1 || nbt[index + key.len()] != 0)
    };
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    // Candidate key starts are bounded above too: the
    // shortest asserting entry (legacy key + byte payload +
    // compound end) needs 13 bytes from its key start, so a
    // start at or past `len - 12` cannot assert anything --
    // a pattern there is truncated or buried data the exact
    // parse would reject anyway. Chunks starting at or past
    // that limit are never scanned, mask bits past it in the
    // last scanned chunk are dropped (bits ascend, so the
    // first such index ends the chunk), and the scalar tail
    // the scan used to walk byte-at-a-time is gone entirely:
    // its starts sit at `len - 7` or later, always past the
    // limit. The absent case therefore skips the last one or
    // two words plus the tail walk on every wear hit, while
    // an asserting entry -- its key start in
    // `[6, len - 13]`, tight at both ends (the 19-byte
    // minimal legacy root) -- is still always reached.
    let limit = nbt.len() - 12;
    let mut may_carry = false;
    'scan: for (chunk_index, chunk) in nbt.chunks_exact(8).enumerate() {
        let base = chunk_index * 8;
        if base >= limit {
            break;
        }
        let word = u64::from_le_bytes(chunk.try_into().unwrap_or_default());
        let mut mask = 0u64;
        for byte in [b'U', b'm'] {
            let x = word ^ LO.wrapping_mul(u64::from(byte));
            mask |= x.wrapping_sub(LO) & !x & HI;
        }
        while mask != 0 {
            let index = base + (mask.trailing_zeros() / 8) as usize;
            if index >= limit {
                break;
            }
            if candidate(index) {
                may_carry = true;
                break 'scan;
            }
            mask &= mask - 1;
        }
    }
    if !may_carry {
        return false;
    }
    let Ok(root) =
        horizon_core::nbt::read_bedrock_named_exact(nbt, horizon_core::nbt::Limits::default())
    else {
        return false;
    };
    let component = match root.tag.get("minecraft:unbreakable") {
        // `Unit.CODEC` ignores a map's fields (see above).
        Some(Tag::Compound(_)) => true,
        Some(Tag::Byte(value)) => *value != 0,
        _ => false,
    };
    component
        || matches!(
            root.tag.get("Unbreakable"),
            Some(Tag::Byte(value)) if *value != 0
        )
}

/// `ItemStack.hasFoil`: the effective override wins over the item-specific fallback.
pub(crate) fn foil(override_glint: Option<bool>, item_foil: bool) -> bool {
    override_glint.unwrap_or(item_foil)
}

/// `Item.isFoil`, including the compass override before enchantments.
/// The compass identity is the parsed `Identifier`, not a literal
/// string compare: Bedrock stacks routinely carry the bare id
/// (`compass`, as `ItemStack::new` stores it unnormalized), and
/// vanilla identity is the parsed `Identifier`, so bare and
/// namespaced forms are the same item while an invalid id is not.
/// The two flags decide most calls before that identity matters --
/// an enchanted stack foils whatever it is, and without a lodestone
/// tracker no compass foils either -- so they are checked first:
/// the old order parsed both identifiers (the item id and the
/// constant) on every call, including the common trackerless
/// non-compass stack whose verdict was already `enchanted`. The
/// identity itself needs no parse either: parsed parts equal
/// `("minecraft", "compass")` for exactly three spellings --
/// bare `compass` (missing namespace defaults to `minecraft`),
/// `:compass` (empty namespace, same default), and canonical
/// `minecraft:compass` -- since the parse splits at the first
/// `:` and defaults only a missing/empty namespace, so no other
/// text can yield those parts and each spelling's bytes are
/// valid path/namespace bytes by construction. Their lengths
/// (7/8/17) are distinct, so one length dispatch plus a single
/// compare decides it: a tracker call on any other-length id
/// (most items) is refused without touching its bytes, instead
/// of the byte-at-a-time validation scan the parse paid on
/// every tracker call.
pub(crate) fn item_foil(item: &str, lodestone_tracker: bool, enchanted: bool) -> bool {
    enchanted
        || (lodestone_tracker
            && match item.len() {
                7 => item == "compass",
                8 => item == ":compass",
                17 => item == "minecraft:compass",
                _ => false,
            })
}

/// `Item.getBarWidth` and `getBarColor`, when the durability bar is visible.
/// Not live in `src/` (see module header): Bedrock clients draw this
/// bar from the wire damage values, so no server seam consumes it.
#[cfg(test)]
fn damage_bar(damage: i32, max_damage: i32) -> Option<ItemBar> {
    if max_damage <= 0 || damage <= 0 {
        return None;
    }
    let damage = damage.min(max_damage);
    let width = (13.0 - damage as f32 * 13.0 / max_damage as f32).round() as i32;
    // Vanilla `getBarColor` subtracts in `int` before widening:
    // `(maxDamage - damage) / (float) maxDamage`. Widening first
    // would round the operands of a huge custom max_damage before
    // the subtraction; the clamp above keeps the difference >= 0.
    let health = ((max_damage - damage) as f32 / max_damage as f32).max(0.0);
    Some(ItemBar {
        width,
        color: hsv_to_argb(health / 3.0, 1.0, 1.0, 0),
    })
}

/// A registry holder or named tag in an item's holder set.
/// A bare tag (`#planks`, `#` + empty namespace) resolves in the
/// default `minecraft` namespace, exactly like a bare item id;
/// `in_tag` therefore always sees the canonical
/// namespaced tag. A tag that is not a valid identifier -- the
/// empty-path spellings `#` and `#minecraft:` included --
/// matches nothing and never reaches `in_tag`.
/// The item itself must likewise be a valid identifier with a
/// nonempty path in both forms: the tag form once validated only
/// the spec, so an empty or invalid item (`""`, `"minecraft:"`,
/// `"Diamond"`) matched any tag whose closure approved -- one
/// identifier the plain form refuses, accepted through the tag
/// form. The tag form parses the item once for that validation
/// (and decides borrowed-vs-canonicalised by length identity
/// below, not a `split_once` rescan after the tag parse has
/// already walked it). The plain form parses neither side up
/// front: parsed parts can only be equal when the texts already
/// agree up to respelling -- identical text for an explicitly
/// namespaced id, and for a `minecraft` id its bare,
/// empty-namespace, and canonical spellings, whose textual
/// paths are the same slice -- so a non-matching spec (the
/// common case in the enchantment supported/primary loops,
/// which call this once per spec) is settled by a length gate,
/// then prefix strips and a path compare, instead of two full
/// identifier validations: respellings of one id differ in
/// length by 0 (identical text), 1 (bare vs empty-namespace),
/// 9 (empty-namespace vs canonical), or 10 (bare vs canonical)
/// and by nothing else, so any other length difference is a
/// non-match settled without touching either text, and an
/// equal-length pair matches only as identical text. Only a
/// textual match pays a parse, of the item
/// alone: the spec's namespace form is valid by construction
/// (bare, empty, `minecraft:`, or the item's own identical
/// text) and its path is the item's path text, so that one
/// parse validates every character either side can contain,
/// empty path included.
pub(crate) fn item_matches(spec: &str, item: &str, mut in_tag: impl FnMut(&str) -> bool) -> bool {
    match spec.strip_prefix('#') {
        Some(tag) => {
            let Some(item_parts) = Identifier::borrowed_parse_parts(item) else {
                return false;
            };
            if item_parts.1.is_empty() {
                return false;
            }
            match Identifier::borrowed_parse_parts(tag) {
                // An explicitly namespaced tag is already canonical, so
                // it reaches `in_tag` borrowed; only a bare/empty
                // namespace needs the `minecraft:` prefix built. The
                // length identity tells them apart without rescanning
                // for the `:`: an explicit spelling is exactly
                // `namespace + ':' + path`, while a bare/empty one
                // carries the defaulted `minecraft` namespace its text
                // never spelled, so it is always shorter than that sum.
                Some((namespace, path))
                    if !path.is_empty() && tag.len() == namespace.len() + path.len() + 1 =>
                {
                    in_tag(tag)
                }
                Some((namespace, path)) if !path.is_empty() => {
                    // Canonicalising a bare/empty namespace used to
                    // `format!` a fresh `String` on every call (the
                    // enchantment spec loops and the anvil gate reach
                    // this for every `#planks`-style spec); the
                    // canonical tag is short, so build it in a stack
                    // buffer and only allocate past it, verdict and
                    // the exact string `in_tag` sees unchanged.
                    let mut buffer = [0u8; 128];
                    let canonical_len = namespace.len() + 1 + path.len();
                    if canonical_len > buffer.len() {
                        in_tag(&format!("{namespace}:{path}"))
                    } else {
                        buffer[..namespace.len()].copy_from_slice(namespace.as_bytes());
                        buffer[namespace.len()] = b':';
                        buffer[namespace.len() + 1..canonical_len]
                            .copy_from_slice(path.as_bytes());
                        match std::str::from_utf8(&buffer[..canonical_len]) {
                            Ok(tag) => in_tag(tag),
                            // Unreachable: namespace/path are slices
                            // of the `&str` spec (or the default
                            // namespace), split at ASCII boundaries.
                            Err(_) => false,
                        }
                    }
                }
                _ => false,
            }
        }
        None => {
            // Textual decision first (see above), dispatched by
            // the length difference itself: only differences
            // 0/1/9/10 can be respellings of one id, an
            // equal-length pair matches only as identical text,
            // and each gated difference names the one respelling
            // pair that can produce it (1: bare/empty-namespace,
            // 9: empty-namespace/canonical, 10: bare/canonical),
            // so the longer side must carry the longer prefix
            // of that pair and the stripped path must equal the
            // shorter side, itself stripped at difference 9.
            // The helper this replaces ran on both sides -- two
            // `minecraft:` strip attempts and, for a bare side,
            // a `contains(':')` scan of the whole path -- even
            // when the first prefix already refused the pair, as
            // a canonical-vs-canonical spec at a gated
            // difference now is by the single strip its
            // difference names, and most non-matching specs in
            // the enchantment loops are still refused by the
            // length subtraction alone. At differences 1 and 10
            // the shorter side is the bare spelling, so once
            // the stripped texts agree it must also carry no
            // colon: without that guard a second `:` in the
            // path (`:a:b` against the valid explicit `a:b` at
            // difference 1, `minecraft:a:b` against it at 10)
            // would strip to the shorter side and smuggle an
            // invalid spec past the item-only validating parse
            // below, which the helper `contains(':')` refusal
            // used to prevent. That guard is only needed when
            // the spec is the longer side, though: when the
            // item is longer (`diamond` against the canonical
            // `minecraft:diamond`, the common matching form in
            // the loops), a colon in the agreed path sits in
            // the item's own path, so the validating parse
            // below refuses it exactly as at difference 9 --
            // rescanning the whole path for that colon after
            // the equality compare had already walked it was
            // pure repetition on every such match. Difference
            // 9 needs no guard:
            // both sides are stripped there, so a second colon
            // in the agreed path makes the item spelling --
            // empty-namespace or canonical, whichever side it
            // sits on -- fail that parse, exactly the verdict
            // the helper produced. At differences 9 and 10 the
            // path equality is checked before the ten-byte
            // `minecraft:` prefix: in the enchantment loops the
            // longer side is usually the canonical item (or a
            // canonical spec), whose prefix always matches, so
            // stripping first paid that ten-byte compare on
            // every gated non-matching spec before the path
            // compare refused it, usually at its first byte.
            // The conjunction is unchanged -- the prefix (and,
            // at 10, the colon guard where it applies) is
            // still checked before
            // a textual match is declared, so a path-equal
            // pair under a wrong namespace still refuses --
            // and a suffix offset that is not a char boundary
            // (`get` returning `None`) is a non-match exactly
            // as the strip was: text behind an ASCII
            // `minecraft:` prefix always has a boundary there.
            let textual_match = match spec.len().abs_diff(item.len()) {
                0 => spec == item,
                diff @ (1 | 9 | 10) => {
                    let spec_is_longer = spec.len() > item.len();
                    let (longer, shorter) = if spec_is_longer {
                        (spec, item)
                    } else {
                        (item, spec)
                    };
                    match diff {
                        1 => longer.strip_prefix(':').is_some_and(|path| {
                            path == shorter && (!spec_is_longer || !shorter.contains(':'))
                        }),
                        9 => match (longer.get(10..), shorter.get(1..)) {
                            (Some(path), Some(shorter_path)) if path == shorter_path => {
                                longer.starts_with("minecraft:") && shorter.starts_with(':')
                            }
                            _ => false,
                        },
                        // Difference 10, the only remaining gated value.
                        _ => {
                            longer.get(10..) == Some(shorter)
                                && longer.starts_with("minecraft:")
                                && (!spec_is_longer || !shorter.contains(':'))
                        }
                    }
                }
                _ => false,
            };
            textual_match
                && matches!(
                    Identifier::borrowed_parse_parts(item),
                    Some((_, path)) if !path.is_empty()
                )
        }
    }
}

/// `Repairable.isValidRepairItem`: the effective component's item holder set.
/// `HolderSetCodec` is an either: a lone `#tag` string, a lone plain
/// holder id (the compact singleton spelling of a one-element direct
/// list, as horizon-command's holder-set validator and
/// `item_data::component_values::holders` both accept), or a list of
/// plain holder ids -- a `#tag` entry inside the list is not a valid
/// identifier there and decode rejects the whole component (the
/// horizon-command holder-set validator checks list entries the
/// same way, without stripping `#`). Resolving such an entry
/// through `in_tag` repaired with a component vanilla would never
/// have accepted. A malformed entry (non-string, or not a valid
/// plain id) likewise fails the whole set closed: skipping it let a
/// corrupt component still repair with its surviving entries.
///
/// Plain ids are judged on their UTF-16 units through the
/// `resolvable::identifier` owner, allocation-free: the former
/// copy lossy-converted every entry to an owned `String` and
/// retained them all in a `Vec` before matching any, on the live
/// anvil gate. The list walk is one pass that remembers a match
/// but keeps validating the remaining entries, so the fail-closed
/// whole-set rejection above is unchanged (a match before a
/// malformed entry still repairs nothing) and `in_tag` is reached
/// only by the lone `#tag` form, exactly as before. Once matched,
/// the remaining entries are validated only: re-running
/// `matches_str` on each (re-splitting the item id and
/// re-encoding it to UTF-16 units for the compare) could not
/// change the remembered verdict, so that compare is skipped.
pub fn repairable(component: &Tag, item: &str, in_tag: impl FnMut(&str) -> bool) -> bool {
    // `None` is a malformed plain entry rejecting the whole set;
    // `Some` is whether the set has matched so far, this entry
    // included (an already-matched set skips the compare, see
    // above, but never the validation). The empty string
    // is the one empty-path identifier the owner accepts (the
    // spelling refused as `minecraft:` elsewhere in this
    // module), so it is
    // malformed here instead of a holder only an empty item id
    // could match; every other empty-path spelling (`:`,
    // `minecraft:`) the owner already refuses, as it refuses a
    // `#tag` entry, an unpaired surrogate, and `..:x`.
    // `matches_str` needs no separate item validation: a valid
    // spec's units can only equal an item spelling that is itself
    // that identifier (bare, empty-namespace, or canonical), so
    // an invalid item matches nothing, as `item_matches` read it.
    let plain_matches = |spec: &Tag, already_matched: bool| -> Option<bool> {
        let Tag::String(units) = spec else {
            return None;
        };
        if units.0.is_empty() {
            return None;
        }
        resolvable::identifier(spec).map(|id| already_matched || id.matches_str(item))
    };
    match component.get("items") {
        Some(Tag::String(units)) if units.0.first() == Some(&u16::from(b'#')) => {
            // The lone-tag form is the common live anvil case
            // (wooden tools repair from `#minecraft:planks`), and
            // lossy-converting it allocated a `String` on every
            // gate check just to hand `item_matches` a `&str`. A
            // valid identifier is pure ASCII (namespace
            // `[a-z0-9_.-]`, path `[a-z0-9_/.-]`, one `:`), so a
            // tag carrying any non-ASCII unit -- an accented
            // letter, an unpaired surrogate the lossy conversion
            // would replace with U+FFFD -- is an invalid
            // identifier that matches nothing and never reaches
            // `in_tag`, exactly as `item_matches` judged the
            // converted string; refuse it while copying the
            // units into a stack buffer instead. Only a tag too
            // long for the buffer (no vanilla tag is) still takes
            // the allocating conversion, verdict unchanged.
            let mut buffer = [0u8; 128];
            if units.0.len() > buffer.len() {
                return item_matches(&units.to_string_lossy(), item, in_tag);
            }
            for (slot, unit) in buffer.iter_mut().zip(&units.0) {
                if *unit > 0x7f {
                    return false;
                }
                *slot = *unit as u8;
            }
            match std::str::from_utf8(&buffer[..units.0.len()]) {
                Ok(spec) => item_matches(spec, item, in_tag),
                // Unreachable: every copied unit is ASCII.
                Err(_) => false,
            }
        }
        Some(spec @ Tag::String(_)) => plain_matches(spec, false).unwrap_or(false),
        Some(Tag::List(specs)) => {
            let mut matched = false;
            for spec in specs {
                match plain_matches(spec, matched) {
                    Some(matches) => matched = matches,
                    None => return false,
                }
            }
            matched
        }
        _ => false,
    }
}

/// An NBT numeric component converted with Java's integer conversion rules.
pub(crate) fn component_int(value: &Tag) -> Option<i32> {
    Some(match value {
        Tag::Byte(n) => i32::from(*n),
        Tag::Short(n) => i32::from(*n),
        Tag::Int(n) => *n,
        Tag::Long(n) => *n as i32,
        Tag::Float(n) => f32::from_bits(*n) as i32,
        Tag::Double(n) => f64::from_bits(*n) as i32,
        _ => return None,
    })
}

/// An NBT number read as a component's float value.
pub(crate) fn component_float(value: &Tag) -> Option<f32> {
    Some(match value {
        Tag::Byte(n) => f32::from(*n),
        Tag::Short(n) => f32::from(*n),
        Tag::Int(n) => *n as f32,
        Tag::Long(n) => *n as f32,
        Tag::Float(n) => f32::from_bits(*n),
        Tag::Double(n) => f64::from_bits(*n) as f32,
        _ => return None,
    })
}

/// `Weapon.CODEC`: optional nonnegative attack damage and finite blocking duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weapon {
    pub item_damage_per_attack: i32,
    pub disable_blocking_for_seconds: f32,
}

impl Weapon {
    /// Decode borrowed NBT with Java numeric conversions, ignoring unknown fields.
    /// Test-only: this crate's `#[cfg(test)]` `item_data` equality
    /// and, under `test-support`, horizon-command's Java
    /// component-codec tests are the only callers, so no production
    /// copy exists to warn as dead code, compile-enforced.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_tag(tag: &Tag) -> Result<Self, &'static str> {
        if !matches!(tag, Tag::Compound(_)) {
            return Err("Weapon must be a map");
        }
        // `Tag::get` is the single field-lookup owner (its lookup
        // key is a reused thread-local, so no allocation either);
        // the hand-rolled UTF-16 scan that duplicated it is deleted.
        // Both fields are `optionalFieldOf`, so a `Tag::End` value
        // (JSON `null`, NBT's absent marker) is an absent field
        // taking its default, exactly as the sibling optional-field
        // codecs in this module (`attack_range`, `swing_animation`)
        // read it -- not a present non-number rejecting the whole
        // component.
        let field = |name: &str| tag.get(name).filter(|v| !matches!(v, Tag::End));
        let item_damage_per_attack = match field("item_damage_per_attack") {
            None => 1,
            Some(value) => component_int(value).ok_or("item_damage_per_attack: Not a number")?,
        };
        if item_damage_per_attack < 0 {
            return Err("item_damage_per_attack: Value must be non-negative");
        }
        let disable_blocking_for_seconds = match field("disable_blocking_for_seconds") {
            None => 0.0,
            Some(value) => {
                component_float(value).ok_or("disable_blocking_for_seconds: Not a number")?
            }
        };
        // Float.compare distinguishes -0.0 from +0.0 and rejects NaN above MAX_VALUE.
        if !disable_blocking_for_seconds.is_finite()
            || disable_blocking_for_seconds.is_sign_negative()
        {
            return Err("disable_blocking_for_seconds: Value must be non-negative and finite");
        }
        Ok(Self {
            item_damage_per_attack,
            disable_blocking_for_seconds,
        })
    }

    /// Canonical codec payload. Both fields are
    /// `optionalFieldOf(name, default)` in `Weapon.CODEC`, so a
    /// value equal to its default (1 / 0.0) is omitted on encode,
    /// exactly as `custom_model_data` omits its empty-list
    /// defaults; writing the defaults explicitly made the live
    /// injected component (`src/items.rs::weapon_component`)
    /// tag-unequal to the vanilla-encoded `{}` / axe
    /// `{disable_blocking_for_seconds: 5.0}` forms it stands for.
    /// `-0.0` equals the `0.0` default and is omitted too, so the
    /// encoded form always re-decodes (the decoder rejects an
    /// explicit `-0.0`, as `Float.compare` distinguishes it). The
    /// fields are `pub`, so a caller can also hold values the codec
    /// rejects outright (negative damage; negative, NaN, or infinite
    /// seconds): those are dropped to their `optionalFieldOf`
    /// defaults rather than emitted as a tag this file's own decoder
    /// refuses -- corrupt input disables no shield, matching
    /// `BlockingRules::disable_ticks`' non-finite guard.
    ///
    /// The field list is at most two entries, so it is built as a
    /// fixed array per presence combination instead of a `Vec`:
    /// the live `src/items.rs::weapon_component` path (catalog
    /// build, shield-cooldown fallback) paid a heap allocation
    /// for the intermediate vector on every non-default weapon,
    /// on top of the compound map `Tag::compound` itself builds.
    pub fn to_tag(self) -> Tag {
        let damage = (self.item_damage_per_attack >= 0 && self.item_damage_per_attack != 1)
            .then_some(self.item_damage_per_attack);
        let seconds = self.disable_blocking_for_seconds;
        let seconds = (seconds.is_finite() && !seconds.is_sign_negative() && seconds != 0.0)
            .then_some(seconds);
        match (damage, seconds) {
            (Some(damage), Some(seconds)) => Tag::compound([
                ("item_damage_per_attack", Tag::Int(damage)),
                (
                    "disable_blocking_for_seconds",
                    Tag::Float(seconds.to_bits()),
                ),
            ]),
            (Some(damage), None) => {
                Tag::compound([("item_damage_per_attack", Tag::Int(damage))])
            }
            (None, Some(seconds)) => Tag::compound([(
                "disable_blocking_for_seconds",
                Tag::Float(seconds.to_bits()),
            )]),
            (None, None) => Tag::compound([] as [(&str, Tag); 0]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ItemRarity, Weapon, component_float, component_int, damage_bar, damageable, foil,
        item_foil, item_matches, repairable, unbreakable_from_stack_nbt,
    };
    use horizon_core::nbt::{JavaString, Tag};

    /// The one live function: pin the anvil-gate semantics `src/`
    /// depends on (string tag form, list-of-ids form, bare-namespace
    /// defaults on both item ids and `#tag` specs).
    #[test]
    fn repairable_holder_set_forms() {
        let planks = |tag: &str| tag == "minecraft:planks";
        let tagged = Tag::compound([("items", Tag::String("#minecraft:planks".into()))]);
        // The closure only answers for the material under test in
        // production; here membership is the closure's verdict.
        assert!(repairable(&tagged, "minecraft:oak_planks", planks));
        let bare_tag = Tag::compound([("items", Tag::String("#planks".into()))]);
        assert!(repairable(&bare_tag, "minecraft:oak_planks", planks));
        // A lone plain id is the compact singleton spelling of a
        // one-element direct list (`HolderSetCodec`), not a tag:
        // it repairs exactly that item (bare namespace defaults
        // included), never reaches the tag closure, and an invalid
        // lone id repairs nothing.
        for singleton in ["minecraft:iron_ingot", "iron_ingot"] {
            let component = Tag::compound([("items", Tag::String(singleton.into()))]);
            assert!(
                repairable(&component, "minecraft:iron_ingot", |_| false),
                "{singleton:?}"
            );
            assert!(
                !repairable(&component, "minecraft:gold_ingot", |_| true),
                "{singleton:?}"
            );
        }
        let invalid_singleton = Tag::compound([("items", Tag::String("Iron_Ingot".into()))]);
        assert!(!repairable(
            &invalid_singleton,
            "minecraft:Iron_Ingot",
            |_| true
        ));
        let listed = Tag::compound([(
            "items",
            Tag::List(vec![
                Tag::String("minecraft:cobblestone".into()),
                Tag::String("blackstone".into()),
            ]),
        )]);
        assert!(repairable(&listed, "cobblestone", |_| false));
        assert!(repairable(&listed, "minecraft:blackstone", |_| false));
        assert!(!repairable(&listed, "minecraft:stone", |_| true));
        // `HolderSetCodec` list entries are plain holder ids only:
        // a `#tag` inside the list is not a valid identifier and
        // decode rejects the whole component, so neither the tag
        // members nor the surviving plain entry repair. (The lone
        // `#tag` string above is the only tag form; a lone plain
        // string is the compact singleton direct list.)
        let mixed = Tag::compound([(
            "items",
            Tag::List(vec![
                Tag::String("#planks".into()),
                Tag::String("minecraft:iron_ingot".into()),
            ]),
        )]);
        assert!(!repairable(&mixed, "minecraft:oak_planks", planks));
        assert!(!repairable(&mixed, "minecraft:iron_ingot", planks));
        assert!(!repairable(&mixed, "minecraft:stone", planks));
        // Lone-string empty-path forms repair nothing, not even
        // an empty material id, and a bare `#` never reaches the
        // tag closure.
        for empty in ["", "#"] {
            let component = Tag::compound([("items", Tag::String(empty.into()))]);
            assert!(!repairable(&component, "", |_| true), "{empty:?}");
            assert!(
                !repairable(&component, "minecraft:oak_planks", |_| true),
                "{empty:?}"
            );
        }
        assert!(!repairable(
            &Tag::Compound(Default::default()),
            "minecraft:stone",
            |_| true
        ));
        // A malformed list entry rejects the whole holder set, as
        // `HolderSetCodec` decode would: the surviving valid entry
        // must not repair through a corrupt component.
        for junk in [
            Tag::Int(42),
            Tag::String("Diamond".into()),
            Tag::String("#Diamond".into()),
            // The empty-path identifier: refused as
            // `minecraft:` everywhere else in this module, so
            // the bare spelling rejects the set too.
            Tag::String("".into()),
        ] {
            let corrupt = Tag::compound([(
                "items",
                Tag::List(vec![Tag::String("minecraft:iron_ingot".into()), junk]),
            )]);
            assert!(
                !repairable(&corrupt, "minecraft:iron_ingot", planks),
                "{corrupt:?}"
            );
        }
        // Plain ids are judged on their UTF-16 units through the
        // `resolvable` owner, not lossy-converted: across every
        // spelling, the lone-string and one-entry-list forms must
        // agree with `item_matches` on the same plain spec (a
        // malformed spec repairs nothing in all three), and the
        // tag closure is never reached by a plain form. An
        // unpaired surrogate is not a valid identifier either:
        // alone it repairs nothing, and after a matching entry it
        // still rejects the whole set.
        let mut closure_calls = 0;
        for spec in [
            "diamond",
            "minecraft:diamond",
            ":diamond",
            "custom:diamond",
            "Diamond",
            "",
            "minecraft:",
            ":",
            "..:diamond",
            "a:diamond:extra",
            "#diamond",
        ] {
            for item in [
                "diamond",
                "minecraft:diamond",
                ":diamond",
                "custom:diamond",
                "Diamond",
                "",
                "minecraft:",
                "..:diamond",
            ] {
                let listed = Tag::compound([(
                    "items",
                    Tag::List(vec![Tag::String(spec.into())]),
                )]);
                assert_eq!(
                    repairable(&listed, item, |_| {
                        closure_calls += 1;
                        true
                    }),
                    item_matches(spec, item, |_| false),
                    "list {spec:?} vs {item:?}"
                );
                if !spec.starts_with('#') {
                    let lone = Tag::compound([("items", Tag::String(spec.into()))]);
                    assert_eq!(
                        repairable(&lone, item, |_| {
                            closure_calls += 1;
                            true
                        }),
                        item_matches(spec, item, |_| false),
                        "lone {spec:?} vs {item:?}"
                    );
                }
            }
        }
        assert_eq!(closure_calls, 0, "plain forms never reach the tag closure");
        let surrogate = Tag::String(JavaString(vec![0xd800]));
        let lone_surrogate = Tag::compound([("items", surrogate.clone())]);
        assert!(!repairable(&lone_surrogate, "minecraft:diamond", planks));
        let corrupt_surrogate = Tag::compound([(
            "items",
            Tag::List(vec![Tag::String("minecraft:diamond".into()), surrogate]),
        )]);
        assert!(!repairable(
            &corrupt_surrogate,
            "minecraft:diamond",
            planks
        ));
        assert!(item_matches("diamond", "minecraft:diamond", |_| false));
        assert!(item_matches(":diamond", "minecraft:diamond", |_| false));
        assert!(!item_matches("mod:diamond", "minecraft:diamond", |_| false));
        assert!(item_matches("#planks", "minecraft:oak_planks", planks));
        assert!(item_matches("#:planks", "minecraft:oak_planks", planks));
        // Not valid identifiers: match nothing, and an invalid tag
        // never reaches the membership closure.
        assert!(!item_matches("Diamond", "minecraft:Diamond", |_| false));
        assert!(!item_matches("", "minecraft:", |_| false));
        // Empty path in every spelling matches nothing, itself
        // included: `""` parses to the empty path `minecraft:`
        // is refused for, and a bare `#` is that same empty tag,
        // so it never reaches the membership closure either.
        assert!(!item_matches("", "", |_| false));
        assert!(!item_matches("#", "minecraft:oak_planks", |_| true));
        assert!(!item_matches("#minecraft:", "minecraft:oak_planks", |_| true));
        // The item side is validated in the tag form too, not
        // only the spec: an empty-path or invalid item is a
        // member of no tag, however the closure answers, and
        // never reaches it -- the same item the plain form
        // above refuses.
        for invalid_item in ["", "minecraft:", "Diamond", "a:diamond:extra"] {
            assert!(
                !item_matches("#planks", invalid_item, |_| true),
                "{invalid_item:?}"
            );
            assert!(
                !repairable(&tagged, invalid_item, |_| true),
                "{invalid_item:?}"
            );
        }
        assert!(!item_matches("a:diamond:extra", "a:diamond:extra", |_| false));
        assert!(!item_matches("#Diamond", "minecraft:oak_planks", |_| true));
        assert!(!item_matches("#planks:", "minecraft:oak_planks", |_| true));
        // Borrowed-parts equality keeps the owner's validators: a
        // lone `..` namespace is refused even against itself, while
        // `..` and `/` are ordinary path characters.
        assert!(!item_matches("..:diamond", "..:diamond", |_| false));
        assert!(item_matches("../diamond", "minecraft:../diamond", |_| false));
        // An explicitly namespaced tag reaches the closure as
        // written (canonical already), not re-prefixed.
        assert!(item_matches("#custom:planks", "minecraft:oak_planks", |tag| {
            tag == "custom:planks"
        }));
    }

    /// Regression for the allocation-free lone-tag path in
    /// `repairable`: the UTF-16 units are copied into a stack
    /// buffer (non-ASCII refused during the copy) instead of a
    /// lossy `String`, so pin the verdicts and the exact tag the
    /// closure sees at and past the buffer boundary, plus the
    /// non-ASCII/surrogate refusals never reaching the closure.
    #[test]
    fn repairable_lone_tag_stack_buffer() {
        let mut seen: Vec<String> = Vec::new();
        // Bare and explicit spellings, at exactly the 128-unit
        // buffer size and one past it (the allocating fallback):
        // all reach the closure under their canonical tag.
        for spec in [
            "#planks".to_owned(),
            "#minecraft:planks".to_owned(),
            format!("#{}", "a".repeat(127)),
            format!("#{}", "a".repeat(128)),
            format!("#minecraft:{}", "a".repeat(200)),
        ] {
            let canonical = if let Some(bare) = spec.strip_prefix('#') {
                if bare.contains(':') {
                    bare.to_owned()
                } else {
                    format!("minecraft:{bare}")
                }
            } else {
                unreachable!()
            };
            let component = Tag::compound([("items", Tag::String(spec.as_str().into()))]);
            assert!(
                repairable(&component, "minecraft:oak_planks", |tag| {
                    seen.push(tag.to_owned());
                    true
                }),
                "{spec:?}"
            );
            assert_eq!(seen.last(), Some(&canonical), "{spec:?}");
        }
        // A non-ASCII unit or an unpaired surrogate after the
        // `#` is an invalid identifier: repairs nothing and
        // never reaches the closure, as the lossy conversion
        // (U+FFFD for the surrogate) was judged before.
        for units in [
            "#minecraft:plänks".encode_utf16().collect::<Vec<_>>(),
            vec![u16::from(b'#'), 0xd800],
            vec![u16::from(b'#'), u16::from(b'a'), 0xdc00],
        ] {
            let component = Tag::compound([("items", Tag::String(JavaString(units)))]);
            assert!(
                !repairable(&component, "minecraft:oak_planks", |_| {
                    panic!("invalid tag reached in_tag")
                }),
                "{component:?}"
            );
        }
    }

    /// Regression for the validate-only tail in `repairable`'s
    /// list walk: once an entry matches, later entries skip the
    /// `matches_str` compare but never the validation, so a
    /// match followed by valid non-matching entries still
    /// repairs, while a match followed by any malformed entry
    /// (non-string, invalid id, `#tag`, empty, unpaired
    /// surrogate) still rejects the whole set -- the skip must
    /// not become an early return. Match position (first, last,
    /// duplicated, absent) keeps its verdict, and the tag
    /// closure is never reached by the list form.
    #[test]
    fn repairable_list_validate_only_after_match() {
        let list = |specs: Vec<Tag>| Tag::compound([("items", Tag::List(specs))]);
        let iron = || Tag::String("minecraft:iron_ingot".into());
        let valid_tail: Vec<Tag> = ["minecraft:gold_ingot", "copper_ingot", "custom:tin_ingot"]
            .iter()
            .map(|spec| Tag::String((*spec).into()))
            .collect();
        let mut first = vec![iron()];
        first.extend(valid_tail.iter().cloned());
        assert!(repairable(&list(first), "iron_ingot", |_| {
            panic!("list form reached in_tag")
        }));
        let mut last = valid_tail.clone();
        last.push(iron());
        assert!(repairable(&list(last), "minecraft:iron_ingot", |_| false));
        assert!(repairable(
            &list(vec![iron(), iron()]),
            "minecraft:iron_ingot",
            |_| false
        ));
        assert!(!repairable(
            &list(valid_tail.clone()),
            "minecraft:iron_ingot",
            |_| true
        ));
        for junk in [
            Tag::Int(42),
            Tag::String("Iron_Ingot".into()),
            Tag::String("#minecraft:planks".into()),
            Tag::String("".into()),
            Tag::String(JavaString(vec![0xd800])),
        ] {
            let mut specs = vec![iron()];
            specs.extend(valid_tail.iter().cloned());
            specs.push(junk);
            assert!(
                !repairable(&list(specs), "minecraft:iron_ingot", |_| true),
                "malformed tail after match must reject the set"
            );
        }
    }

    /// Regression for the single-parse `item_matches`: the plain
    /// form compares against the item parts parsed for validation
    /// (not a two-parse equality re-parse) and the tag form decides
    /// borrowed-vs-canonicalised by length identity (not a
    /// `split_once` rescan), so pin every spelling's verdict and
    /// the exact tag string the closure sees -- a length test that
    /// misread a bare/empty namespace as explicit would hand
    /// `in_tag` the un-prefixed tag, and one that misread explicit
    /// as bare would double-prefix it.
    #[test]
    fn item_matches_single_parse_spellings() {
        let mut seen: Vec<String> = Vec::new();
        for (spec, canonical) in [
            ("#minecraft:planks", "minecraft:planks"),
            ("#planks", "minecraft:planks"),
            ("#:planks", "minecraft:planks"),
            ("#custom:planks", "custom:planks"),
            // A one-letter explicit namespace is the shortest
            // explicit spelling the length identity must accept.
            ("#a:planks", "a:planks"),
        ] {
            assert!(
                item_matches(spec, "oak_planks", |tag| {
                    seen.push(tag.to_owned());
                    true
                }),
                "{spec:?}"
            );
            assert_eq!(seen.last().map(String::as_str), Some(canonical), "{spec:?}");
        }
        // Plain spellings compare by parsed parts, never reach the
        // closure, and empty-path/invalid sides match nothing.
        for (spec, item, expected) in [
            ("diamond", "minecraft:diamond", true),
            (":diamond", "diamond", true),
            ("minecraft:diamond", ":diamond", true),
            ("custom:diamond", "minecraft:diamond", false),
            ("diamond", "custom:diamond", false),
            ("", "", false),
            ("minecraft:", "minecraft:", false),
            ("Diamond", "minecraft:Diamond", false),
        ] {
            assert_eq!(
                item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                expected,
                "{spec:?} vs {item:?}"
            );
        }
        // An invalid item in tag form still never reaches `in_tag`.
        let before = seen.len();
        assert!(!item_matches("#planks", "Diamond", |tag| {
            seen.push(tag.to_owned());
            true
        }));
        assert_eq!(seen.len(), before);
    }

    /// Regression for the respelling fast path in `item_matches`:
    /// a plain spec that merely respells the validated item is
    /// settled without parsing the spec, so pin every respelling
    /// branch (identical text in any namespace; bare,
    /// empty-namespace, and canonical spellings of a `minecraft`
    /// item in both directions), the same-length near misses
    /// that pass a length gate and must still fall through to
    /// the parse and fail, and the invalid/empty-path items an
    /// identical spec must not smuggle past the item validation
    /// above the fast path.
    #[test]
    fn item_matches_respelling_fast_path() {
        for (spec, item) in [
            // Identical text, custom namespace included.
            ("custom:diamond", "custom:diamond"),
            ("minecraft:diamond", "minecraft:diamond"),
            ("diamond", "diamond"),
            // Bare / empty-namespace spec, canonical item.
            ("diamond", "minecraft:diamond"),
            (":diamond", "minecraft:diamond"),
            // Canonical spec, bare / empty-namespace item.
            ("minecraft:diamond", "diamond"),
            ("minecraft:diamond", ":diamond"),
            // Bare spec, empty-namespace item (and the reverse).
            ("diamond", ":diamond"),
            (":diamond", "diamond"),
            // A path with separators respells the same way.
            ("minecraft:../diamond", "../diamond"),
        ] {
            assert!(
                item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
        for (spec, item) in [
            // Same length as a respelling, one byte off: the
            // length gate passes, the byte compare fails, and
            // the fall-through parse must still refuse.
            ("minecraft:diamonx", "diamond"),
            ("minecraft:diamonx", "minecraft:diamond"),
            (":diamonx", "minecraft:diamond"),
            ("diamonx", "minecraft:diamond"),
            ("custom:diamonx", "custom:diamond"),
            // Bare/empty-namespace spec denotes the `minecraft`
            // item, never a custom-namespace one.
            ("diamond", "custom:diamond"),
            (":diamond", "custom:diamond"),
            ("minecraft:diamond", "custom:diamond"),
            // Identical text does not rescue an invalid or
            // empty-path item: validation runs before the
            // fast path.
            ("Diamond", "Diamond"),
            ("", ""),
            ("minecraft:", "minecraft:"),
            (":", ":"),
            ("a:diamond:extra", "a:diamond:extra"),
        ] {
            assert!(
                !item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
    }

    /// Regression for the textual-first plain form in
    /// `item_matches`: a non-matching spec is now settled by
    /// prefix strips and a path compare, with neither side
    /// parsed, so pin the verdict against the two-parse
    /// definition it replaced (both sides parsed, nonempty
    /// paths, equal parts) over every spelling shape -- bare,
    /// empty-namespace, canonical, explicitly namespaced,
    /// near-miss namespaces, empty paths in each spelling,
    /// invalid characters whose textual paths still agree
    /// (`minecraft:Diamond` vs `Diamond`, a second `:` in the
    /// path), and identical invalid texts. A respelling the
    /// textual decision missed, or a textual match it let past
    /// the single validating parse, disagrees with the oracle
    /// somewhere in the cross product; the plain form must
    /// also still never reach the tag closure.
    #[test]
    fn item_matches_plain_textual_decision() {
        use horizon_core::identifier::Identifier;
        let texts = [
            "",
            ":",
            "minecraft:",
            "diamond",
            ":diamond",
            "minecraft:diamond",
            "gold_ingot",
            "minecraft:gold_ingot",
            "custom:diamond",
            "custom:gold_ingot",
            "Diamond",
            ":Diamond",
            "minecraft:Diamond",
            "a:b",
            "a:b:c",
            ":a:b",
            "minecraft:a:b",
            "..:diamond",
            "../diamond",
            "minecraft:../diamond",
            "/diamond",
            ":/diamond",
            "minecraft:/diamond",
            "a/b",
            "a/b:c",
            "minecraft:a/b",
            "minecraftx:diamond",
            "minecraf:diamond",
            "Minecraft:diamond",
            "my-mod:diamond",
            "my.mod:diamond",
            ".:diamond",
            "-:diamond",
            "_:diamond",
            "0:diamond",
            "..",
            ":..",
            "minecraft:..",
            "diamond/",
            "minecraft:diamond/",
            "minecraft:diamond ",
            "dia mond",
        ];
        for spec in texts {
            for item in texts {
                let expected = match (
                    Identifier::borrowed_parse_parts(spec),
                    Identifier::borrowed_parse_parts(item),
                ) {
                    (Some(spec_parts), Some(item_parts)) => {
                        !spec_parts.1.is_empty()
                            && !item_parts.1.is_empty()
                            && spec_parts == item_parts
                    }
                    _ => false,
                };
                assert_eq!(
                    item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                    expected,
                    "{spec:?} vs {item:?}"
                );
            }
        }
    }

    /// Regression for the length gate in `item_matches`' plain
    /// form: respellings of one id differ in length by exactly
    /// 0/1/9/10, so pin a match at each gated difference (both
    /// directions), a near miss at each (the gate passes, the
    /// textual decision must still refuse), an equal-length
    /// non-identical pair, and same-path pairs at ungated
    /// differences (a custom namespace against the bare path,
    /// an over-long namespace) that the gate refuses without
    /// the prefix strips -- none of which may match, and the
    /// plain form must still never reach the tag closure.
    /// Empty-path spellings at gated differences still match
    /// nothing: the gate lets them reach the validating parse,
    /// which refuses them as before.
    #[test]
    fn item_matches_plain_length_gate() {
        for (difference, spec, item) in [
            // Difference 0: identical text, any namespace.
            (0, "minecraft:diamond", "minecraft:diamond"),
            (0, "custom:diamond", "custom:diamond"),
            // Difference 1: bare vs empty-namespace.
            (1, "diamond", ":diamond"),
            (1, ":diamond", "diamond"),
            // Difference 9: empty-namespace vs canonical.
            (9, ":diamond", "minecraft:diamond"),
            (9, "minecraft:diamond", ":diamond"),
            // Difference 10: bare vs canonical.
            (10, "diamond", "minecraft:diamond"),
            (10, "minecraft:diamond", "diamond"),
        ] {
            assert_eq!(
                spec.len().abs_diff(item.len()),
                difference,
                "test table drifted: {spec:?} vs {item:?}"
            );
            assert!(
                item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
        for (spec, item) in [
            // Equal length, not identical.
            ("minecraft:diamonx", "minecraft:diamond"),
            ("custom:diamond", "minecr:diamond"),
            // Gated differences, near-miss path or namespace:
            // the textual decision behind the gate refuses.
            ("diamonx", ":diamond"),
            (":diamonx", "minecraft:diamond"),
            ("diamonx", "minecraft:diamond"),
            ("minecraft:diamonx", "diamond"),
            // Ungated differences with the same path text: a
            // custom/over-long namespace is never a respelling
            // of the bare or canonical `minecraft` id.
            ("a:diamond", "diamond"),
            ("custom:diamond", "diamond"),
            ("minecraftx:diamond", "diamond"),
            ("custom:diamond", "minecraft:diamond"),
            ("minecraft:diamond_sword", "diamond"),
            // Empty path at gated differences (0/1/9/10):
            // refused by the validating parse, as before.
            ("", ""),
            ("", ":"),
            (":", "minecraft:"),
            ("", "minecraft:"),
        ] {
            assert!(
                !item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
    }

    /// Regression for the difference-dispatched textual
    /// decision in the plain form of `item_matches`: each
    /// gated length difference (1/9/10) now checks only the
    /// prefix pair that difference names, with the colon
    /// guard deferred until the stripped texts agree, so pin
    /// the pairs that strip to agreement yet must not match
    /// -- a second `:` in the path against the valid explicit
    /// id it strips to (differences 1 and 10, both
    /// directions), the same second-colon path at difference
    /// 9, and explicit namespaces whose length alone lands
    /// on a gated difference against the bare or
    /// empty-namespace spelling. The plain form must still
    /// never reach the tag closure.
    #[test]
    fn item_matches_difference_dispatch_colon_guard() {
        for (spec, item) in [
            // Difference 1: `:a:b` strips to the valid `a:b`.
            (":a:b", "a:b"),
            ("a:b", ":a:b"),
            // Difference 9: both spellings carry the second `:`.
            ("minecraft:a:b", ":a:b"),
            (":a:b", "minecraft:a:b"),
            // Difference 10: `minecraft:a:b` strips to `a:b`.
            ("minecraft:a:b", "a:b"),
            ("a:b", "minecraft:a:b"),
            // Explicit namespaces at gated differences: a
            // one-letter namespace against empty-namespace
            // (1), a nine-letter one against empty-namespace
            // (9) and against bare (10) -- none is a
            // `minecraft` respelling, however the lengths
            // line up.
            ("a:diamond", ":diamond"),
            ("abcdefghi:diamond", ":diamond"),
            ("abcdefghi:diamond", "diamond"),
            ("diamond", "abcdefghi:diamond"),
        ] {
            assert!(
                !item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
    }

    /// Regression for the path-first order at differences 9
    /// and 10 in `item_matches`: the path equality now runs
    /// before the `minecraft:` prefix check, so pin that a
    /// gated non-match under the canonical prefix still
    /// refuses, a path-equal pair under a wrong nine-letter
    /// namespace still refuses at both differences (the
    /// prefix check must not be skipped on path equality),
    /// the valid respellings at both differences still match
    /// in both directions, the second-colon smuggle still
    /// refuses, and a suffix offset inside a multi-byte
    /// character (`get` returning `None`) refuses instead of
    /// panicking or matching. The plain form must still
    /// never reach the tag closure.
    #[test]
    fn item_matches_path_first_prefix_still_checked() {
        for (spec, item) in [
            // Valid respellings, differences 9 and 10, both ways.
            (":diamond", "minecraft:diamond"),
            ("minecraft:diamond", ":diamond"),
            ("diamond", "minecraft:diamond"),
            ("minecraft:diamond", "diamond"),
        ] {
            assert!(
                item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
        for (spec, item) in [
            // Canonical prefix, gated difference, different path.
            ("emerald", "minecraft:diamond"),
            ("minecraft:emerald", "diamond"),
            (":emerald", "minecraft:diamond"),
            ("minecraft:emerald", ":diamond"),
            // Path-equal suffix under a wrong nine-letter
            // namespace: difference 10 against the bare
            // spelling, 9 against the empty-namespace one.
            ("abcdefghi:diamond", "diamond"),
            ("diamond", "abcdefghi:diamond"),
            ("abcdefghi:diamond", ":diamond"),
            (":diamond", "abcdefghi:diamond"),
            // Second-colon smuggle at difference 10.
            ("minecraft:a:b", "a:b"),
            ("a:b", "minecraft:a:b"),
            // Suffix offset inside a multi-byte character:
            // byte 10 of the longer side is not a boundary.
            ("x", "aééééé"),
            ("aééééé", "x"),
        ] {
            assert!(
                !item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
    }

    /// Regression for the direction-dependent colon guard in
    /// `item_matches`: at differences 1 and 10 the
    /// `contains(':')` scan of the agreed path now runs only
    /// when the spec is the longer side (the direction where
    /// an invalid spec could smuggle past the item-only
    /// validating parse); when the item is longer, that parse
    /// itself refuses a second colon in the item's path. Pin
    /// the valid respellings in both directions at both
    /// differences (the item-longer ones are the matches that
    /// no longer pay the rescan) and the second-colon smuggle
    /// in both directions (spec-longer refused by the guard,
    /// item-longer by the parse). The plain form must still
    /// never reach the tag closure.
    #[test]
    fn item_matches_colon_guard_only_when_spec_longer() {
        for (spec, item) in [
            // Difference 1, both directions.
            ("diamond", ":diamond"),
            (":diamond", "diamond"),
            // Difference 10, both directions; the first is the
            // common bare-spec/canonical-item match.
            ("diamond", "minecraft:diamond"),
            ("minecraft:diamond", "diamond"),
            ("../diamond", "minecraft:../diamond"),
        ] {
            assert!(
                item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
        for (spec, item) in [
            // Difference 1: spec-longer guard, item-longer parse.
            (":a:b", "a:b"),
            ("a:b", ":a:b"),
            // Difference 10: spec-longer guard, item-longer parse.
            ("minecraft:a:b", "a:b"),
            ("a:b", "minecraft:a:b"),
        ] {
            assert!(
                !item_matches(spec, item, |_| panic!("plain form reached in_tag")),
                "{spec:?} vs {item:?}"
            );
        }
    }

    /// Regression for the stack-buffer canonicalisation in
    /// `item_matches`: a bare/empty-namespace tag used to
    /// `format!` a fresh `String` on every call, so pin the
    /// exact canonical tag the closure sees at and past the
    /// 128-byte buffer boundary (the allocating fallback),
    /// for both spellings.
    #[test]
    fn item_matches_bare_tag_stack_buffer() {
        let mut seen: Vec<String> = Vec::new();
        for spec in [
            "#planks".to_owned(),
            "#:planks".to_owned(),
            // Canonical `minecraft:` + path is exactly the
            // 128-byte buffer at a 118-byte path, one past it
            // at 119.
            format!("#{}", "a".repeat(118)),
            format!("#{}", "a".repeat(119)),
            format!("#:{}", "a".repeat(118)),
            format!("#:{}", "a".repeat(119)),
            format!("#{}", "a".repeat(200)),
        ] {
            let path = spec.trim_start_matches('#').trim_start_matches(':');
            let canonical = format!("minecraft:{path}");
            assert!(
                item_matches(&spec, "oak_planks", |tag| {
                    seen.push(tag.to_owned());
                    tag == canonical
                }),
                "{spec:?}"
            );
            assert_eq!(seen.last(), Some(&canonical), "{spec:?}");
        }
    }

    /// Pin the demoted (not `src/`-live) damageable/bar rules so the
    /// vendored semantics cannot rot while unwired.
    #[test]
    fn damageable_and_bar_rules() {
        let has = |present: &'static [&'static str]| {
            move |component: &str| present.contains(&component)
        };
        assert!(damageable(has(&["minecraft:max_damage", "minecraft:damage"])));
        assert!(!damageable(has(&[
            "minecraft:max_damage",
            "minecraft:damage",
            "minecraft:unbreakable",
        ])));
        assert!(!damageable(has(&["minecraft:max_damage"])));
        assert_eq!(damage_bar(0, 250), None);
        assert_eq!(damage_bar(10, 0), None);
        let half = damage_bar(125, 250).unwrap();
        assert_eq!((half.width, half.color), (7, 0x00ff_ff00));
        let spent = damage_bar(9999, 250).unwrap();
        assert_eq!((spent.width, spent.color), (0, 0x00ff_0000));
        // Huge custom max_damage: the int subtraction must not
        // overflow or round the bar away at 1 damage.
        let huge = damage_bar(1, i32::MAX).unwrap();
        assert_eq!((huge.width, huge.color), (13, 0x0000_ff00));
    }

    /// Pin the live unbreakable seam `src/` wear depends on:
    /// presence in the stack NBT root, fail-closed otherwise.
    #[test]
    fn unbreakable_stack_nbt_presence() {
        use horizon_core::nbt::{Limits, NamedTag, write_bedrock_named};
        let bytes = |tag: Tag| {
            write_bedrock_named(&NamedTag::new("", tag), Limits::default()).unwrap()
        };
        // Compound (Java Unit) and nonzero-byte (Bedrock
        // boolean) payloads both count. `Unit.CODEC`
        // (`MapCodec.unitCodec`) ignores a map's fields, so a
        // non-empty compound -- the pre-tooltip-display
        // `{show_in_tooltip:…}` shape included -- counts exactly
        // like the empty one, as `durability::stack_max_damage`
        // already reads it; it is not junk.
        for payload in [
            Tag::Compound(Default::default()),
            Tag::compound([("show_in_tooltip", Tag::Byte(0))]),
            Tag::compound([("x", Tag::Byte(1))]),
        ] {
            let nbt = bytes(Tag::compound([("minecraft:unbreakable", payload)]));
            assert!(unbreakable_from_stack_nbt(Some(&nbt)));
        }
        let byte = bytes(Tag::compound([("minecraft:unbreakable", Tag::Byte(1))]));
        assert!(unbreakable_from_stack_nbt(Some(&byte)));
        // Bedrock's own item format asserts it with the legacy
        // `Unbreakable` byte beside `Damage`/`ench` -- the shape a
        // Bedrock creative client or restored stack sends, as its
        // `/give` components JSON cannot produce the namespaced
        // key. A zero byte there is no assertion and cannot veto
        // the namespaced key's valid one, nor the reverse.
        let legacy = bytes(Tag::compound([
            ("Damage", Tag::Int(3)),
            ("Unbreakable", Tag::Byte(1)),
        ]));
        assert!(unbreakable_from_stack_nbt(Some(&legacy)));
        // Regression for the minimum-length gate and the
        // length-first candidate prune: the shortest asserting
        // roots sit exactly on the gate (legacy entry alone,
        // 19 bytes; component byte alone, 29) and still
        // assert -- an off-by-one gate would prune them --
        // while every shorter buffer asserts nothing, even
        // one carrying the full header+key+payload pattern
        // with only the compound end missing (18 bytes), and
        // a `Damage`-only stack under the gate stays
        // breakable.
        let minimal_legacy = bytes(Tag::compound([("Unbreakable", Tag::Byte(1))]));
        assert_eq!(minimal_legacy.len(), 19);
        assert!(unbreakable_from_stack_nbt(Some(&minimal_legacy)));
        let minimal_component =
            bytes(Tag::compound([("minecraft:unbreakable", Tag::Byte(1))]));
        assert_eq!(minimal_component.len(), 29);
        assert!(unbreakable_from_stack_nbt(Some(&minimal_component)));
        for cut in 0..minimal_legacy.len() {
            assert!(
                !unbreakable_from_stack_nbt(Some(&minimal_legacy[..cut])),
                "prefix {cut}"
            );
        }
        let damage_only = bytes(Tag::compound([("Damage", Tag::Int(3))]));
        assert!(damage_only.len() < 19);
        assert!(!unbreakable_from_stack_nbt(Some(&damage_only)));
        for (legacy_value, component) in [
            (Tag::Byte(0), Tag::Compound(Default::default())),
            (Tag::Byte(1), Tag::Byte(0)),
        ] {
            let both = bytes(Tag::compound([
                ("Unbreakable", legacy_value),
                ("minecraft:unbreakable", component),
            ]));
            assert!(unbreakable_from_stack_nbt(Some(&both)));
        }
        // Junk under the legacy key (zero byte, string, int) is
        // not the Bedrock byte flag: no exemption.
        for junk in [Tag::Byte(0), Tag::String("yes".into()), Tag::Int(1)] {
            let nbt = bytes(Tag::compound([("Unbreakable", junk)]));
            assert!(!unbreakable_from_stack_nbt(Some(&nbt)));
        }
        // A zero byte or a junk payload is
        // not a codec-valid Unit/boolean component: no exemption.
        for junk in [Tag::Byte(0), Tag::String("yes".into()), Tag::Int(1)] {
            let nbt = bytes(Tag::compound([("minecraft:unbreakable", junk)]));
            assert!(!unbreakable_from_stack_nbt(Some(&nbt)));
        }
        // Regression for the zero-byte payload prune in the
        // candidate gate: a byte payload of zero asserts
        // nothing under either key, so its header+key pattern
        // alone no longer pays the full parse on every wear
        // hit -- but the prune is per candidate, never a veto:
        // the scan continues past a zero entry to the other
        // key's asserting one in either entry order (the
        // hand-built orders below; map order would put the
        // legacy key first), and an empty compound, whose
        // payload byte is its end and also zero, still asserts
        // (pinned above). The minimal zero roots sit exactly
        // on the tail bound, so the payload byte the prune
        // reads is the last-but-one byte.
        let zero_legacy = bytes(Tag::compound([("Unbreakable", Tag::Byte(0))]));
        assert_eq!(zero_legacy.len(), 19);
        assert!(!unbreakable_from_stack_nbt(Some(&zero_legacy)));
        let zero_component =
            bytes(Tag::compound([("minecraft:unbreakable", Tag::Byte(0))]));
        assert_eq!(zero_component.len(), 29);
        assert!(!unbreakable_from_stack_nbt(Some(&zero_component)));
        let mut zero_first = vec![10u8, 0, 0, 1, 21, 0];
        zero_first.extend_from_slice(b"minecraft:unbreakable");
        zero_first.push(0);
        zero_first.extend_from_slice(&[1, 11, 0]);
        zero_first.extend_from_slice(b"Unbreakable");
        zero_first.extend_from_slice(&[1, 0]);
        assert!(unbreakable_from_stack_nbt(Some(&zero_first)));
        let mut zero_legacy_first = vec![10u8, 0, 0, 1, 11, 0];
        zero_legacy_first.extend_from_slice(b"Unbreakable");
        zero_legacy_first.push(0);
        zero_legacy_first.extend_from_slice(&[10, 21, 0]);
        zero_legacy_first.extend_from_slice(b"minecraft:unbreakable");
        zero_legacy_first.extend_from_slice(&[0, 0]);
        assert!(unbreakable_from_stack_nbt(Some(&zero_legacy_first)));
        // Other components, absent/malformed/trailing NBT: no
        // exemption from wear.
        let plain = bytes(Tag::compound([("minecraft:item_lock", Tag::Byte(1))]));
        assert!(!unbreakable_from_stack_nbt(Some(&plain)));
        assert!(!unbreakable_from_stack_nbt(None));
        assert!(!unbreakable_from_stack_nbt(Some(&[])));
        assert!(!unbreakable_from_stack_nbt(Some(b"junk")));
        let mut trailing = byte.clone();
        trailing.push(0);
        assert!(!unbreakable_from_stack_nbt(Some(&trailing)));
        // The header+key fast path only gates the exact parse,
        // never decides: either key's bytes inside a string
        // value, as a nested compound's key, inside a longer
        // root key, or as the root's own name assert nothing,
        // and a truncated buffer carrying the pattern still
        // fails closed.
        let named = bytes(Tag::compound([(
            "display",
            Tag::compound([(
                "Name",
                Tag::String("Unbreakable minecraft:unbreakable".into()),
            )]),
        )]));
        assert!(!unbreakable_from_stack_nbt(Some(&named)));
        // A rename that is exactly a key's spelling, or a longer
        // name mentioning it, is a string payload, not a root
        // entry: its length prefix sits behind the `Name` key's
        // last byte, not a byte/compound type byte, so it
        // asserts nothing. The exact header+key pattern inside
        // a byte array does reach the parse -- and still
        // asserts nothing, because the gate never decides.
        for name in [
            "Unbreakable",
            "minecraft:unbreakable",
            "my Unbreakable sword",
        ] {
            let renamed = bytes(Tag::compound([(
                "display",
                Tag::compound([("Name", Tag::String(name.into()))]),
            )]));
            assert!(!unbreakable_from_stack_nbt(Some(&renamed)), "{name:?}");
        }
        let mut embedded = vec![1u8, 11, 0];
        embedded.extend_from_slice(b"Unbreakable");
        embedded.push(1);
        let array = bytes(Tag::compound([("x", Tag::ByteArray(embedded))]));
        assert!(!unbreakable_from_stack_nbt(Some(&array)));
        // The header gate must not prune a real entry sitting
        // behind other root entries.
        let behind = bytes(Tag::compound([
            (
                "display",
                Tag::compound([("Name", Tag::String("Unbreakable".into()))]),
            ),
            (
                "minecraft:unbreakable",
                Tag::Compound(Default::default()),
            ),
        ]));
        assert!(unbreakable_from_stack_nbt(Some(&behind)));
        let nested = bytes(Tag::compound([(
            "tag",
            Tag::compound([("Unbreakable", Tag::Byte(1))]),
        )]));
        assert!(!unbreakable_from_stack_nbt(Some(&nested)));
        for longer in ["xUnbreakable", "Unbreakablex", "minecraft:unbreakablex"] {
            let nbt = bytes(Tag::compound([(longer, Tag::Byte(1))]));
            assert!(!unbreakable_from_stack_nbt(Some(&nbt)), "{longer:?}");
        }
        let root_named = write_bedrock_named(
            &NamedTag::new("Unbreakable", Tag::Compound(Default::default())),
            Limits::default(),
        )
        .unwrap();
        assert!(!unbreakable_from_stack_nbt(Some(&root_named)));
        // Regression for the scan window `[6, len - 13]` on
        // candidate key starts: the root's own name spelling
        // the component key sits at index 3 behind a compound
        // type byte and a 21 length -- a candidate under the
        // old floor of 3 -- and still asserts nothing, while
        // a real entry behind a one-byte root name (key start
        // 7, one past the floor) still asserts. At the upper
        // end, the header+key pattern buried at the very end
        // of a byte array asserts nothing whether its key
        // start sits exactly on the `len - 13` bound (payload
        // byte included, gate reached, parse decides) or one
        // past it (payload cut, window excludes it); the
        // asserting tight-bound case is the 19-byte minimal
        // legacy root pinned above, and the padding loop
        // below keeps a last-entry legacy key start exactly
        // on the bound at every word offset.
        let root_named_component = write_bedrock_named(
            &NamedTag::new(
                "minecraft:unbreakable",
                Tag::Compound(Default::default()),
            ),
            Limits::default(),
        )
        .unwrap();
        assert!(!unbreakable_from_stack_nbt(Some(&root_named_component)));
        let named_root_entry = write_bedrock_named(
            &NamedTag::new("x", Tag::compound([("Unbreakable", Tag::Byte(1))])),
            Limits::default(),
        )
        .unwrap();
        assert!(unbreakable_from_stack_nbt(Some(&named_root_entry)));
        let mut tail_pattern = vec![1u8, 11, 0];
        tail_pattern.extend_from_slice(b"Unbreakable");
        tail_pattern.push(1);
        for cut in [tail_pattern.len() - 1, tail_pattern.len()] {
            let nbt = bytes(Tag::compound([(
                "Pad",
                Tag::ByteArray(tail_pattern[..cut].to_vec()),
            )]));
            assert!(
                !unbreakable_from_stack_nbt(Some(&nbt)),
                "tail pattern cut {cut} of {}",
                tail_pattern.len()
            );
        }
        let mut truncated = legacy.clone();
        truncated.pop();
        assert!(!unbreakable_from_stack_nbt(Some(&truncated)));
        // Regression for the per-key tail bound in the
        // candidate gate: the component key needs 23 bytes
        // from its key start (21 key + payload + root end)
        // against the legacy key's 13, so its header+key
        // pattern buried at the very end of a byte array
        // asserts nothing with its key start exactly on the
        // `len - 23` bound (payload included, gate reached,
        // parse decides) or one past it (payload cut, gate
        // prunes it without the parse); the asserting
        // tight-bound case is the 29-byte minimal component
        // root pinned above, key start exactly `len - 23`.
        let mut component_tail = vec![1u8, 21, 0];
        component_tail.extend_from_slice(b"minecraft:unbreakable");
        component_tail.push(1);
        for cut in [component_tail.len() - 1, component_tail.len()] {
            let nbt = bytes(Tag::compound([(
                "Pad",
                Tag::ByteArray(component_tail[..cut].to_vec()),
            )]));
            assert!(
                !unbreakable_from_stack_nbt(Some(&nbt)),
                "component tail pattern cut {cut} of {}",
                component_tail.len()
            );
        }
        // Regression for the word-at-a-time candidate scan: a
        // real entry behind a padding array of every length
        // (so its header+key lands at every offset within an
        // 8-byte scan word, and in the scalar tail) still
        // asserts, for both keys, even when the padding itself
        // is full of candidate/false-positive bytes (`U`/`m`
        // and the `T`/`l` borrow neighbours); the exact
        // header+key pattern buried in the padding at every
        // offset still asserts nothing, because the scan only
        // gates the parse.
        for pad in 0..24usize {
            let padding: Vec<u8> = (0..pad).map(|i| b"UmTl"[i % 4]).collect();
            for (key, payload) in [
                ("Unbreakable", Tag::Byte(1)),
                ("minecraft:unbreakable", Tag::Compound(Default::default())),
            ] {
                let nbt = bytes(Tag::compound([
                    ("Pad", Tag::ByteArray(padding.clone())),
                    (key, payload),
                ]));
                assert!(unbreakable_from_stack_nbt(Some(&nbt)), "pad {pad} {key}");
            }
            let mut buried = padding;
            buried.extend_from_slice(&[1, 11, 0]);
            buried.extend_from_slice(b"Unbreakable");
            buried.push(1);
            let nbt = bytes(Tag::compound([("Pad", Tag::ByteArray(buried))]));
            assert!(!unbreakable_from_stack_nbt(Some(&nbt)), "buried pad {pad}");
        }
    }

    /// Pin the vendored-only foil/component conversions and the
    /// `Weapon` codec in this file (previously covered only through
    /// horizon-command), so they cannot rot while unwired in `src/`.
    #[test]
    fn foil_component_and_weapon_rules() {
        assert!(foil(Some(true), false));
        assert!(!foil(Some(false), true));
        assert!(foil(None, true));
        assert!(item_foil("minecraft:compass", true, false));
        // Bare Bedrock id is the same parsed Identifier.
        assert!(item_foil("compass", true, false));
        assert!(!item_foil("Compass", true, false));
        assert!(!item_foil("minecraft:compass", false, false));
        assert!(item_foil("minecraft:stick", false, true));
        assert_eq!(component_int(&Tag::Long(4_294_967_298)), Some(2));
        assert_eq!(component_int(&Tag::Float(f32::NAN.to_bits())), Some(0));
        assert_eq!(
            component_int(&Tag::Double(f64::INFINITY.to_bits())),
            Some(i32::MAX)
        );
        assert_eq!(component_int(&Tag::String("1".into())), None);
        assert_eq!(component_float(&Tag::Int(3)), Some(3.0));
        assert_eq!(
            component_float(&Tag::Double(f64::MAX.to_bits())),
            Some(f32::INFINITY)
        );
        let default = Weapon::from_tag(&Tag::Compound(Default::default())).unwrap();
        assert_eq!(
            (default.item_damage_per_attack, default.disable_blocking_for_seconds),
            (1, 0.0)
        );
        assert_eq!(
            Weapon::from_tag(&default.to_tag()).unwrap(),
            default,
            "canonical to_tag round-trips"
        );
        // `optionalFieldOf` defaults are omitted on encode: the
        // default weapon is `{}`, an axe carries only its blocking
        // duration, and `-0.0` (equal to the default) never reaches
        // the tag the decoder would reject.
        assert_eq!(
            default.to_tag(),
            Tag::compound([] as [(&str, Tag); 0]),
            "default weapon encodes as the empty compound"
        );
        let axe = Weapon {
            item_damage_per_attack: 1,
            disable_blocking_for_seconds: 5.0,
        };
        assert_eq!(
            axe.to_tag(),
            Tag::compound([(
                "disable_blocking_for_seconds",
                Tag::Float(5.0f32.to_bits()),
            )])
        );
        assert_eq!(Weapon::from_tag(&axe.to_tag()).unwrap(), axe);
        let heavy = Weapon {
            item_damage_per_attack: 3,
            disable_blocking_for_seconds: -0.0,
        };
        assert_eq!(
            heavy.to_tag(),
            Tag::compound([("item_damage_per_attack", Tag::Int(3))])
        );
        // Values the codec rejects (reachable through the `pub`
        // fields) drop to their defaults on encode, so the tag
        // always re-decodes instead of carrying a payload
        // `from_tag` refuses.
        for invalid in [
            Weapon {
                item_damage_per_attack: -3,
                disable_blocking_for_seconds: f32::NAN,
            },
            Weapon {
                item_damage_per_attack: 1,
                disable_blocking_for_seconds: f32::INFINITY,
            },
            Weapon {
                item_damage_per_attack: 1,
                disable_blocking_for_seconds: -5.0,
            },
        ] {
            assert_eq!(invalid.to_tag(), default.to_tag(), "{invalid:?}");
            assert_eq!(Weapon::from_tag(&invalid.to_tag()).unwrap(), default);
        }
        // Regression for the allocation-free fixed-array field
        // list in `to_tag`: every presence combination encodes
        // exactly its surviving fields -- both non-default fields
        // together (previously unpinned), and a valid field
        // beside an invalid/default one is kept, not dropped
        // with its neighbour -- and each form re-decodes to the
        // weapon it stands for.
        let both = Weapon {
            item_damage_per_attack: 3,
            disable_blocking_for_seconds: 5.0,
        };
        assert_eq!(
            both.to_tag(),
            Tag::compound([
                ("item_damage_per_attack", Tag::Int(3)),
                (
                    "disable_blocking_for_seconds",
                    Tag::Float(5.0f32.to_bits()),
                ),
            ])
        );
        assert_eq!(Weapon::from_tag(&both.to_tag()).unwrap(), both);
        for (weapon, expected) in [
            (
                Weapon {
                    item_damage_per_attack: -3,
                    disable_blocking_for_seconds: 5.0,
                },
                axe,
            ),
            (
                Weapon {
                    item_damage_per_attack: 3,
                    disable_blocking_for_seconds: f32::NAN,
                },
                Weapon {
                    item_damage_per_attack: 3,
                    disable_blocking_for_seconds: 0.0,
                },
            ),
        ] {
            assert_eq!(weapon.to_tag(), expected.to_tag(), "{weapon:?}");
            assert_eq!(Weapon::from_tag(&weapon.to_tag()).unwrap(), expected);
        }
        // `optionalFieldOf` fields carrying `Tag::End` (JSON null /
        // NBT absent) take their defaults, as in the sibling
        // `attack_range`/`swing_animation` decoders; the surviving
        // present field still decodes.
        let nulled = Tag::compound([
            ("item_damage_per_attack", Tag::End),
            ("disable_blocking_for_seconds", Tag::Float(5.0f32.to_bits())),
        ]);
        assert_eq!(Weapon::from_tag(&nulled).unwrap(), axe);
        let nulled_seconds = Tag::compound([
            ("item_damage_per_attack", Tag::Int(3)),
            ("disable_blocking_for_seconds", Tag::End),
        ]);
        assert_eq!(
            Weapon::from_tag(&nulled_seconds).unwrap(),
            Weapon {
                item_damage_per_attack: 3,
                disable_blocking_for_seconds: 0.0,
            }
        );
        for bad in [
            Tag::compound([("item_damage_per_attack", Tag::Int(-1))]),
            Tag::compound([(
                "disable_blocking_for_seconds",
                Tag::Float((-0.0f32).to_bits()),
            )]),
            Tag::compound([(
                "disable_blocking_for_seconds",
                Tag::Float(f32::NAN.to_bits()),
            )]),
            Tag::List(Vec::new()),
            // `optionalFieldOf` defaults cover absent/`Tag::End`
            // fields (above), not a null component: the record
            // itself must still be a map.
            Tag::End,
        ] {
            assert!(Weapon::from_tag(&bad).is_err(), "{bad:?}");
        }
    }

    /// Regression for the flag-first short circuit and the
    /// single-parse compass identity in `item_foil`: `enchanted`
    /// and the lodestone tracker decide before the identity
    /// parse, and that parse is compared against the spelled-out
    /// `("minecraft", "compass")` parts instead of re-parsing
    /// the constant, so pin the whole truth table -- every
    /// compass spelling foils only with a tracker, near-miss
    /// ids (wrong namespace, path prefix/suffix, path
    /// separators) never do, an enchanted stack foils whatever
    /// its id (invalid ids included, as before: the enchantment
    /// arm never consulted the identity), and a trackerless,
    /// unenchanted stack never foils.
    #[test]
    fn item_foil_flag_first_truth_table() {
        for compass in ["compass", ":compass", "minecraft:compass"] {
            assert!(item_foil(compass, true, false), "{compass:?}");
            assert!(!item_foil(compass, false, false), "{compass:?}");
            assert!(item_foil(compass, false, true), "{compass:?}");
            assert!(item_foil(compass, true, true), "{compass:?}");
        }
        for other in [
            "minecraft:stick",
            "custom:compass",
            "compass:compass",
            "minecraf:compass",
            "minecraft:compas",
            "minecraft:compasss",
            "compass/",
            "minecraft:/compass",
            "minecraft:./compass",
            "Compass",
            "minecraft:Compass",
            "minecraft:compass:extra",
            "",
            ":",
            "minecraft:",
        ] {
            assert!(!item_foil(other, true, false), "{other:?}");
            assert!(!item_foil(other, false, false), "{other:?}");
            assert!(item_foil(other, true, true), "{other:?}");
            assert!(item_foil(other, false, true), "{other:?}");
        }
    }

    /// Regression for the spelling length dispatch in
    /// `item_foil`: parsed parts `("minecraft", "compass")`
    /// have exactly the three spellings of lengths 7/8/17, so
    /// pin each spelling, a one-byte-off text at each of those
    /// lengths (the dispatch reaches the compare, which must
    /// refuse -- a length-only verdict would foil them), a
    /// displaced/absent colon at the canonical length, and
    /// near lengths either side of each spelling (refused by
    /// length alone), all under a tracker so the identity arm
    /// is the decider.
    #[test]
    fn item_foil_spelling_length_dispatch() {
        for compass in ["compass", ":compass", "minecraft:compass"] {
            assert!(item_foil(compass, true, false), "{compass:?}");
        }
        for other in [
            // One byte off at each dispatched length (7/8/17).
            "compasx",
            "xompass",
            ":compasx",
            "xcompass",
            "minecraft:compasx",
            "minecrafx:compass",
            // Colon displaced or replaced at length 17: the
            // parse would split elsewhere (or nowhere) and
            // never yield the compass parts.
            "minecraftxcompass",
            "minecraft::compass",
            ":minecraft:compass",
            // Adjacent lengths either side of each spelling.
            "compas",
            "compassx",
            ":compas",
            ":compassx",
            "minecraft:compas",
            "minecraft:compassx",
        ] {
            assert!(!item_foil(other, true, false), "{other:?}");
        }
    }

    /// Pin the demoted rarity upgrade table so it cannot rot silently.
    #[test]
    fn rarity_upgrade_table() {
        assert_eq!(ItemRarity::of("epic", false), ItemRarity::Epic);
        assert_eq!(ItemRarity::of("rare", true), ItemRarity::Epic);
        assert_eq!(ItemRarity::of("rare", false), ItemRarity::Rare);
        assert_eq!(ItemRarity::of("common", true), ItemRarity::Rare);
        assert_eq!(ItemRarity::of("uncommon", true), ItemRarity::Rare);
        assert_eq!(ItemRarity::of("uncommon", false), ItemRarity::Uncommon);
        assert_eq!(ItemRarity::of("common", false), ItemRarity::Common);
        assert_eq!(ItemRarity::of("bogus", false), ItemRarity::Common);
        assert_eq!(ItemRarity::Epic.as_str(), "epic");
        assert_eq!(ItemRarity::Common.as_str(), "common");
    }
}

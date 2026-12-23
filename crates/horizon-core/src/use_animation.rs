//! Horizon's `ItemUseAnimation`: the held-use animation an item
//! declares, harmonized to Bedrock.
//!
//! The variants and their serialized names are Horizon's, in
//! Horizon's order; this module is their single owner, so callers
//! decode and encode through [`UseAnimation::name`] /
//! `UseAnimation::from_name` instead of keeping local name
//! tables or local scans of `UseAnimation::ALL` (production
//! name decoding is horizon-items' `animation_name`, which
//! delegates to [`UseAnimation::from_name_utf16`] and folds an
//! unknown name to `None`; that fold stays the caller's
//! choice, so the strict lookup here can still tell the
//! literal name `"none"` from an unknown name).
//! Two variants have no Bedrock 766 item form: `Spear` (no spear
//! item) and `Bundle` (no using-item arm pose). They are not
//! inert parity rows, though: a kinetic-weapon timing decodes
//! to `Spear` in production (`items::item_use_animation`), so
//! its pose below does raise USING_ITEM on the wire for the
//! held item, while `Bundle` poses as `Item` and raises no
//! flag. Production surface, by caller: the enum itself
//! (horizon-items/world decode, `animations::UseKind`
//! conversion), [`UseAnimation::NAMES`] (horizon-command's
//! consumable validator), [`UseAnimation::name`]
//! (horizon-items' `ingredient_defaults::catalog_prototype`,
//! encoding a consumable's `animation` into the component
//! prototype `bind_catalog_component_defaults` publishes for
//! the production item catalog), [`UseAnimation::from_name_utf16`]
//! (horizon-items' `animation_name`), and
//! [`UseAnimation::bedrock_arm_pose`] /
//! [`UseAnimation::bedrock_flags`] (`animations::arm_pose_for`
//! / `PoseState::apply_use`, broadcast by `server::begin_use`).
//! `UseAnimation::ALL` and `UseAnimation::from_name` have no
//! production caller (only this file's and downstream tests),
//! so they are `pub(crate)` in production and public only
//! under `test`/`test-support`, compile-enforced.
//! [`UseAnimation::name`] additionally backs the ungated
//! `horizon_adapter::horizon_use_animation_name` wrapper
//! behind the test-only-called
//! `animations::UseKind::horizon_name`, but it stays `pub`
//! for the production prototype encoding above regardless.
//! The Bedrock harmonization of every
//! variant — which [`ArmPose`] it poses and which `SetActorData`
//! flags that raises — is owned here
//! ([`UseAnimation::bedrock_arm_pose`] /
//! [`UseAnimation::bedrock_flags`]), so production
//! `animations::arm_pose_for` / `PoseState::apply_use` delegate
//! instead of restating the animation-to-pose table and the
//! eat/drink flag exception locally.

use crate::arm_pose::ArmPose;

/// `ItemUseAnimation`'s constants. `None` (the default) is no
/// held-use animation; a consumable component that names no
/// animation defaulting to `Eat` is the consumable decoder's
/// choice, not this type's default. Like Horizon's Java enum
/// (hashable, comparable by ordinal), it derives `Hash` and
/// `Ord` by declaration order, so callers can key sets/maps
/// by animation and sort animations in Horizon order instead
/// of restating a local discriminant table.
// exhaustive: ItemUseAnimation is the fixed set of vanilla use
// animations, not an extensible registry
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub enum UseAnimation {
    #[default]
    None,
    Eat,
    Drink,
    Block,
    Bow,
    Trident,
    Crossbow,
    Spyglass,
    TootHorn,
    Brush,
    Bundle,
    Spear,
}

impl UseAnimation {
    // The one declaration-order table; the cfg pair below only
    // varies `ALL`'s visibility, never its contents.
    const ALL_TABLE: [Self; 12] = [
        Self::None,
        Self::Eat,
        Self::Drink,
        Self::Block,
        Self::Bow,
        Self::Trident,
        Self::Crossbow,
        Self::Spyglass,
        Self::TootHorn,
        Self::Brush,
        Self::Bundle,
        Self::Spear,
    ];
    /// Every animation, in Horizon declaration order.
    /// No production caller reads it (production decodes via
    /// [`Self::from_name_utf16`] / validates via [`Self::NAMES`],
    /// both derived from it here); `pub(crate)` in production,
    /// public only under `test`/`test-support` for downstream
    /// table tests, compile-enforced.
    #[cfg(any(test, feature = "test-support"))]
    pub const ALL: [Self; 12] = Self::ALL_TABLE;
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) const ALL: [Self; 12] = Self::ALL_TABLE;

    /// Every `ItemUseAnimation.CODEC` name, in `UseAnimation::ALL`
    /// order: the table name-validation callers read instead of
    /// restating the twelve names locally (production:
    /// horizon-command's consumable component validator checks an
    /// `animation` string against it). Derived from [`Self::name`]
    /// over [`Self::ALL`] at compile time, so the spellings live
    /// in exactly one place and cannot drift from
    /// [`Self::name`] or from `ALL` order (both pinned by tests).
    pub const NAMES: [&'static str; 12] = {
        let mut names = [""; 12];
        let mut index = 0;
        while index < Self::ALL.len() {
            names[index] = Self::ALL[index].name();
            index += 1;
        }
        names
    };

    /// The `ItemUseAnimation.CODEC` name: `none`, `eat`, `drink`,
    /// `block`, `bow`, `trident`, `crossbow`, `spyglass`,
    /// `toot_horn`, `brush`, `bundle`, `spear`. This match is the
    /// single owner of the spellings; [`Self::NAMES`] derives
    /// from it, and no discriminant value is load-bearing.
    /// Production caller: horizon-items'
    /// `ingredient_defaults::catalog_prototype` encodes a
    /// consumable's `animation` with it into the component
    /// prototype the production item catalog publishes
    /// (`bind_catalog_component_defaults`); the ungated
    /// `horizon_adapter::horizon_use_animation_name` wrapper
    /// behind test-only-called
    /// `animations::UseKind::horizon_name` also reads it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Eat => "eat",
            Self::Drink => "drink",
            Self::Block => "block",
            Self::Bow => "bow",
            Self::Trident => "trident",
            Self::Crossbow => "crossbow",
            Self::Spyglass => "spyglass",
            Self::TootHorn => "toot_horn",
            Self::Brush => "brush",
            Self::Bundle => "bundle",
            Self::Spear => "spear",
        }
    }

    /// The animation a `ItemUseAnimation.CODEC` name gives,
    /// the strict inverse of [`Self::name`]: unknown names
    /// (including Bedrock-only `"camera"`, which has no
    /// Horizon variant) are `None`, never folded to
    /// [`Self::None`] here — a caller wanting that fold
    /// applies its own, and can still distinguish a literal
    /// `"none"` (`Some(Self::None)`) from a malformed name.
    /// This is the single strict lookup; callers must not
    /// restate it as a local scan of `Self::ALL`. No
    /// production caller (production decodes UTF-16 via
    /// [`Self::from_name_utf16`]; the `&str` wrapper chain in
    /// `horizon_adapter`/`animations` is test-gated), so
    /// `pub(crate)` in production, public only under
    /// `test`/`test-support`, compile-enforced. `const`, so a
    /// compile-time name decodes at compile time.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    #[inline]
    pub const fn from_name(name: &str) -> Option<Self> {
        Self::from_name_str(name)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[must_use]
    #[inline]
    pub(crate) const fn from_name(name: &str) -> Option<Self> {
        Self::from_name_str(name)
    }

    // The one `&str` lookup body; the cfg pair above only varies
    // `from_name`'s visibility, never its behaviour. It compares
    // the UTF-8 bytes directly instead of round-tripping through
    // `encode_utf16` into [`Self::from_name_utf16`]: every
    // spelling is ASCII, so a non-ASCII byte can never match one
    // and the byte scan below is the same strict inverse, minus
    // a per-character UTF-8 decode / UTF-16 encode / re-buffer.
    // `const` (like `name`/`NAMES`/`bedrock_arm_pose`): the
    // former plain `fn` chain could not decode a compile-time
    // name at all, and its body was unavailable to the generic
    // [`Self::from_name_utf16`] instantiated in horizon-items,
    // so every production UTF-16 decode paid a cross-crate call
    // into the byte scan; `const` admits const evaluation and
    // `#[inline]` makes the body available cross-crate.
    #[inline]
    const fn from_name_str(name: &str) -> Option<Self> {
        Self::from_ascii_bytes(name.as_bytes())
    }

    /// Longest [`Self::name`] spelling (`toot_horn`), the
    /// bound [`Self::from_name_utf16`] buffers a candidate
    /// name in: derived from [`Self::NAMES`] so a longer
    /// future spelling widens the buffer with it instead of
    /// silently never decoding.
    const MAX_NAME_LEN: usize = {
        let mut max = 0;
        let mut index = 0;
        while index < Self::NAMES.len() {
            if Self::NAMES[index].len() > max {
                max = Self::NAMES[index].len();
            }
            index += 1;
        }
        max
    };

    /// Shortest [`Self::name`] spelling (`eat`/`bow`), derived
    /// from [`Self::NAMES`] like [`Self::MAX_NAME_LEN`]: with it,
    /// [`Self::from_ascii_bytes`] rejects an empty/one-/two-byte
    /// candidate in O(1) instead of scanning all twelve names.
    const MIN_NAME_LEN: usize = {
        let mut min = usize::MAX;
        let mut index = 0;
        while index < Self::NAMES.len() {
            if Self::NAMES[index].len() < min {
                min = Self::NAMES[index].len();
            }
            index += 1;
        }
        min
    };

    // Indices into [`Self::ALL`]/[`Self::NAMES`] sorted by
    // spelling length (stable, so declaration order inside a
    // length), derived from [`Self::NAMES`] at compile time:
    // with [`Self::NAME_RANGES_BY_LENGTH`] it lets both
    // lookups ([`Self::from_ascii_bytes`] and the packed-key
    // scan in [`Self::from_name_utf16`]) visit only the
    // same-length spellings instead of length-testing all
    // twelve entries on every decode (a `toot_horn`/`spear`
    // decode, or any unknown name, previously walked the
    // whole table).
    const NAME_INDICES_BY_LENGTH: [usize; Self::ALL.len()] = {
        let mut indices = [0; Self::ALL.len()];
        let mut index = 0;
        while index < indices.len() {
            indices[index] = index;
            index += 1;
        }
        let mut sorted = 1;
        while sorted < indices.len() {
            let current = indices[sorted];
            let mut hole = sorted;
            while hole > 0
                && Self::NAMES[indices[hole - 1]].len()
                    > Self::NAMES[current].len()
            {
                indices[hole] = indices[hole - 1];
                hole -= 1;
            }
            indices[hole] = current;
            sorted += 1;
        }
        indices
    };

    // For each spelling length, the `[start, end)` slice of
    // [`Self::NAME_INDICES_BY_LENGTH`] holding exactly the
    // spellings of that length, derived from [`Self::NAMES`]
    // like the table above, so a future spelling joins its
    // length group (and widens the table past
    // [`Self::MAX_NAME_LEN`]) without a hand-kept range to
    // drift. Lengths no spelling has map to an empty range.
    const NAME_RANGES_BY_LENGTH: [(usize, usize);
        Self::MAX_NAME_LEN + 1] = {
        let mut ranges = [(0, 0); Self::MAX_NAME_LEN + 1];
        let mut len = 0;
        while len <= Self::MAX_NAME_LEN {
            let mut start = 0;
            let mut count = 0;
            let mut index = 0;
            while index < Self::NAMES.len() {
                if Self::NAMES[index].len() < len {
                    start += 1;
                } else if Self::NAMES[index].len() == len {
                    count += 1;
                }
                index += 1;
            }
            ranges[len] = (start, start + count);
            len += 1;
        }
        ranges
    };

    // Packed spelling keys for [`Self::from_name_utf16`]:
    // each name's first eight bytes little-endian in a `u64`
    // (zero-padded past a shorter spelling) plus its ninth
    // byte (zero when it has none; only `toot_horn` does),
    // derived from [`Self::NAMES`] at compile time so the
    // spellings still live in exactly one place. The UTF-16
    // lookup already holds the candidate in a zero-padded
    // `MAX_NAME_LEN` buffer, so its key is one load of that
    // buffer's first eight bytes plus the ninth byte, and
    // each same-length candidate then costs one `u64`
    // compare instead of a byte-by-byte rescan of the
    // buffered name against the spelling (nine compares for
    // `toot_horn`, up to eight wasted on the predecessors of
    // a late group member like `spear`). Zero padding is
    // unambiguous here because the length range already
    // restricts the scan to spellings of the candidate's
    // exact length, so padding bytes only ever compare
    // against padding bytes. Stored in
    // [`Self::NAME_INDICES_BY_LENGTH`] order (position-aligned
    // with it), not declaration order: the scan below walks a
    // length range by position, so it reads each candidate's
    // key directly at that position and pays the
    // position-to-variant indirection only once, on a match,
    // instead of a dependent `indices[position]` load feeding
    // every candidate's key load (up to four in the
    // five-byte group, all of them wasted on an unknown name).
    const NAME_KEYS_BY_LENGTH: [(u64, u8); Self::ALL.len()] = {
        let mut keys = [(0, 0); Self::ALL.len()];
        let mut position = 0;
        while position < Self::NAMES.len() {
            let name = Self::NAMES
                [Self::NAME_INDICES_BY_LENGTH[position]]
                .as_bytes();
            let mut packed = 0u64;
            let mut offset = 0;
            while offset < name.len() && offset < 8 {
                packed |= (name[offset] as u64) << (offset * 8);
                offset += 1;
            }
            let ninth = if name.len() > 8 { name[8] } else { 0 };
            keys[position] = (packed, ninth);
            position += 1;
        }
        keys
    };

    // Bitmasks of the bytes occurring at each position in
    // some spelling no longer than a given length, derived
    // from [`Self::NAMES`] at compile time: row `max_len`
    // holds, per position, the bytes of spellings with
    // `len <= max_len`. [`Self::from_name_utf16`] tests each
    // pulled unit against the row its iterator's upper bound
    // selects (`buffer_cap` there): a bounded candidate's
    // length is at most that bound, so a spelling it could
    // decode to is no longer than the bound either, and a
    // unit occurring at that position only in longer
    // spellings already proves no match. The former
    // length-blind position masks (and first-byte mask,
    // this table's `[MAX_NAME_LEN][0]` entry) buffered such
    // a candidate in full: `bundl` (upper bound 5, `u` at
    // position 1 only in six-byte `bundle`) and `cross`
    // (`c` starts only eight-byte `crossbow`) each paid all
    // five pulls before the packed-key scan rejected them.
    // An unbounded iterator selects the `MAX_NAME_LEN` row,
    // exactly the former masks, so its pulls are unchanged;
    // every row is a subset of that row, so no verdict
    // changes and every spelling's bytes still pass the row
    // its own length selects. Stored as `u64`s over the
    // `64..128` byte window every spelling byte falls in
    // (bit `byte - 64`), not `u128`s over all of ASCII: the
    // production test is then one 64-bit shift, where
    // shifting a `u128` by the pulled unit needs a
    // double-width shift plus a select between its halves
    // on every decode. A future spelling byte outside the
    // window fails this derivation at compile time instead
    // of silently never decoding. Rows below the shortest
    // spelling stay zero and are never selected (an upper
    // bound below it is rejected before any pull).
    const SPELLING_BYTE_MASKS_BY_MAX_LEN: [[u64;
        Self::MAX_NAME_LEN];
        Self::MAX_NAME_LEN + 1] = {
        let mut masks = [[0u64; Self::MAX_NAME_LEN];
            Self::MAX_NAME_LEN + 1];
        let mut index = 0;
        while index < Self::NAMES.len() {
            let name = Self::NAMES[index].as_bytes();
            let mut offset = 0;
            while offset < name.len() {
                let byte = name[offset];
                assert!(
                    byte >= 64 && byte < 128,
                    "spelling byte outside the spelling-byte window"
                );
                let mut max_len = name.len();
                while max_len <= Self::MAX_NAME_LEN {
                    masks[max_len][offset] |=
                        1u64 << (byte - 64);
                    max_len += 1;
                }
                offset += 1;
            }
            index += 1;
        }
        masks
    };

    // The UTF-8 byte-spelling lookup: out-of-range lengths
    // are rejected before the scan, and the scan itself
    // reads the spellings from [`Self::NAMES`] (derived
    // from [`Self::name`] over [`Self::ALL`], so the
    // spellings still live in exactly one place) rather
    // than restating them as literals or re-running the
    // twelve-arm `name` match per candidate. The length
    // range selects only same-length spellings (at most
    // four, one for the longest) up front, so no entry is
    // length-tested or even visited for a candidate of
    // another length. [`Self::from_name_utf16`] reaches the
    // same verdicts through the packed [`Self::NAME_KEYS_BY_LENGTH`]
    // derived from the same table; the two encodings'
    // agreement is pinned by tests. `const` + `#[inline]`
    // for the reasons on `from_name_str` above: an iterator
    // `find` is not const-evaluable, hence the explicit
    // loop.
    #[inline]
    const fn from_ascii_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < Self::MIN_NAME_LEN
            || bytes.len() > Self::MAX_NAME_LEN
        {
            return None;
        }
        let (start, end) =
            Self::NAME_RANGES_BY_LENGTH[bytes.len()];
        let mut position = start;
        while position < end {
            let index = Self::NAME_INDICES_BY_LENGTH[position];
            let candidate = Self::NAMES[index].as_bytes();
            let mut offset = 0;
            while offset < candidate.len()
                && candidate[offset] == bytes[offset]
            {
                offset += 1;
            }
            if offset == candidate.len() {
                return Some(Self::ALL[index]);
            }
            position += 1;
        }
        None
    }

    /// [`Self::from_name`] over a UTF-16 name (an NBT string
    /// as read), without allocating a UTF-8 copy: the same
    /// strict inverse, so a UTF-16 caller and a `&str`
    /// caller can never disagree on a spelling. Single
    /// pass over `name`, buffered in `MAX_NAME_LEN` bytes
    /// (every spelling is ASCII, so a non-ASCII unit
    /// or a unit past the longest spelling is already no
    /// match): the former clone-and-rescan per candidate
    /// silently misdecoded a valid name from an iterator
    /// whose clones share their cursor, and rescanned the
    /// input up to twelve times for an unknown name. An
    /// iterator whose `size_hint` bounds already put its
    /// length outside the spelling range (a slice iterator,
    /// or `encode_utf16` over a long malformed `animation`
    /// string, whose lower bound alone exceeds the longest
    /// spelling) is rejected before any unit is pulled, so
    /// that malformed input costs O(1) instead of up to
    /// `MAX_NAME_LEN + 1` UTF-8 decode / UTF-16 encode
    /// steps and does not advance a shared cursor at all;
    /// an iterator with unknown bounds (`(0, None)`, e.g.
    /// the shared-cursor reader) is unaffected and still
    /// bounded by the buffer below. Likewise, an upper
    /// bound inside the spelling range caps the pulls at
    /// that bound: the contract already proves no unit
    /// follows it, so the terminating `None` pull (one
    /// extra UTF-8 decode / UTF-16 encode step on every
    /// production `encode_utf16` decode, whose upper bound
    /// is the byte length and so equals the unit count of
    /// any ASCII spelling) is not paid. Each pulled unit is
    /// likewise tested against the spelling bytes possible
    /// at its position in a spelling no longer than that
    /// upper bound (see `SPELLING_BYTE_MASKS_BY_MAX_LEN`),
    /// so a unit occurring there only in longer spellings
    /// (`bundl`'s `u`, `cross`'s `c`) is rejected on its
    /// own pull instead of buffering the units after it.
    /// The buffered
    /// candidate is matched by its packed key against the
    /// derived [`Self::NAME_KEYS_BY_LENGTH`] of its length group, not
    /// rescanned byte by byte against each spelling.
    #[must_use]
    pub fn from_name_utf16(
        mut name: impl Iterator<Item = u16>,
    ) -> Option<Self> {
        // `size_hint` bounds are part of the `Iterator`
        // contract (lower <= remaining <= upper), so a
        // length already outside the spelling range can
        // never decode: reject it without pulling a unit.
        let (lower, upper) = name.size_hint();
        if lower > Self::MAX_NAME_LEN
            || upper.is_some_and(|upper| upper < Self::MIN_NAME_LEN)
        {
            return None;
        }
        // An in-range upper bound is also a pull cap (see
        // above); an absent or overlong upper bound proves
        // nothing about where the name ends, so those
        // iterators are still pulled to their terminating
        // `None` (or the one unit past the longest
        // spelling that already rejects them). That case
        // is the `MAX_NAME_LEN + 1` sentinel cap: `len`
        // reaches at most `MAX_NAME_LEN`, so the loop
        // still makes exactly that one extra pull, and
        // the per-unit loop test is one `usize` compare
        // instead of re-testing an `Option` cap (through
        // `is_none_or`'s closure) on every pulled unit.
        let pull_cap = upper
            .filter(|&upper| upper <= Self::MAX_NAME_LEN)
            .unwrap_or(Self::MAX_NAME_LEN + 1);
        let mut buffer = [0u8; Self::MAX_NAME_LEN];
        // The mask row every pulled unit is tested against:
        // the pull cap itself when an upper bound proved
        // one, else the longest spelling (the former
        // length-blind masks). It also caps the buffering
        // loop at the buffer, once: the loop previously
        // also tested `len == MAX_NAME_LEN` on every pulled
        // unit, though that can only become true after the
        // longest spelling is buffered. The one unit past
        // it (owed only under the sentinel cap, where no
        // upper bound proved the name ended) is pulled once
        // after the loop below instead, so pull counts and
        // verdicts are otherwise unchanged.
        let buffer_cap = pull_cap.min(Self::MAX_NAME_LEN);
        // Hoist the first pull (always within the cap: an
        // upper bound below `MIN_NAME_LEN` was rejected
        // above, so a present cap is at least that) to test
        // it against its mask row before buffering the
        // rest; an empty iterator answers `None` here
        // exactly as the loop's first pull did.
        let Some(first) = name.next() else {
            return None;
        };
        // Each mask test (here and in the loop) is one
        // wrapping subtraction: a unit outside the
        // `64..128` window wraps to an offset of at least
        // 64 (one unsigned compare, where the range test
        // spelled two), and an in-window unit's offset is
        // its mask bit.
        let first_offset = first.wrapping_sub(64);
        if first_offset >= 64
            || (Self::SPELLING_BYTE_MASKS_BY_MAX_LEN
                [buffer_cap][0]
                >> first_offset)
                & 1
                == 0
        {
            return None;
        }
        buffer[0] = first as u8;
        let mut len = 1;
        while len < buffer_cap {
            let Some(unit) = name.next() else {
                break;
            };
            let offset = unit.wrapping_sub(64);
            // `len` is this unit's position: the first unit
            // is already buffered, so it indexes its own
            // position in the bound's mask row.
            if offset >= 64
                || (Self::SPELLING_BYTE_MASKS_BY_MAX_LEN
                    [buffer_cap][len]
                    >> offset)
                    & 1
                    == 0
            {
                return None;
            }
            buffer[len] = unit as u8;
            len += 1;
        }
        if len == Self::MAX_NAME_LEN
            && pull_cap > Self::MAX_NAME_LEN
            && name.next().is_some()
        {
            return None;
        }
        if len < Self::MIN_NAME_LEN {
            return None;
        }
        // `len` cannot exceed `MAX_NAME_LEN` (the pull loop
        // rejects the unit past it), and `buffer` is
        // zero-padded past `len`, so this key is directly
        // comparable with the same-length `NAME_KEYS_BY_LENGTH` (see
        // there): `buffer[8]` is the ninth byte of a
        // longest-length candidate and the zero padding of
        // every shorter one.
        let [b0, b1, b2, b3, b4, b5, b6, b7, ninth] = buffer;
        let key = (
            u64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7]),
            ninth,
        );
        let (start, end) = Self::NAME_RANGES_BY_LENGTH[len];
        let mut position = start;
        while position < end {
            // Keys are position-aligned with the length
            // order (see `NAME_KEYS_BY_LENGTH`), so the
            // variant index is recovered only on a match.
            if Self::NAME_KEYS_BY_LENGTH[position] == key {
                return Some(
                    Self::ALL
                        [Self::NAME_INDICES_BY_LENGTH[position]],
                );
            }
            position += 1;
        }
        None
    }

    /// The [`ArmPose`] this use animation poses the arm in,
    /// harmonized to Bedrock: the single animation-to-pose
    /// table (production `animations::arm_pose_for` delegates
    /// here through `UseKind::to_horizon`). `crossbow_loaded`
    /// picks `CrossbowHold` over `CrossbowCharge` once charging
    /// finished. Eat/drink/bundle keep the ordinary `Item`
    /// pose and `None` is the idle pose. An empty hand poses
    /// `Empty` for every animation: Horizon derives the pose
    /// from the held stack's use animation while using it,
    /// and Bedrock derives it from USING_ITEM plus the held
    /// item, so no held item means no held-use pose (and, via
    /// [`Self::bedrock_flags`], no USING_ITEM/BLOCKING flag)
    /// even if a stale use state names e.g. `Bow`/`Block`.
    // `const` + `#[inline]`: production callers live in other
    // crates (`animations::arm_pose_for`), where a plain
    // non-generic `fn` body is not available to inline, so the
    // per-broadcast pose lookup paid a cross-crate call for a
    // twelve-arm match; `ArmPose::bedrock_flags` is already
    // `#[inline]` for the same reason.
    #[must_use]
    #[inline]
    pub const fn bedrock_arm_pose(
        self,
        crossbow_loaded: bool,
        holding_item: bool,
    ) -> ArmPose {
        if !holding_item {
            return ArmPose::Empty;
        }
        match self {
            Self::Block => ArmPose::Block,
            Self::Bow => ArmPose::Bow,
            // Nested `if`, not a match guard, so the body stays
            // inside what `const fn` evaluation allows.
            Self::Crossbow => {
                if crossbow_loaded {
                    ArmPose::CrossbowHold
                } else {
                    ArmPose::CrossbowCharge
                }
            }
            Self::Trident => ArmPose::ThrowTrident,
            Self::TootHorn => ArmPose::TootHorn,
            Self::Spyglass => ArmPose::Spyglass,
            Self::Spear => ArmPose::Spear,
            Self::Brush => ArmPose::Brush,
            Self::None | Self::Eat | Self::Drink | Self::Bundle => {
                ArmPose::Item
            }
        }
    }

    /// Both Bedrock `SetActorData` wire flags for this use
    /// animation, `(using_item, blocking)` — the derivation
    /// production `animations::PoseState::apply_use` broadcasts
    /// (via `server::begin_use` / `broadcast_pose`). The pose
    /// owns the flags ([`ArmPose::bedrock_flags`]); the one
    /// distinction a pose cannot express is eat/drink vs
    /// bundle (all pose as `Item`, only eat/drink raise
    /// USING_ITEM), and that kind check lives here with the
    /// animation instead of as a local exception in each
    /// caller. Only `Block` also raises BLOCKING.
    // `const` like both halves it composes
    // ([`Self::bedrock_arm_pose`] and
    // `ArmPose::bedrock_flags` are already `const`): it was
    // the one non-`const` link, so a caller with a
    // compile-time animation could const-evaluate its pose
    // but not the flags broadcast from that pose.
    #[must_use]
    #[inline]
    pub const fn bedrock_flags(
        self,
        crossbow_loaded: bool,
        holding_item: bool,
    ) -> (bool, bool) {
        self.bedrock_arm_pose(crossbow_loaded, holding_item)
            .bedrock_flags(matches!(self, Self::Eat | Self::Drink))
    }
}

#[cfg(test)]
mod tests {
    use super::UseAnimation;

    #[test]
    fn names_are_unique_and_exact() {
        // Production decoding (horizon-items' `animation_name`)
        // scans ALL by `name`, so a duplicated or folded name
        // would silently shadow a variant; pin uniqueness and
        // that near-miss spellings match no entry (strictness
        // the callers' unknown-name fold relies on).
        for (index, name) in UseAnimation::NAMES.into_iter().enumerate() {
            assert!(
                !UseAnimation::NAMES[..index].contains(&name),
                "duplicate name {name}"
            );
        }
        for near_miss in ["bogus", "", "Eat", " eat", "toot-horn"] {
            assert!(
                !UseAnimation::NAMES.contains(&near_miss),
                "{near_miss:?} must not decode"
            );
        }
    }

    #[test]
    fn all_and_names_pin_horizon_declaration_order() {
        // A round-trip alone cannot catch two names (or two
        // variants) being swapped, which would silently change
        // what production decoding in horizon-items yields for a
        // consumable's `animation` string; pin the exact table.
        assert_eq!(
            UseAnimation::ALL.map(UseAnimation::name),
            [
                "none",
                "eat",
                "drink",
                "block",
                "bow",
                "trident",
                "crossbow",
                "spyglass",
                "toot_horn",
                "brush",
                "bundle",
                "spear",
            ]
        );
        // NAMES derives from ALL/name at compile time; pin that
        // the derivation stayed position-aligned (a validator
        // reading NAMES[i] must get ALL[i]'s spelling).
        for (index, animation) in UseAnimation::ALL.into_iter().enumerate() {
            assert_eq!(UseAnimation::NAMES[index], animation.name());
        }
        assert_eq!(UseAnimation::default(), UseAnimation::None);
    }

    #[test]
    fn from_name_is_the_strict_inverse_in_both_encodings() {
        // Production decoding folds unknown names to `None`
        // in horizon-items; the strict lookup it delegates to
        // must keep `"none"` distinct from a malformed name,
        // in UTF-8 and UTF-16 alike, or that fold could not
        // tell a declared no-animation from corrupt data.
        for animation in UseAnimation::ALL {
            assert_eq!(
                UseAnimation::from_name(animation.name()),
                Some(animation)
            );
            assert_eq!(
                UseAnimation::from_name_utf16(
                    animation.name().encode_utf16()
                ),
                Some(animation)
            );
        }
        assert_eq!(
            UseAnimation::from_name("none"),
            Some(UseAnimation::None)
        );
        for unknown in ["bogus", "", "camera", "Eat", " eat", "toot-horn"] {
            assert_eq!(UseAnimation::from_name(unknown), None, "{unknown:?}");
            assert_eq!(
                UseAnimation::from_name_utf16(unknown.encode_utf16()),
                None,
                "{unknown:?}"
            );
        }
        // A lone surrogate is not a spelling either.
        assert_eq!(
            UseAnimation::from_name_utf16([0xD800u16].into_iter()),
            None
        );
    }

    #[test]
    fn from_name_utf16_is_single_pass_over_a_shared_cursor() {
        // Regression: the lookup used to clone the iterator
        // once per candidate and rescan from the start, so
        // an iterator whose clones share their cursor (a
        // reader over shared state) had its first units
        // eaten by the `none` comparison and a valid name
        // misdecoded as unknown — production decoding in
        // horizon-items would fold a declared `eat` to
        // `UseAnimation::None`. The single-pass buffer must
        // decode it, and must still reject a name one unit
        // past the longest spelling and a non-ASCII unit
        // after a valid prefix.
        use std::cell::Cell;
        use std::rc::Rc;
        #[derive(Clone)]
        struct SharedCursor {
            units: Rc<Vec<u16>>,
            cursor: Rc<Cell<usize>>,
        }
        impl Iterator for SharedCursor {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                let index = self.cursor.get();
                self.cursor.set(index + 1);
                self.units.get(index).copied()
            }
        }
        let shared = |name: &str| SharedCursor {
            units: Rc::new(name.encode_utf16().collect()),
            cursor: Rc::new(Cell::new(0)),
        };
        assert_eq!(
            UseAnimation::from_name_utf16(shared("eat")),
            Some(UseAnimation::Eat)
        );
        // The longest spelling still fits the buffer exactly.
        assert_eq!(
            UseAnimation::from_name_utf16(shared("toot_horn")),
            Some(UseAnimation::TootHorn)
        );
        assert_eq!(
            UseAnimation::from_name_utf16(shared("toot_horns")),
            None
        );
        assert_eq!(
            UseAnimation::from_name_utf16(
                "eat".encode_utf16().chain([0x00e9u16])
            ),
            None
        );
    }

    #[test]
    fn utf8_and_utf16_lookups_agree_on_the_length_and_ascii_edges() {
        // The `&str` lookup compares UTF-8 bytes directly (no
        // `encode_utf16` round-trip) and both encodings funnel
        // into one byte scan with a derived min/max length
        // early-out; pin that the shortcut changed no verdict:
        // below-minimum, above-maximum (valid spelling plus a
        // suffix), embedded NUL, and multi-byte UTF-8 whose byte
        // length lands inside the spelling range must all stay
        // unknown in both encodings, while every real spelling
        // still decodes identically.
        for unknown in [
            "",
            "e",
            "ea",
            "eats",
            "eat\0",
            "éat",
            "toot_hornx",
            "crossbow_loaded",
        ] {
            assert_eq!(
                UseAnimation::from_name(unknown),
                None,
                "{unknown:?}"
            );
            assert_eq!(
                UseAnimation::from_name(unknown),
                UseAnimation::from_name_utf16(unknown.encode_utf16()),
                "{unknown:?} encodings disagree"
            );
        }
        for animation in UseAnimation::ALL {
            assert_eq!(
                UseAnimation::from_name(animation.name()),
                UseAnimation::from_name_utf16(
                    animation.name().encode_utf16()
                ),
                "{animation:?} encodings disagree"
            );
        }
        // The pose table is const-evaluable, so a caller with a
        // compile-time animation pays no runtime lookup at all.
        use crate::arm_pose::ArmPose;
        const BOW_POSE: ArmPose =
            UseAnimation::Bow.bedrock_arm_pose(false, true);
        const EMPTY_POSE: ArmPose =
            UseAnimation::Block.bedrock_arm_pose(false, false);
        assert_eq!(BOW_POSE, ArmPose::Bow);
        assert_eq!(EMPTY_POSE, ArmPose::Empty);
    }

    #[test]
    fn from_name_decodes_at_compile_time() {
        // Regression: `from_name` was a plain `fn` over an
        // iterator `find`, so a compile-time `animation` name
        // could not decode in a `const` context at all (and
        // the generic production `from_name_utf16` in
        // horizon-items paid a cross-crate call into the scan
        // whose body it could not inline). Pin the whole
        // table decoding in const evaluation, position-aligned
        // with `ALL`/`NAMES`, with the strict unknown verdicts
        // (including literal `"none"` staying distinct from a
        // malformed name) unchanged at compile time.
        const DECODED: [Option<UseAnimation>; 12] = {
            let mut decoded = [None; 12];
            let mut index = 0;
            while index < UseAnimation::NAMES.len() {
                decoded[index] =
                    UseAnimation::from_name(UseAnimation::NAMES[index]);
                index += 1;
            }
            decoded
        };
        const LITERAL_NONE: Option<UseAnimation> =
            UseAnimation::from_name("none");
        const UNKNOWN: Option<UseAnimation> =
            UseAnimation::from_name("camera");
        const SUFFIXED: Option<UseAnimation> =
            UseAnimation::from_name("toot_horns");
        const TOO_SHORT: Option<UseAnimation> =
            UseAnimation::from_name("ea");
        for (index, animation) in
            UseAnimation::ALL.into_iter().enumerate()
        {
            assert_eq!(DECODED[index], Some(animation), "{animation:?}");
            assert_eq!(
                DECODED[index],
                UseAnimation::from_name(animation.name())
            );
        }
        assert_eq!(LITERAL_NONE, Some(UseAnimation::None));
        assert_eq!(UNKNOWN, None);
        assert_eq!(SUFFIXED, None);
        assert_eq!(TOO_SHORT, None);
    }

    #[test]
    fn length_grouped_lookup_visits_only_same_length_spellings() {
        // Regression: the byte lookup length-tested all
        // twelve `NAMES` entries on every decode, so a
        // late-table spelling (`spear`, `toot_horn`) and
        // every unknown name walked the whole table before
        // answering. The derived length ranges must select
        // exactly the same-length spellings — no spelling
        // dropped from or duplicated into a group (either
        // would silently break production decoding in
        // horizon-items for that animation), groups in
        // declaration order, and the strict verdicts
        // unchanged: every spelling still decodes in both
        // encodings, and a same-length near miss differing
        // only in its last byte (so a group scan that
        // stopped at a shared prefix would wrongly decode
        // it) stays unknown in both.
        let mut seen = [false; UseAnimation::ALL.len()];
        for len in 0..=UseAnimation::MAX_NAME_LEN {
            let (start, end) =
                UseAnimation::NAME_RANGES_BY_LENGTH[len];
            assert!(start <= end, "len {len} range inverted");
            let group =
                &UseAnimation::NAME_INDICES_BY_LENGTH[start..end];
            let expected = UseAnimation::NAMES
                .iter()
                .filter(|name| name.len() == len)
                .count();
            assert_eq!(group.len(), expected, "len {len} group size");
            for pair in group.windows(2) {
                assert!(
                    pair[0] < pair[1],
                    "len {len} group out of declaration order"
                );
            }
            for &index in group {
                assert_eq!(
                    UseAnimation::NAMES[index].len(),
                    len,
                    "index {index} grouped under wrong length"
                );
                assert!(!seen[index], "index {index} grouped twice");
                seen[index] = true;
            }
        }
        assert!(seen.iter().all(|&grouped| grouped));
        // The grouping actually narrows the scan: no length
        // group holds the whole table, and the longest
        // spelling's group is itself alone.
        for len in 0..=UseAnimation::MAX_NAME_LEN {
            let (start, end) =
                UseAnimation::NAME_RANGES_BY_LENGTH[len];
            assert!(end - start < UseAnimation::ALL.len());
        }
        let (start, end) = UseAnimation::NAME_RANGES_BY_LENGTH
            [UseAnimation::MAX_NAME_LEN];
        assert_eq!(end - start, 1);
        assert_eq!(
            UseAnimation::ALL
                [UseAnimation::NAME_INDICES_BY_LENGTH[start]],
            UseAnimation::TootHorn
        );
        for animation in UseAnimation::ALL {
            assert_eq!(
                UseAnimation::from_name(animation.name()),
                Some(animation),
                "{animation:?}"
            );
            assert_eq!(
                UseAnimation::from_name_utf16(
                    animation.name().encode_utf16()
                ),
                Some(animation),
                "{animation:?}"
            );
        }
        for near_miss in [
            "nonx", "eax", "drinx", "blocx", "bax", "tridenx",
            "crossbox", "spyglasx", "toot_horx", "brusx",
            "bundlx", "speax",
        ] {
            assert_eq!(
                UseAnimation::from_name(near_miss),
                None,
                "{near_miss:?}"
            );
            assert_eq!(
                UseAnimation::from_name_utf16(
                    near_miss.encode_utf16()
                ),
                None,
                "{near_miss:?}"
            );
        }
    }

    #[test]
    fn animations_hash_and_order_by_declaration() {
        // Horizon's Java enum is hashable and comparable by
        // ordinal; without the derives this plain value type
        // could not key a set/map or sort, forcing callers
        // into local discriminant tables. Pin both: every
        // variant is a distinct set member (re-inserting an
        // equal animation does not grow the set, so `Hash`
        // agrees with `Eq`), and ordering is exactly `ALL`
        // (Horizon declaration) order.
        use std::collections::{BTreeSet, HashSet};
        let mut hashed = HashSet::new();
        for animation in UseAnimation::ALL {
            assert!(hashed.insert(animation), "{animation:?}");
            assert!(!hashed.insert(animation), "{animation:?}");
        }
        assert_eq!(hashed.len(), UseAnimation::ALL.len());
        let mut reversed = UseAnimation::ALL;
        reversed.reverse();
        let ordered: Vec<_> = reversed
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(ordered, UseAnimation::ALL);
        assert!(UseAnimation::None < UseAnimation::Eat);
        assert!(UseAnimation::Bundle < UseAnimation::Spear);
    }

    #[test]
    fn from_name_utf16_rejects_out_of_range_lengths_without_pulling() {
        // Regression: an overlong or too-short candidate was
        // pulled unit by unit (up to `MAX_NAME_LEN + 1`
        // UTF-8 decode / UTF-16 encode steps for a long
        // malformed `animation` string, advancing a shared
        // cursor) before the length bound rejected it, even
        // when the iterator's `size_hint` already proved the
        // length out of range. Such candidates must now be
        // rejected with zero pulls, while in-range names
        // still decode exactly as before.
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counting<I> {
            inner: I,
            pulls: Rc<Cell<usize>>,
        }
        impl<I: Iterator<Item = u16>> Iterator for Counting<I> {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                self.pulls.set(self.pulls.get() + 1);
                self.inner.next()
            }
            fn size_hint(&self) -> (usize, Option<usize>) {
                self.inner.size_hint()
            }
        }
        fn counting<I: Iterator<Item = u16>>(
            inner: I,
        ) -> (Counting<I>, Rc<Cell<usize>>) {
            let pulls = Rc::new(Cell::new(0));
            (
                Counting {
                    inner,
                    pulls: Rc::clone(&pulls),
                },
                pulls,
            )
        }
        // Exact-length slice iterator, far past the longest
        // spelling: no unit may be pulled.
        let overlong = vec![b'a' as u16; 100];
        let (iter, pulls) = counting(overlong.into_iter());
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 0, "overlong name was pulled");
        // The production shape: `encode_utf16` over a long
        // malformed string, whose lower bound alone exceeds
        // the longest spelling.
        let malformed = "a_very_long_unknown_animation_name";
        assert!(
            malformed.encode_utf16().size_hint().0
                > UseAnimation::MAX_NAME_LEN,
            "test premise: lower bound must exceed MAX_NAME_LEN"
        );
        let (iter, pulls) = counting(malformed.encode_utf16());
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 0, "malformed name was pulled");
        // Below the shortest spelling, by upper bound.
        let (iter, pulls) = counting("ea".encode_utf16());
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 0, "too-short name was pulled");
        // In-range names still decode exactly, longest
        // spelling included, pulling only their own units:
        // `encode_utf16`'s upper bound is the byte length,
        // so no terminating `None` pull is owed (pinned
        // exhaustively by the pull-cap regression below).
        for animation in UseAnimation::ALL {
            let (iter, pulls) =
                counting(animation.name().encode_utf16());
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                Some(animation),
                "{animation:?}"
            );
            assert_eq!(pulls.get(), animation.name().len());
        }
    }

    #[test]
    fn from_name_utf16_pull_cap_skips_only_the_proven_none_pull() {
        // Regression: every decode paid one terminating
        // `None` pull past the name's last unit (a wasted
        // UTF-8 decode / UTF-16 encode step on the
        // production `encode_utf16` path in horizon-items'
        // `animation_name`), even when `size_hint`'s upper
        // bound already proved no unit could follow. The
        // cap must skip exactly that pull and no more:
        // bounded in-range candidates (valid or unknown)
        // pull only their units, while an iterator whose
        // upper bound is absent or overlong still has to
        // be pulled to its `None` / rejecting unit, or a
        // valid prefix followed by more units would
        // wrongly decode.
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counting<I> {
            inner: I,
            pulls: Rc<Cell<usize>>,
            hint: (usize, Option<usize>),
        }
        impl<I: Iterator<Item = u16>> Iterator for Counting<I> {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                self.pulls.set(self.pulls.get() + 1);
                self.inner.next()
            }
            fn size_hint(&self) -> (usize, Option<usize>) {
                self.hint
            }
        }
        fn counting<I: Iterator<Item = u16>>(
            inner: I,
            hint: (usize, Option<usize>),
        ) -> (Counting<I>, Rc<Cell<usize>>) {
            let pulls = Rc::new(Cell::new(0));
            (
                Counting {
                    inner,
                    pulls: Rc::clone(&pulls),
                    hint,
                },
                pulls,
            )
        }
        // Production shape (`encode_utf16`, upper bound =
        // byte length): no candidate pays the terminating
        // `None` pull; valid and position-spelled unknown
        // candidates pull exactly their units, while
        // `bogus` is pruned earlier still, at the `g` no
        // spelling has at position 2.
        for (candidate, expected, pulls_expected) in [
            ("eat", Some(UseAnimation::Eat), 3),
            ("toot_horn", Some(UseAnimation::TootHorn), 9),
            ("bogus", None, 3),
            ("eats", None, 4),
        ] {
            let hint = candidate.encode_utf16().size_hint();
            let (iter, pulls) = counting(candidate.encode_utf16(), hint);
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                expected,
                "{candidate:?}"
            );
            assert_eq!(
                pulls.get(),
                pulls_expected,
                "{candidate:?}"
            );
        }
        // No upper bound (the shared-cursor shape): the
        // terminating `None` is the only proof the name
        // ended, so it is still pulled.
        let (iter, pulls) =
            counting("eat".encode_utf16(), (0, None));
        assert_eq!(
            UseAnimation::from_name_utf16(iter),
            Some(UseAnimation::Eat)
        );
        assert_eq!(pulls.get(), 4);
        // Overlong upper bound: a valid spelling plus a
        // suffix must still be rejected by pulling the
        // suffix, not truncated into a decode by the cap.
        let (iter, pulls) =
            counting("eats".encode_utf16(), (0, Some(100)));
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 5);
        // Overlong upper bound, longest spelling plus one
        // unit: rejected at that unit, without pulling on.
        let (iter, pulls) =
            counting("toot_horns".encode_utf16(), (0, Some(100)));
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 10);
    }

    #[test]
    fn bedrock_pose_and_flags_come_from_the_animation() {
        use crate::arm_pose::ArmPose;
        // The table production `animations::arm_pose_for` /
        // `PoseState::apply_use` delegate to: pin every
        // variant's pose and wire flags, so a swapped arm
        // cannot silently change the SetActorData a seer
        // derives the held-use pose from.
        let table = [
            (UseAnimation::None, ArmPose::Item, (false, false)),
            (UseAnimation::Eat, ArmPose::Item, (true, false)),
            (UseAnimation::Drink, ArmPose::Item, (true, false)),
            (UseAnimation::Block, ArmPose::Block, (true, true)),
            (UseAnimation::Bow, ArmPose::Bow, (true, false)),
            (
                UseAnimation::Trident,
                ArmPose::ThrowTrident,
                (true, false),
            ),
            (
                UseAnimation::Crossbow,
                ArmPose::CrossbowCharge,
                (true, false),
            ),
            (
                UseAnimation::Spyglass,
                ArmPose::Spyglass,
                (true, false),
            ),
            (
                UseAnimation::TootHorn,
                ArmPose::TootHorn,
                (true, false),
            ),
            (UseAnimation::Brush, ArmPose::Brush, (true, false)),
            // Bundle poses as Item but raises no flag; spear
            // keeps its distinct pose for Horizon parity.
            (UseAnimation::Bundle, ArmPose::Item, (false, false)),
            (UseAnimation::Spear, ArmPose::Spear, (true, false)),
        ];
        assert_eq!(table.len(), UseAnimation::ALL.len());
        for (index, (animation, pose, flags)) in
            table.into_iter().enumerate()
        {
            assert_eq!(UseAnimation::ALL[index], animation);
            assert_eq!(
                animation.bedrock_arm_pose(false, true),
                pose,
                "{animation:?}"
            );
            assert_eq!(
                animation.bedrock_flags(false, true),
                flags,
                "{animation:?}"
            );
        }
        // Crossbow charge->loaded is the one sub-state.
        assert_eq!(
            UseAnimation::Crossbow.bedrock_arm_pose(true, true),
            ArmPose::CrossbowHold
        );
        assert_eq!(
            UseAnimation::Crossbow.bedrock_flags(true, true),
            (true, false)
        );
        // Not holding: every animation is Empty and raises
        // nothing, distinct held-use poses included — an
        // empty hand has no held stack whose use animation
        // could pose the arm, and a USING_ITEM/BLOCKING flag
        // with no held item would show a phantom bow draw /
        // shield block on the Bedrock client.
        for animation in UseAnimation::ALL {
            for crossbow_loaded in [false, true] {
                assert_eq!(
                    animation
                        .bedrock_arm_pose(crossbow_loaded, false),
                    ArmPose::Empty,
                    "{animation:?} loaded={crossbow_loaded}"
                );
                assert_eq!(
                    animation.bedrock_flags(crossbow_loaded, false),
                    (false, false),
                    "{animation:?} loaded={crossbow_loaded}"
                );
            }
        }
    }

    #[test]
    fn bedrock_flags_evaluate_at_compile_time() {
        // Regression: `bedrock_flags` was a plain `fn` even
        // though both halves it composes
        // (`bedrock_arm_pose`, `ArmPose::bedrock_flags`) are
        // `const`, so the flags a compile-time animation
        // broadcasts could not be const-evaluated alongside
        // its pose. Pin the whole input space in const
        // evaluation, position-aligned with `ALL`, and that
        // it agrees with the runtime call for every
        // combination — including the eat/drink-vs-bundle
        // distinction only this layer expresses and the
        // empty hand raising nothing.
        const FLAGS: [[[(bool, bool); 2]; 2]; 12] = {
            let mut flags = [[[(false, false); 2]; 2]; 12];
            let mut index = 0;
            while index < UseAnimation::ALL.len() {
                let mut loaded = 0;
                while loaded < 2 {
                    let mut holding = 0;
                    while holding < 2 {
                        flags[index][loaded][holding] =
                            UseAnimation::ALL[index].bedrock_flags(
                                loaded == 1,
                                holding == 1,
                            );
                        holding += 1;
                    }
                    loaded += 1;
                }
                index += 1;
            }
            flags
        };
        const EAT_FLAGS: (bool, bool) =
            UseAnimation::Eat.bedrock_flags(false, true);
        const BUNDLE_FLAGS: (bool, bool) =
            UseAnimation::Bundle.bedrock_flags(false, true);
        const BLOCK_FLAGS: (bool, bool) =
            UseAnimation::Block.bedrock_flags(false, true);
        const EMPTY_HAND_FLAGS: (bool, bool) =
            UseAnimation::Bow.bedrock_flags(false, false);
        assert_eq!(EAT_FLAGS, (true, false));
        assert_eq!(BUNDLE_FLAGS, (false, false));
        assert_eq!(BLOCK_FLAGS, (true, true));
        assert_eq!(EMPTY_HAND_FLAGS, (false, false));
        for (index, animation) in
            UseAnimation::ALL.into_iter().enumerate()
        {
            for loaded in 0..2 {
                for holding in 0..2 {
                    assert_eq!(
                        FLAGS[index][loaded][holding],
                        animation.bedrock_flags(
                            loaded == 1,
                            holding == 1
                        ),
                        "{animation:?} loaded={loaded} holding={holding}"
                    );
                }
            }
        }
    }

    #[test]
    fn bedrock_flags_invariants_across_all_input_combinations() {
        // Production `PoseState::apply_use` broadcasts these
        // flags verbatim in SetActorData, for whichever
        // (crossbow_loaded, holding_item) pair the caller
        // passes; pin the invariants over the whole input
        // space, not just the held-item row: BLOCKING is
        // Block-only, `crossbow_loaded` moves only Crossbow,
        // and no animation raises a flag while posing Empty
        // (a flag with the idle pose would show a held-use
        // pose for an empty hand).
        use crate::arm_pose::ArmPose;
        for animation in UseAnimation::ALL {
            for crossbow_loaded in [false, true] {
                for holding_item in [false, true] {
                    let pose = animation
                        .bedrock_arm_pose(crossbow_loaded, holding_item);
                    let (using_item, blocking) = animation
                        .bedrock_flags(crossbow_loaded, holding_item);
                    assert_eq!(
                        blocking,
                        holding_item
                            && animation == UseAnimation::Block,
                        "{animation:?} loaded={crossbow_loaded} \
                         holding={holding_item}"
                    );
                    if pose == ArmPose::Empty {
                        assert!(
                            !using_item && !blocking,
                            "{animation:?} poses Empty but raises a flag"
                        );
                    }
                    if animation != UseAnimation::Crossbow {
                        assert_eq!(
                            pose,
                            animation.bedrock_arm_pose(false, holding_item),
                            "{animation:?} must ignore crossbow_loaded"
                        );
                        assert_eq!(
                            (using_item, blocking),
                            animation.bedrock_flags(false, holding_item),
                            "{animation:?} flags must ignore crossbow_loaded"
                        );
                    }
                }
            }
        }
        // Spear is reachable in production (kinetic-weapon
        // timing) despite having no Bedrock spear item: with
        // the item held it raises USING_ITEM in either
        // crossbow state, never BLOCKING; empty-handed it
        // raises nothing like every other animation.
        for crossbow_loaded in [false, true] {
            assert_eq!(
                UseAnimation::Spear
                    .bedrock_flags(crossbow_loaded, true),
                (true, false)
            );
            assert_eq!(
                UseAnimation::Spear
                    .bedrock_flags(crossbow_loaded, false),
                (false, false)
            );
        }
    }

    #[test]
    fn from_name_utf16_packed_keys_agree_with_the_byte_lookup() {
        // Regression: the UTF-16 lookup used to rescan its
        // buffered candidate byte by byte against every
        // same-length spelling (nine compares for
        // `toot_horn` alone, after already pulling all nine
        // units). It now compares one packed key against
        // the derived `NAME_KEYS_BY_LENGTH`; pin that the packing
        // changed no verdict against the UTF-8 byte lookup,
        // especially where a packing bug would hide: the
        // ninth byte (`toot_horx` shares the packed `u64`
        // with `toot_horn` and differs only there), the
        // eighth byte (`crossbox`/`spyglasx`), zero padding
        // past a short spelling (`eat` must not match a
        // longer candidate sharing its bytes, and the
        // eight-byte prefix `toot_hor` is no spelling), and
        // a too-short candidate from an iterator whose
        // bounds did not already reject it.
        for animation in UseAnimation::ALL {
            assert_eq!(
                UseAnimation::from_name_utf16(
                    animation.name().encode_utf16()
                ),
                Some(animation),
                "{animation:?}"
            );
        }
        for unknown in [
            "toot_horx",
            "toot_hor",
            "crossbox",
            "spyglasx",
            "eats",
            "nonx",
            "speax",
            "bundlx",
            "ea",
            "e",
            "",
        ] {
            assert_eq!(
                UseAnimation::from_name_utf16(unknown.encode_utf16()),
                None,
                "{unknown:?}"
            );
            assert_eq!(
                UseAnimation::from_name_utf16(unknown.encode_utf16()),
                UseAnimation::from_name(unknown),
                "{unknown:?} encodings disagree"
            );
        }
        // No size hint at all (`from_fn` reports
        // `(0, None)`), so the too-short rejection happens
        // after buffering, not from `size_hint`.
        for short in ["ea", ""] {
            let mut units = short.encode_utf16();
            assert_eq!(
                UseAnimation::from_name_utf16(std::iter::from_fn(
                    move || units.next()
                )),
                None,
                "{short:?}"
            );
        }
    }

    #[test]
    fn from_name_utf16_rejects_an_unstarted_name_after_one_pull() {
        // Regression: a candidate whose first unit starts
        // no spelling was buffered in full (up to
        // `MAX_NAME_LEN` pulls, each a UTF-8 decode /
        // UTF-16 encode step on the production
        // `encode_utf16` path in horizon-items'
        // `animation_name`) before the packed-key scan
        // rejected it, even though that first unit alone
        // already proved no match. It must now be rejected
        // after exactly one pull, while a candidate
        // starting with a real spelling's first byte is
        // not pruned there (no over-pruning: `bogus`
        // shares `bow`/`block`'s `b` and passes `o` at
        // position 1 before its position-2 `g` rejects it,
        // and `bunde`, whose every byte occurs at its
        // position, is still pulled in full) and every
        // spelling still decodes pulling only its own
        // units.
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counting<I> {
            inner: I,
            pulls: Rc<Cell<usize>>,
        }
        impl<I: Iterator<Item = u16>> Iterator for Counting<I> {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                self.pulls.set(self.pulls.get() + 1);
                self.inner.next()
            }
            // Unknown bounds, so neither the size-hint
            // rejection nor the pull cap can be what stops
            // the pulls early.
            fn size_hint(&self) -> (usize, Option<usize>) {
                (0, None)
            }
        }
        fn counting<I: Iterator<Item = u16>>(
            inner: I,
        ) -> (Counting<I>, Rc<Cell<usize>>) {
            let pulls = Rc::new(Cell::new(0));
            (
                Counting {
                    inner,
                    pulls: Rc::clone(&pulls),
                },
                pulls,
            )
        }
        for unstarted in [
            "quantum",
            "zebra_crossing",
            "Eat",
            "_eat",
            "9eat",
        ] {
            let (iter, pulls) = counting(unstarted.encode_utf16());
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{unstarted:?}"
            );
            assert_eq!(pulls.get(), 1, "{unstarted:?} over-pulled");
        }
        // A real first byte is not pruned there: `bogus`
        // is pulled past `b`/`o` and rejected only at its
        // position-2 `g`, while `bunde` (every byte spelled
        // at its position) is pulled in full, plus its
        // terminating `None`, bounds being unknown, before
        // the key scan rejects it.
        let (iter, pulls) = counting("bogus".encode_utf16());
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 3);
        let (iter, pulls) = counting("bunde".encode_utf16());
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 6);
        // Every spelling's first byte passes the mask.
        for animation in UseAnimation::ALL {
            let (iter, pulls) =
                counting(animation.name().encode_utf16());
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                Some(animation),
                "{animation:?}"
            );
            assert_eq!(pulls.get(), animation.name().len() + 1);
        }
        // Empty still answers after its one `None` pull.
        let (iter, pulls) = counting("".encode_utf16());
        assert_eq!(UseAnimation::from_name_utf16(iter), None);
        assert_eq!(pulls.get(), 1);
    }

    #[test]
    fn first_byte_mask_window_matches_the_spelling_starts() {
        // Regression: the first-byte mask is a `u64` over the
        // `64..128` window (bit `byte - 64`), not a `u128`
        // over all of ASCII, so an off-by-the-window
        // derivation would silently reject a real spelling
        // (folded to `None` by production decoding in
        // horizon-items) or admit a first byte no spelling
        // starts with. Pin every ASCII byte's bit against
        // `NAMES`, and the window edges' verdicts: just
        // below (`?`), the window's first byte (`@`, starts
        // no spelling), just inside the top (DEL), and just
        // above it must all stay unknown, while every
        // spelling still decodes.
        for byte in 0..128u8 {
            let expected = UseAnimation::NAMES
                .iter()
                .any(|name| name.as_bytes()[0] == byte);
            let bit = byte >= 64
                && (UseAnimation::SPELLING_BYTE_MASKS_BY_MAX_LEN
                    [UseAnimation::MAX_NAME_LEN][0]
                    >> (byte - 64))
                    & 1
                    == 1;
            assert_eq!(bit, expected, "byte {byte:#04x}");
        }
        for unknown in
            ["?eat", "@eat", "`eat", "\u{7f}eat", "\u{80}eat"]
        {
            assert_eq!(
                UseAnimation::from_name_utf16(unknown.encode_utf16()),
                None,
                "{unknown:?}"
            );
        }
        for animation in UseAnimation::ALL {
            assert_eq!(
                UseAnimation::from_name_utf16(
                    animation.name().encode_utf16()
                ),
                Some(animation),
                "{animation:?}"
            );
        }
    }

    #[test]
    fn from_name_utf16_rejects_an_unspelled_position_byte_at_its_pull() {
        // Regression: only the first unit was pruned by
        // position (the first-byte mask); a later unit was
        // tested against one any-position mask, so a
        // spelling byte at the wrong position (`bogus`'s
        // position-2 `g`, `toot_horr`'s position-8 `r`) was
        // buffered along with every unit after it (each a
        // UTF-8 decode / UTF-16 encode step on the
        // production `encode_utf16` path in horizon-items'
        // `animation_name`) before the packed-key scan
        // rejected the candidate, exactly like a byte no
        // spelling contains anywhere (digit, `-`, space,
        // uppercase, DEL, non-ASCII after a valid prefix).
        // Such a unit must now be rejected on its own pull,
        // while a candidate whose every byte occurs at its
        // position is still pulled in full (no over-pruning:
        // `eats`/`bunde` must reach the key scan) and every
        // spelling still decodes.
        // Pin the derived masks themselves against `NAMES`,
        // position by position, so an off-by-the-window or
        // off-by-one-position derivation cannot silently
        // reject a real spelling byte or admit an unspelled
        // one.
        for position in 0..UseAnimation::MAX_NAME_LEN {
            for byte in 0..128u8 {
                let expected = UseAnimation::NAMES.iter().any(|name| {
                    name.as_bytes().get(position) == Some(&byte)
                });
                let bit = byte >= 64
                    && (UseAnimation::SPELLING_BYTE_MASKS_BY_MAX_LEN
                        [UseAnimation::MAX_NAME_LEN][position]
                        >> (byte - 64))
                        & 1
                        == 1;
                assert_eq!(
                    bit, expected,
                    "position {position} byte {byte:#04x}"
                );
            }
        }
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counting<I> {
            inner: I,
            pulls: Rc<Cell<usize>>,
        }
        impl<I: Iterator<Item = u16>> Iterator for Counting<I> {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                self.pulls.set(self.pulls.get() + 1);
                self.inner.next()
            }
            // Unknown bounds, so neither the size-hint
            // rejection nor the pull cap can be what stops
            // the pulls early.
            fn size_hint(&self) -> (usize, Option<usize>) {
                (0, None)
            }
        }
        fn counting<I: Iterator<Item = u16>>(
            inner: I,
        ) -> (Counting<I>, Rc<Cell<usize>>) {
            let pulls = Rc::new(Cell::new(0));
            (
                Counting {
                    inner,
                    pulls: Rc::clone(&pulls),
                },
                pulls,
            )
        }
        // The unspelled byte's own pull is the last one:
        // nothing after it is pulled.
        for (candidate, pulls_at_reject) in [
            ("b9ow", 2),
            ("eat ", 4),
            ("toot-horn", 5),
            ("bow\u{7f}x", 4),
            ("eat\u{e9}more", 4),
            ("drinK", 5),
        ] {
            let (iter, pulls) = counting(candidate.encode_utf16());
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{candidate:?}"
            );
            assert_eq!(
                pulls.get(),
                pulls_at_reject,
                "{candidate:?} over-pulled"
            );
            assert_eq!(
                UseAnimation::from_name(candidate),
                None,
                "{candidate:?} encodings disagree"
            );
        }
        // A spelling byte at the wrong position rejects on
        // its own pull (`bogus` at its position-2 `g`,
        // `toot_horr` at its position-8 `r`, neither paying
        // for the units after it or the terminating
        // `None`); a candidate spelled at every position
        // is pulled in full (plus that `None`, bounds being
        // unknown) before the key scan rejects it.
        for (candidate, pulls_expected) in
            [("bogus", 3), ("toot_horr", 9), ("eats", 5), ("bunde", 6)]
        {
            let (iter, pulls) = counting(candidate.encode_utf16());
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{candidate:?}"
            );
            assert_eq!(
                pulls.get(),
                pulls_expected,
                "{candidate:?} pull count changed"
            );
        }
        // Every spelling's bytes pass their positions' masks.
        for animation in UseAnimation::ALL {
            let (iter, pulls) =
                counting(animation.name().encode_utf16());
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                Some(animation),
                "{animation:?}"
            );
            assert_eq!(pulls.get(), animation.name().len() + 1);
        }
    }

    #[test]
    fn from_name_utf16_sentinel_cap_and_mask_window_edges() {
        // Regression: the pull cap used to be an `Option`
        // re-tested through `is_none_or` on every pulled
        // unit, and each mask test spelled the `64..128`
        // window as a two-compare range test. The cap is
        // now a plain `usize` whose absent/overlong-bound
        // sentinel is `MAX_NAME_LEN + 1`, and each mask
        // test is one `wrapping_sub` offset compare. Pin
        // the boundaries either change could break: a
        // sentinel of `MAX_NAME_LEN` would truncate
        // `toot_horns` into a `toot_horn` decode, an
        // in-range cap must still stop at exactly its
        // bound, and units on both window edges (63, 64,
        // 127, 128) must still reject on their own pull,
        // first unit and later units alike.
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counting<I> {
            inner: I,
            pulls: Rc<Cell<usize>>,
            hint: (usize, Option<usize>),
        }
        impl<I: Iterator<Item = u16>> Iterator for Counting<I> {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                self.pulls.set(self.pulls.get() + 1);
                self.inner.next()
            }
            fn size_hint(&self) -> (usize, Option<usize>) {
                self.hint
            }
        }
        fn counting<I: Iterator<Item = u16>>(
            inner: I,
            hint: (usize, Option<usize>),
        ) -> (Counting<I>, Rc<Cell<usize>>) {
            let pulls = Rc::new(Cell::new(0));
            (
                Counting {
                    inner,
                    pulls: Rc::clone(&pulls),
                    hint,
                },
                pulls,
            )
        }
        // Sentinel cap (absent or overlong upper bound):
        // the longest spelling still needs its terminating
        // `None` pull, and one unit past it still rejects
        // instead of truncating into that spelling.
        for hint in [(0, None), (0, Some(100))] {
            let (iter, pulls) =
                counting("toot_horn".encode_utf16(), hint);
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                Some(UseAnimation::TootHorn),
                "hint {hint:?}"
            );
            assert_eq!(pulls.get(), 10, "hint {hint:?}");
            let (iter, pulls) =
                counting("toot_horns".encode_utf16(), hint);
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "hint {hint:?}"
            );
            assert_eq!(pulls.get(), 10, "hint {hint:?}");
        }
        // In-range caps stop at exactly their bound: no
        // terminating `None` pull at the longest spelling,
        // none below it either.
        for (candidate, hint, expected, pulls_expected) in [
            (
                "toot_horn",
                (0, Some(9)),
                Some(UseAnimation::TootHorn),
                9,
            ),
            ("toot_horx", (0, Some(9)), None, 9),
            ("eat", (0, Some(3)), Some(UseAnimation::Eat), 3),
        ] {
            let (iter, pulls) =
                counting(candidate.encode_utf16(), hint);
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                expected,
                "{candidate:?}"
            );
            assert_eq!(pulls.get(), pulls_expected, "{candidate:?}");
        }
        // Window edges as the first unit: rejected after
        // exactly one pull, bounds unknown so no earlier
        // rejection can be what stops them.
        for unstarted in ["?eat", "@eat", "\u{7f}eat", "\u{80}eat"] {
            let (iter, pulls) =
                counting(unstarted.encode_utf16(), (0, None));
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{unstarted:?}"
            );
            assert_eq!(pulls.get(), 1, "{unstarted:?} over-pulled");
        }
        // Window edges as a later unit: rejected on that
        // unit's own pull, nothing after it pulled.
        for (candidate, pulls_at_reject) in
            [("e?t", 2), ("e@t", 2), ("ea\u{7f}", 3), ("ea\u{80}", 3)]
        {
            let (iter, pulls) =
                counting(candidate.encode_utf16(), (0, None));
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{candidate:?}"
            );
            assert_eq!(
                pulls.get(),
                pulls_at_reject,
                "{candidate:?} over-pulled"
            );
        }
    }

    #[test]
    fn from_name_utf16_past_longest_spelling_pulls_exactly_once() {
        // Regression: the buffering loop tested
        // `len == MAX_NAME_LEN` on every pulled unit; it now
        // caps the loop at the buffer once and pulls the one
        // unit past the longest spelling after the loop.
        // Pin that hoist's pull counts with unknown bounds
        // (`from_fn` reports `(0, None)`, so the sentinel
        // cap applies): the longest spelling pays exactly
        // its terminating `None` pull, and any unit past it
        // — spelling byte, unspelled byte, or a whole suffix
        // — rejects on that single extra pull, never
        // pulling further into the suffix.
        use std::cell::Cell;
        for (candidate, expected) in [
            ("toot_horn", Some(UseAnimation::TootHorn)),
            ("toot_horns", None),
            ("toot_horn9", None),
            ("toot_hornsextra", None),
        ] {
            let pulls = Cell::new(0);
            let mut units = candidate.encode_utf16();
            let decoded =
                UseAnimation::from_name_utf16(std::iter::from_fn(
                    || {
                        pulls.set(pulls.get() + 1);
                        units.next()
                    },
                ));
            assert_eq!(decoded, expected, "{candidate:?}");
            assert_eq!(
                pulls.get(),
                UseAnimation::MAX_NAME_LEN + 1,
                "{candidate:?} pull count changed"
            );
        }
    }

    #[test]
    fn name_keys_are_position_aligned_with_the_length_order() {
        // Regression: the packed keys used to be stored in
        // declaration order while the UTF-16 scan walks a
        // length range by position, so every candidate paid
        // a dependent `NAME_INDICES_BY_LENGTH[position]`
        // load feeding its key load. The keys are now
        // position-aligned with that order and the variant
        // index is recovered only on a match; pin the
        // alignment against an independently recomputed
        // packing of each position's spelling (a key left
        // in declaration order would decode a same-length
        // neighbour instead of its own variant, silently
        // changing production decoding in horizon-items),
        // that each length group's keys are exactly its
        // spellings' keys with no duplicate, and that every
        // spelling still decodes to itself in both
        // encodings while same-length near misses that
        // share a packed prefix stay unknown.
        fn packed(name: &str) -> (u64, u8) {
            let bytes = name.as_bytes();
            let mut buffer = [0u8; 9];
            buffer[..bytes.len()].copy_from_slice(bytes);
            let [b0, b1, b2, b3, b4, b5, b6, b7, ninth] = buffer;
            (
                u64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7]),
                ninth,
            )
        }
        for (position, &index) in UseAnimation::NAME_INDICES_BY_LENGTH
            .iter()
            .enumerate()
        {
            assert_eq!(
                UseAnimation::NAME_KEYS_BY_LENGTH[position],
                packed(UseAnimation::NAMES[index]),
                "position {position} key is not {index}'s spelling"
            );
        }
        for len in 0..=UseAnimation::MAX_NAME_LEN {
            let (start, end) =
                UseAnimation::NAME_RANGES_BY_LENGTH[len];
            let group = &UseAnimation::NAME_KEYS_BY_LENGTH[start..end];
            for (offset, key) in group.iter().enumerate() {
                assert!(
                    !group[..offset].contains(key),
                    "len {len} group holds a duplicate key"
                );
            }
            for name in UseAnimation::NAMES
                .iter()
                .filter(|name| name.len() == len)
            {
                assert!(
                    group.contains(&packed(name)),
                    "len {len} group is missing {name:?}'s key"
                );
            }
        }
        for animation in UseAnimation::ALL {
            assert_eq!(
                UseAnimation::from_name_utf16(
                    animation.name().encode_utf16()
                ),
                Some(animation),
                "{animation:?} decoded to a same-length neighbour"
            );
            assert_eq!(
                UseAnimation::from_name(animation.name()),
                Some(animation),
                "{animation:?}"
            );
        }
        // Same-length neighbours in the largest (five-byte)
        // group and the ninth-byte spelling: a misaligned
        // key would surface here as a wrong-variant decode.
        for near_miss in ["drinx", "blocx", "brusx", "speax", "toot_horx"]
        {
            assert_eq!(
                UseAnimation::from_name_utf16(
                    near_miss.encode_utf16()
                ),
                None,
                "{near_miss:?}"
            );
        }
    }

    #[test]
    fn from_name_utf16_upper_bound_prunes_longer_spellings_bytes() {
        // Regression: the position masks were length-blind,
        // so a bounded candidate whose unit occurs at that
        // position only in a longer spelling was buffered in
        // full before the packed-key scan rejected it, even
        // though its `size_hint` upper bound (the production
        // `encode_utf16` byte length) already proved no
        // spelling that long could match: `bundl`/`cross`/
        // `spyga`/`toot_` each paid all five pulls. The mask
        // row the bound selects must reject each on the pull
        // that proves it, while an unbounded iterator (the
        // longest row, the former masks) pulls exactly as
        // before and every spelling still decodes under its
        // own bound (no over-pruning). Pin the derived rows
        // against `NAMES`, row by row, so an off-by-one
        // length in the derivation cannot silently reject a
        // real spelling byte or admit a longer spelling's.
        for max_len in 0..=UseAnimation::MAX_NAME_LEN {
            for position in 0..UseAnimation::MAX_NAME_LEN {
                for byte in 0..128u8 {
                    let expected =
                        UseAnimation::NAMES.iter().any(|name| {
                            name.len() <= max_len
                                && name.as_bytes().get(position)
                                    == Some(&byte)
                        });
                    let bit = byte >= 64
                        && (UseAnimation::SPELLING_BYTE_MASKS_BY_MAX_LEN
                            [max_len][position]
                            >> (byte - 64))
                            & 1
                            == 1;
                    assert_eq!(
                        bit, expected,
                        "max_len {max_len} position {position} \
                         byte {byte:#04x}"
                    );
                }
            }
        }
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counting<I> {
            inner: I,
            pulls: Rc<Cell<usize>>,
            hint: (usize, Option<usize>),
        }
        impl<I: Iterator<Item = u16>> Iterator for Counting<I> {
            type Item = u16;
            fn next(&mut self) -> Option<u16> {
                self.pulls.set(self.pulls.get() + 1);
                self.inner.next()
            }
            fn size_hint(&self) -> (usize, Option<usize>) {
                self.hint
            }
        }
        fn counting<I: Iterator<Item = u16>>(
            inner: I,
            hint: (usize, Option<usize>),
        ) -> (Counting<I>, Rc<Cell<usize>>) {
            let pulls = Rc::new(Cell::new(0));
            (
                Counting {
                    inner,
                    pulls: Rc::clone(&pulls),
                    hint,
                },
                pulls,
            )
        }
        // Production shape (`encode_utf16`, upper bound =
        // byte length): the proving pull is the last one.
        for (candidate, pulls_at_reject) in
            [("bundl", 2), ("cross", 1), ("spyga", 3), ("toot_", 1)]
        {
            let hint = candidate.encode_utf16().size_hint();
            assert_eq!(
                hint.1,
                Some(candidate.len()),
                "{candidate:?} premise: upper bound"
            );
            let (iter, pulls) =
                counting(candidate.encode_utf16(), hint);
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{candidate:?}"
            );
            assert_eq!(
                pulls.get(),
                pulls_at_reject,
                "{candidate:?} over-pulled"
            );
            assert_eq!(
                UseAnimation::from_name(candidate),
                None,
                "{candidate:?} encodings disagree"
            );
        }
        // No upper bound: the longest row is the former
        // length-blind masks, so these pull in full (plus
        // the terminating `None`) exactly as before.
        for candidate in ["bundl", "cross"] {
            let (iter, pulls) =
                counting(candidate.encode_utf16(), (0, None));
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                None,
                "{candidate:?}"
            );
            assert_eq!(
                pulls.get(),
                candidate.len() + 1,
                "{candidate:?} pull count changed"
            );
        }
        // Every spelling's bytes pass the row its own
        // length selects, pulling only its own units.
        for animation in UseAnimation::ALL {
            let hint = animation.name().encode_utf16().size_hint();
            let (iter, pulls) =
                counting(animation.name().encode_utf16(), hint);
            assert_eq!(
                UseAnimation::from_name_utf16(iter),
                Some(animation),
                "{animation:?}"
            );
            assert_eq!(
                pulls.get(),
                animation.name().len(),
                "{animation:?}"
            );
        }
    }
}

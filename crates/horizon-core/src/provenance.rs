//! Portable item provenance identity and the opt-in disk codec scope.
//!
//! Production surface (the only items with production callers in
//! `src/`+`crates/`, verified by grep): [`StackId`] with
//! [`StackId::NONE`]/[`StackId::from_raw`]/[`StackId::raw`]/
//! [`StackId::is_tracked`] (bundle identity tags in `src/items.rs`, whose
//! `adopt_horizon` maps Horizon's resulting contents back to the Bedrock
//! originals by that tag — the live output effect — plus origin/nested
//! ids carried through `horizon-gameplay`'s `api_values` conversion and
//! `horizon-mod-vocab`), [`STACK_ID_NBT_KEY`], and [`in_disk_codec`]
//! (item NBT in `horizon-items`, block-entity NBT in
//! `horizon-client-core`). No production path enters the disk scope
//! (`with_disk_codec`/`maybe_disk_codec` exist only under
//! `test`/`test-support`, absent from production builds,
//! compile-enforced), so those readers always see the
//! scope off outside tests and stack ids are stripped, not persisted or
//! restored, on production paths. That must stay so until a real minting
//! ledger exists: the production [`StackId`] values today are transient
//! identity tags (bundle slot indices `1..=n` and `u64::MAX` for the
//! offered stack), and entering the disk scope on a Bedrock save path
//! would persist those transient tags as `horizon:stack_id` and leak
//! them toward clients. This identity is also distinct from the Bedrock
//! wire/container `stack_id` (`i64`) used by the root server; the two
//! must not be conflated. No duplicate of this identity/scope exists
//! elsewhere in the tree (grep: one `StackId`, one `horizon:stack_id`
//! owner); `horizon-items`' `encode_stack_id` open-codes `raw() as i64`
//! instead of the test-only `to_nbt_long` here. The one neighbouring
//! encoder, `horizon-mod-vocab`'s `to_saved_nbt`, writes a distinct
//! `horizon:provenance` `LongArray` (origin+nested) for mod storage,
//! has no caller in `src/`+`crates/` (grep), and is not this key/scope.
//!
//! Everything below the disk scope — the `Location`/`Held`/`Transaction`/
//! `Census`/`Policy`/`Verdict`/`Sink`/`Loader` ledger vocabulary — has
//! no production caller and no loader is registered, so it is gated
//! `#[cfg(any(test, feature = "test-support"))]`: absent from production
//! builds, compile-enforced, not live ledger behavior. Re-promote an
//! item only together with its real production caller. In that
//! vocabulary `dim` fields carry Bedrock dimension ids (0 = overworld,
//! 1 = nether, 2 = end; unvalidated), `menu` fields carry the Bedrock
//! container/window id (`u8`, as in `src/player.rs`), and
//! `Actor::Player::op` carries the Bedrock permission level.
#[cfg(any(test, feature = "test-support"))]
use std::cell::Cell;
use std::fmt;
use std::hash::{Hash, Hasher};
#[cfg(any(test, feature = "test-support"))]
use std::ops::Range;
#[cfg(any(test, feature = "test-support"))]
use std::path::Path;
#[cfg(any(test, feature = "test-support"))]
use std::sync::{Arc, OnceLock};

/// Slot sentinel meaning the block entity itself rather than one of its
/// inventory slots; see [`Location::block_self`]. Crate-private: no
/// caller outside this file names the sentinel (grep over the whole
/// tree), and external vocabulary users must go through
/// [`Location::is_block_self`] instead of open-coding the raw value.
#[cfg(any(test, feature = "test-support"))]
pub(crate) const BLOCK_SELF_SLOT: u16 = u16::MAX;

pub const STACK_ID_NBT_KEY: &str = "horizon:stack_id";

/// Opaque provenance identity attached to a stack. The instance/sequence
/// packing exists only in the `test`/`test-support` minting path
/// (`StackId::new`, absent from production builds); production values are
/// transient tags built with [`StackId::from_raw`] (see module docs), so
/// production code must not decode instance/sequence fields from them.
/// Stack value equality and hashing ignore this metadata entirely (every
/// pair compares equal and hashes the same), so a `StackId` is never a
/// sound identity key by itself: key on [`StackId::raw`] in production
/// (`same_id` is likewise `test`/`test-support` only).
#[derive(Clone, Copy, Default)]
#[repr(transparent)]
pub struct StackId(u64);

impl StackId {
    // Packing constants serve only the test/test-support minting and
    // unpacking methods below; gated with them.
    #[cfg(any(test, feature = "test-support"))]
    const SEQ_BITS: u32 = 52;
    #[cfg(any(test, feature = "test-support"))]
    const SEQ_MASK: u64 = (1 << Self::SEQ_BITS) - 1;
    #[cfg(any(test, feature = "test-support"))]
    const INSTANCE_BITS: u32 = 64 - Self::SEQ_BITS;
    #[cfg(any(test, feature = "test-support"))]
    const INSTANCE_MASK: u64 = (1 << Self::INSTANCE_BITS) - 1;

    /// Sentinel for a stack without a provenance identity.
    pub const NONE: Self = Self(0);

    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// Packs the low 12 bits of `instance` and the low 52 bits of `seq`;
    /// higher bits of either argument are discarded, so instances must be
    /// allocated below 4096 to stay distinct. `new(0, 0)` is [`Self::NONE`]
    /// (untracked); any other combination is tracked.
    // Only under `test`/`test-support` (external test callers in
    // `horizon-items`, whose dev-dependency enables `test-support`);
    // no production caller mints ids yet, so absent in production.
    #[cfg(any(test, feature = "test-support"))]
    pub const fn new(instance: u16, seq: u64) -> Self {
        Self(
            (((instance as u64) & Self::INSTANCE_MASK) << Self::SEQ_BITS)
                | (seq & Self::SEQ_MASK),
        )
    }

    /// The signed NBT `Long` payload this id is stored as on disk.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn to_nbt_long(self) -> i64 {
        self.0 as i64
    }

    /// Inverse of [`Self::to_nbt_long`].
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn from_nbt_long(raw: i64) -> Self {
        Self(raw as u64)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }

    pub const fn is_tracked(self) -> bool {
        self.0 != 0
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn instance(self) -> u16 {
        (self.0 >> Self::SEQ_BITS) as u16
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn seq(self) -> u64 {
        self.0 & Self::SEQ_MASK
    }

    // Test/test-support only, like `new`: production callers compare
    // `raw()` (bundle tags) or `is_tracked()`.
    #[cfg(any(test, feature = "test-support"))]
    pub const fn same_id(self, other: Self) -> bool {
        self.0 == other.0
    }
}

// `#[inline]`: non-generic cross-crate impls are not inlinable without
// LTO, and stack equality/hashing in the item crates calls these per
// stack; inlined, both collapse to nothing.
impl PartialEq for StackId {
    #[inline]
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for StackId {}
impl Hash for StackId {
    #[inline]
    fn hash<H: Hasher>(&self, _: &mut H) {}
}
impl fmt::Debug for StackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_tracked() {
            write!(f, "StackId({:#018x})", self.0)
        } else {
            f.write_str("StackId(0)")
        }
    }
}

// Gated with its only writers/readers below: in a production build
// no scope can be entered, so the depth cell itself does not exist.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static DISK_CODEC_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Enable provenance metadata for item codecs called synchronously in `f`.
/// Nested scopes and unwinding restore the caller's previous state.
/// Only under `test`/`test-support`, absent from production builds:
/// no production path may enter the scope until a real minting ledger
/// exists (see module docs), compile-enforced.
#[cfg(any(test, feature = "test-support"))]
pub fn with_disk_codec<R>(f: impl FnOnce() -> R) -> R {
    struct RestoreDepth<'a>(&'a Cell<u32>, u32);

    impl Drop for RestoreDepth<'_> {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }

    // `try_with`: during thread teardown the depth cell may already be
    // destroyed (e.g. a codec reached from another thread-local's drop).
    // Panicking there would abort the thread; running `f` unscoped keeps
    // the strip-ids default instead.
    let mut f = Some(f);
    match DISK_CODEC_DEPTH.try_with(|depth| {
        let previous = depth.get();
        // Saturate rather than wrap: a wrapped depth would read as "not in
        // a disk codec" inside the scope and silently strip stack ids.
        depth.set(previous.saturating_add(1));
        let _restore = RestoreDepth(depth, previous);
        f.take().expect("disk codec closure runs once")()
    }) {
        Ok(result) => result,
        // The closure never ran, so `f` is still present to run unscoped.
        Err(_) => f.take().expect("disk codec closure did not run")(),
    }
}

/// Enter the disk codec scope only when provenance is active for this
/// save/load. Copied from Horizon's host adapter
/// (`lan/provenance.rs::maybe_disk_codec`) and harmonized into the core
/// vocabulary so Bedrock save paths have one owner for the conditional
/// instead of open-coding `if active { with_disk_codec(f) } else { f() }`
/// at each caller. `active` must come from a real ledger being loaded:
/// passing `true` while production [`StackId`] values are still transient
/// tags would persist them (see module docs), so this is
/// test/test-support only until that ledger exists.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn maybe_disk_codec<R>(active: bool, f: impl FnOnce() -> R) -> R {
    if active {
        with_disk_codec(f)
    } else {
        f()
    }
}

// `#[inline]`: called per item/block-entity NBT encode/decode from
// other crates, where a non-generic fn is not inlinable without LTO.
#[cfg(any(test, feature = "test-support"))]
#[inline]
pub fn in_disk_codec() -> bool {
    // A destroyed depth cell (thread teardown) reads as "not in a disk
    // codec", matching the strip-ids default, rather than panicking.
    DISK_CODEC_DEPTH.try_with(|depth| depth.get() != 0).unwrap_or(false)
}

/// Production build: the scope cannot be entered at all
/// (`with_disk_codec`/`maybe_disk_codec` and the depth cell are
/// `test`/`test-support` only, see module docs), so the answer is
/// constantly `false`. Folding it here removes a thread-local probe
/// from every production item/block-entity NBT encode/decode, which
/// could only ever read the never-incremented depth. Promoting the
/// scope to production must remove this cfg together with the
/// writers gating -- and cannot silently forget: an ungated
/// `with_disk_codec` would fail to compile against the still-gated
/// depth cell above.
#[cfg(not(any(test, feature = "test-support")))]
#[inline]
pub const fn in_disk_codec() -> bool {
    false
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Location {
    PlayerSlot { player: u128, slot: u16 },
    EnderChest { player: u128, slot: u16 },
    Block { dim: u32, pos: [i32; 3], slot: u16 },
    Entity { uuid: u128, slot: u16 },
    Nested { within: StackId, index: u16 },
}

#[cfg(any(test, feature = "test-support"))]
impl Location {
    /// The block entity at `pos` itself, not one of its inventory slots.
    pub const fn block_self(dim: u32, pos: [i32; 3]) -> Self {
        Self::Block {
            dim,
            pos,
            slot: BLOCK_SELF_SLOT,
        }
    }

    pub const fn is_block_self(self) -> bool {
        matches!(
            self,
            Self::Block {
                slot: BLOCK_SELF_SLOT,
                ..
            }
        )
    }

    /// Inventory slot, or the nested index for [`Self::Nested`].
    pub const fn slot(self) -> u16 {
        match self {
            Self::PlayerSlot { slot, .. }
            | Self::EnderChest { slot, .. }
            | Self::Block { slot, .. }
            | Self::Entity { slot, .. } => slot,
            Self::Nested { index, .. } => index,
        }
    }

    pub fn same_slot(self, other: Self) -> bool {
        match (self, other) {
            (Self::PlayerSlot { player: a, slot: x }, Self::PlayerSlot { player: b, slot: y })
            | (Self::EnderChest { player: a, slot: x }, Self::EnderChest { player: b, slot: y })
            | (Self::Entity { uuid: a, slot: x }, Self::Entity { uuid: b, slot: y }) => {
                (a, x) == (b, y)
            }
            (
                Self::Block {
                    dim: a,
                    pos: p,
                    slot: x,
                },
                Self::Block {
                    dim: b,
                    pos: q,
                    slot: y,
                },
            ) => (a, p, x) == (b, q, y),
            (
                Self::Nested {
                    within: a,
                    index: x,
                },
                Self::Nested {
                    within: b,
                    index: y,
                },
            ) => a.is_tracked() && a.same_id(b) && x == y,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Place {
    Player(u128),
    Chunk { dim: u32, cx: i32, cz: i32 },
    EntityChunk { dim: u32, cx: i32, cz: i32 },
    Mod(&'static str),
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Pass {
    Load,
    Save,
    Unload,
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Actor {
    Player { uuid: u128, creative: bool, op: u8 },
    Server,
    Command { by: Option<u128> },
    Mod,
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Cause {
    Click { menu: u8, mode: u8 },
    CreativeSlot,
    Pickup,
    Drop,
    Command,
    ModWrite,
    Destroy(Destroy),
    Place,
    Tick,
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Destroy {
    Despawn,
    Burn,
    Void,
    Damage,
    Explosion,
    Used,
    Broke,
    Command,
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Origin {
    Kept,
    Fresh,
    CopyOf(StackId),
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum MintSource {
    Unattributed,
    Adopted,
    Creative,
    Command,
    Menu(u8),
    BlockBreak,
    Craft,
    Smelt,
    MobDrop,
    LootChest,
    Trade,
    Fishing,
    Copy,
    Mod,
}

#[cfg(any(test, feature = "test-support"))]
impl Origin {
    pub const fn is_kept(self) -> bool {
        matches!(self, Self::Kept)
    }

    pub const fn is_fresh(self) -> bool {
        matches!(self, Self::Fresh)
    }

    /// The stack this one was copied from, for [`Self::CopyOf`] of a tracked
    /// stack. Copying an untracked stack ([`StackId::NONE`]) has no source
    /// identity to trace, so it reports `None` like the other origins.
    pub const fn copied_from(self) -> Option<StackId> {
        match self {
            Self::CopyOf(id) if id.is_tracked() => Some(id),
            Self::CopyOf(_) | Self::Kept | Self::Fresh => None,
        }
    }
}

#[derive(Clone, Debug)]
#[cfg(any(test, feature = "test-support"))]
pub struct Held {
    pub at: Location,
    pub id: StackId,
    pub item: Arc<str>,
    pub count: u32,
    pub max: u32,
    pub origin: Origin,
}

#[cfg(any(test, feature = "test-support"))]
impl Held {
    pub const fn is_tracked(&self) -> bool {
        self.id.is_tracked()
    }

    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Count exceeds the stack's own maximum (`max == 0` means no maximum
    /// was recorded, so nothing is overfull).
    pub const fn is_overfull(&self) -> bool {
        self.max != 0 && self.count > self.max
    }
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub struct Transaction<'a> {
    pub tick: u64,
    pub actor: Actor,
    pub cause: Cause,
    pub closed: bool,
    pub player_view: Option<u128>,
    pub before: &'a [Held],
    pub after: &'a [Held],
    pub destroyed: &'a [Held],
    pub mint: MintSource,
}

#[cfg(any(test, feature = "test-support"))]
impl<'a> Transaction<'a> {
    pub fn new(tick: u64, actor: Actor, cause: Cause) -> Self {
        Self {
            tick,
            actor,
            cause,
            closed: false,
            player_view: None,
            before: &[],
            after: &[],
            destroyed: &[],
            mint: MintSource::Unattributed,
        }
    }
    pub fn closed(mut self, closed: bool) -> Self {
        self.closed = closed;
        self
    }

    /// The player whose complete inventory this view covers.
    pub fn player_view(mut self, player: u128) -> Self {
        self.player_view = Some(player);
        self
    }

    pub fn before(mut self, before: &'a [Held]) -> Self {
        self.before = before;
        self
    }

    pub fn after(mut self, after: &'a [Held]) -> Self {
        self.after = after;
        self
    }

    pub fn destroyed(mut self, destroyed: &'a [Held]) -> Self {
        self.destroyed = destroyed;
        self
    }

    pub fn mint(mut self, mint: MintSource) -> Self {
        self.mint = mint;
        self
    }

    /// Whether any before/after/destroyed entry carries identity `id`.
    /// Compares with [`StackId::same_id`], never value equality (which
    /// ignores identity by design). [`StackId::NONE`] is the absence of an
    /// identity, not a shared one, so it involves nothing: untracked
    /// entries must not all match each other through the sentinel.
    pub fn involves(&self, id: StackId) -> bool {
        id.is_tracked()
            && [self.before, self.after, self.destroyed]
                .into_iter()
                .flatten()
                .any(|held| held.id.same_id(id))
    }
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub struct Census<'a> {
    pub tick: u64,
    pub pass: Pass,
    pub place: Place,
    pub held: &'a [Held],
}

#[cfg(any(test, feature = "test-support"))]
impl<'a> Census<'a> {
    /// A census of `held` taken at `tick` during `pass` over `place`.
    /// (`Census` is `#[non_exhaustive]`, so without this constructor no
    /// caller outside this crate could ever build one for [`Sink::census`].)
    pub fn new(tick: u64, pass: Pass, place: Place, held: &'a [Held]) -> Self {
        Self {
            tick,
            pass,
            place,
            held,
        }
    }

    /// The held entry carrying identity `id`, if this census contains it.
    /// [`StackId::NONE`] never matches: it is the absence of an identity,
    /// so an untracked entry is not "the" entry for the sentinel.
    pub fn find(&self, id: StackId) -> Option<&'a Held> {
        if !id.is_tracked() {
            return None;
        }
        self.held.iter().find(|held| held.id.same_id(id))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub struct Policy {
    pub track_stackables: bool,
    pub tracked: Arc<[Arc<str>]>,
    pub watched: Arc<[Arc<str>]>,
    pub quarantine: bool,
    pub mint_items: Arc<[Arc<str>]>,
}

#[cfg(any(test, feature = "test-support"))]
impl Policy {
    /// Bedrock harmonization of Horizon's exact id match: Bedrock item
    /// names in this tree are spelled both bare (`diamond`) and
    /// namespaced (`minecraft:diamond`), and Bedrock identifiers are
    /// case-insensitive, so an operator list entry in either spelling
    /// or case must match a stack in the other — Horizon's exact
    /// `contains` silently never matched a bare entry against the
    /// namespaced stack ids its adapter reports. Only the vanilla
    /// namespace is folded: a foreign-namespace entry (`mod:diamond`)
    /// still matches only that exact id, never the vanilla item of the
    /// same short name. A malformed id (empty, empty namespace/path,
    /// a second `:`, or any character outside the identifier charset
    /// owned by [`crate::identifier`] — whitespace/control, punctuation
    /// such as `!`, a `/` in the namespace, the lone `..` namespace,
    /// non-ASCII) is no item and canonicalizes to `None`, so a stray
    /// malformed list entry cannot match a malformed stack id (e.g.
    /// `:` matching `:` or `diamond!` matching itself). Degenerate
    /// segment spellings the Bedrock registry gate
    /// (`Identifier::parse_namespaced`) refuses — an empty or
    /// trailing-dot path segment (`minecraft:a//b`, `minecraft:..`,
    /// `minecraft:stone.`), a trailing-dot namespace
    /// (`mod.:diamond`), a Windows device stem in the namespace or
    /// any path segment (`aux.mod:diamond`, `minecraft:con`, bare
    /// `con`), or a namespace/path segment over 255 bytes — are
    /// likewise no item: no Bedrock registry resolves them, so they
    /// must not track or list-match.
    ///
    /// The returned flag is whether the canonical form still carries
    /// a foreign namespace's `:` (bare and vanilla-stripped forms
    /// never do: a second `:` after the stripped prefix is refused
    /// below), which the validation pass already knows; returning it
    /// spares list matching a rescan of the item for that colon.
    fn canonical(item: &str) -> Option<(&str, bool)> {
        // A stripped vanilla prefix leaves a bare path: any remaining
        // `:` is a second namespace (`minecraft:mod:diamond`,
        // `minecraft:minecraft:diamond`), which is malformed — it must
        // not canonicalize onto the foreign/vanilla id after it.
        // Colon-at-9 prefilter before the prefix scan: only an id
        // whose byte 9 is `:` can carry the 10-byte vanilla prefix, so
        // bare and foreign ids (the ordinary lookup) skip the
        // case-insensitive prefix comparison entirely. A `:` there is
        // ASCII, so slicing at 10 is always a char boundary.
        let (item, vanilla) = match item.as_bytes().get(9) {
            Some(b':')
                if item[.."minecraft:".len()].eq_ignore_ascii_case("minecraft:") =>
            {
                (&item["minecraft:".len()..], true)
            }
            _ => (item, false),
        };
        // One byte pass instead of scanning for uppercase, allocating
        // a lowercased copy of any mixed-case id, and then rescanning
        // it in `is_valid_namespace`/`is_valid_path`/`split_once`/
        // `split('/')` on every lookup. The charset stays owned by
        // `identifier`: each non-separator byte is judged by its
        // byte surface after ASCII case folding (non-ASCII bytes pass
        // through unchanged and are refused), which is exactly the
        // namespace charset plus `/` — and a `/` before the `:`
        // is refused at the `:` below, so the namespace never gains
        // the one path byte its charset excludes. Segments close at
        // each `:`/`/` and at the end, where the same
        // degenerate-segment gate as `Identifier::parse_namespaced`
        // runs on that segment alone: no empty or trailing-dot
        // segment (which also refuses an empty namespace/path and
        // dot-only segments like `..`), no segment over the
        // 255-byte component limit, and no Windows device stem
        // (the device table stays owned by `level_id`, whose check
        // already folds case, so it judges the segment as written).
        // A second `:` — or any `:` after a stripped vanilla
        // prefix — is malformed, as before.
        //
        // The device check is prefiltered in O(1) instead of paying
        // `is_windows_device_name`'s path-resolution rescans (last
        // separator, dots/spaces, stem) for every segment of every
        // lookup: a segment reaching `degenerate` has already passed
        // the identifier charset byte by byte (its bytes were all
        // visited before the separator or end that closed it), and
        // in that charset only a 3- or 4-byte stem can spell a
        // device name — every longer device stem needs a `$` or a
        // superscript digit, both refused by the charset above.
        // A 3/4-byte stem is exactly a segment of length 3/4 or one
        // whose byte 3/4 is the `.` ending the stem, so any other
        // segment (the ordinary `diamond_sword`, `stone`, `emerald`)
        // skips the device check entirely; segments that pass the
        // prefilter are still judged by `level_id` alone, so no
        // device name is restated here.
        let degenerate = |segment: &str| {
            let bytes = segment.as_bytes();
            segment.is_empty()
                || segment.ends_with('.')
                || segment.len() > 255
                || ((matches!(bytes.len(), 3 | 4)
                    || bytes.get(3) == Some(&b'.')
                    || bytes.get(4) == Some(&b'.'))
                    && crate::level_id::is_windows_device_name(segment))
        };
        let mut colon = false;
        let mut slash_before_colon = false;
        let mut segment_start = 0;
        for (index, &byte) in item.as_bytes().iter().enumerate() {
            match byte {
                b':' => {
                    if vanilla
                        || colon
                        || slash_before_colon
                        || degenerate(&item[segment_start..index])
                    {
                        return None;
                    }
                    colon = true;
                    segment_start = index + 1;
                }
                b'/' => {
                    if degenerate(&item[segment_start..index]) {
                        return None;
                    }
                    slash_before_colon |= !colon;
                    segment_start = index + 1;
                }
                _ if crate::identifier::Identifier::is_allowed_in_identifier_byte(
                    byte.to_ascii_lowercase(),
                ) => {}
                _ => return None,
            }
        }
        if degenerate(&item[segment_start..]) {
            return None;
        }
        Some((item, colon))
    }

    fn listed(list: &[Arc<str>], item: &str) -> bool {
        // An empty list lists nothing, whatever the item: skip the
        // canonical validation pass (the ordinary default-policy
        // lookup) instead of validating an id no entry can match.
        // Verdict-identical: a malformed item already returned
        // `false`, and a valid one matched no entry of an empty list.
        if list.is_empty() {
            return false;
        }
        let Some((item, has_colon)) = Self::canonical(item) else {
            return false;
        };
        Self::listed_canonical(list, item, has_colon)
    }

    /// `listed` for an item already run through [`Self::canonical`], so
    /// callers that canonicalized for their own checks (see
    /// [`Self::tracks`]) do not pay for a second validation pass.
    /// `has_colon` is that call's foreign-namespace flag for `item`.
    fn listed_canonical(list: &[Arc<str>], item: &str, has_colon: bool) -> bool {
        list.iter().any(|entry| {
            let entry: &str = entry;
            // Length dispatch: canonicalizing an entry only ever
            // strips a vanilla `minecraft:` prefix, so only an entry
            // of the item's length, or that length plus the prefix,
            // can match it; every other entry is skipped on length
            // alone. The two lengths also decide the prefix scan:
            // an equal-length entry that carried the prefix would
            // strip to ten bytes shorter than the item and could
            // not match, and its full form cannot equal the item
            // either — a canonical item never carries the vanilla
            // prefix (`canonical` strips it, and a second `:` in
            // the remainder is refused) — so equal-length entries
            // compare directly, with no byte-9 probe or prefix
            // scan. Only a prefix-length-longer entry can match
            // through the fold, and only if it really carries the
            // prefix; a longer foreign entry is refused by the
            // prefix checks below, without a length-mismatched
            // compare against the item.
            if entry.len() == item.len() {
                return entry.eq_ignore_ascii_case(item);
            }
            if entry.len() != item.len() + "minecraft:".len() {
                return false;
            }
            // A foreign item can never match through this branch:
            // the only length-changing fold strips a vanilla prefix,
            // and a vanilla entry whose stripped form equalled the
            // foreign item (`minecraft:mod:diamond` against
            // `mod:diamond`) is the malformed second-`:` shape
            // `canonical` refuses, while every other longer entry
            // canonicalizes to a different length than the item.
            // Refusing on the flag `canonical` already computed
            // skips the prefix scan and the stripped compare (and
            // the `item.contains(':')` rescan this used to end
            // with) for every such entry, verdict-identical.
            if has_colon {
                return false;
            }
            // Same colon-at-9 prefilter as `canonical`: an entry
            // without `:` at byte 9 cannot carry the vanilla prefix.
            // A `:` there is ASCII, so slicing at the prefix length
            // is always a char boundary. The stripped name is
            // compared before the full prefix: this branch exists
            // for vanilla-prefixed entries, and for those a name
            // mismatch (the ordinary list miss) now refuses on the
            // name alone instead of first scanning all ten prefix
            // bytes that are known to match; a match still pays
            // both compares, in the other order. The prefix's first
            // byte is hoisted ahead of the name so a foreign
            // nine-letter namespace not starting with `m` still
            // refuses before the name compare; only an `m`-initial
            // one carrying the same short name pays the name compare
            // before the prefix refusal, and it could never match a
            // bare query either way. Conjunction reorder only:
            // verdict-identical.
            if entry.as_bytes().get(9) != Some(&b':')
                || !entry
                    .as_bytes()
                    .first()
                    .is_some_and(|byte| byte.eq_ignore_ascii_case(&b'm'))
                || !entry["minecraft:".len()..].eq_ignore_ascii_case(item)
            {
                return false;
            }
            // No `canonical(entry)` revalidation: that call returns
            // exactly the stripped entry when it is valid, and
            // `item` is already canonical-valid, so the stripped
            // entry equalling `item` modulo case (checked above)
            // makes their lowercased forms equal and every charset/
            // segment/device check `canonical` would run on the
            // entry has the same outcome it had on the item — the
            // same `valid_path` the item passed as a bare or
            // vanilla-stripped path. (The one exception, a vanilla
            // entry whose stripped form is a foreign id, never
            // reaches here: `has_colon` refused it above.) This
            // drops the per-entry uppercase scan, charset and
            // segment/device validation, and the lowercase allocation
            // an uppercase entry used to pay on every lookup. What
            // remains is the prefix itself.
            entry[.."minecraft:".len()].eq_ignore_ascii_case("minecraft:")
        })
    }

    /// Item id is explicitly listed for tracking.
    pub fn lists_tracked(&self, item: &str) -> bool {
        Self::listed(&self.tracked, item)
    }

    /// Item id is explicitly listed for watching.
    pub fn lists_watched(&self, item: &str) -> bool {
        Self::listed(&self.watched, item)
    }

    /// Item id is explicitly listed as a mint item.
    pub fn lists_mint_item(&self, item: &str) -> bool {
        Self::listed(&self.mint_items, item)
    }

    /// Whether a stack of `item` with maximum size `max` should carry a
    /// provenance identity. Horizon predicate, copied verbatim from its
    /// ledger view (`lan/provenance.rs`, both mint and census paths):
    /// `track_stackables || max == 1 || tracked.contains(item)` — despite
    /// the field name, `track_stackables` is Horizon's track-all switch
    /// (antidupe `Track::All`), so it tracks even when `max == 0` records
    /// no maximum; narrowing it to `max > 1` would silently drop identity
    /// for unknown-maximum stacks once the ledger is wired. The one
    /// Bedrock guard kept on top: a malformed/empty item id (or the
    /// vanilla air family — `air`/`cave_air`/`void_air`, bare or
    /// `minecraft:`-namespaced, in any case — which the rest of the
    /// tree treats as the empty stack; a foreign namespace's
    /// `cave_air` stays a real item) is no item and never tracks
    /// (Horizon callers filter air/empty before this predicate; a
    /// Bedrock census that reaches here unfiltered must not mint an
    /// identity for an empty slot).
    pub fn tracks(&self, item: &str, max: u32) -> bool {
        // No tracking route at all (not track-all, not a
        // non-stackable, nothing listed) tracks nothing, whatever
        // the item: skip the canonical validation pass instead of
        // validating an id whose verdict is already `false` —
        // malformed/air ids returned `false` through the guard
        // below, and a valid id fell through every disjunct. Any
        // live route still pays for (and is judged by) that guard.
        if !self.track_stackables && max != 1 && self.tracked.is_empty() {
            return false;
        }
        let Some((canonical, has_colon)) = Self::canonical(item) else {
            return false;
        };
        // Length dispatch instead of probing all three air names:
        // `air` is the only 3-byte member and `cave_air`/`void_air`
        // the only 8-byte ones, so every other canonical length
        // (the ordinary item) skips the case-insensitive compares
        // entirely. Verdict-identical: `eq_ignore_ascii_case`
        // already required equal lengths before comparing bytes.
        let is_air = match canonical.len() {
            3 => canonical.eq_ignore_ascii_case("air"),
            8 => {
                canonical.eq_ignore_ascii_case("cave_air")
                    || canonical.eq_ignore_ascii_case("void_air")
            }
            _ => false,
        };
        !is_air
            && (self.track_stackables
                || max == 1
                || Self::listed_canonical(&self.tracked, canonical, has_colon))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Verdict {
    Allow,
    Flag,
    Deny,
}

#[cfg(any(test, feature = "test-support"))]
impl Verdict {
    pub const fn is_allow(self) -> bool {
        matches!(self, Self::Allow)
    }

    pub const fn is_flag(self) -> bool {
        matches!(self, Self::Flag)
    }

    pub const fn is_deny(self) -> bool {
        matches!(self, Self::Deny)
    }

    /// The more severe of two verdicts (`Deny` > `Flag` > `Allow`), for
    /// combining checks within one sink.
    pub const fn worst(self, other: Self) -> Self {
        match (self, other) {
            (Self::Deny, _) | (_, Self::Deny) => Self::Deny,
            (Self::Flag, _) | (_, Self::Flag) => Self::Flag,
            (Self::Allow, Self::Allow) => Self::Allow,
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Flush {
    Periodic,
    Save,
    Shutdown,
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum AlertKind {
    Resurrection,
    LocationCollision,
    CountInflation,
    StorageDegraded,
    Velocity,
}

#[derive(Clone, Debug)]
#[cfg(any(test, feature = "test-support"))]
pub struct Alert {
    pub kind: AlertKind,
    pub tick: u64,
    pub id: StackId,
    pub item: Arc<str>,
    pub actor: Option<Actor>,
    pub detail: String,
    pub post_crash: bool,
}

#[derive(Clone, Debug)]
#[cfg(any(test, feature = "test-support"))]
pub struct Minted {
    pub tick: u64,
    pub id: StackId,
    pub item: Arc<str>,
    pub count: u32,
    pub source: MintSource,
    pub actor: Actor,
    pub at: Location,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Query {
    Status,
    Trace(StackId),
    Alerts { limit: usize },
    Quarantine(StackId),
    Release(StackId),
}

#[derive(Clone, Debug)]
#[cfg(any(test, feature = "test-support"))]
pub struct Report {
    pub lines: Vec<String>,
    pub done: bool,
}

#[cfg(any(test, feature = "test-support"))]
impl Report {
    /// A finished report carrying `lines`.
    pub fn done(lines: Vec<String>) -> Self {
        Self { lines, done: true }
    }

    /// No output yet; the query is still running.
    pub fn pending() -> Self {
        Self {
            lines: Vec::new(),
            done: false,
        }
    }
}

/// Ledger backend supplied through [`register_loader`]. The defaulted
/// methods below are honest no-ops for sinks that do not implement that
/// facet: `minted`/`reports`/`standing` drop their input, `query` answers
/// an empty finished report, and `live_at` always says no. A sink must
/// override any facet it claims to support.
#[cfg(any(test, feature = "test-support"))]
pub trait Sink: Send + Sync {
    fn policy(&self) -> Policy;
    fn reserve(&self, count: u32) -> Range<u64>;
    fn transaction(&self, t: &Transaction<'_>) -> Verdict;
    fn census(&self, c: &Census<'_>);
    /// A destination census after admitting the named player's saved RootVehicle.
    /// Imported stacks come from that file's vehicle tree, before join hooks.
    fn census_vehicle_restore(&self, c: &Census<'_>, _player: u128, _imported: &[Held]) {
        self.census(c);
    }
    fn alerts(&self, out: &mut Vec<Alert>);
    fn alert_level(&self) -> u8 {
        2
    }
    fn minted(&self, _m: &Minted) {}
    fn query(&self, _ticket: u64, _q: &Query) -> Report {
        Report::done(Vec::new())
    }
    /// Run an operator query with the server tick and its authenticated requester.
    fn query_as(&self, ticket: u64, query: &Query, _tick: u64, _actor: Actor) -> Report {
        self.query(ticket, query)
    }

    /// Whether the ledger has `id` live with `at` as its home. A sink that keeps no homes says
    /// no.
    fn live_at(&self, _id: StackId, _at: Location) -> bool {
        false
    }

    fn reports(&self, _out: &mut Vec<(u64, Report)>) {}
    /// Drain changes to the held-ID set. The first call supplies saved holds.
    fn standing(&self, _out: &mut Vec<(StackId, bool)>) {}
    fn flush(&self, why: Flush);
}

#[non_exhaustive]
#[cfg(any(test, feature = "test-support"))]
pub enum Loaded {
    Disabled,
    MissingLoader,
    Active(Arc<dyn Sink>),
    Error(String),
}

#[cfg(any(test, feature = "test-support"))]
pub type Loader = fn(server_toml: &str, world_dir: &Path) -> Loaded;

#[cfg(any(test, feature = "test-support"))]
static LOADER: OnceLock<Loader> = OnceLock::new();

/// Register the ledger loader. First registration wins for the life of the
/// process; a later call returns `false` and leaves the original in place,
/// so callers must check the result rather than assume theirs is active.
#[cfg(any(test, feature = "test-support"))]
pub fn register_loader(loader: Loader) -> bool {
    LOADER.set(loader).is_ok()
}

#[cfg(any(test, feature = "test-support"))]
pub fn has_loader() -> bool {
    LOADER.get().is_some()
}

/// Load the ledger through the registered loader, or
/// [`Loaded::MissingLoader`] when none was ever registered.
#[cfg(any(test, feature = "test-support"))]
pub fn load(server_toml: &str, world_dir: &Path) -> Loaded {
    LOADER.get().map_or(Loaded::MissingLoader, |loader| {
        loader(server_toml, world_dir)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::DefaultHasher;
    use std::panic::catch_unwind;

    #[test]
    fn stack_id_packs_identity_without_changing_value_equality_or_hash() {
        let id = StackId::new(0xabc, 0xd_1234_5678_9abc);
        assert_eq!(id.raw(), 0xabcd_1234_5678_9abc);
        assert_eq!(id.instance(), 0xabc);
        assert_eq!(id.seq(), 0xd_1234_5678_9abc);
        assert!(id.same_id(StackId::from_raw(0xabcd_1234_5678_9abc)));
        assert!(!id.same_id(StackId::NONE));
        assert!(id.is_tracked());
        assert!(!StackId::default().is_tracked());
        assert_eq!(id, StackId::NONE);
        let mut hasher = DefaultHasher::new();
        let before = hasher.finish();
        id.hash(&mut hasher);
        assert_eq!(hasher.finish(), before);
    }

    #[test]
    fn disk_codec_is_thread_local_and_restores_each_scope_on_unwind() {
        assert!(!in_disk_codec());
        with_disk_codec(|| {
            assert!(in_disk_codec());
            assert!(!std::thread::spawn(in_disk_codec).join().unwrap());
            assert!(with_disk_codec(in_disk_codec));
            assert!(catch_unwind(|| with_disk_codec(|| panic!("inner scope"))).is_err());
            assert!(in_disk_codec());
        });
        assert!(!in_disk_codec());
        assert!(catch_unwind(|| with_disk_codec(|| panic!("outer scope"))).is_err());
        assert!(!in_disk_codec());
        // Inactive runs unscoped; active enters the scope, and an inactive
        // call nested inside an active scope does not clear it.
        assert!(!maybe_disk_codec(false, in_disk_codec));
        assert!(maybe_disk_codec(true, in_disk_codec));
        assert!(maybe_disk_codec(true, || maybe_disk_codec(false, in_disk_codec)));
        assert!(!in_disk_codec());
    }

    #[test]
    fn none_sentinel_is_not_a_shared_identity() {
        let untracked = Held {
            at: Location::PlayerSlot { player: 1, slot: 0 },
            id: StackId::NONE,
            item: Arc::from("minecraft:stone"),
            count: 1,
            max: 64,
            origin: Origin::Kept,
        };
        let tracked_id = StackId::new(1, 7);
        let tracked = Held {
            id: tracked_id,
            ..untracked.clone()
        };
        let held = [untracked, tracked];

        let census = Census::new(0, Pass::Load, Place::Player(1), &held);
        assert!(census.find(StackId::NONE).is_none());
        assert_eq!(census.find(tracked_id).map(|h| h.id.raw()), Some(tracked_id.raw()));

        let transaction =
            Transaction::new(0, Actor::Server, Cause::Tick).before(&held);
        assert!(!transaction.involves(StackId::NONE));
        assert!(transaction.involves(tracked_id));

        let nested_none = Location::Nested {
            within: StackId::NONE,
            index: 0,
        };
        assert!(!nested_none.same_slot(nested_none));
        let nested_tracked = Location::Nested {
            within: tracked_id,
            index: 0,
        };
        assert!(nested_tracked.same_slot(nested_tracked));
        assert!(!nested_tracked.same_slot(nested_none));

        assert!(Origin::CopyOf(StackId::NONE).copied_from().is_none());
        assert_eq!(
            Origin::CopyOf(tracked_id).copied_from().map(StackId::raw),
            Some(tracked_id.raw())
        );
    }

    #[test]
    fn stack_id_nbt_long_round_trips_and_new_truncates_to_field_widths() {
        for raw in [0, 1, u64::MAX, 0x8000_0000_0000_0000] {
            let id = StackId::from_raw(raw);
            assert_eq!(StackId::from_nbt_long(id.to_nbt_long()).raw(), raw);
        }
        // Instance keeps only its low 12 bits, seq only its low 52.
        let truncated = StackId::new(0x1abc, u64::MAX);
        assert_eq!(truncated.instance(), 0xabc);
        assert_eq!(truncated.seq(), (1 << 52) - 1);
        assert!(!StackId::new(0, 0).is_tracked());
        assert!(StackId::new(0, 1).is_tracked());
        assert!(StackId::new(1, 0).is_tracked());
    }

    #[test]
    fn policy_tracks_listed_and_non_stackables_and_honours_stackable_opt_in() {
        let mut policy = Policy::default();
        assert!(!policy.tracks("minecraft:stone", 64));
        assert!(policy.tracks("minecraft:diamond_sword", 1));
        policy.tracked = Arc::from([Arc::from("minecraft:stone")]);
        policy.watched = Arc::from([Arc::from("minecraft:tnt")]);
        policy.mint_items = Arc::from([Arc::from("minecraft:diamond")]);
        assert!(policy.lists_tracked("minecraft:stone"));
        assert!(!policy.lists_tracked("minecraft:tnt"));
        assert!(policy.lists_watched("minecraft:tnt"));
        assert!(policy.lists_mint_item("minecraft:diamond"));
        assert!(policy.tracks("minecraft:stone", 64));
        assert!(!policy.tracks("minecraft:dirt", 64));
        policy.track_stackables = true;
        assert!(policy.tracks("minecraft:dirt", 64));
        // `max == 0` is "no maximum recorded", not a non-stackable, and an
        // empty id is no item even if a list carries a stray empty entry.
        policy.track_stackables = false;
        assert!(!policy.tracks("minecraft:dirt", 0));
        policy.tracked = Arc::from([Arc::from("")]);
        assert!(!policy.lists_tracked(""));
        assert!(!policy.tracks("", 1));
        policy.track_stackables = true;
        assert!(!policy.tracks("", 64));
        // Horizon semantics: `track_stackables` is track-all, so it covers
        // an unrecorded maximum (`max == 0`) too; without it, only listed
        // items track at `max == 0`. The empty-id guard still wins.
        assert!(policy.tracks("minecraft:dirt", 0));
        assert!(!policy.tracks("", 0));
        policy.track_stackables = false;
        assert!(!policy.tracks("minecraft:dirt", 0));
        policy.tracked = Arc::from([Arc::from("minecraft:dirt")]);
        assert!(policy.tracks("minecraft:dirt", 0));
        // Bedrock spelling fold: a bare list entry matches the namespaced
        // stack id and vice versa, in every list; a foreign namespace
        // never folds onto the vanilla item of the same short name.
        policy.tracked = Arc::from([Arc::from("diamond")]);
        policy.watched = Arc::from([Arc::from("minecraft:tnt")]);
        policy.mint_items = Arc::from([Arc::from("mod:diamond")]);
        assert!(policy.lists_tracked("minecraft:diamond"));
        assert!(policy.lists_tracked("diamond"));
        assert!(!policy.lists_tracked("mod:diamond"));
        assert!(policy.lists_watched("tnt"));
        assert!(policy.lists_mint_item("mod:diamond"));
        assert!(!policy.lists_mint_item("minecraft:diamond"));
        assert!(!policy.lists_mint_item("diamond"));
        assert!(policy.tracks("minecraft:diamond", 64));
        // The empty path is no item, and air never tracks in either
        // spelling — even listed, even under track-all.
        policy.tracked = Arc::from([Arc::from("minecraft:"), Arc::from("air")]);
        assert!(!policy.lists_tracked("minecraft:"));
        assert!(!policy.tracks("minecraft:", 1));
        policy.track_stackables = true;
        assert!(!policy.tracks("minecraft:air", 1));
        assert!(!policy.tracks("air", 64));
        // A foreign-namespace `air` is a real item, not the empty slot.
        assert!(policy.tracks("mod:air", 64));
        // The whole vanilla air family is the empty stack, as in
        // bundle/durability/equipment: cave/void air never track
        // either — bare, namespaced, any case, even when listed,
        // under track-all, or at `max == 1`.
        policy.tracked = Arc::from([Arc::from("cave_air"), Arc::from("minecraft:void_air")]);
        for air in [
            "cave_air",
            "minecraft:cave_air",
            "Minecraft:Cave_Air",
            "void_air",
            "minecraft:void_air",
            "VOID_AIR",
        ] {
            assert!(!policy.tracks(air, 1), "{air}");
            assert!(!policy.tracks(air, 64), "{air}");
        }
        // Listed alone (no track-all, stackable max) must not track
        // them either, while a foreign namespace's variants are real
        // items and still track under track-all.
        policy.track_stackables = false;
        assert!(!policy.tracks("minecraft:cave_air", 64));
        assert!(!policy.tracks("void_air", 64));
        policy.track_stackables = true;
        assert!(policy.tracks("mod:cave_air", 64));
        assert!(policy.tracks("mod:void_air", 64));
        // Bedrock identifiers are case-insensitive: entry/stack case
        // and the vanilla namespace's case all fold, air included.
        policy.tracked = Arc::from([Arc::from("Minecraft:Diamond")]);
        assert!(policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("MINECRAFT:DIAMOND"));
        assert!(!policy.tracks("Minecraft:AIR", 1));
        // Malformed ids are no item: they neither list-match (not even
        // themselves) nor track, even under track-all.
        policy.tracked = Arc::from([
            Arc::from(":"),
            Arc::from("mod:"),
            Arc::from(":diamond"),
            Arc::from("minecraft:minecraft:diamond"),
            Arc::from("dia mond"),
        ]);
        for malformed in [":", "mod:", ":diamond", "minecraft:minecraft:diamond", "dia mond"] {
            assert!(!policy.lists_tracked(malformed), "{malformed}");
            assert!(!policy.tracks(malformed, 1), "{malformed}");
        }
        // Characters outside the identifier charset are malformed
        // too, from either side: they neither list-match themselves
        // nor track, even under track-all.
        policy.tracked = Arc::from([
            Arc::from("diamond!"),
            Arc::from("mod:diamond!"),
            Arc::from("..:diamond"),
            Arc::from("mo/d:diamond"),
            Arc::from("minecraft:diamond!"),
            Arc::from("diam\u{f6}nd"),
        ]);
        for malformed in [
            "diamond!",
            "mod:diamond!",
            "..:diamond",
            "mo/d:diamond",
            "minecraft:diamond!",
            "diam\u{f6}nd",
        ] {
            assert!(!policy.lists_tracked(malformed), "{malformed}");
            assert!(!policy.tracks(malformed, 1), "{malformed}");
        }
        // The full valid charset (`.`, `-`, `/` in the path) still
        // matches and tracks.
        policy.tracked = Arc::from([Arc::from("mod:my-item.v2/x")]);
        assert!(policy.lists_tracked("MOD:MY-ITEM.V2/X"));
        assert!(policy.tracks("mod:my-item.v2/x", 64));
        // A second namespace after the vanilla prefix must not fold
        // onto the id behind it, from either side of the match.
        policy.tracked = Arc::from([Arc::from("minecraft:mod:diamond")]);
        assert!(!policy.lists_tracked("mod:diamond"));
        assert!(!policy.lists_tracked("minecraft:mod:diamond"));
        policy.tracked = Arc::from([Arc::from("mod:diamond")]);
        assert!(!policy.lists_tracked("minecraft:mod:diamond"));
        assert!(!policy.tracks("minecraft:mod:diamond", 1));
        assert!(!policy.tracks("Minecraft:Minecraft:Diamond", 1));
    }

    #[test]
    fn policy_rejects_degenerate_bedrock_id_segments() {
        // Spellings `Identifier::parse_namespaced` refuses (empty or
        // trailing-dot path segment, trailing-dot namespace, Windows
        // device stem, over-255-byte segment) name no Bedrock item:
        // they must neither list-match themselves nor track, even
        // under track-all / max == 1.
        let mut policy = Policy {
            track_stackables: true,
            ..Policy::default()
        };
        for degenerate in [
            "minecraft:stone.",
            "minecraft:a//b",
            "minecraft:/stone",
            "minecraft:stone/",
            "minecraft:..",
            "minecraft:.",
            "mod.:diamond",
            ".:diamond",
            "stone.",
            "a//b",
            // A Windows device stem cannot name a pack file/folder,
            // in the namespace or any path segment, bare or
            // namespaced, with or without an extension or case fold.
            "minecraft:con",
            "MINECRAFT:CON",
            "con",
            "aux.txt",
            "mod:dir/aux.txt",
            "mod:com1",
            "con:diamond",
            "aux.mod:diamond",
        ] {
            policy.tracked = Arc::from([Arc::from(degenerate)]);
            assert!(!policy.lists_tracked(degenerate), "{degenerate}");
            assert!(!policy.tracks(degenerate, 1), "{degenerate}");
        }
        // A segment over the 255-byte component limit is likewise
        // no item, in the namespace, the path, or bare form.
        let longest = "a".repeat(255);
        let overlong = "a".repeat(256);
        for degenerate in [
            format!("minecraft:{overlong}"),
            format!("{overlong}:diamond"),
            format!("mod:dir/{overlong}"),
            overlong.clone(),
        ] {
            policy.tracked = Arc::from([Arc::from(degenerate.as_str())]);
            assert!(!policy.lists_tracked(&degenerate), "{degenerate}");
            assert!(!policy.tracks(&degenerate, 1), "{degenerate}");
        }
        // Ordinary dotted/slashed ids are unaffected, as are
        // near-miss device stems and exactly-255-byte segments.
        policy.tracked = Arc::from([Arc::from("my.mod:dir/item.v2")]);
        assert!(policy.lists_tracked("my.mod:dir/item.v2"));
        assert!(policy.tracks("my.mod:dir/item.v2", 64));
        policy.tracked = Arc::from([Arc::from("console")]);
        assert!(policy.lists_tracked("minecraft:console"));
        assert!(policy.tracks("mod:com10", 64));
        assert!(policy.tracks("mod:auxiliary", 64));
        let longest_path = format!("minecraft:{longest}");
        policy.tracked = Arc::from([Arc::from(longest_path.as_str())]);
        assert!(policy.lists_tracked(&longest_path));
        assert!(policy.tracks(&format!("{longest}:diamond"), 64));
    }

    #[test]
    fn policy_device_prefilter_keeps_device_verdicts() {
        // `canonical` consults `is_windows_device_name` only for a
        // segment that can spell a device stem in the identifier
        // charset (length 3/4, or a `.` at byte 3/4 ending a 3/4-byte
        // stem). Pin both sides: every device spelling reachable in
        // the charset still refuses — bare, namespaced, slashed,
        // dotted extension, any case — while near-miss stems the
        // prefilter skips (5+ bytes: `conin`/`clock`/`conout` without
        // their `$`, `com10`/`lpt10`, ordinary long ids) and dotted
        // segments it still consults (`abcd.ef`) stay real items.
        let mut policy = Policy {
            track_stackables: true,
            ..Policy::default()
        };
        for device in [
            "con",
            "prn.txt",
            "aux.mod:diamond",
            "nul",
            "com1",
            "lpt9.txt",
            "mod:com0",
            "CON.TXT",
            "mod:dir/prn",
            "minecraft:aux",
        ] {
            policy.tracked = Arc::from([Arc::from(device)]);
            assert!(!policy.lists_tracked(device), "{device}");
            assert!(!policy.tracks(device, 1), "{device}");
        }
        for ordinary in [
            "conin",
            "clock",
            "conout",
            "conin.txt",
            "clock.txt",
            "com10",
            "lpt10.txt",
            "conx",
            "abcd.ef",
            "abcde.f",
            "ab.cde",
            "diamond_sword",
            "stone",
            "emerald",
        ] {
            policy.tracked = Arc::from([Arc::from(ordinary)]);
            assert!(policy.lists_tracked(ordinary), "{ordinary}");
            assert!(policy.tracks(ordinary, 64), "{ordinary}");
        }
    }

    #[test]
    fn policy_tracks_reuses_canonical_item_for_list_match() {
        // `tracks` canonicalizes once and matches the tracked list
        // against that form: bare/uppercase spellings still fold onto
        // the vanilla id, a foreign namespace still does not, and a
        // malformed id still never tracks through the list.
        let mut policy = Policy::default();
        policy.tracked = Arc::from([Arc::from("Diamond")]);
        assert!(policy.tracks("MINECRAFT:DIAMOND", 64));
        assert!(policy.tracks("diamond", 64));
        policy.tracked = Arc::from([Arc::from("mod:diamond")]);
        assert!(!policy.tracks("minecraft:diamond", 64));
        assert!(policy.tracks("MOD:Diamond", 64));
        policy.tracked = Arc::from([Arc::from("diamond!")]);
        assert!(!policy.tracks("diamond!", 64));
    }

    #[test]
    fn policy_canonical_case_fold_and_segment_boundaries_keep_verdicts() {
        // `canonical` validates in one case-folding byte pass with
        // no lowercased copy: pin the verdicts that pass must keep —
        // mixed-case foreign/bare ids still match and track, a `/`
        // before the `:` still refuses the namespace however it is
        // cased, uppercase device stems still refuse in every
        // segment position, a leading-dot segment (not dot-only,
        // no trailing dot) is still a real id, and the 255-byte
        // segment limit still applies to uppercase segments.
        let mut policy = Policy {
            track_stackables: true,
            ..Policy::default()
        };
        policy.tracked = Arc::from([Arc::from("MOD:Dir/Item.V2")]);
        assert!(policy.lists_tracked("mod:dir/item.v2"));
        assert!(policy.tracks("Mod:DIR/item.v2", 64));
        policy.tracked = Arc::from([Arc::from("DiAmOnD")]);
        assert!(policy.lists_tracked("minecraft:diamond"));
        for malformed in [
            "a/b:diamond",
            "A/B:DIAMOND",
            "mod:dir/AUX.TXT",
            "CON:diamond",
            "minecraft:COM1",
            "mod:dir//item",
            "mod:dir/",
        ] {
            policy.tracked = Arc::from([Arc::from(malformed)]);
            assert!(!policy.lists_tracked(malformed), "{malformed}");
            assert!(!policy.tracks(malformed, 1), "{malformed}");
        }
        policy.tracked = Arc::from([Arc::from(".mod:diamond")]);
        assert!(policy.lists_tracked(".mod:diamond"));
        assert!(policy.tracks("mod:.hidden/item", 64));
        let longest = "A".repeat(255);
        let overlong = "A".repeat(256);
        assert!(policy.tracks(&longest, 64));
        assert!(!policy.tracks(&overlong, 1));
        assert!(!policy.tracks(&format!("mod:{overlong}"), 1));
        assert!(!policy.tracks(&format!("{overlong}:diamond"), 1));
    }

    #[test]
    fn policy_list_match_length_prefilter_keeps_vanilla_fold() {
        // `listed_canonical` skips entries whose canonical length
        // cannot equal the item's, on raw length alone. The one
        // length-changing fold is the stripped vanilla prefix, so a
        // `minecraft:` entry (raw length item + 10) must still match
        // the bare item, and a bare entry the namespaced item; a
        // foreign entry that merely happens to be item + 10 long, a
        // vanilla entry whose raw length equals a longer item, and
        // malformed same-length entries must still not match.
        let mut policy = Policy::default();
        policy.tracked = Arc::from([Arc::from("minecraft:emerald")]);
        assert!(policy.lists_tracked("emerald"));
        assert!(policy.lists_tracked("MINECRAFT:EMERALD"));
        assert!(policy.tracks("emerald", 64));
        policy.tracked = Arc::from([Arc::from("emerald")]);
        assert!(policy.lists_tracked("minecraft:emerald"));
        // Raw length 15 equals the query, canonical length 5 does not.
        policy.tracked = Arc::from([Arc::from("minecraft:stone")]);
        assert!(policy.lists_tracked("stone"));
        assert!(!policy.lists_tracked("diamond_sword_x"));
        // Item + 10 long, but the prefix is foreign, not vanilla.
        policy.tracked = Arc::from([Arc::from("modxxxxxx:diamond")]);
        assert!(!policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("modxxxxxx:diamond"));
        // Same canonical length as the item, but malformed.
        policy.tracked = Arc::from([Arc::from("diamon!"), Arc::from("minecraft:diamon!")]);
        assert!(!policy.lists_tracked("diamond"));
        // A match behind many non-matching entries is still found.
        let mut entries: Vec<Arc<str>> = (0..64)
            .map(|i| Arc::from(format!("item{i}").as_str()))
            .collect();
        entries.push(Arc::from("Minecraft:Diamond"));
        policy.tracked = Arc::from(entries);
        assert!(policy.lists_tracked("diamond"));
        assert!(!policy.lists_tracked("emerald"));
    }

    #[test]
    fn policy_list_match_without_entry_revalidation_keeps_canonical_verdicts() {
        // `listed_canonical` no longer runs `canonical` on each
        // entry: a stripped entry equalling the already-validated
        // item modulo case is taken as valid. Pin the verdicts that
        // shortcut must preserve — the vanilla fold in any case, a
        // foreign entry matching only its own namespace, a slashed
        // vanilla path matching its bare form, and the one shape
        // where stripped equality is not validity: a vanilla prefix
        // in front of a foreign id (`minecraft:mod:diamond`), whose
        // stripped form equals the foreign query but which
        // `canonical` refuses for the second `:`. A degenerate id
        // still never matches even an identical entry, because the
        // item side is canonicalized (and refused) before the list
        // is consulted.
        let mut policy = Policy::default();
        policy.tracked = Arc::from([Arc::from("MINECRAFT:DIAMOND")]);
        assert!(policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("minecraft:diamond"));
        assert!(policy.tracks("diamond", 64));
        policy.tracked = Arc::from([Arc::from("minecraft:mod:diamond")]);
        assert!(!policy.lists_tracked("mod:diamond"));
        policy.tracked = Arc::from([Arc::from("Minecraft:Mod:Diamond")]);
        assert!(!policy.lists_tracked("mod:diamond"));
        assert!(!policy.tracks("mod:diamond", 64));
        policy.tracked = Arc::from([Arc::from("MOD:DIAMOND")]);
        assert!(policy.lists_tracked("mod:diamond"));
        assert!(!policy.lists_tracked("diamond"));
        policy.tracked = Arc::from([Arc::from("minecraft:dir/item.v2")]);
        assert!(policy.lists_tracked("dir/item.v2"));
        assert!(policy.lists_tracked("minecraft:dir/item.v2"));
        // Same-length malformed near-misses still do not match, and
        // a match behind uppercase non-matching entries is found.
        policy.tracked = Arc::from([
            Arc::from("diamon!"),
            Arc::from("minecraft:diamon!"),
            Arc::from("EMERALD"),
            Arc::from("Diamond"),
        ]);
        assert!(policy.lists_tracked("diamond"));
        policy.tracked = Arc::from([Arc::from("minecraft:con")]);
        assert!(!policy.lists_tracked("con"));
        assert!(!policy.lists_tracked("minecraft:con"));
        policy.tracked = Arc::from([Arc::from("mod:aux.txt")]);
        assert!(!policy.lists_tracked("mod:aux.txt"));
    }

    #[test]
    fn policy_list_match_length_dispatch_keeps_both_branches() {
        // `listed_canonical` dispatches on entry length: an
        // equal-length entry compares directly (a vanilla-prefixed
        // entry of that length strips ten bytes shorter than the
        // item and cannot match it, and its full form cannot equal
        // a canonical item, which never carries the prefix), while
        // only a prefix-length-longer entry may match through the
        // vanilla fold. Pin both branches and the lengths around
        // them.
        let mut policy = Policy::default();
        // Equal length: bare and foreign entries match in any case.
        policy.tracked = Arc::from([Arc::from("Diamond")]);
        assert!(policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("minecraft:diamond"));
        policy.tracked = Arc::from([Arc::from("MOD:Diamond")]);
        assert!(policy.lists_tracked("mod:diamond"));
        assert!(!policy.lists_tracked("diamond"));
        // Equal length but vanilla-prefixed: no match against a
        // same-length canonical item, bare or foreign; the fold
        // still matches the ten-bytes-shorter item.
        policy.tracked = Arc::from([Arc::from("minecraft:stone")]);
        assert!(!policy.lists_tracked("diamond_sword_x"));
        assert!(!policy.lists_tracked("abcdefghi:stone"));
        assert!(policy.lists_tracked("stone"));
        assert!(policy.lists_tracked("MINECRAFT:STONE"));
        assert!(policy.tracks("stone", 64));
        // Prefix-length longer: only a real vanilla prefix folds.
        // A foreign entry of that length, a vanilla entry whose
        // stripped form differs, and a vanilla entry in front of a
        // foreign id all stay unmatched.
        policy.tracked = Arc::from([Arc::from("modxxxxxx:diamond")]);
        assert!(!policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("modxxxxxx:diamond"));
        policy.tracked = Arc::from([Arc::from("minecraft:emerald")]);
        assert!(!policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("emerald"));
        policy.tracked = Arc::from([Arc::from("minecraft:mod:diamond")]);
        assert!(!policy.lists_tracked("mod:diamond"));
        // Lengths beside the two branches never match.
        policy.tracked = Arc::from([Arc::from("diamonds"), Arc::from("minecraft:diamonds")]);
        assert!(!policy.lists_tracked("diamond"));
        assert!(policy.lists_tracked("diamonds"));
    }

    #[test]
    fn policy_list_match_foreign_item_never_matches_through_vanilla_fold() {
        // `listed_canonical` refuses the prefix-length-longer branch
        // outright for a foreign item (the `has_colon` flag from
        // `canonical`), instead of scanning the entry's prefix and
        // stripped form and rescanning the item for `:`. Pin the
        // verdicts that shortcut must keep: the exact vanilla entry
        // in front of the foreign id and a same-length near-miss
        // both stay unmatched, the equal-length foreign entry still
        // matches in any case, and a bare item still folds onto its
        // vanilla entry.
        let mut policy = Policy::default();
        policy.tracked = Arc::from([
            Arc::from("minecraft:mod:diamond"),
            Arc::from("minecraft:mod:diamonx"),
        ]);
        assert!(!policy.lists_tracked("mod:diamond"));
        assert!(!policy.tracks("mod:diamond", 64));
        policy.tracked = Arc::from([
            Arc::from("minecraft:mod:diamond"),
            Arc::from("MOD:Diamond"),
        ]);
        assert!(policy.lists_tracked("mod:diamond"));
        assert!(policy.tracks("mod:diamond", 64));
        policy.tracked = Arc::from([Arc::from("minecraft:diamond")]);
        assert!(policy.lists_tracked("diamond"));
        assert!(policy.tracks("diamond", 64));
    }

    #[test]
    fn policy_list_match_vanilla_fold_name_first_keeps_verdicts() {
        // `listed_canonical`'s prefix-length-longer branch compares
        // the stripped name before the full vanilla prefix, with the
        // prefix's first byte hoisted ahead of the name. Pin the
        // verdicts that reorder must keep, in list order: a vanilla
        // near-miss and same-short-name foreign nine-letter entries
        // (either initial) ahead of the real vanilla entry neither
        // match nor mask it, and without the real entry the same
        // list matches nothing -- the foreign entries never fold
        // onto the bare item, however their short name compares.
        let mut policy = Policy::default();
        policy.tracked = Arc::from([
            Arc::from("minecraft:diamonx"),
            Arc::from("abcdefghi:diamond"),
            Arc::from("modxxxxxx:diamond"),
            Arc::from("Minecraft:Diamond"),
        ]);
        assert!(policy.lists_tracked("diamond"));
        assert!(policy.tracks("diamond", 64));
        policy.tracked = Arc::from([
            Arc::from("minecraft:diamonx"),
            Arc::from("abcdefghi:diamond"),
            Arc::from("modxxxxxx:diamond"),
        ]);
        assert!(!policy.lists_tracked("diamond"));
        assert!(!policy.tracks("diamond", 64));
        // The foreign entries still match their own full ids, and
        // the vanilla near-miss still matches its own name.
        assert!(policy.lists_tracked("abcdefghi:diamond"));
        assert!(policy.lists_tracked("modxxxxxx:diamond"));
        assert!(policy.lists_tracked("diamonx"));
    }

    #[test]
    fn policy_vanilla_prefix_fold_requires_the_exact_nine_letter_namespace() {
        // Colon-at-9 prefilter regression: a nine-letter foreign
        // namespace reaches the prefix scan and must not fold, a
        // longer namespace never reaches it, and only the exact
        // vanilla namespace (any case) strips.
        let mut policy = Policy::default();
        policy.tracked = Arc::from([Arc::from("diamond")]);
        assert!(policy.lists_tracked("MINECRAFT:diamond"));
        assert!(!policy.lists_tracked("abcdefghi:diamond"));
        assert!(!policy.lists_tracked("minecraftx:diamond"));
        assert!(!policy.tracks("abcdefghi:diamond", 64));
        policy.tracked = Arc::from([Arc::from("abcdefghi:diamond")]);
        assert!(policy.lists_tracked("abcdefghi:diamond"));
        assert!(policy.lists_tracked("ABCDEFGHI:DIAMOND"));
        assert!(!policy.lists_tracked("diamond"));
        policy.tracked = Arc::from([Arc::from("minecraftx:diamond")]);
        assert!(policy.lists_tracked("minecraftx:diamond"));
        assert!(!policy.lists_tracked("diamond"));
        // A bare item named like the namespace still folds with its
        // namespaced spelling.
        policy.tracked = Arc::from([Arc::from("minecraft")]);
        assert!(policy.lists_tracked("minecraft:minecraft"));
        assert!(policy.lists_tracked("minecraft"));
    }

    #[test]
    fn policy_with_no_tracking_route_never_tracks_or_lists() {
        // The empty-list / no-route shortcuts in `listed`/`tracks`
        // skip canonical validation only where the verdict is
        // already `false`: a default policy lists and tracks
        // nothing — ordinary, malformed, air, and device ids alike,
        // at stackable and unrecorded maxima — while every live
        // route (non-stackable, track-all, a non-empty list) still
        // goes through the malformed/air guard unchanged.
        let mut policy = Policy::default();
        for item in ["minecraft:stone", "diamond!", "", "minecraft:air", "con"] {
            assert!(!policy.lists_tracked(item), "{item}");
            assert!(!policy.lists_watched(item), "{item}");
            assert!(!policy.lists_mint_item(item), "{item}");
            assert!(!policy.tracks(item, 64), "{item}");
            assert!(!policy.tracks(item, 0), "{item}");
        }
        // `max == 1` is a live route even with an empty list, and
        // the guard still refuses malformed/air ids on it.
        assert!(policy.tracks("minecraft:stone", 1));
        assert!(!policy.tracks("diamond!", 1));
        assert!(!policy.tracks("minecraft:air", 1));
        // Track-all is a live route even with an empty list, with
        // the same guard.
        policy.track_stackables = true;
        assert!(policy.tracks("minecraft:stone", 64));
        assert!(!policy.tracks("diamond!", 64));
        assert!(!policy.tracks("minecraft:air", 64));
        policy.track_stackables = false;
        // A non-empty list is a live route: listed ids track/list,
        // unlisted and malformed ids still do not.
        policy.tracked = Arc::from([Arc::from("minecraft:stone")]);
        policy.watched = Arc::from([Arc::from("minecraft:tnt")]);
        policy.mint_items = Arc::from([Arc::from("minecraft:diamond")]);
        assert!(policy.tracks("minecraft:stone", 64));
        assert!(!policy.tracks("minecraft:dirt", 64));
        assert!(!policy.tracks("diamond!", 64));
        assert!(policy.lists_watched("minecraft:tnt"));
        assert!(policy.lists_mint_item("minecraft:diamond"));
        assert!(!policy.lists_watched("diamond!"));
    }

    #[test]
    fn policy_air_length_dispatch_keeps_air_verdicts() {
        // `tracks` dispatches the air guard on canonical length
        // (3 = `air`, 8 = `cave_air`/`void_air`, anything else is
        // no air). Pin both sides: the family still never tracks
        // in any spelling/case under track-all, while near-length
        // and same-length near-miss ids stay real items.
        let policy = Policy {
            track_stackables: true,
            ..Policy::default()
        };
        for air in ["air", "AIR", "minecraft:air", "cave_air", "VOID_AIR", "minecraft:void_air"] {
            assert!(!policy.tracks(air, 64), "{air}");
            assert!(!policy.tracks(air, 1), "{air}");
        }
        for ordinary in [
            "ai",
            "airs",
            "dirt",
            "cave_ai",
            "cave_airx",
            "void_ai",
            "void_airx",
            "cave_ait",
            "void_ait",
            "mod:air",
            "mod:cave_air",
        ] {
            assert!(policy.tracks(ordinary, 64), "{ordinary}");
        }
    }

    #[test]
    fn census_new_carries_every_field_for_external_callers() {
        // `Census` is `#[non_exhaustive]` (as `Census::new` documents),
        // so a caller outside this crate cannot build one with a struct
        // literal and must go through `Census::new`; that constructor
        // therefore has to carry every field through unchanged, or the
        // census a sink receives would silently lose its tick, pass,
        // place, or held entries. (The attribute itself is
        // compile-enforced only for external crates, so this pins the
        // constructor contract external callers rely on.)
        let held = [Held {
            at: Location::PlayerSlot { player: 1, slot: 0 },
            id: StackId::new(1, 7),
            item: Arc::from("minecraft:stone"),
            count: 1,
            max: 64,
            origin: Origin::Kept,
        }];
        let census = Census::new(
            42,
            Pass::Save,
            Place::Chunk {
                dim: 1,
                cx: -2,
                cz: 3,
            },
            &held,
        );
        assert_eq!(census.tick, 42);
        assert!(matches!(census.pass, Pass::Save));
        assert!(matches!(
            census.place,
            Place::Chunk {
                dim: 1,
                cx: -2,
                cz: 3
            }
        ));
        assert_eq!(census.held.len(), 1);
        assert_eq!(census.held[0].id.raw(), StackId::new(1, 7).raw());
    }

    #[test]
    fn verdict_worst_is_the_more_severe_of_the_pair() {
        use Verdict::*;
        for (a, b, want) in [
            (Allow, Allow, Allow),
            (Allow, Flag, Flag),
            (Flag, Allow, Flag),
            (Flag, Flag, Flag),
            (Allow, Deny, Deny),
            (Deny, Flag, Deny),
            (Flag, Deny, Deny),
            (Deny, Deny, Deny),
        ] {
            assert_eq!(a.worst(b), want);
        }
        assert!(Allow.is_allow() && !Allow.is_deny() && !Allow.is_flag());
        assert!(Deny.is_deny() && !Deny.is_allow() && !Deny.is_flag());
        assert!(Flag.is_flag() && !Flag.is_allow() && !Flag.is_deny());
    }

    #[test]
    fn location_slot_block_self_and_same_slot_variants() {
        let block = Location::block_self(1, [3, 64, -5]);
        assert!(block.is_block_self());
        assert_eq!(block.slot(), BLOCK_SELF_SLOT);
        assert!(block.same_slot(Location::Block {
            dim: 1,
            pos: [3, 64, -5],
            slot: BLOCK_SELF_SLOT,
        }));
        assert!(!block.same_slot(Location::Block {
            dim: 0,
            pos: [3, 64, -5],
            slot: BLOCK_SELF_SLOT,
        }));
        let player = Location::PlayerSlot { player: 7, slot: 9 };
        assert!(!player.is_block_self());
        assert_eq!(player.slot(), 9);
        assert!(player.same_slot(Location::PlayerSlot { player: 7, slot: 9 }));
        assert!(!player.same_slot(Location::PlayerSlot { player: 7, slot: 10 }));
        // Same player and slot in a different container is a different slot.
        assert!(!player.same_slot(Location::EnderChest { player: 7, slot: 9 }));
        let entity = Location::Entity { uuid: 7, slot: 9 };
        assert!(entity.same_slot(Location::Entity { uuid: 7, slot: 9 }));
        assert!(!entity.same_slot(player));
    }

    #[test]
    fn held_and_transaction_builders_report_their_state() {
        let held = Held {
            at: Location::PlayerSlot { player: 1, slot: 0 },
            id: StackId::new(2, 3),
            item: Arc::from("minecraft:stone"),
            count: 65,
            max: 64,
            origin: Origin::Fresh,
        };
        assert!(held.is_tracked());
        assert!(!held.is_empty());
        assert!(held.is_overfull());
        let unknown_max = Held { max: 0, ..held.clone() };
        assert!(!unknown_max.is_overfull());
        let empty = Held { count: 0, ..held.clone() };
        assert!(empty.is_empty());
        assert!(Origin::Kept.is_kept() && !Origin::Kept.is_fresh());
        assert!(Origin::Fresh.is_fresh() && !Origin::Fresh.is_kept());

        let after = [held];
        let transaction = Transaction::new(42, Actor::Server, Cause::Tick)
            .closed(true)
            .player_view(1)
            .after(&after)
            .mint(MintSource::Craft);
        assert_eq!(transaction.tick, 42);
        assert!(transaction.closed);
        assert_eq!(transaction.player_view, Some(1));
        assert!(transaction.before.is_empty());
        assert_eq!(transaction.after.len(), 1);
        assert!(matches!(transaction.mint, MintSource::Craft));

        let report = Report::pending();
        assert!(!report.done && report.lines.is_empty());
        let report = Report::done(vec!["ok".to_string()]);
        assert!(report.done && report.lines == ["ok"]);
    }

    #[test]
    fn sink_defaults_are_noops_and_no_loader_is_registered() {
        // Minimal sink: only the required facets. Everything else must
        // stay the documented honest no-op, never invent ledger behavior.
        struct BareSink(std::sync::atomic::AtomicUsize);
        impl Sink for BareSink {
            fn policy(&self) -> Policy {
                Policy::default()
            }
            fn reserve(&self, _count: u32) -> Range<u64> {
                0..0
            }
            fn transaction(&self, _t: &Transaction<'_>) -> Verdict {
                Verdict::Allow
            }
            fn census(&self, _c: &Census<'_>) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            fn alerts(&self, _out: &mut Vec<Alert>) {}
            fn flush(&self, _why: Flush) {}
        }
        let sink = BareSink(std::sync::atomic::AtomicUsize::new(0));
        assert_eq!(sink.alert_level(), 2);
        assert!(!sink.live_at(StackId::new(1, 1), Location::PlayerSlot { player: 1, slot: 0 }));
        let report = sink.query_as(7, &Query::Status, 0, Actor::Server);
        assert!(report.done && report.lines.is_empty());
        // Vehicle-restore census delegates to the plain census facet.
        let census = Census::new(0, Pass::Load, Place::Player(1), &[]);
        sink.census_vehicle_restore(&census, 1, &[]);
        assert_eq!(sink.0.load(std::sync::atomic::Ordering::Relaxed), 1);
        // No antidupe ledger is copied/wired yet: load must say so, not
        // fabricate an active sink. (Do not register a loader in tests:
        // the OnceLock is process-wide and would mask this.)
        assert!(!has_loader());
        assert!(matches!(
            load("", Path::new(".")),
            Loaded::MissingLoader
        ));
    }
}

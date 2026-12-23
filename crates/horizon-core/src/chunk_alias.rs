//! Chunk aliases: a level whose chunk positions name other, stored chunks.
//!
//! A level may say that chunk (`cx`, `cz`) is the same chunk as a stored one, moved by a whole
//! number of chunks: a block at any alias of a position is the block stored at the stored one.
//! The level keeps each stored chunk once, and everything keyed by a position (chunks, blocks,
//! block entities, scheduled ticks, block events) reads and writes it from any alias. A level
//! whose X repeats is one alias; a torus or two linked regions are others. Vanilla levels have
//! none, and every lookup then takes the path it always did.
//!
//! This module only canonicalises positions: it aliases nothing by itself. Every store keyed by
//! a chunk or block position must pass its key through [`LevelAlias`] (chunk storage, block
//! entities and scheduled ticks/block events alike), or that store will keep one entry per
//! alias instead of one per stored chunk.
//!
//! Bedrock wiring: `server::World` (src/server.rs) owns one [`LevelAlias`], built at
//! `World::from_config` from [`LevelAlias::from_env`] (`VELORS_CHUNK_REPEAT_X` /
//! `VELORS_CHUNK_REPEAT_Z`, chunk periods; unset = no alias, the vanilla path, identity
//! everywhere). Every position-keyed store `World` owns is canonicalised at its boundary:
//! chunk cache/generation, edited blocks + edit index, biome overrides, aquifer fluid
//! updates and the gateway-centre queue key by the stored chunk/block, while
//! `chunk_packet` re-stamps the requested chunk coordinates into the LevelChunk header
//! (and remaps biome-override keys through [`LevelAlias::block_in_chunk_alias`],
//! dropping keys the requested chunk cannot name in `i32` block coordinates
//! instead of wrapping them) so the client still receives the chunk it asked for,
//! filled with the stored chunk's blocks. An edit through any alias therefore reads back
//! through every alias and is persisted once, at the stored position.
//!
//! Game-owned stores canonicalise through the same alias, installed once in
//! `Game::new` from `World::alias`: scheduled ticks/block events
//! (`BlockTickEngine::set_alias`, incl. the Horizon bridge `Ticks`) and block
//! entities (`ContainerStore::set_alias`, loaded entities re-keyed to stored
//! positions; every position-keyed `ContainerStore` boundary — pairing, chest
//! view/slot writes, hopper target, lid viewers, comparator — canonicalises
//! its argument, with [`LevelAlias::block_direction_to`] for adjacency across
//! an alias seam, so a chest clicked through any alias pairs, reads, writes
//! and lids as the one stored entity; hopper-cart transfer likewise reads
//! its destination through the canonicalising `get`, and cart placeholder
//! keys — a runtime id split across x/z at `CART_KEY_Y`, not a block — are
//! exempt from canonicalisation so distinct carts never collide). Honest
//! limit: mob entities still key by the alias they were written through.
//! The alias is restart-only (read once at world
//! construction; `/reload` does not swap it).
//!
//! Surface honesty: [`LevelAlias`] and its `from_env`/`is_some`/`chunk`/
//! `chunk_pos`/`block`/`block_pos`/`block_in_chunk_alias`/
//! `block_direction_to` have production callers (`src/server.rs`,
//! `src/containers.rs`, `src/block_tick.rs`,
//! `crates/horizon-world/src/level/ticks.rs`) and stay `pub`.
//! [`LevelAlias::repeating`] has no production caller (only tests in
//! `src/server.rs`/`src/containers.rs`, whose crate enables
//! `horizon-core/test-support` in dev-dependencies), so it is
//! `pub(crate)` in production and `pub` only under
//! `cfg(any(test, feature = "test-support"))`, compile-enforced.
//! `ChunkAlias` and `LevelAlias::new` likewise have no production
//! caller (their only external caller is the `horizon-world` ticks
//! tests, whose crate enables `horizon-core/test-support` in
//! dev-dependencies), so both are demoted the same way:
//! `pub(crate)` in production, `pub` only under
//! `cfg(any(test, feature = "test-support"))`, compile-enforced
//! (the production `LevelAlias::new` carries `allow(dead_code)`:
//! no production caller, kept so the custom-alias path stays
//! compile-checked).
//! Production installs only the env repeating alias, never a custom
//! `ChunkAlias`. `RepeatingChunks` (and its `MAX_PERIOD`/`new`) has no
//! caller outside this file at all, so it is private, not `pub(crate)`.

use std::sync::Arc;

use crate::position::{BlockPos, ChunkPos};

/// The chunks whose 16 blocks all fit an `i32` (`-2^27..2^27`): the bound a
/// moved axis must land inside (see `assert_block_representable`).
const BLOCK_CHUNK_RANGE: std::ops::Range<i32> = -(1 << 27)..(1 << 27);

/// Which stored chunk each chunk position of a level names. No production
/// caller (production installs only the env repeating alias); `pub` only
/// for tests/`test-support` (the `horizon-world` ticks tests), `pub(crate)`
/// otherwise, compile-enforced.
#[cfg(any(test, feature = "test-support"))]
pub trait ChunkAlias: std::fmt::Debug + Send + Sync {
    /// The stored chunk that chunk (`cx`, `cz`) names: itself, when it is stored. Pure and
    /// total over the whole `i32` range (it is probed at the extremes when the level opens),
    /// stored chunks name themselves (`stored(stored(c)) == stored(c)`), and on each axis it
    /// either leaves the chunk where it is or moves it to a chunk with block coordinates
    /// (in `-2^27..2^27`, so its corner block `stored * 16` and that corner `+ 15` both fit
    /// an `i32`): moving outside that range would make [`LevelAlias::block`] wrap the corner
    /// onto another chunk's blocks, and block-keyed stores would land in a different chunk
    /// than chunk storage names. An axis it leaves alone may sit outside that range (a
    /// repeating-X level's Z): no block names such a chunk (`block >> 4` is always inside
    /// the range), so chunk storage alone keys by it, exactly as without an alias.
    fn stored(&self, cx: i32, cz: i32) -> [i32; 2];
}

/// Which stored chunk each chunk position of a level names (production
/// declaration; see the `test-support` twin above).
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) trait ChunkAlias: std::fmt::Debug + Send + Sync {
    /// The stored chunk that chunk (`cx`, `cz`) names; see the
    /// `test-support` declaration for the full contract.
    fn stored(&self, cx: i32, cz: i32) -> [i32; 2];
}

/// A level that repeats every `period_x` chunks in X and/or every `period_z` chunks in Z: the
/// repeating-X level with only `period_x` set, a torus with both. The stored chunks are
/// `0..period` on each repeating axis and every chunk on an axis that does not repeat.
/// Private: no caller outside this file names it (production reaches it only
/// through [`LevelAlias::from_env`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RepeatingChunks {
    /// Repeat period in chunks, or `0` for an axis that does not repeat.
    /// Encoded in a plain `i32`, not `Option<i32>`: an `Option<i32>` pair
    /// pads this `Copy` value from 8 to 16 bytes. Only
    /// [`RepeatingChunks::new`] constructs
    /// it, so each field is always `0` or in `1..=MAX_PERIOD`.
    period_x: i32,
    period_z: i32,
}

impl RepeatingChunks {
    /// The largest repeat period whose stored chunks still have block coordinates: stored
    /// chunks are `0..period`, so the last stored chunk's corner block is
    /// `(period - 1) * 16 + 15`, which fits an `i32` only up to `period == 2^27`. A larger
    /// period would make [`LevelAlias::block`] wrap that corner past `i32::MAX` onto negative
    /// coordinates, colliding stored blocks of different chunks under one key, so it is
    /// refused here rather than silently aliasing blocks it must keep apart.
    const MAX_PERIOD: i32 = 1 << 27;

    /// `None` when a period is not positive or exceeds [`Self::MAX_PERIOD`], or when neither
    /// axis repeats (that level has no alias at all: [`LevelAlias::default`], not an alias
    /// that maps everything to itself).
    fn new(period_x: Option<i32>, period_z: Option<i32>) -> Option<Self> {
        if period_x.is_none() && period_z.is_none() {
            return None;
        }
        if period_x.is_some_and(|p| p <= 0 || p > Self::MAX_PERIOD)
            || period_z.is_some_and(|p| p <= 0 || p > Self::MAX_PERIOD)
        {
            return None;
        }
        Some(Self {
            period_x: period_x.unwrap_or(0),
            period_z: period_z.unwrap_or(0),
        })
    }
}

/// One axis of [`RepeatingChunks::stored`]: a power-of-two period wraps
/// with a mask instead of `rem_euclid`'s division
/// (`c & (period - 1) == c.rem_euclid(period)` in two's complement,
/// negatives and period 1 included), and an axis that does not repeat
/// (`period == 0`) takes the same mask: `period - 1 == -1`, so
/// `c & -1 == c` leaves the chunk where it is. One branch therefore
/// covers both, instead of testing `period == 0` before the
/// power-of-two test on every canonicalisation, since canonicalisation
/// runs for every position-keyed store lookup on an aliased level.
/// Other periods keep the division, except that a chunk
/// already stored on this axis (`0..period`, one unsigned compare:
/// negatives cast above every positive period) is itself, so
/// re-canonicalising a stored key — every store lookup keyed by an
/// already-canonical position — skips the division too. The chunks one
/// period either side of the stored range skip it as well: the seam's
/// immediate neighbours (`-1` west/north of the origin, `period`
/// east/south of the last stored chunk, and the rest of
/// `-period..0` / `period..2 * period`) are the out-of-range chunks a
/// player at the seam actually loads, and one unsigned compare plus
/// an add/subtract wraps them (`c - period` in `period..2 * period`,
/// `c + period` in `-period..0`; the wrapping arithmetic only feeds
/// the compares, so the `i32` extremes cast above `period` and fall
/// through). A chunk further out pays those compares before the
/// division it always took.
#[inline(always)]
fn wrap_axis(c: i32, period: i32) -> i32 {
    if period & (period - 1) == 0 {
        // Power-of-two period, or `period == 0` (mask `-1`: identity).
        c & (period - 1)
    } else if (c as u32) < period as u32 {
        c
    } else if (c.wrapping_sub(period) as u32) < period as u32 {
        c - period
    } else if (c.wrapping_add(period) as u32) < period as u32 {
        c + period
    } else {
        c.rem_euclid(period)
    }
}

impl ChunkAlias for RepeatingChunks {
    #[inline(always)]
    fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
        [wrap_axis(cx, self.period_x), wrap_axis(cz, self.period_z)]
    }
}

/// Whether block column `c` is already a stored column on an axis
/// repeating every `period` chunks: every column on an axis that does
/// not repeat (`period == 0`), else `0..period * 16` (one unsigned
/// compare: negatives cast above every such width, and the width
/// itself fits a `u32` because `period <= MAX_PERIOD == 2^27`, so
/// `period << 4 <= 2^31`). This is the block-column twin of
/// `wrap_axis`'s stored-chunk check, one level down.
#[inline(always)]
fn stored_block_axis(c: i32, period: i32) -> bool {
    period == 0 || (c as u32) < ((period as u32) << 4)
}

/// One axis of a repeating alias's block canonicalisation: a stored
/// column (see [`stored_block_axis`]) is itself, so it returns as-is
/// (the re-canonicalising-a-stored-key case, unchanged: one unsigned
/// compare). An alias column wraps in block space, keeping its
/// in-chunk offset: a power-of-two period masks the whole column
/// (the stored width `period * 16` is itself a power of two), and
/// the columns one stored width either side of the stored range --
/// the seam neighbours a player at the seam actually loads -- wrap
/// by one add/subtract of the width instead of `rem_euclid`'s
/// division. Only a column further out divides, by its chunk.
/// Wrapping each axis independently is what lets [`LevelAlias::block`]
/// skip re-wrapping and rebuilding a stored axis when only the other
/// axis is an alias column, instead of falling through to a whole
/// chunk lookup for both axes.
#[inline(always)]
fn wrap_block_axis(c: i32, period: i32) -> i32 {
    if stored_block_axis(c, period) {
        return c;
    }
    // Not stored, so this axis repeats: `period` is in
    // `1..=MAX_PERIOD` and the stored width `period * 16` fits a
    // `u32` (at most `2^31`).
    let width = (period as u32) << 4;
    if period & (period - 1) == 0 {
        // `width - 1` fits an `i32` even at `MAX_PERIOD`
        // (`width == 2^31`, mask `i32::MAX`), and masking a negative
        // column wraps it exactly as `rem_euclid(width)` would.
        return c & (width - 1) as i32;
    }
    // Near-seam bands `width..2 * width` and `-width..0`, checked in
    // `i64`: at the widest non-power-of-two period the width is
    // `2^31 - 16`, where wrapping `i32` add/subtract would alias a
    // column near `i32::MIN` into the east band (and overflow
    // subtracting the width back out). One unsigned compare per
    // band, as in `wrap_axis`.
    let width = i64::from(width);
    let c = i64::from(c);
    if ((c - width) as u64) < width as u64 {
        (c - width) as i32
    } else if ((c + width) as u64) < width as u64 {
        (c + width) as i32
    } else {
        // The chunk is outside `-period..2 * period`, so every
        // stored/near-seam check in `wrap_axis` would miss too;
        // divide directly. The stored chunk's corner plus the
        // offset in the chunk: no intermediate that can overflow
        // at the ends of the `i32` range.
        (c as i32 >> 4).rem_euclid(period).wrapping_shl(4) | (c as i32 & 15)
    }
}

/// A level's chunk alias, or none: what storage keys by. Cheap to clone.
///
/// The repeating alias the Bedrock server installs from the environment is kept
/// typed, rather than erased behind `ChunkAlias`: its constructor has already
/// established idempotence and block representability, so the hot canonicalisation
/// path does not repeat those checks (or a virtual call) for every position.
/// It is also stored inline, not behind an `Arc`: it is `Copy`, so cloning
/// a repeating [`LevelAlias`] — which `World::alias` and every `set_alias`
/// install do — is a plain copy with no
/// heap allocation or atomic refcount traffic. Only a custom alias, which
/// must erase its type, pays for the `Arc`. That `Arc` is boxed, so its
/// fat pointer does not inflate every [`LevelAlias`] — the none/repeating
/// values production actually stores and clones — from 16 to 24 bytes;
/// the custom path (no production caller) pays the extra allocation on
/// construction and clone instead. Custom aliases retain the
/// checked dynamic path.
#[derive(Clone, Debug, Default)]
pub struct LevelAlias(LevelAliasInner);

#[derive(Clone, Debug, Default)]
enum LevelAliasInner {
    #[default]
    None,
    Repeating(RepeatingChunks),
    Custom(Box<Arc<dyn ChunkAlias>>),
}

impl LevelAlias {
    /// A level with a custom alias (or none). No production caller
    /// (production builds it through [`Self::from_env`]); `pub` only for
    /// tests/`test-support`, `pub(crate)` otherwise, compile-enforced.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(alias: Option<Arc<dyn ChunkAlias>>) -> Self {
        Self::from_custom(alias)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)] // no production caller; kept pub(crate) so the custom-alias path stays compile-checked
    pub(crate) fn new(alias: Option<Arc<dyn ChunkAlias>>) -> Self {
        Self::from_custom(alias)
    }
    fn from_custom(alias: Option<Arc<dyn ChunkAlias>>) -> Self {
        match alias {
            Some(alias) => {
                probe_idempotent(alias.as_ref());
                Self(LevelAliasInner::Custom(Box::new(alias)))
            }
            None => Self::default(),
        }
    }
    /// A repeating-X level or torus; `None` for non-positive or over-wide periods,
    /// and when neither axis repeats. No production caller (production builds
    /// it through [`Self::from_env`]); `pub` only for tests/`test-support`,
    /// `pub(crate)` otherwise, compile-enforced.
    #[cfg(any(test, feature = "test-support"))]
    pub fn repeating(period_x: Option<i32>, period_z: Option<i32>) -> Option<Self> {
        Self::from_repeating(period_x, period_z)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn repeating(period_x: Option<i32>, period_z: Option<i32>) -> Option<Self> {
        Self::from_repeating(period_x, period_z)
    }
    fn from_repeating(period_x: Option<i32>, period_z: Option<i32>) -> Option<Self> {
        RepeatingChunks::new(period_x, period_z)
            .map(|alias| Self(LevelAliasInner::Repeating(alias)))
    }
    /// The level alias the Bedrock server installs at world construction, from
    /// `VELORS_CHUNK_REPEAT_X` / `VELORS_CHUNK_REPEAT_Z` (repeat periods in chunks;
    /// either or both for a repeating axis / torus). Both unset is no alias (vanilla).
    /// A set-but-invalid period is an error naming the variable, never a silently
    /// un-aliased level: the caller refuses to start rather than serve a different
    /// world than the one configured.
    pub fn from_env() -> Result<Self, String> {
        // `var_os`, not `var(..).ok()`: a set-but-non-UTF-8 period must error like any
        // other invalid period, never read as unset and silently serve an un-aliased level.
        fn value(name: &str) -> Result<Option<String>, String> {
            match std::env::var_os(name) {
                None => Ok(None),
                Some(v) => v
                    .into_string()
                    .map(Some)
                    .map_err(|_| format!("{name} is not a chunk repeat period (not UTF-8)")),
            }
        }
        Self::from_env_values(
            value("VELORS_CHUNK_REPEAT_X")?.as_deref(),
            value("VELORS_CHUNK_REPEAT_Z")?.as_deref(),
        )
    }
    /// [`Self::from_env`] over already-read values (the testable core): `None`/blank
    /// is unset; a set value must parse as an accepted repeat period.
    fn from_env_values(x: Option<&str>, z: Option<&str>) -> Result<Self, String> {
        fn period(name: &str, value: Option<&str>) -> Result<Option<i32>, String> {
            match value.map(str::trim) {
                None | Some("") => Ok(None),
                Some(v) => v
                    .parse::<i32>()
                    .map(Some)
                    .map_err(|_| format!("{name}={v:?} is not a chunk repeat period")),
            }
        }
        let period_x = period("VELORS_CHUNK_REPEAT_X", x)?;
        let period_z = period("VELORS_CHUNK_REPEAT_Z", z)?;
        if period_x.is_none() && period_z.is_none() {
            return Ok(Self::default());
        }
        Self::repeating(period_x, period_z).ok_or_else(|| {
            format!(
                "VELORS_CHUNK_REPEAT_X={period_x:?} VELORS_CHUNK_REPEAT_Z={period_z:?}: \
                 repeat periods must be in 1..={}",
                RepeatingChunks::MAX_PERIOD
            )
        })
    }
    /// Whether the level has an alias.
    #[inline(always)]
    #[must_use]
    pub fn is_some(&self) -> bool {
        !matches!(self.0, LevelAliasInner::None)
    }
    /// The stored chunk chunk (`cx`, `cz`) names.
    #[inline(always)]
    #[must_use]
    pub fn chunk(&self, cx: i32, cz: i32) -> (i32, i32) {
        match &self.0 {
            LevelAliasInner::None => (cx, cz),
            LevelAliasInner::Repeating(alias) => {
                let [x, z] = alias.stored(cx, cz);
                (x, z)
            }
            LevelAliasInner::Custom(alias) => {
                let [x, z] = alias.stored(cx, cz);
                // A chunk stored as itself needs neither check below:
                // representability exempts an unmoved axis, and
                // idempotence for it is this very lookup (`stored` is
                // pure, so `stored(x, z)` would repeat it exactly and
                // answer `[x, z]`), so return instead of paying a
                // second virtual call to re-ask the same question.
                // Only a moved chunk can break either rule, and it
                // still takes both checks.
                if x == cx && z == cz {
                    return (x, z);
                }
                // The probe at level open samples this, but an alias can still store a
                // chunk without block coordinates at an unsampled position; refuse it
                // here rather than let `block` wrap its corner onto another chunk.
                assert_block_representable(cx, cz, x, z);
                // Likewise idempotence: an unsampled position whose stored chunk maps
                // on again would make canonicalisation non-idempotent (a store keyed
                // by `chunk(c)` and one keyed by `chunk(chunk(c))` would disagree),
                // so refuse it at this lookup, not as split entries later.
                assert_eq!(
                    alias.stored(x, z),
                    [x, z],
                    "a chunk alias must map a stored chunk to itself: ({cx}, {cz}) is \
                     stored at ({x}, {z}), which it maps on again"
                );
                (x, z)
            }
        }
    }
    /// The stored chunk `pos` names, for callers keyed by [`ChunkPos`] (chunk storage).
    #[inline(always)]
    #[must_use]
    pub fn chunk_pos(&self, pos: ChunkPos) -> ChunkPos {
        let (x, z) = self.chunk(pos.x, pos.z);
        ChunkPos::new(x, z)
    }
    /// The stored block column block column (`x`, `z`) names: moved by its chunk's offset.
    #[inline(always)]
    #[must_use]
    pub fn block(&self, x: i32, z: i32) -> (i32, i32) {
        // One dispatch, not `is_some` then `chunk`'s: no alias is the
        // identity, and a repeating alias wraps each axis
        // independently (`wrap_block_axis`), so columns already stored
        // on both axes — re-canonicalising an already-canonical key,
        // the store-lookup case `wrap_axis`'s stored check exists for
        // — return for two unsigned compares, and a column stored on
        // only one axis returns that axis as-is instead of paying a
        // second dispatch plus its `wrap_axis` and corner rebuild
        // alongside the alias axis's wrap. A custom alias falls
        // through unchanged, so its checked `chunk` path
        // (representability and idempotence asserts) still runs for
        // every column.
        match &self.0 {
            LevelAliasInner::None => (x, z),
            LevelAliasInner::Repeating(alias) => (
                wrap_block_axis(x, alias.period_x),
                wrap_block_axis(z, alias.period_z),
            ),
            LevelAliasInner::Custom(_) => {
                // The stored chunk's corner plus the offset in the
                // chunk: no intermediate that can overflow at the
                // ends of the i32 range.
                let (sx, sz) = self.chunk(x >> 4, z >> 4);
                (sx.wrapping_shl(4) | (x & 15), sz.wrapping_shl(4) | (z & 15))
            }
        }
    }
    /// The stored block `pos` names (its Y unchanged), for callers keyed by [`BlockPos`]
    /// (block entities, scheduled ticks, block events).
    #[inline(always)]
    #[must_use]
    pub fn block_pos(&self, pos: BlockPos) -> BlockPos {
        let (x, z) = self.block(pos.x, pos.z);
        BlockPos::new(x, pos.y, z)
    }
    /// The block column stored block column (`x`, `z`) is named by in chunk
    /// (`cx`, `cz`): the inverse of [`Self::block`] for that chunk, shifting
    /// by the whole-chunk offset between the chunk and the stored chunk it
    /// names. This is what re-stamping a stored chunk for a requested alias
    /// chunk must shift its stored absolute keys (biome overrides) by.
    /// `None` when (`x`, `z`) is not a column of the stored chunk at all
    /// (it is then no stored key of this chunk, and shifting it could
    /// return a column that does not canonicalise back to it), and when
    /// that alias column has no `i32` block coordinates (the requested
    /// chunk sits outside `-2^27..2^27` on an axis, or the shift
    /// itself leaves the range): such a key cannot be named, so the caller
    /// drops it rather than wrap it onto another chunk's blocks. The
    /// stored-column check is what refuses the identity-axis case the
    /// shift alone cannot: a repeating-X level asked for chunk
    /// `(5, i32::MAX)` shifts Z by zero, so without it a stored column
    /// would be "named" in a chunk whose Z has no block coordinates and
    /// which the returned column is not in. The shift is computed in
    /// `i64`: `(cx - stored_cx) * 16` overflows an `i32`
    /// long before the shifted column does (a stored column at
    /// `i32::MIN` named in the last block chunk shifts to `i32::MAX`, a
    /// shift of `2^32 - 1`), and computing it in `i32` panicked in debug
    /// builds and wrapped in release ones even when there was no key to
    /// shift.
    // `#[inline]`: called per stored key (biome-override remap) from
    // another crate, like the `inline(always)` canonicalisers above.
    #[inline]
    pub fn block_in_chunk_alias(
        &self,
        cx: i32,
        cz: i32,
        x: i32,
        z: i32,
    ) -> Option<(i32, i32)> {
        let (sx, sz) = self.chunk(cx, cz);
        if x >> 4 != sx || z >> 4 != sz {
            return None;
        }
        // The requested chunk is the stored chunk itself (every chunk of
        // a no-alias level, and the stored range of a repeating one): the
        // column is named as itself, so skip the `i64` shift arithmetic
        // below, which would only add zero and range-check the column
        // back to itself. This runs per stored key on the biome-override
        // remap, where on a no-alias level the identity naming is every
        // key. The stored-column check above still runs first, so a
        // column outside this chunk is refused exactly as before.
        if cx == sx && cz == sz {
            return Some((x, z));
        }
        // Per axis, not both-or-neither: a single-axis repeat (the
        // production ring) shifts one axis and leaves the other the
        // identity on every alias chunk, and a torus chunk stored on
        // one axis does the same, so the identity axis returns its
        // column as-is instead of paying the `i64` shift and
        // range-check that would only add zero to it. Only a shifted
        // axis takes the `i64` path (see the doc comment for why the
        // shift itself needs `i64`).
        fn shift_axis(requested: i32, stored: i32, column: i32) -> Option<i32> {
            if requested == stored {
                Some(column)
            } else {
                i32::try_from(
                    i64::from(column) + (i64::from(requested) - i64::from(stored)) * 16,
                )
                .ok()
            }
        }
        Some((shift_axis(cx, sx, x)?, shift_axis(cz, sz, z)?))
    }
    /// The horizontal direction from block column (`ax`, `az`) to block column
    /// (`bx`, `bz`) when they are neighbours in the level — including across an
    /// alias seam, where the stored columns are not literally adjacent (a
    /// repeating-X level of period 4: stored block 63's east neighbour is
    /// block 64, stored as block 0, so 63 and 0 are neighbours east/west).
    /// `None` when the columns name the same stored block or are not
    /// neighbours. Arguments may be any alias of each column. This is the
    /// adjacency double-chest pairing and validity must use: literal
    /// `|ax - bx| + |az - bz| == 1` on stored columns refuses every pair
    /// spanning a seam, and on uncanonicalised columns misses the stored
    /// partner entirely. Adjacency is symmetric: a seam may be visible
    /// stepping from one stored column but not the other (chunk 1 aliasing
    /// chunk 0 makes block 15's east neighbour block 0, while stepping
    /// west from stored block 0 lands on block -1, not 15 — the west
    /// neighbour is seen through block 0's alias at block 16), so each
    /// direction is checked from both stored columns, or pairing would
    /// depend on which chest was clicked first. A custom alias can also
    /// seam only at a given column, not at either stored column (chunk 4
    /// aliasing chunk 0 and chunk 5 aliasing chunk 2 makes blocks 79 and
    /// 80 literal neighbours naming stored blocks 15 and 32, while
    /// stepping from the stored columns lands on blocks 16 and 31), so
    /// each direction is checked from both given columns too: a step
    /// from a given column naming the other stored block is a witnessed
    /// neighbour in the level, and refusing it would make adjacency
    /// depend on which alias was clicked. With no alias or a repeating
    /// alias (the production kinds) the answer is computed directly
    /// from the stored columns — a unit step, or the seam wrap from
    /// the last stored column to the first — and only a custom alias
    /// takes the witnessed stepping path. Honest limit: adjacency a
    /// custom alias witnesses only through representatives that are
    /// neither the stored nor the given columns cannot be discovered
    /// from a black-box alias and is not reported.
    #[must_use]
    pub fn block_direction_to(
        &self,
        ax: i32,
        az: i32,
        bx: i32,
        bz: i32,
    ) -> Option<(i32, i32)> {
        // One dispatch, not `block`'s plus a second match for the
        // periods: the none/repeating arms canonicalise inline (the
        // identity, resp. `wrap_block_axis` per axis, exactly as
        // `block` does) and carry their periods out with the stored
        // columns. Only a custom alias re-enters `block`'s checked
        // path, and it is the cold arm.
        let (a, b, periods) = match &self.0 {
            LevelAliasInner::None => ((ax, az), (bx, bz), Some((0, 0))),
            LevelAliasInner::Repeating(alias) => (
                (
                    wrap_block_axis(ax, alias.period_x),
                    wrap_block_axis(az, alias.period_z),
                ),
                (
                    wrap_block_axis(bx, alias.period_x),
                    wrap_block_axis(bz, alias.period_z),
                ),
                Some((alias.period_x, alias.period_z)),
            ),
            LevelAliasInner::Custom(_) => (self.block(ax, az), self.block(bx, bz), None),
        };
        if a == b {
            return None;
        }
        // No alias / repeating (the production kinds): neighbours are
        // decided directly from the stored columns. On a repeating axis
        // the stored columns span `0..period * 16`, so east/west (resp.
        // north/south) is a unit step or the seam wrap from the last
        // stored column to the first (`dx == -(width - 1)` east,
        // `dx == width - 1` west); on an axis that does not repeat only
        // the unit step counts, and at the `i32` ends it cannot occur:
        // the diffs are widened to `i64`, so a step past an end never
        // wraps onto the far side. This answers exactly what stepping
        // each stored column through `chunk` answered, without up to
        // eight stepped chunk lookups (and their `i64` div/rem) per
        // call; the equivalence is pinned by
        // `direct_adjacency_matches_stepped_adjacency` below. Only a
        // custom alias, whose seams are not known from the stored
        // columns alone, takes the witnessed stepping path. The axis
        // that does not move decides first, so a diagonal pair (and a
        // unit step, the ordinary neighbour) never computes either
        // seam width; only a same-row/column pair further apart than
        // one column computes its own axis's seam.
        if let Some((period_x, period_z)) = periods {
            let dx = i64::from(b.0) - i64::from(a.0);
            let dz = i64::from(b.1) - i64::from(a.1);
            return if dz == 0 {
                if dx == 1 {
                    Some((1, 0))
                } else if dx == -1 {
                    Some((-1, 0))
                } else if period_x > 0 && dx == -(i64::from(period_x) * 16 - 1) {
                    Some((1, 0))
                } else if period_x > 0 && dx == i64::from(period_x) * 16 - 1 {
                    Some((-1, 0))
                } else {
                    None
                }
            } else if dx == 0 {
                if dz == 1 {
                    Some((0, 1))
                } else if dz == -1 {
                    Some((0, -1))
                } else if period_z > 0 && dz == -(i64::from(period_z) * 16 - 1) {
                    Some((0, 1))
                } else if period_z > 0 && dz == i64::from(period_z) * 16 - 1 {
                    Some((0, -1))
                } else {
                    None
                }
            } else {
                None
            };
        }
        // Custom alias only from here. The stored column one step from
        // column `from` (a stored or a given column, widened to i64),
        // or `None` when that step names no block column.
        let stepped = |from: (i64, i64), dx: i32, dz: i32| {
            // Step in i64, then canonicalise in chunk space: one step past
            // an i32 block end still names an i32 chunk (`2^27` east of
            // `i32::MAX`, `-2^27 - 1` west of `i32::MIN`), so every alias
            // kind — repeating, custom, or none — resolves its seam the
            // same way, with no wrapping i32 arithmetic. A stored chunk
            // outside `-2^27..2^27` has no block coordinates (an identity
            // axis stepped past the end, or no alias at all): that
            // neighbour is no neighbour, never a wrap onto the far side.
            let (nx, nz) = (from.0 + i64::from(dx), from.1 + i64::from(dz));
            let (scx, scz) = self.chunk(
                i32::try_from(nx.div_euclid(16))
                    .expect("one step past an i32 block still names an i32 chunk"),
                i32::try_from(nz.div_euclid(16))
                    .expect("one step past an i32 block still names an i32 chunk"),
            );
            (BLOCK_CHUNK_RANGE.contains(&scx) && BLOCK_CHUNK_RANGE.contains(&scz)).then(|| {
                (
                    scx.wrapping_shl(4) | nx.rem_euclid(16) as i32,
                    scz.wrapping_shl(4) | nz.rem_euclid(16) as i32,
                )
            })
        };
        // Only a custom alias reaches here, and only it can seam at a
        // given column alone, so both the stored and the given columns
        // are stepped as witnesses (see the doc comment above). A
        // given column that is already its stored column is not
        // stepped again: `stored` is pure (see `ChunkAlias`), so that
        // step would repeat the stored column's lookup exactly, and
        // skipping it halves the stepped lookups of the ordinary
        // stored-column pair (8, not 16, when neither direction
        // matches and nothing short-circuits).
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if stepped((i64::from(a.0), i64::from(a.1)), dx, dz) == Some(b)
                || stepped((i64::from(b.0), i64::from(b.1)), -dx, -dz) == Some(a)
                || ((ax, az) != a
                    && stepped((i64::from(ax), i64::from(az)), dx, dz) == Some(b))
                || ((bx, bz) != b
                    && stepped((i64::from(bx), i64::from(bz)), -dx, -dz) == Some(a))
            {
                return Some((dx, dz));
            }
        }
        None
    }
}

/// Refuse a chunk moved to a stored chunk without block coordinates (see
/// `ChunkAlias::stored`): a moved axis must land in `-2^27..2^27`, the chunks whose 16
/// blocks all fit an `i32`. [`RepeatingChunks`] keeps its repeating axes inside this by
/// refusing larger periods; a custom alias is held to the same bound, or
/// `block_pos(p).chunk()` would differ from `chunk_pos(p.chunk())`. An axis left where it
/// is is exempt however far out it sits: a block's chunk (`block >> 4`) is always inside
/// the range, so an unmoved axis outside it is named by chunk storage only and `block`
/// never wraps it. (Without the exemption a repeating-X level would be refused at level
/// open for its identity Z axis at the probe's extremes.)
fn assert_block_representable(cx: i32, cz: i32, sx: i32, sz: i32) {
    assert!(
        (sx == cx || BLOCK_CHUNK_RANGE.contains(&sx))
            && (sz == cz || BLOCK_CHUNK_RANGE.contains(&sz)),
        "a chunk alias must store chunks with block coordinates: ({cx}, {cz}) is stored at \
         ({sx}, {sz}), whose blocks do not fit an i32"
    );
}

/// The check of `ChunkAlias::stored`'s contract at a spread of chunks, in every build: a
/// stored chunk names itself (`stored(stored(c)) == stored(c)`) and every axis it moves
/// lands on a chunk with block coordinates. An alias that breaks it would move writes to a
/// chunk that maps on again (or wrap its blocks onto another chunk), so it fails here, at
/// level open, not as lost blocks later; a release build must not be the one that accepts
/// it silently. Idempotence is checked first so an alias that shifts every chunk on again
/// is refused for that, not for the unrepresentable chunk the shift reaches at the
/// extremes. 81 sampled positions (each probed, then its stored chunk probed
/// again for idempotence), once per level open.
fn probe_idempotent(alias: &dyn ChunkAlias) {
    const AT: [i32; 9] = [i32::MIN, -1_000_003, -4097, -65, -1, 0, 63, 4099, i32::MAX];
    for x in AT {
        for z in AT {
            let [sx, sz] = alias.stored(x, z);
            assert_eq!(
                alias.stored(sx, sz),
                [sx, sz],
                "a chunk alias must map a stored chunk to itself: ({x}, {z}) is stored at \
                 ({sx}, {sz}), which it maps on again"
            );
            assert_block_representable(x, z, sx, sz);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in: X repeats every `.0` chunks.
    #[derive(Debug)]
    struct RepeatX(i32);
    impl ChunkAlias for RepeatX {
        fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
            [cx.rem_euclid(self.0), cz]
        }
    }

    /// An alias clamping every chunk to the boundary stored chunks
    /// (`-2^27` and `2^27 - 1`) on both axes.
    #[derive(Debug)]
    struct Clamp;
    impl ChunkAlias for Clamp {
        fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
            [
                cx.clamp(-(1 << 27), (1 << 27) - 1),
                cz.clamp(-(1 << 27), (1 << 27) - 1),
            ]
        }
    }

    /// An alias that maps a stored chunk on again breaks the contract, and every build refuses
    /// it at level open (the probe is not debug-only, so neither is this test).
    #[test]
    #[should_panic(expected = "must map a stored chunk to itself")]
    fn an_alias_that_maps_a_stored_chunk_on_is_refused() {
        #[derive(Debug)]
        struct Shift;
        impl ChunkAlias for Shift {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                [cx.wrapping_add(1), cz]
            }
        }
        LevelAlias::new(Some(std::sync::Arc::new(Shift)));
    }

    /// A block at the ends of the i32 range maps without overflowing, flooring as below zero.
    #[test]
    fn a_block_at_the_ends_of_the_range_maps_to_its_stored_chunk() {
        let alias = LevelAlias::new(Some(std::sync::Arc::new(RepeatX(4))));
        assert_eq!(alias.block(i32::MIN, 0), (0, 0));
        assert_eq!(alias.block(i32::MAX, -1), (63, -1));
        assert_eq!(alias.block(-1, 5), (63, 5));
    }

    #[test]
    fn no_alias_is_identity_and_blocks_move_by_their_chunks_offset() {
        let none = LevelAlias::default();
        assert_eq!(none.chunk(-9, 4), (-9, 4));
        assert_eq!(none.block(-130, 7), (-130, 7));
        let ring = LevelAlias::new(Some(Arc::new(RepeatX(4))));
        assert_eq!(ring.chunk(5, -2), (1, -2));
        assert_eq!(ring.chunk(-1, 0), (3, 0));
        // Block -1 is in chunk -1, stored as chunk 3: block 63, same Z.
        assert_eq!(ring.block(-1, -20), (63, -20));
        assert_eq!(ring.block(64 + 17, 3), (17, 3));
        assert_eq!(ring.block(17, 3), (17, 3));
    }

    /// The repeating/torus constructor refuses no-repeat and non-positive periods, and a torus
    /// canonicalises both axes (negatives and the i32 extremes included) idempotently.
    #[test]
    fn repeating_chunks_refuses_bad_periods_and_a_torus_wraps_both_axes() {
        assert_eq!(RepeatingChunks::new(None, None), None);
        assert_eq!(RepeatingChunks::new(Some(0), None), None);
        assert_eq!(RepeatingChunks::new(Some(-3), Some(4)), None);
        assert_eq!(RepeatingChunks::new(None, Some(0)), None);
        assert!(LevelAlias::repeating(None, None).is_none());
        assert!(LevelAlias::repeating(Some(0), None).is_none());
        // A period past MAX_PERIOD would wrap stored block corners past i32::MAX and collide
        // distinct stored chunks' blocks; MAX_PERIOD itself keeps the last stored block at
        // exactly i32::MAX.
        assert_eq!(
            RepeatingChunks::new(Some(RepeatingChunks::MAX_PERIOD + 1), None),
            None
        );
        assert_eq!(RepeatingChunks::new(None, Some(i32::MAX)), None);
        let widest = LevelAlias::repeating(Some(RepeatingChunks::MAX_PERIOD), None).unwrap();
        assert_eq!(widest.block(i32::MAX, 0), (i32::MAX, 0));
        assert_eq!(widest.block(-1, 0), (i32::MAX, 0));

        let torus = RepeatingChunks::new(Some(4), Some(3)).unwrap();
        assert_eq!(torus.stored(-1, -1), [3, 2]);
        assert_eq!(torus.stored(8, 9), [0, 0]);
        assert_eq!(torus.stored(i32::MIN, i32::MAX), [0, 1]);
        for cx in -9..=9 {
            for cz in -9..=9 {
                let [sx, sz] = torus.stored(cx, cz);
                assert!((0..4).contains(&sx) && (0..3).contains(&sz));
                assert_eq!(torus.stored(sx, sz), [sx, sz]);
            }
        }
        // One repeating axis leaves the other axis' chunks stored as themselves.
        let ring = RepeatingChunks::new(None, Some(2)).unwrap();
        assert_eq!(ring.stored(-7, -1), [-7, 1]);
    }

    /// The power-of-two mask fast path in `wrap_axis` and the plain-`i32`
    /// period encoding (`0` = axis does not repeat) agree with
    /// `rem_euclid` at the extremes, for period 1 and `MAX_PERIOD`
    /// included; the identity axis takes the same mask (`c & -1 == c`)
    /// and stays itself at the extremes on either axis, non-power-of-two
    /// periods keep the division path, and the plain-`i32` encoding
    /// keeps `RepeatingChunks` at 8 bytes.
    #[test]
    fn repeating_mask_fast_path_matches_rem_euclid_and_stays_small() {
        const AT: [i32; 9] = [i32::MIN, -1_000_003, -65, -1, 0, 1, 63, 4099, i32::MAX];
        for period in [1, 2, 4, 16, RepeatingChunks::MAX_PERIOD, 3, 6, 1000] {
            let alias = LevelAlias::repeating(Some(period), None).unwrap();
            for cx in AT {
                assert_eq!(alias.chunk(cx, -7), (cx.rem_euclid(period), -7));
            }
            let alias_z = LevelAlias::repeating(None, Some(period)).unwrap();
            for cz in AT {
                assert_eq!(alias_z.chunk(i32::MIN, cz), (i32::MIN, cz.rem_euclid(period)));
            }
        }
        // The identity axis (`period == 0`) takes the same mask path
        // (`c & -1 == c`): its chunk is itself at the extremes, on
        // either axis, while the repeating axis still wraps.
        let ring_x = LevelAlias::repeating(Some(4), None).unwrap();
        assert_eq!(ring_x.chunk(i32::MIN, i32::MAX), (0, i32::MAX));
        assert_eq!(ring_x.chunk(i32::MAX, i32::MIN), (3, i32::MIN));
        let ring_z = LevelAlias::repeating(None, Some(4)).unwrap();
        assert_eq!(ring_z.chunk(i32::MAX, i32::MIN), (i32::MAX, 0));
        assert_eq!(ring_z.chunk(i32::MIN, i32::MAX), (i32::MIN, 3));
        assert_eq!(std::mem::size_of::<RepeatingChunks>(), 8);
    }

    /// The stored-chunk fast path in `wrap_axis` (non-power-of-two
    /// periods only; power-of-two periods mask first) answers exactly
    /// `rem_euclid` at its boundaries: `period - 1` is stored and stays,
    /// `period` wraps to 0, and `-1` wraps to `period - 1` rather than
    /// reading as stored through the unsigned compare. The widest
    /// non-power-of-two period is included, where `period + 1` is still
    /// an ordinary chunk.
    #[test]
    fn stored_chunk_fast_path_matches_rem_euclid_at_its_boundaries() {
        for period in [3, 6, 1000, RepeatingChunks::MAX_PERIOD - 1] {
            let alias_x = LevelAlias::repeating(Some(period), None).unwrap();
            let alias_z = LevelAlias::repeating(None, Some(period)).unwrap();
            for c in [
                -period - 1,
                -period,
                -1,
                0,
                1,
                period - 1,
                period,
                period + 1,
            ] {
                assert_eq!(alias_x.chunk(c, -7), (c.rem_euclid(period), -7));
                assert_eq!(alias_z.chunk(-7, c), (-7, c.rem_euclid(period)));
            }
            // Stored chunks are fixed points on both axes (the fast
            // path's whole claim), sampled across the stored range.
            for c in [0, period / 2, period - 1] {
                assert_eq!(alias_x.chunk(c, c), (c, c));
                assert_eq!(alias_z.chunk(c, c), (c, c));
            }
        }
        // Exhaustive around a small period, negatives included.
        let alias = LevelAlias::repeating(Some(3), Some(5)).unwrap();
        for cx in -10..=10 {
            for cz in -10..=10 {
                assert_eq!(alias.chunk(cx, cz), (cx.rem_euclid(3), cz.rem_euclid(5)));
            }
        }
    }

    /// The near-seam fast paths in `wrap_axis` (one period either side
    /// of the stored range, wrapped by add/subtract instead of
    /// `rem_euclid`'s division) answer exactly `rem_euclid` at every
    /// boundary they claim and just past it: `2 * period - 1` is the
    /// last chunk the subtract wraps, `2 * period` falls through to
    /// the division, `-period` is the first chunk the add wraps, and
    /// `-period - 1` falls through. The `i32` extremes must also fall
    /// through (their wrapping add/subtract casts above `period`),
    /// never wrap onto a stored chunk. The widest non-power-of-two
    /// period is included, where `2 * period` is still an ordinary
    /// chunk.
    #[test]
    fn near_seam_fast_paths_match_rem_euclid_at_their_boundaries() {
        for period in [3, 5, 6, 1000, RepeatingChunks::MAX_PERIOD - 1] {
            let alias_x = LevelAlias::repeating(Some(period), None).unwrap();
            let alias_z = LevelAlias::repeating(None, Some(period)).unwrap();
            for c in [
                i32::MIN,
                -2 * period - 1,
                -2 * period,
                -period - 1,
                -period,
                -period + 1,
                -1,
                period,
                period + 1,
                2 * period - 1,
                2 * period,
                2 * period + 1,
                i32::MAX,
            ] {
                assert_eq!(alias_x.chunk(c, -7), (c.rem_euclid(period), -7));
                assert_eq!(alias_z.chunk(-7, c), (-7, c.rem_euclid(period)));
            }
            // The seam neighbours themselves, named plainly.
            assert_eq!(alias_x.chunk(-1, 0), (period - 1, 0));
            assert_eq!(alias_x.chunk(period, 0), (0, 0));
        }
        // Exhaustive across both near-seam bands of small periods.
        for period in [3, 5, 6, 7] {
            let alias = LevelAlias::repeating(Some(period), Some(period)).unwrap();
            for c in -2 * period - 2..=2 * period + 2 {
                assert_eq!(
                    alias.chunk(c, c),
                    (c.rem_euclid(period), c.rem_euclid(period))
                );
            }
        }
    }

    /// The stored-block fast path in `block` (a repeating alias whose
    /// columns are already stored on both axes returns them unchanged,
    /// skipping `wrap_axis`) answers exactly the wrap at its
    /// boundaries: the last stored column (`period * 16 - 1`) stays,
    /// the first alias column past it wraps to 0, and `-1` wraps to
    /// the last stored column rather than reading as stored through
    /// the unsigned compare. Power-of-two and other periods, period 1
    /// and the widest periods are included; a single repeating axis
    /// keeps its identity axis' column exact at the `i32` ends, and a
    /// custom alias still canonicalises through its checked path.
    #[test]
    fn stored_block_columns_stay_and_alias_columns_still_wrap() {
        for period in [
            1,
            3,
            4,
            1000,
            RepeatingChunks::MAX_PERIOD - 1,
            RepeatingChunks::MAX_PERIOD,
        ] {
            // Z repeats every 3 chunks: stored columns `0..48`.
            let alias = LevelAlias::repeating(Some(period), Some(3)).unwrap();
            let last = (i64::from(period) * 16 - 1) as i32;
            assert_eq!(alias.block(0, 0), (0, 0));
            assert_eq!(alias.block(last, 47), (last, 47));
            assert_eq!(alias.block(-1, -1), (last, 47));
            if period < RepeatingChunks::MAX_PERIOD {
                assert_eq!(alias.block(last + 1, 48), (0, 0));
            }
            // One axis stored, the other an alias column: not the
            // fast path, and still exact on both axes.
            assert_eq!(alias.block(last, 48), (last, 0));
            assert_eq!(alias.block(-1, 47), (last, 47));
        }
        // Single repeating axis: the identity axis' column is stored
        // however far out, ends included, while the repeating axis
        // still wraps its alias columns.
        let ring_x = LevelAlias::repeating(Some(3), None).unwrap();
        assert_eq!(ring_x.block(47, i32::MIN), (47, i32::MIN));
        assert_eq!(ring_x.block(47, i32::MAX), (47, i32::MAX));
        assert_eq!(ring_x.block(48, i32::MAX), (0, i32::MAX));
        assert_eq!(ring_x.block(-1, i32::MIN), (47, i32::MIN));
        // Custom alias: no fast path, stored and alias columns alike
        // canonicalise through the checked `chunk` path.
        let custom = LevelAlias::new(Some(Arc::new(RepeatX(4))));
        assert_eq!(custom.block(63, -17), (63, -17));
        assert_eq!(custom.block(64, -17), (0, -17));
    }

    /// `block` wraps each repeating axis independently
    /// (`wrap_block_axis`: a stored axis returns as-is, an alias axis
    /// wraps by its chunk), so it must answer exactly what the
    /// whole-chunk lookup it replaced answered — the stored chunk's
    /// corner plus the in-chunk offset, via `chunk` as the oracle —
    /// for stored/stored, stored/alias, alias/stored and alias/alias
    /// column pairs alike, single-axis repeats and the `i32` ends
    /// included.
    #[test]
    fn block_wrapping_each_axis_matches_the_chunk_lookup() {
        const AT: [i32; 16] = [
            i32::MIN,
            i32::MIN + 15,
            -65,
            -48,
            -17,
            -16,
            -1,
            0,
            15,
            16,
            47,
            48,
            63,
            64,
            127,
            i32::MAX,
        ];
        let aliases = [
            LevelAlias::repeating(Some(1), None).unwrap(),
            LevelAlias::repeating(None, Some(3)).unwrap(),
            LevelAlias::repeating(Some(3), Some(4)).unwrap(),
            LevelAlias::repeating(Some(4), Some(3)).unwrap(),
            LevelAlias::repeating(Some(1000), Some(6)).unwrap(),
            LevelAlias::repeating(
                Some(RepeatingChunks::MAX_PERIOD - 1),
                Some(RepeatingChunks::MAX_PERIOD),
            )
            .unwrap(),
        ];
        for alias in &aliases {
            for &x in &AT {
                for &z in &AT {
                    let (sx, sz) = alias.chunk(x >> 4, z >> 4);
                    assert_eq!(
                        alias.block(x, z),
                        (sx.wrapping_shl(4) | (x & 15), sz.wrapping_shl(4) | (z & 15)),
                        "{alias:?} block ({x}, {z})"
                    );
                }
            }
        }
        // The mixed pairs the per-axis wrap exists for, named plainly:
        // the stored axis is itself, the alias axis wraps.
        let ring = LevelAlias::repeating(Some(3), Some(4)).unwrap();
        assert_eq!(ring.block(47, 64), (47, 0));
        assert_eq!(ring.block(48, 63), (0, 63));
        assert_eq!(ring.block(-1, 63), (47, 63));
        assert_eq!(ring.block(47, -1), (47, 63));
    }

    /// The block-space wraps in `wrap_block_axis` (power-of-two mask,
    /// near-seam add/subtract of the stored width, division only
    /// further out) answer exactly `rem_euclid` of the stored width
    /// at every band boundary and just past it, the widest periods
    /// and the `i32` ends included -- where a wrapping-`i32` band
    /// check would alias `i32::MIN` into the east band at period
    /// `MAX_PERIOD - 1`.
    #[test]
    fn block_space_wraps_match_rem_euclid_at_their_boundaries() {
        for period in [
            1,
            2,
            3,
            5,
            6,
            16,
            1000,
            RepeatingChunks::MAX_PERIOD - 1,
            RepeatingChunks::MAX_PERIOD,
        ] {
            let alias = LevelAlias::repeating(Some(period), None).unwrap();
            let width = i64::from(period) * 16;
            let mut at = vec![i32::MIN, i32::MIN + 15, -1, 0, 1, 15, 16, i32::MAX];
            for v in [
                -2 * width - 1,
                -2 * width,
                -width - 1,
                -width,
                -width + 1,
                width - 1,
                width,
                width + 1,
                2 * width - 1,
                2 * width,
                2 * width + 1,
            ] {
                if let Ok(v) = i32::try_from(v) {
                    at.push(v);
                }
            }
            for c in at {
                assert_eq!(
                    alias.block(c, -7),
                    (i64::from(c).rem_euclid(width) as i32, -7),
                    "period {period} block {c}"
                );
            }
        }
        // Exhaustive across both near-seam bands of small periods.
        for period in [3, 5, 6, 7] {
            let alias = LevelAlias::repeating(Some(period), Some(period)).unwrap();
            let width = period * 16;
            for c in -2 * width - 2..=2 * width + 2 {
                assert_eq!(
                    alias.block(c, c),
                    (c.rem_euclid(width), c.rem_euclid(width)),
                    "period {period} block {c}"
                );
            }
        }
    }

    /// The custom alias's fat pointer is boxed, so it does not inflate
    /// every `LevelAlias` (the none/repeating values production stores
    /// and clones) from 16 to 24 bytes; the boxed custom path still
    /// canonicalises, clone included.
    #[test]
    fn level_alias_stays_small_and_the_boxed_custom_alias_still_works() {
        assert_eq!(std::mem::size_of::<LevelAlias>(), 16);
        let custom = LevelAlias::new(Some(Arc::new(RepeatX(4))));
        assert_eq!(custom.chunk(5, -2), (1, -2));
        assert_eq!(custom.clone().block(-1, -20), (63, -20));
        let repeating = LevelAlias::repeating(Some(4), None).unwrap();
        assert_eq!(repeating.clone().chunk(5, -2), (1, -2));
    }

    /// The typed wrappers stores key by (`chunk_pos`/`block_pos`) agree with `chunk`/`block`
    /// and keep Y.
    #[test]
    fn typed_wrappers_agree() {
        let alias = LevelAlias::repeating(Some(4), Some(3)).unwrap();
        assert!(alias.is_some());
        assert!(!LevelAlias::default().is_some());
        assert_eq!(alias.chunk_pos(ChunkPos::new(-1, 7)), ChunkPos::new(3, 1));
        assert_eq!(
            alias.block_pos(BlockPos::new(-1, 64, 114)),
            BlockPos::new(63, 64, 18)
        );
        assert_eq!(
            LevelAlias::default().block_pos(BlockPos::new(-1, 64, 114)),
            BlockPos::new(-1, 64, 114)
        );
    }

    /// Env wiring: unset/blank is the vanilla identity alias, set periods build the
    /// repeating/torus alias, and invalid periods error instead of silently serving
    /// an un-aliased level.
    #[test]
    fn env_periods_build_the_alias_or_error() {
        assert!(!LevelAlias::from_env_values(None, None).unwrap().is_some());
        assert!(!LevelAlias::from_env_values(Some(" "), Some("")).unwrap().is_some());
        let ring = LevelAlias::from_env_values(Some("4"), None).unwrap();
        assert_eq!(ring.chunk(9, -2), (1, -2));
        let torus = LevelAlias::from_env_values(Some("4"), Some("3")).unwrap();
        assert_eq!(torus.chunk(-1, -1), (3, 2));
        assert!(LevelAlias::from_env_values(Some("0"), None).is_err());
        assert!(LevelAlias::from_env_values(None, Some("-2")).is_err());
        assert!(LevelAlias::from_env_values(Some("wide"), None).is_err());
        assert!(LevelAlias::from_env_values(
            Some(&(RepeatingChunks::MAX_PERIOD + 1).to_string()),
            None
        )
        .is_err());
        // A padded period is the period (config files pad values); a period of
        // 1 collapses every chunk on that axis onto stored chunk 0, keeping
        // only the in-chunk block offset.
        let padded = LevelAlias::from_env_values(Some(" 4 "), None).unwrap();
        assert_eq!(padded.chunk(9, -2), (1, -2));
        let single = LevelAlias::from_env_values(Some("1"), Some("1")).unwrap();
        assert_eq!(single.chunk(-7, 123), (0, 0));
        assert_eq!(single.block(-7, 123), (9, 11));
        assert_eq!(
            single.block_pos(BlockPos::new(-7, 64, 123)),
            BlockPos::new(9, 64, 11)
        );
    }

    /// A single repeating axis leaves the other axis stored as itself, however far out:
    /// construction (whose probe visits the `i32` extremes) and lookups must accept the
    /// identity axis outside the block-coordinate range, while blocks still canonicalise
    /// on the repeating axis and keep the identity axis' block coordinate exact.
    #[test]
    fn a_single_repeating_axis_keeps_its_identity_axis_at_the_extremes() {
        let ring_x = LevelAlias::repeating(Some(4), None).unwrap();
        assert_eq!(ring_x.chunk(i32::MAX, i32::MIN), (3, i32::MIN));
        assert_eq!(ring_x.chunk(i32::MIN, i32::MAX), (0, i32::MAX));
        assert_eq!(ring_x.block(i32::MAX, i32::MIN), (63, i32::MIN));
        assert_eq!(ring_x.block(-1, i32::MAX), (63, i32::MAX));
        // The env path builds the same single-axis alias (only X set).
        let env_x = LevelAlias::from_env_values(Some("4"), None).unwrap();
        assert_eq!(env_x.chunk(9, i32::MIN), (1, i32::MIN));

        let ring_z = LevelAlias::repeating(None, Some(3)).unwrap();
        assert_eq!(ring_z.chunk(i32::MIN, i32::MAX), (i32::MIN, 1));
        assert_eq!(ring_z.block(i32::MIN, i32::MAX), (i32::MIN, 31));
        assert_eq!(ring_z.block(i32::MAX, -1), (i32::MAX, 47));
    }

    /// A custom alias is held to the bound `RepeatingChunks::MAX_PERIOD` enforces: stored
    /// chunks without block coordinates are refused at level open, not wrapped by `block`
    /// onto another chunk's blocks.
    #[test]
    #[should_panic(expected = "must store chunks with block coordinates")]
    fn a_custom_alias_storing_chunks_without_block_coordinates_is_refused() {
        // Period 2^28 stores chunks up to 2^28 - 1; chunk -1_000_003 (probed) is stored
        // at 267_435_453, past the last chunk whose blocks fit an i32.
        LevelAlias::new(Some(Arc::new(RepeatX(1 << 28))));
    }

    /// An alias clamping to the boundary stored chunks (`-2^27` and `2^27 - 1`) is
    /// accepted: their corner blocks are exactly `i32::MIN` / `i32::MAX`, and block-keyed
    /// and chunk-keyed canonicalisation name the same chunk.
    #[test]
    fn boundary_stored_chunks_keep_block_and_chunk_canonicalisation_in_agreement() {
        let alias = LevelAlias::new(Some(Arc::new(Clamp)));
        assert_eq!(alias.chunk(i32::MAX, i32::MIN), ((1 << 27) - 1, -(1 << 27)));
        assert_eq!(alias.block(i32::MAX, i32::MIN), (i32::MAX, i32::MIN));
        let pos = BlockPos::new(i32::MAX, 7, i32::MIN);
        assert_eq!(alias.block_pos(pos).chunk(), alias.chunk_pos(pos.chunk()));
    }

    /// The probe samples, so an alias storing an unrepresentable chunk only at an unsampled
    /// position passes level open and is refused at that lookup instead.
    #[test]
    #[should_panic(expected = "must store chunks with block coordinates")]
    fn an_unsampled_unrepresentable_stored_chunk_is_refused_at_lookup() {
        #[derive(Debug)]
        struct Sneaky;
        impl ChunkAlias for Sneaky {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                if cx == 12_345 {
                    [1 << 27, cz]
                } else {
                    [
                        cx.clamp(-(1 << 27), (1 << 27) - 1),
                        cz.clamp(-(1 << 27), (1 << 27) - 1),
                    ]
                }
            }
        }
        let alias = LevelAlias::new(Some(Arc::new(Sneaky)));
        let _ = alias.chunk(12_345, 0);
    }

    /// Likewise a stored chunk that maps on again only at an unsampled position passes
    /// level open and is refused at that lookup, keeping canonicalisation idempotent
    /// everywhere, not just at the probe's samples.
    #[test]
    #[should_panic(expected = "must map a stored chunk to itself")]
    fn an_unsampled_stored_chunk_that_maps_on_is_refused_at_lookup() {
        #[derive(Debug)]
        struct SneakyShift;
        impl ChunkAlias for SneakyShift {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                if cx == 12_345 {
                    [12_346, cz]
                } else if cx == 12_346 {
                    [12_347, cz]
                } else {
                    [cx, cz]
                }
            }
        }
        let alias = LevelAlias::new(Some(Arc::new(SneakyShift)));
        let _ = alias.chunk(12_345, 0);
    }

    /// Naming a stored column in a requested alias chunk is the inverse of
    /// canonicalising it, at the ends of the range included: the shift can
    /// exceed an `i32` while the shifted column still fits, and a requested
    /// chunk without block coordinates names no column at all (`None`,
    /// never a wrap onto another chunk).
    #[test]
    fn a_stored_column_named_in_an_alias_chunk_round_trips() {
        let ring = LevelAlias::repeating(Some(4), Some(3)).unwrap();
        // Stored chunk (1, 2)'s column (17, 33), named in chunk (5, -1).
        assert_eq!(ring.block_in_chunk_alias(5, -1, 17, 33), Some((81, -15)));
        assert_eq!(ring.block(81, -15), (17, 33));
        // The last block chunk (stored chunk 3 on X) names stored column
        // 63 at exactly `i32::MAX`; one chunk further names nothing.
        assert_eq!(
            ring.block_in_chunk_alias((1 << 27) - 1, 0, 63, 0),
            Some((i32::MAX, 0))
        );
        assert_eq!(ring.block_in_chunk_alias(1 << 27, 0, 63, 0), None);
        assert_eq!(ring.block_in_chunk_alias(i32::MAX, 0, 63, 0), None);
        // The first block chunk (stored chunk 0 on X) names stored column
        // 0 at exactly `i32::MIN`; one chunk further names nothing.
        assert_eq!(
            ring.block_in_chunk_alias(-(1 << 27), 0, 0, 0),
            Some((i32::MIN, 0))
        );
        assert_eq!(ring.block_in_chunk_alias(-(1 << 27) - 1, 0, 0, 0), None);
        // A shift wider than an `i32` whose result still fits: an alias
        // storing the last block chunk at the first stored chunk shifts
        // its stored column `i32::MIN` by `2^32 - 16` to `i32::MAX - 15`.
        #[derive(Debug)]
        struct EndsMeet;
        impl ChunkAlias for EndsMeet {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                let sx = if cx >= (1 << 27) - 1 || cx <= -(1 << 27) {
                    -(1 << 27)
                } else {
                    cx
                };
                [sx, cz.clamp(-(1 << 27), (1 << 27) - 1)]
            }
        }
        let ends = LevelAlias::new(Some(Arc::new(EndsMeet)));
        assert_eq!(
            ends.block_in_chunk_alias((1 << 27) - 1, 0, i32::MIN, 0),
            Some((i32::MAX - 15, 0))
        );
        // A column that is not in the stored chunk is no stored key of
        // it: shifting it would return a column that does not
        // canonicalise back to it (81 is stored as 17, not as itself),
        // so it is refused, not shifted into some other chunk.
        assert_eq!(ring.block_in_chunk_alias(5, -1, 81, 33), None);
        assert_eq!(ring.block_in_chunk_alias(5, -1, 17, 81), None);
        // The identity axis of a single-axis repeat, asked past the
        // block-coordinate range: the Z shift is zero, so only the
        // stored-column check refuses naming the column in a chunk it
        // is not in.
        let ring_x = LevelAlias::repeating(Some(4), None).unwrap();
        assert_eq!(ring_x.block_in_chunk_alias(5, i32::MAX, 17, 33), None);
        assert_eq!(ring_x.block_in_chunk_alias(5, 2, 17, 33), Some((81, 33)));
        // No alias: the column is named as itself in its own chunk, and
        // in no other chunk.
        assert_eq!(
            LevelAlias::default().block_in_chunk_alias(-1, 0, -7, 9),
            Some((-7, 9))
        );
        assert_eq!(
            LevelAlias::default().block_in_chunk_alias(i32::MAX, i32::MIN, -7, 9),
            None
        );
    }

    /// The identity-shift fast path in `block_in_chunk_alias` (the
    /// requested chunk is the stored chunk itself) returns the stored
    /// column unchanged at the stored chunk's corners and at the `i32`
    /// ends, still refuses a column outside that chunk, and leaves the
    /// shifted naming of a neighbouring alias chunk — one axis shifted
    /// or both — exactly as the `i64` path computes it.
    #[test]
    fn identity_chunk_alias_naming_returns_the_stored_column_unchanged() {
        // No alias: every chunk is its own stored chunk, ends included.
        let none = LevelAlias::default();
        assert_eq!(
            none.block_in_chunk_alias(-(1 << 27), (1 << 27) - 1, i32::MIN, i32::MAX),
            Some((i32::MIN, i32::MAX))
        );
        assert_eq!(none.block_in_chunk_alias(-1, 0, -16, 15), Some((-16, 15)));
        // A column outside the identity chunk is still refused.
        assert_eq!(none.block_in_chunk_alias(-1, 0, 0, 0), None);

        // Repeating: the stored range's corners name themselves, a
        // column from the next chunk over is refused in the last stored
        // chunk, and that next chunk's shifted naming is unchanged.
        let ring = LevelAlias::repeating(Some(4), Some(3)).unwrap();
        assert_eq!(ring.block_in_chunk_alias(0, 0, 0, 0), Some((0, 0)));
        assert_eq!(ring.block_in_chunk_alias(3, 2, 63, 47), Some((63, 47)));
        assert_eq!(ring.block_in_chunk_alias(3, 2, 64, 47), None);
        assert_eq!(ring.block_in_chunk_alias(4, 3, 0, 0), Some((64, 48)));
        assert_eq!(ring.block(64, 48), (0, 0));
        // One axis identity, the other shifted: not the fast path, and
        // still exact on both axes.
        assert_eq!(ring.block_in_chunk_alias(3, 3, 63, 0), Some((63, 48)));
        assert_eq!(ring.block_in_chunk_alias(4, 2, 0, 47), Some((64, 47)));

        // The widest period's last stored chunk names its last column,
        // at exactly `i32::MAX`, as itself.
        let widest = LevelAlias::repeating(Some(RepeatingChunks::MAX_PERIOD), None).unwrap();
        assert_eq!(
            widest.block_in_chunk_alias(RepeatingChunks::MAX_PERIOD - 1, 0, i32::MAX, 0),
            Some((i32::MAX, 0))
        );

        // A custom alias's identity chunk takes the same path, and its
        // shifted chunk still shifts.
        let custom = LevelAlias::new(Some(Arc::new(RepeatX(4))));
        assert_eq!(custom.block_in_chunk_alias(3, -2, 63, -17), Some((63, -17)));
        assert_eq!(custom.block_in_chunk_alias(7, -2, 63, -17), Some((127, -17)));
    }

    /// The per-axis identity shortcut in `block_in_chunk_alias`: a
    /// single-axis repeat shifts only its repeating axis, so the
    /// identity axis' column comes back exact even at the `i32` ends,
    /// while a shifted axis that would leave the `i32` range still
    /// refuses the whole naming (`None`), identity axis included.
    #[test]
    fn mixed_axis_alias_naming_shifts_only_the_repeating_axis() {
        // Ring in X: stored column 17 named in alias chunk 5 shifts
        // to 81; the identity Z column is itself, ends included
        // (its chunk is the column's own chunk).
        let ring_x = LevelAlias::repeating(Some(4), None).unwrap();
        assert_eq!(
            ring_x.block_in_chunk_alias(5, i32::MAX >> 4, 17, i32::MAX),
            Some((81, i32::MAX))
        );
        assert_eq!(
            ring_x.block_in_chunk_alias(5, i32::MIN >> 4, 17, i32::MIN),
            Some((81, i32::MIN))
        );
        // Shifted X past the last block chunk names nothing, even
        // though the identity Z column is nameable on its own.
        assert_eq!(
            ring_x.block_in_chunk_alias(1 << 27, i32::MAX >> 4, 63, i32::MAX),
            None
        );
        // Ring in Z, mirrored: identity X exact at the ends, shifted
        // Z exact, shifted Z past the end refused.
        let ring_z = LevelAlias::repeating(None, Some(3)).unwrap();
        assert_eq!(
            ring_z.block_in_chunk_alias(i32::MAX >> 4, 4, i32::MAX, 17),
            Some((i32::MAX, 65))
        );
        assert_eq!(
            ring_z.block_in_chunk_alias(i32::MIN >> 4, -(1 << 27) - 1, i32::MIN, 0),
            None
        );
        // A torus chunk stored on one axis and aliasing on the other
        // shifts only the aliasing axis, both ways round.
        let torus = LevelAlias::repeating(Some(4), Some(3)).unwrap();
        assert_eq!(torus.block_in_chunk_alias(3, 5, 63, 33), Some((63, 81)));
        assert_eq!(torus.block_in_chunk_alias(6, 2, 33, 47), Some((97, 47)));
    }

    /// Adjacency is in the level, not in stored coordinates: across a repeat
    /// seam the stored columns 63 and 0 are east/west neighbours (block 64 is
    /// stored as block 0), aliases of either column answer the same, and the
    /// same stored block is never its own neighbour.
    #[test]
    fn adjacency_crosses_the_alias_seam() {
        let ring = LevelAlias::repeating(Some(4), None).unwrap();
        assert_eq!(ring.block_direction_to(63, 0, 0, 0), Some((1, 0)));
        assert_eq!(ring.block_direction_to(0, 0, 63, 0), Some((-1, 0)));
        // Through aliases of both columns (127 = 63 + 64, 64 = 0 + 64).
        assert_eq!(ring.block_direction_to(127, 5, 64, 5), Some((1, 0)));
        assert!(ring.block_direction_to(-1, 0, 0, 0).is_some());
        assert!(ring.block_direction_to(63, 0, 1, 0).is_none());
        assert!(ring.block_direction_to(63, 0, 63, 0).is_none());
        assert!(ring.block_direction_to(5, 0, 69, 0).is_none()); // same stored block
        assert!(ring.block_direction_to(63, 0, 0, 1).is_none());
        // The widest repeating period puts its seam at the i32 end itself:
        // stored block i32::MAX's east neighbour is stored block 0, while a
        // step past the end on the non-repeating axis is still no neighbour.
        let widest = LevelAlias::repeating(Some(RepeatingChunks::MAX_PERIOD), None).unwrap();
        assert_eq!(widest.block_direction_to(i32::MAX, 0, 0, 0), Some((1, 0)));
        assert_eq!(widest.block_direction_to(0, 0, i32::MAX, 0), Some((-1, 0)));
        assert!(widest.block_direction_to(0, i32::MAX, 0, i32::MIN).is_none());

        // A custom alias resolves a seam at the i32 end the same way: the
        // widest custom repeat folds block `i32::MAX` east onto stored
        // block 0, and a clamping alias folds it east onto the first block
        // of its own stored chunk. (Stepping in i32 and refusing the
        // out-of-range neighbour missed both.)
        let custom_widest = LevelAlias::new(Some(Arc::new(RepeatX(1 << 27))));
        assert_eq!(custom_widest.block_direction_to(i32::MAX, 0, 0, 0), Some((1, 0)));
        assert_eq!(custom_widest.block_direction_to(0, 0, i32::MAX, 0), Some((-1, 0)));
        let clamp = LevelAlias::new(Some(Arc::new(Clamp)));
        assert_eq!(
            clamp.block_direction_to(i32::MAX, 0, i32::MAX - 15, 0),
            Some((1, 0))
        );
        assert_eq!(
            clamp.block_direction_to(i32::MIN, 0, i32::MIN + 15, 0),
            Some((-1, 0))
        );
        // But an identity axis stepped past the end is still no neighbour:
        // the stored chunk there has no block coordinates, and wrapping it
        // would invent adjacency to the far side of the level.
        let custom_ring = LevelAlias::new(Some(Arc::new(RepeatX(4))));
        assert!(custom_ring.block_direction_to(63, i32::MAX, 63, i32::MIN).is_none());
        assert!(custom_ring.block_direction_to(0, i32::MIN, 0, i32::MAX).is_none());

        // No alias: literal adjacency, no wrap at the i32 ends.
        let none = LevelAlias::default();
        assert_eq!(none.block_direction_to(3, 4, 3, 5), Some((0, 1)));
        assert!(none.block_direction_to(i32::MAX, 0, i32::MIN, 0).is_none());
        assert!(none.block_direction_to(3, 4, 5, 4).is_none());
    }

    /// Adjacency across a seam visible from only one stored column is
    /// still symmetric: chunk 1 aliasing chunk 0 makes block 16 another
    /// name for block 0, so block 15's east neighbour is block 0 and
    /// block 0's west neighbour is block 15, even though stepping west
    /// from stored block 0 itself lands on block -1. Checking only the
    /// first argument's stored column answered the pair in one order and
    /// refused it in the other, so double-chest pairing depended on
    /// which chest was clicked first. The clamping alias's boundary fold
    /// is the same seam at the i32 ends.
    #[test]
    fn adjacency_across_a_one_way_seam_is_symmetric() {
        #[derive(Debug)]
        struct FoldEast;
        impl ChunkAlias for FoldEast {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                [if cx == 1 { 0 } else { cx }, cz]
            }
        }
        let fold = LevelAlias::new(Some(Arc::new(FoldEast)));
        assert_eq!(fold.block_direction_to(15, 0, 0, 0), Some((1, 0)));
        assert_eq!(fold.block_direction_to(0, 0, 15, 0), Some((-1, 0)));
        // Through the alias column itself, and no invented adjacency.
        assert_eq!(fold.block_direction_to(16, 0, 15, 0), Some((-1, 0)));
        assert!(fold.block_direction_to(0, 0, 14, 0).is_none());
        assert!(fold.block_direction_to(14, 0, 0, 0).is_none());

        let clamp = LevelAlias::new(Some(Arc::new(Clamp)));
        assert_eq!(
            clamp.block_direction_to(i32::MAX - 15, 0, i32::MAX, 0),
            Some((-1, 0))
        );
        assert_eq!(
            clamp.block_direction_to(i32::MIN + 15, 0, i32::MIN, 0),
            Some((1, 0))
        );
    }

    /// Adjacency seamed only at a given alias column is still seen:
    /// chunk 4 aliasing chunk 0 and chunk 5 aliasing chunk 2 makes
    /// blocks 79 and 80 literal neighbours naming stored blocks 15 and
    /// 32, while stepping from either stored column lands on blocks 16
    /// and 31, so stored-only stepping refused the pair (and every
    /// mixed stored/alias naming of it) even though the given columns
    /// witness the seam. Checking both given columns answers it
    /// symmetrically, without inventing adjacency to other columns.
    #[test]
    fn adjacency_witnessed_only_by_a_given_alias_column_is_seen() {
        #[derive(Debug)]
        struct FarSeam;
        impl ChunkAlias for FarSeam {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                [
                    match cx {
                        4 => 0,
                        5 => 2,
                        _ => cx,
                    },
                    cz,
                ]
            }
        }
        let seam = LevelAlias::new(Some(Arc::new(FarSeam)));
        assert_eq!(seam.block(79, 0), (15, 0));
        assert_eq!(seam.block(80, 0), (32, 0));
        // Both given columns, and each mixed stored/alias naming.
        assert_eq!(seam.block_direction_to(79, 0, 80, 0), Some((1, 0)));
        assert_eq!(seam.block_direction_to(80, 0, 79, 0), Some((-1, 0)));
        assert_eq!(seam.block_direction_to(79, 0, 32, 0), Some((1, 0)));
        assert_eq!(seam.block_direction_to(15, 0, 80, 0), Some((1, 0)));
        assert_eq!(seam.block_direction_to(32, 0, 79, 0), Some((-1, 0)));
        assert_eq!(seam.block_direction_to(80, 0, 15, 0), Some((-1, 0)));
        // No invented adjacency, and the same stored block is no neighbour.
        assert!(seam.block_direction_to(79, 0, 33, 0).is_none());
        assert!(seam.block_direction_to(79, 0, 31, 0).is_none());
        assert!(seam.block_direction_to(79, 1, 80, 0).is_none());
        assert!(seam.block_direction_to(79, 0, 15, 0).is_none());
    }

    /// The direct stored-column adjacency for no/repeating alias answers
    /// exactly what stepping each stored column through `chunk` (the
    /// pre-acceleration path, kept here as the oracle) answered, seam
    /// wraps and the `i32` ends included, for every period shape
    /// production can install.
    #[test]
    fn direct_adjacency_matches_stepped_adjacency() {
        fn stepped_direction(
            alias: &LevelAlias,
            ax: i32,
            az: i32,
            bx: i32,
            bz: i32,
        ) -> Option<(i32, i32)> {
            let a = alias.block(ax, az);
            let b = alias.block(bx, bz);
            if a == b {
                return None;
            }
            let stepped = |from: (i64, i64), dx: i32, dz: i32| {
                let (nx, nz) = (from.0 + i64::from(dx), from.1 + i64::from(dz));
                let (scx, scz) = alias.chunk(
                    i32::try_from(nx.div_euclid(16)).unwrap(),
                    i32::try_from(nz.div_euclid(16)).unwrap(),
                );
                (BLOCK_CHUNK_RANGE.contains(&scx) && BLOCK_CHUNK_RANGE.contains(&scz)).then(|| {
                    (
                        scx.wrapping_shl(4) | nx.rem_euclid(16) as i32,
                        scz.wrapping_shl(4) | nz.rem_euclid(16) as i32,
                    )
                })
            };
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if stepped((i64::from(a.0), i64::from(a.1)), dx, dz) == Some(b)
                    || stepped((i64::from(b.0), i64::from(b.1)), -dx, -dz) == Some(a)
                {
                    return Some((dx, dz));
                }
            }
            None
        }
        const AT: [i32; 20] = [
            i32::MIN,
            i32::MIN + 15,
            -65,
            -64,
            -63,
            -17,
            -16,
            -15,
            -1,
            0,
            1,
            15,
            16,
            31,
            47,
            48,
            63,
            64,
            80,
            i32::MAX,
        ];
        let aliases = [
            LevelAlias::default(),
            LevelAlias::repeating(Some(1), None).unwrap(),
            LevelAlias::repeating(None, Some(1)).unwrap(),
            LevelAlias::repeating(Some(1), Some(1)).unwrap(),
            LevelAlias::repeating(Some(4), Some(3)).unwrap(),
            LevelAlias::repeating(Some(3), Some(5)).unwrap(),
            LevelAlias::repeating(Some(RepeatingChunks::MAX_PERIOD), None).unwrap(),
            LevelAlias::repeating(None, Some(RepeatingChunks::MAX_PERIOD)).unwrap(),
        ];
        for alias in &aliases {
            // Every sampled pair on each axis, seams and ends included.
            for &ax in &AT {
                for &bx in &AT {
                    assert_eq!(
                        alias.block_direction_to(ax, 0, bx, 0),
                        stepped_direction(alias, ax, 0, bx, 0),
                        "{alias:?} x {ax} -> {bx}"
                    );
                    assert_eq!(
                        alias.block_direction_to(0, ax, 0, bx),
                        stepped_direction(alias, 0, ax, 0, bx),
                        "{alias:?} z {ax} -> {bx}"
                    );
                }
            }
            // Near pairs around sampled columns; `wrapping_add` at an
            // `i32` end names the far column, which both paths must
            // still refuse as a neighbour.
            for &ax in &AT {
                for &az in &[i32::MIN, -1, 0, 63, i32::MAX] {
                    for (dx, dz) in [
                        (1, 0),
                        (-1, 0),
                        (0, 1),
                        (0, -1),
                        (15, 0),
                        (-15, 0),
                        (0, 15),
                        (0, -15),
                        (2, 0),
                        (1, 1),
                    ] {
                        let (bx, bz) = (ax.wrapping_add(dx), az.wrapping_add(dz));
                        assert_eq!(
                            alias.block_direction_to(ax, az, bx, bz),
                            stepped_direction(alias, ax, az, bx, bz),
                            "{alias:?} ({ax}, {az}) -> ({bx}, {bz})"
                        );
                    }
                }
            }
        }
    }

    /// A custom alias's given columns that are already stored are not
    /// stepped a second time as witnesses: that step repeats the
    /// stored column's lookup exactly (`stored` is pure), so the
    /// ordinary stored-column pair pays 8 stepped lookups, not 16.
    /// Counted through `stored` itself: canonicalising the two given
    /// columns is 1 call each (both name stored chunks, whose
    /// idempotence is the lookup itself), and of the 8 stepped
    /// lookups 7 name stored chunks (1 call each) while the west
    /// step names chunk -1, moved to chunk 3 and idempotence-checked
    /// (2 calls), so a non-neighbour pair — where no direction
    /// matches and nothing short-circuits — is 2 + 7 + 2 = 11 calls,
    /// not the 4 + 16 * 2 = 36 of stepping every witness and
    /// re-checking every stored chunk.
    /// A given alias column is still stepped (the seam it alone
    /// witnesses is still seen), so this only drops the duplicates.
    #[test]
    fn stored_given_columns_are_not_stepped_twice_as_witnesses() {
        #[derive(Debug)]
        struct Counting {
            calls: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl ChunkAlias for Counting {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                [cx.rem_euclid(4), cz]
            }
        }
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let alias = LevelAlias::new(Some(Arc::new(Counting { calls: calls.clone() })));
        calls.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(alias.block_direction_to(0, 0, 32, 0), None);
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 11);
        // The given-alias witness still answers: 127 names stored 63,
        // whose east neighbour is stored 0, named here by 64.
        assert_eq!(alias.block_direction_to(127, 5, 64, 5), Some((1, 0)));
        assert_eq!(alias.block_direction_to(63, 0, 0, 0), Some((1, 0)));
    }

    /// A custom alias's stored chunk is not looked up twice: when
    /// `stored(c) == c`, the idempotence re-check `stored(x, z)` is
    /// the same pure lookup answering itself, and representability
    /// exempts both unmoved axes, so `chunk` returns after 1 call.
    /// A moved chunk still pays both calls — its idempotence is a
    /// different question, and the unsampled-alias refusals above
    /// still reach it.
    #[test]
    fn identity_custom_chunk_is_not_looked_up_twice() {
        #[derive(Debug)]
        struct Counting {
            calls: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl ChunkAlias for Counting {
            fn stored(&self, cx: i32, cz: i32) -> [i32; 2] {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                [cx.rem_euclid(4), cz]
            }
        }
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let alias = LevelAlias::new(Some(Arc::new(Counting { calls: calls.clone() })));
        calls.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(alias.chunk(1, -7), (1, -7));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(alias.chunk(5, -7), (1, -7));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 3);
        // One axis moved is still a moved chunk: both calls, and the
        // unmoved axis is exact at the extremes.
        assert_eq!(alias.chunk(-1, i32::MAX), (3, i32::MAX));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 5);
    }
}

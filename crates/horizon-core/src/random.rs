//! Horizon's Java-Edition random streams, harmonized for Bedrock output:
//! the legacy 48-bit LCG and xoroshiro128++ below, plus the positional,
//! owner, and worldgen adapters in the submodules. These are *Java*
//! vanilla's generators, not Bedrock's native RNG; Bedrock-facing callers
//! draw from them where the copied Horizon logic does, and no
//! platform/default Rust RNG is used in this module. That is not the whole
//! server's story, honestly: `src/worldgen.rs`'s `PyRandom` (MT19937) is
//! still a production duplicate stream outside this module, while
//! `src/structures.rs`' `JavaRandom` and `src/vanilla_noise.rs`'
//! `Xoroshiro`/`Splitter` only wrap the types here.
//!
//! Caller audit (grep of `src/` + `crates/`, 2026-12-17): production-live
//! are `LegacyRandom`, `XoroshiroRandom`, `RandomSource`, `InvalidBound`,
//! `create_random` (via `horizon-client-lib`'s entity shim; there is no
//! level shim), `create_seeded` (loot fill, End spike), `mix_stafford13`
//! and `XoroshiroRandom::state_words`/`from_state` (`random_sequences`),
//! `seed_from_hash` (`random_sequences`, the `positional` submodule),
//! `position_seed` (dynamic
//! support, jigsaw, legacy-structure palette, structure processors,
//! horizon-items block offset jitter), the positional re-exports, and
//! `EntityRandom` / `LevelRandom` / `WorldgenRandom`. No
//! production caller names `OrderedDraws`/`LaneDone` (the parallel mob
//! tick they were built for does not call them; only this file's and
//! `ordered`'s tests do), so `OrderedDraws` is imported `#[cfg(test)]`
//! only and `LaneDone` is not re-exported at all; `seed_from_hash_utf16`
//! is named only by the `positional` submodule, so its import is
//! private, as are `marsaglia_polar` and `LegacyRandom::from_state`
//! (named only by this module tree's children) and `unique_seed`/`trace`;
//! `cached_gaussian` and `restore` are named only by this file's tests,
//! so they are `#[cfg(test)]`. `slime_chunk_random` has no caller
//! anywhere in `src/` or `crates/`; its re-export stays `pub(crate)`
//! only because the definition lives in `random/worldgen.rs`, where
//! dropping the re-export would leave it dead code — wiring a slime
//! caller or deleting the definition is that file's owner's call.
//! The `rng-trace` module is private to this file: grep found no caller of `set`/`take`
//! anywhere in `src/` or `crates/` outside this file's tests, so its
//! former `pub(crate)` overstated a cross-crate surface that
//! `pub(crate)` could not have served anyway. `EntityPositional`,
//! `LevelPositional`, `WorldgenPositional`, and `WorldgenSource` also
//! have no direct production caller, but stay `pub`: they are the
//! associated `Positional` types / generic bound of the live
//! `EntityRandom` / `LevelRandom` / `WorldgenRandom`, so demoting them
//! would leak private types through that public surface.
//! `LegacyRandom::state` likewise stays `pub` for cross-crate tests
//! (its only callers); the tuple conversions have no caller outside
//! this file's tests and cannot be demoted (trait impls).
mod hash;
mod ordered;
mod owner;
mod positional;
mod worldgen;
pub use hash::seed_from_hash;
use hash::seed_from_hash_utf16;
#[cfg(test)]
use ordered::OrderedDraws;
pub use owner::{EntityPositional, EntityRandom, LevelPositional, LevelRandom};
pub use positional::{
    LegacyPositionalRandom, PositionalRandom, XoroshiroPositionalRandom, position_seed,
};
pub use worldgen::{WorldgenPositional, WorldgenRandom, WorldgenSource};
pub(crate) use worldgen::slime_chunk_random;

/// Call sites of `LegacyRandom` draws, recorded while switched on (the
/// counterpart of the mob AI oracle's `TracingRandom`).
#[cfg(feature = "rng-trace")]
#[allow(dead_code)] // `set`/`take` are called only by this file's tests.
mod trace {
    use std::cell::{Cell, RefCell};
    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    pub(super) fn set(on: bool) {
        ON.with(|c| c.set(on));
    }
    /// The draws recorded since the last call, as `bits=value: frames`.
    pub(super) fn take() -> Vec<String> {
        LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }
    /// The file name of a backtrace location (`.../file.rs:line:col`,
    /// column optional), with both numeric suffixes stripped. Windows
    /// backtraces record `\`-separated paths with a drive colon
    /// (`C:\\work\\bedrock-horizon\\src\\block_tick.rs:12:34`): splitting
    /// on `/` alone left the whole path, and then splitting on the
    /// first `:` returned just `C`. Strip the numeric `:line`/`:col`
    /// suffixes first (a drive colon is never followed by digits
    /// alone at the end), then take the last component under either
    /// separator.
    pub(super) fn short_file(at: &str) -> &str {
        let mut path = at;
        while let Some((head, tail)) = path.rsplit_once(':') {
            if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
                break;
            }
            path = head;
        }
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    }
    /// A caller frame worth recording: any horizon crate
    /// (`crates/horizon-*/src/...`) or the root Bedrock crate
    /// (`bedrock-horizon/src/...`, or plain `src/...` when the build
    /// recorded relative paths), minus this module's own frames
    /// (`record`/`stepped`/`bits`/the draw itself). The old
    /// `horizon-` + `/src/` filter alone missed every root-crate
    /// caller (`src/block_tick.rs`, `src/entities.rs`,
    /// `src/structures.rs`, ... draw from `LegacyRandom` in
    /// production): their path is `bedrock-horizon/src/...`, which
    /// contains `horizon/` but not `horizon-`, so their trace lines
    /// carried no frames at all. Std/dependency paths match none of
    /// these shapes. Windows backtraces use `\` separators, which
    /// matched none of the `/`-shaped tests either, so on the exe
    /// target every trace line again carried no frames; separators
    /// are normalized before testing. The own-module exclusion names
    /// `random.rs`/`random/` exactly: the bare `random` prefix also
    /// excluded horizon-core callers in files that merely start with
    /// that name (`random_foo.rs`). A relative root-crate path may
    /// also be recorded as `./src/...` (`.\src\...` on Windows,
    /// normalized above): the plain `src/` prefix test missed that
    /// shape, so those callers again carried no frames.
    pub(super) fn is_caller_frame(at: &str) -> bool {
        let normalized;
        let at = if at.contains('\\') {
            normalized = at.replace('\\', "/");
            &normalized
        } else {
            at
        };
        let mut at = at;
        while let Some(rest) = at.strip_prefix("./") {
            at = rest;
        }
        !(at.contains("horizon-core/src/random.rs")
            || at.contains("horizon-core/src/random/"))
            && ((at.contains("horizon-") && at.contains("/src/"))
                || at.contains("bedrock-horizon/src/")
                || at.starts_with("src/"))
    }
    /// The short name of a backtrace symbol for a trace line: the
    /// last path segment, without generic arguments. Splitting on
    /// `<` first (the old form) emptied the name for the two shapes
    /// that carry one: a generic function (`crate::draw::<u32>`
    /// split to `crate::draw::`, whose last `::` segment is empty)
    /// and a trait-impl method (`<Type as Trait>::tick` split to
    /// the empty string before its leading `<`), so those caller
    /// frames were recorded as ` @file.rs` with no function at all.
    /// A closure body is a trailing `::{closure#0}` segment (nested
    /// closures stack them: `crate::tick::{closure#0}::{closure#0}`),
    /// so the last-segment rule recorded `{closure#0}@file.rs` and
    /// lost the function the draw actually sits in; those segments
    /// are stripped first, leaving the enclosing function. An async
    /// body is not always named as a closure, though: symbol formats
    /// that name it separately give `::{async_block#0}` (legacy
    /// mangling `::{{async_block}}`, as legacy closures are
    /// `::{{closure}}`), which the closure-only test left in place,
    /// so a draw inside an async caller was recorded as
    /// `{async_block#0}@file.rs` with the enclosing function lost
    /// exactly as before. Both body kinds, in either brace form and
    /// with or without the `#n` index, are stripped. A generic
    /// function's closure (`crate::draw::<u32>::{closure#0}`) then
    /// still resolves through the generic-argument strip below.
    /// Closure/async-block are not the only compiler-generated body
    /// segments, though: an `async fn` body, an async closure, and
    /// coroutine (gen-block) bodies are named `::{async_fn#0}`,
    /// `::{async_closure#0}`, `::{coroutine#0}`, and
    /// `::{coroutine_closure#0}` in the same trailing position, and
    /// the two-kind test left every one of them in place, recording
    /// the body segment itself as the caller with the enclosing
    /// function lost exactly as before. A body segment can also
    /// carry the instantiation's generic arguments after it
    /// (`crate::tick::{closure#0}::<u32>`): the tail then ends in
    /// `>` rather than `}`, the unwrap below never matched, and the
    /// generic strip further down cut at `::<` only to leave
    /// `{closure#0}` as the last segment. All of these body kinds,
    /// with or without trailing generic arguments, are stripped;
    /// no user-written function can carry a brace segment, so
    /// stripping them cannot eat a real name. What remains is
    /// resolved by the last `::` segment outside angle brackets
    /// that starts with an identifier, not by cutting at the first
    /// `<`: an inherent method of a generic type in the bare
    /// (legacy-mangling) shape,
    /// `crate::WorldgenRandom<XoroshiroRandom>::next_int`, cut at
    /// its first `<` to `crate::WorldgenRandom` and was recorded
    /// as the type name with the method lost, and the same cut
    /// truncated `crate::Foo<u32>::tick::<i32>` and a closure
    /// inside such a method identically. A trailing `::<...>`
    /// segment is generic arguments, not a name, so it never
    /// becomes the candidate; the candidate is then cut at its
    /// own `<`/`::` tail. The `->` of a function-pointer generic
    /// argument (`fill::<fn() -> crate::Item>`) is not a closing
    /// bracket: counting it as one dropped the depth to zero
    /// inside the arguments and made `Item` the candidate.
    pub(super) fn short_name(name: &str) -> &str {
        let mut name = name;
        while let Some((head, tail)) = name.rsplit_once("::{") {
            // `tail` is `closure#0}` / `async_block#0}` (or the bare
            // `closure}`), or `{closure}}` / `{async_block}}` in the
            // legacy double-brace form, optionally followed by the
            // instantiation's generic arguments (`closure#0}::<u32>`);
            // drop those first, then unwrap both brace forms to the
            // body kind plus its optional `#n` index.
            let tail = match tail.find("}::<") {
                Some(end) if tail.ends_with('>') => &tail[..=end],
                _ => tail,
            };
            let inner = tail.strip_suffix('}').unwrap_or(tail);
            let inner = inner
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
                .unwrap_or(inner);
            let is_body = [
                "closure",
                "async_block",
                "async_fn",
                "async_closure",
                "coroutine",
                "coroutine_closure",
            ]
            .iter()
            .any(|kind| {
                inner == *kind
                    || inner
                        .strip_prefix(kind)
                        .and_then(|rest| rest.strip_prefix('#'))
                        .is_some_and(|digits| {
                            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                        })
            });
            if !is_body {
                break;
            }
            name = head;
        }
        // Last identifier-starting `::` segment at angle-bracket
        // depth zero (see the doc comment); `segment` starts at the
        // whole name so a bare `tick` with no `::` resolves to
        // itself. Bytes are safe to scan: `<`, `>`, `:`, and `-`
        // never occur inside a multi-byte UTF-8 sequence, and a
        // segment start right after `::` is a char boundary.
        let bytes = name.as_bytes();
        let mut depth = 0usize;
        let mut segment = 0usize;
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'<' => depth += 1,
                b'>' => depth = depth.saturating_sub(1),
                // `->` inside generic arguments is not a closing
                // bracket; skip both bytes.
                b'-' if bytes.get(i + 1) == Some(&b'>') => i += 1,
                b':' if depth == 0 && bytes.get(i + 1) == Some(&b':') => {
                    if bytes.get(i + 2).is_some_and(|b| {
                        b.is_ascii_alphabetic() || *b == b'_' || *b >= 0x80
                    }) {
                        segment = i + 2;
                    }
                    i += 1;
                }
                _ => {}
            }
            i += 1;
        }
        let short = &name[segment..];
        let end = [short.find('<'), short.find("::")]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(short.len());
        &short[..end]
    }
    pub(super) fn record(bits: u32, value: i32) {
        if !ON.with(Cell::get) {
            return;
        }
        let text = std::backtrace::Backtrace::force_capture().to_string();
        let mut line = format!("{bits}={value:x}:");
        let mut name = "";
        let mut n = 0;
        for raw in text.lines() {
            let raw = raw.trim();
            match raw.strip_prefix("at ") {
                Some(at) if n < 7 && is_caller_frame(at) => {
                    let file = short_file(at);
                    let short = short_name(name);
                    line.push_str(&format!(" {short}@{file}"));
                    n += 1;
                }
                Some(_) => {}
                None => name = raw.split_once(": ").map_or("", |(_, f)| f),
            }
        }
        LOG.with(|l| l.borrow_mut().push(line));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidBound;

impl std::fmt::Display for InvalidBound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("bound must be positive")
    }
}

impl std::error::Error for InvalidBound {}

pub trait RandomSource: Sized {
    type Positional: PositionalRandom<Source = Self>;
    fn set_seed(&mut self, seed: i64);
    fn next_int(&mut self) -> i32;
    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound>;
    fn next_long(&mut self) -> i64;
    fn next_boolean(&mut self) -> bool;
    fn next_float(&mut self) -> f32;
    fn next_double(&mut self) -> f64;
    /// MarsagliaPolarGaussian over this source; the cached second value is
    /// part of the source state (reset by `set_seed` where vanilla resets it).
    fn next_gaussian(&mut self) -> f64;
    fn fork_positional(&mut self) -> Self::Positional;
    fn fork(&mut self) -> Self
    where
        Self: Sized;

    fn consume_count(&mut self, count: i32) {
        for _ in 0..count {
            self.next_int();
        }
    }
    #[inline]
    fn next_int_between_inclusive(&mut self, min: i32, max: i32) -> Result<i32, InvalidBound> {
        // Vanilla `RandomSource.nextIntBetweenInclusive` is
        // `min >= max ? min : min + nextInt(max - min + 1)`: a single-value
        // or inverted range returns `min` and consumes no draw (a
        // `UniformInt` with min == max must not desync the stream).
        if min >= max {
            return Ok(min);
        }
        // Width in i64: wrapping i32 arithmetic would turn an over-wide
        // range into a bogus bound. Reject without drawing, as
        // `next_int_bound` does for a non-positive bound; a width above
        // i32::MAX cannot be expressed as that bound at all (vanilla's
        // `max - min + 1` overflows to a non-positive bound and throws).
        let width = i64::from(max) - i64::from(min) + 1;
        if width > i64::from(i32::MAX) {
            return Err(InvalidBound);
        }
        self.next_int_bound(width as i32)
            .map(|v| v.wrapping_add(min))
    }
    /// `origin..bound`, upper end **exclusive** (Java's
    /// `RandomGenerator.nextInt(origin, bound)` shape). This is not
    /// vanilla `Mth.nextInt(random, min, max)`, whose upper end is
    /// inclusive: that is [`next_int_between_inclusive`](Self::next_int_between_inclusive).
    /// Every vanilla `Mth.nextInt` call site must use the inclusive form:
    /// frogspawn's hatch delay is `Mth.nextInt(random, 3600, 12000)`, i.e.
    /// `3600 + nextInt(8401)`; routing it through this exclusive form drew
    /// `nextInt(8400)`, so 12000 was unreachable and every delay (and the
    /// stream after it) diverged from vanilla.
    /// An empty or inverted range is an error and consumes no draw.
    /// A range wider than `i32::MAX` is not an error: Java's
    /// `RandomGenerator.nextInt(origin, bound)` cannot express that
    /// width as the `int` bound of `nextInt(bound)` (`bound - origin`
    /// overflows non-positive), so it rejection-samples raw `nextInt`
    /// draws until one lands in `origin..bound`. Rejecting it here
    /// instead made every over-wide range (up to the full
    /// `i32::MIN..i32::MAX`) unusable where Java draws from it; the
    /// acceptance rate is above one half (the width exceeds
    /// `2^31 - 1` of the `2^32` raw values), so the loop takes under
    /// two draws in expectation and consumes exactly the draws
    /// Java's loop would on the same stream.
    #[inline]
    fn next_int_between(&mut self, origin: i32, bound: i32) -> Result<i32, InvalidBound> {
        if origin >= bound {
            return Err(InvalidBound);
        }
        let width = i64::from(bound) - i64::from(origin);
        if width > i64::from(i32::MAX) {
            loop {
                let value = self.next_int();
                if value >= origin && value < bound {
                    return Ok(value);
                }
            }
        }
        self.next_int_bound(width as i32)
            .map(|v| v.wrapping_add(origin))
    }
    #[inline]
    fn triangle(&mut self, mean: f64, deviation: f64) -> f64 {
        mean + deviation * (self.next_double() - self.next_double())
    }
    #[inline]
    fn triangle_float(&mut self, mean: f32, deviation: f32) -> f32 {
        mean + deviation * (self.next_float() - self.next_float())
    }
    /// Vanilla `Util.shuffle(list, random)`: Fisher-Yates from the end,
    /// `for i = size; i > 1; i--: swap(i - 1, nextInt(i))` — one bounded
    /// draw per position from the last down to the second, none for a
    /// list of length 0 or 1. This default, `LegacyRandom`'s
    /// one-sync override, and `XoroshiroRandom`'s validated-bound
    /// override below are the owners of that draw order in
    /// this file; the hand-rolled copies in horizon-world (`loot`,
    /// `structure::jigsaw`, `structure::mansion`, `tree_blocks`) draw
    /// the same sequence for lists that fit an `i32`, but three of them
    /// cast the length `as i32` and swallow the bound error with
    /// `unwrap_or(0)`, so an over-long list would wrap to a negative
    /// bound and silently swap every position with index 0 while
    /// consuming no draws. A Java list's size is an `int`, so vanilla
    /// cannot express that case; here it is rejected before any draw
    /// or swap, leaving both the list and the stream untouched.
    fn shuffle<T>(&mut self, values: &mut [T]) -> Result<(), InvalidBound> {
        if values.len() > i32::MAX as usize {
            return Err(InvalidBound);
        }
        for i in (2..=values.len()).rev() {
            let j = self.next_int_bound(i as i32)? as usize;
            values.swap(i - 1, j);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct LegacyRandom {
    state: u64,
    gaussian: Option<f64>,
    /// Memo of recent non-power-of-two `next_int_bound` bounds and
    /// their Barrett multipliers `(bound, floor(2^32 / bound))`, so a
    /// stream drawing the same bound repeatedly (loot, mob AI) pays
    /// one comparison and a 64-bit multiply instead of a division per
    /// draw. Two slots keyed by the bound's parity: a single slot
    /// missed on every draw of an alternating even/odd pair (loot's
    /// `nextInt(100)` beside `nextInt(3)`), paying the division the
    /// memo exists to avoid, while the parity key keeps both
    /// multipliers resident with no promotion writes on a hit.
    /// Same-parity alternation still misses and recomputes, as the
    /// single slot did. It is a pure
    /// function of the bound, not stream state: it stays valid
    /// across reseeds, gated-lane syncs, and clones, and the tuple
    /// dump drops it (the next bounded draw recomputes it). Bound 0
    /// is an empty slot; no valid bound is 0, and
    /// invalid/power-of-two bounds never overwrite a slot, and
    /// `shuffle`'s one-shot bounds bypass the memo entirely
    /// (see `bound_stepped`), so a shuffle cannot evict them.
    bound_magics: [(i32, u32); 2],
    /// A lane of an `OrderedDraws` stream: each item's first draw waits for its turn.
    gate: Option<Box<ordered::Gate>>,
}

/// A copy draws on its own, from the state it was copied at: it is never gated.
/// A gated lane that is not holding the shared stream has no stream state to
/// copy yet (only its placeholder, or the stale state it last published), so
/// cloning it would silently restart or rewind the stream; that is refused
/// instead, as `OrderedDraws::new` refuses a lane. Clone after the lane's
/// first draw of an item, while it holds the stream.
impl Clone for LegacyRandom {
    fn clone(&self) -> Self {
        self.assert_copied_state_is_stream();
        Self {
            state: self.state,
            gaussian: self.gaussian,
            bound_magics: self.bound_magics,
            gate: None,
        }
    }
}

/// The whole generator: its 48-bit state and the cached second gaussian, so a copy draws on
/// exactly as the original would. Like [`Clone`], this refuses a gated lane
/// that is not holding the shared stream, whose local state is not the stream.
impl From<&LegacyRandom> for (u64, Option<f64>) {
    fn from(random: &LegacyRandom) -> Self {
        random.assert_copied_state_is_stream();
        (random.state, random.gaussian)
    }
}
/// A generator from its state (masked to 48 bits) and cached gaussian.
impl From<(u64, Option<f64>)> for LegacyRandom {
    fn from((state, gaussian): (u64, Option<f64>)) -> Self {
        Self {
            state: state & Self::MASK,
            gaussian,
            bound_magics: [(0, 0); 2],
            gate: None,
        }
    }
}

impl LegacyRandom {
    const MULTIPLIER: u64 = 0x5_deec_e66d;
    const MASK: u64 = (1 << 48) - 1;
    /// The two-step map's coefficients (see `stepped_pair`):
    /// `x -> MULTIPLIER_SQUARED * x + TWO_STEP_ADD (mod 2^48)`.
    const MULTIPLIER_SQUARED: u64 = Self::MULTIPLIER.wrapping_mul(Self::MULTIPLIER);
    const TWO_STEP_ADD: u64 = Self::MULTIPLIER * 11 + 11;

    /// Java's seed scrambling: `(seed ^ MULTIPLIER) & MASK`, the single
    /// owner for both construction and `set_seed`.
    const fn seeded_state(seed: i64) -> u64 {
        (seed as u64 ^ Self::MULTIPLIER) & Self::MASK
    }

    #[inline]
    pub fn new(seed: i64) -> Self {
        Self {
            state: Self::seeded_state(seed),
            gaussian: None,
            bound_magics: [(0, 0); 2],
            gate: None,
        }
    }

    /// Construct from a generator state, masked to 48 bits (as
    /// `restore` (test-only) and the `(u64, Option<f64>)` conversion
    /// already did; an unmasked state broke the 48-bit invariant that
    /// [`state`](Self::state) and the tuple round-trip rely on).
    const fn from_state(state: u64) -> Self {
        Self {
            state: state & Self::MASK,
            gaussian: None,
            bound_magics: [(0, 0); 2],
            gate: None,
        }
    }

    /// The 48-bit generator state. No production caller reads it (grep
    /// 2026-12-17); it stays `pub` only because other crates' tests
    /// compare it, which `pub(crate)`/`#[cfg(test)]` would break. On a
    /// gated `OrderedDraws` lane that has not drawn yet this is the
    /// lane's local placeholder, not the shared stream: the shared state
    /// is only taken on the first draw/reseed/restore, in turn order.
    #[inline]
    pub fn state(&self) -> u64 {
        self.state
    }

    /// The cached second `nextGaussian` value, if one is pending. On a
    /// gated `OrderedDraws` lane that has not drawn yet this is the
    /// lane's local placeholder, not the shared stream's cache (as with
    /// [`state`](Self::state)): the shared cache is only taken on the
    /// first draw/reseed/restore, in turn order.
    #[cfg(test)]
    fn cached_gaussian(&self) -> Option<f64> {
        self.gaussian
    }

    /// Restore a dumped generator (state masked to 48 bits, plus the cached gaussian): the
    /// counterpart of [`state`](Self::state)/[`cached_gaussian`](Self::cached_gaussian), for
    /// replaying another engine's recorded stream (the RNG tape). Like
    /// `set_seed`, restoring is an ordered mutation: a gated lane first
    /// waits for its turn and takes the shared state, so the restored
    /// stream is what its draws use and what `end_item` publishes, instead
    /// of being silently overwritten by the first draw's sync.
    #[cfg(test)]
    fn restore(&mut self, state: u64, gaussian: Option<f64>) {
        self.sync();
        self.state = state & Self::MASK;
        self.gaussian = gaussian;
    }

    /// The local state is the stream only when ungated or holding a gated
    /// lane's turn; otherwise it is a placeholder/stale publish, and copying
    /// it (clone, tuple dump) would silently restart or rewind the stream.
    fn assert_copied_state_is_stream(&self) {
        assert!(
            self.gate.as_deref().is_none_or(|gate| gate.held()),
            "cannot copy a gated OrderedDraws lane that is not holding the shared stream"
        );
    }

    /// A gated lane's first draw of an item waits for its turn and takes the shared state.
    #[inline]
    fn sync(&mut self) {
        if let Some(gate) = self.gate.as_deref_mut()
            && !gate.held()
        {
            (self.state, self.gaussian) = gate.take();
        }
    }

    #[inline]
    fn bits(&mut self, count: u32) -> i32 {
        self.sync();
        self.stepped(count)
    }

    /// One LCG step on an already-synced generator: the top `count` bits of
    /// the new state. `next_int_bound` syncs once for the whole call, since a
    /// rejection redraw's sync would be a no-op (the gate is held, or absent).
    #[inline]
    fn stepped(&mut self, count: u32) -> i32 {
        self.state = self.state.wrapping_mul(Self::MULTIPLIER).wrapping_add(11) & Self::MASK;
        let value = (self.state >> (48 - count)) as i32;
        #[cfg(feature = "rng-trace")]
        trace::record(count, value);
        value
    }

    /// Two LCG steps on an already-synced generator, returning both
    /// intermediate states and leaving the second as the stream
    /// state. The second state is computed straight from the
    /// starting state through the squared step map
    /// (`M*(M*x + 11) + 11 = M^2*x + 11*M + 11`, exact in the low
    /// 48 bits the mask keeps) instead of from the first state, so
    /// the two multiplies are independent rather than a serial
    /// dependency chain: `next_long`/`next_double` (and every
    /// gaussian/triangle pair drawn through the latter) paid two
    /// chained multiply latencies per call, and the chain also
    /// gated the next call on the same stream. The states, the
    /// values read from them, and the draws consumed are exactly
    /// two `stepped` calls'; under `rng-trace` the callers below
    /// still record each draw with its own bit count, in order.
    #[inline]
    fn stepped_pair(&mut self) -> (u64, u64) {
        let start = self.state;
        let first = start.wrapping_mul(Self::MULTIPLIER).wrapping_add(11) & Self::MASK;
        let second = start
            .wrapping_mul(Self::MULTIPLIER_SQUARED)
            .wrapping_add(Self::TWO_STEP_ADD)
            & Self::MASK;
        self.state = second;
        (first, second)
    }

    /// `next_long` on an already-synced generator (see `stepped`):
    /// the two draws share the caller's one gated-lane sync instead
    /// of each re-testing the gate through `bits`.
    #[inline]
    fn long_stepped(&mut self) -> i64 {
        let (first, second) = self.stepped_pair();
        let high = (first >> 16) as i32;
        let low = (second >> 16) as i32;
        #[cfg(feature = "rng-trace")]
        {
            trace::record(32, high);
            trace::record(32, low);
        }
        // Java sign-extends the low int before addition; concatenation differs.
        (i64::from(high) << 32).wrapping_add(i64::from(low))
    }

    /// `next_double` on an already-synced generator; the gaussian
    /// loop draws its pair through this after its own one sync.
    #[inline]
    fn double_stepped(&mut self) -> f64 {
        let (first, second) = self.stepped_pair();
        let high = (first >> 22) as i32;
        let low = (second >> 21) as i32;
        #[cfg(feature = "rng-trace")]
        {
            trace::record(26, high);
            trace::record(27, low);
        }
        let value = (i64::from(high) << 27) + i64::from(low);
        value as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    /// `next_float` on an already-synced generator; `triangle_float`
    /// draws its pair through this after its own one sync.
    #[inline]
    fn float_stepped(&mut self) -> f32 {
        self.stepped(24) as f32 * (1.0 / 16_777_216.0)
    }

    /// `next_int_bound` on an already-synced generator with a
    /// positive `bound` (see `stepped`): the trait method validates
    /// and syncs once, and the multi-draw defaults below
    /// (`shuffle`, `next_int_between`) draw their whole sequence
    /// through here under that one sync instead of re-testing the
    /// gate on every element/draw. `MEMO` selects the multiplier
    /// memo below; `shuffle` passes `false` for its one-shot
    /// bounds, which can never hit it.
    #[inline]
    fn bound_stepped<const MEMO: bool>(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        if bound & (bound - 1) == 0 {
            // Java's power-of-two form `(bound * next(31)) >> 31` is
            // exactly the top `log2(bound)` bits of the stepped state,
            // so one variable shift replaces the 64-bit multiply (the
            // common worldgen bound is 16). `bound == 1` steps once
            // and returns the top 0 bits, as Java's draw does. Under
            // `rng-trace` the literal form stays, so the recorded
            // draw is still labelled `31=...`, not `log2(bound)=...`.
            #[cfg(feature = "rng-trace")]
            return ((i64::from(bound) * i64::from(self.stepped(31))) >> 31) as i32;
            #[cfg(not(feature = "rng-trace"))]
            return self.stepped(bound.trailing_zeros());
        }
        if !MEMO {
            // One-shot bound: `shuffle` draws strictly decreasing
            // bounds, each exactly once, so the parity slot holds
            // `bound + 2` or an older entry and the memo below
            // missed on every element -- a division plus a store
            // per element, evicting the resident multipliers
            // a later repeated bound would have hit. The exact
            // u32 remainder under Java's rejection test (accept
            // while `bits - value <= 2^31 - bound`, as below) is
            // the same value and draws consumed, with no memo
            // write; `stepped(31)` is non-negative, so the cast
            // is exact.
            let bound32 = bound as u32;
            let limit = (1u32 << 31) - bound32;
            loop {
                let bits = self.stepped(31) as u32;
                let value = bits % bound32;
                if bits - value <= limit {
                    return value as i32;
                }
            }
        }
        // The quotient comes from a Barrett multiplier instead of a
        // hardware div, but the result must be Java's exactly:
        // `bits % bound`, with Java's rejection rule, so the stream
        // (values and draws consumed) is unchanged. With
        // `magic = floor(2^32 / bound)` and `bits < 2^31`, the
        // estimate `bits * magic / 2^32` never exceeds the true
        // quotient and falls short of it by
        // `bits * (2^32 / bound - magic) / 2^32 < bits / 2^32 < 1/2`,
        // so it truncates to the true quotient or one below it; one
        // exact correction step then restores the true remainder
        // (see the unit test that replays Java's algorithm over the
        // same stream). The multiplier is memoized on the stream
        // (see `bound_magics`): a bound still resident in its parity
        // slot skips the division, so an alternating even/odd pair
        // hits both slots; a bound that displaced its slot's entry
        // recomputes and replaces that slot only. A non-power-of-two
        // bound is at least 3, so the multiplier fits a `u32`, and a
        // hit is one 64-bit multiply with none of the int-to-double,
        // double-multiply, double-to-int conversions the former
        // `f64` reciprocal paid on every draw.
        let bound32 = bound as u32;
        let slot = (bound & 1) as usize;
        let magic = if self.bound_magics[slot].0 == bound {
            self.bound_magics[slot].1
        } else {
            let magic = ((1u64 << 32) / u64::from(bound32)) as u32;
            self.bound_magics[slot] = (bound, magic);
            magic
        };
        // Java accepts a draw while `bits - value + bound - 1` does not
        // overflow i32. That sum lies below 2^32, so as unsigned arithmetic
        // the accept test is `bits - value <= 2^31 - bound`.
        let limit = (1u32 << 31) - bound32;
        loop {
            let bits = self.stepped(31) as u32;
            let quotient = ((u64::from(bits) * u64::from(magic)) >> 32) as u32;
            let mut value = bits - quotient * bound32;
            if value >= bound32 {
                value -= bound32;
            }
            if bits - value <= limit {
                return value as i32;
            }
        }
    }

    /// Java `LegacyRandomSource.nextLong()`: two `nextInt` draws, the
    /// first shifted into the high word and the second sign-extended
    /// before addition (see the `RandomSource` impl, the single owner
    /// of that arithmetic). This inherent form exists so concrete
    /// `LegacyRandom` callers need not import `RandomSource` merely to
    /// draw a long; it delegates to the trait method, so the value,
    /// the draws consumed, and the gated-lane sync are identical
    /// whichever form a caller resolves to.
    #[inline]
    pub fn next_long(&mut self) -> i64 {
        <Self as RandomSource>::next_long(self)
    }

    /// Inherent form of `RandomSource::next_int_bound`, same
    /// rationale as `next_long` above: concrete `LegacyRandom`
    /// callers (core-tests lanes) need not import the trait merely
    /// to draw a bounded int. Delegates to the trait method, so
    /// value, draws consumed, and `InvalidBound` on bound <= 0
    /// are identical whichever form a caller resolves to.
    /// (Supervisor R60: owed core/full compile had 103
    /// `next_int_bound` + 35 `next_float` E0599s of this shape;
    /// `next_long`'s 590 were fixed by the wrapper above.)
    #[inline]
    pub fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        <Self as RandomSource>::next_int_bound(self, bound)
    }

    /// Inherent form of `RandomSource::next_float`; see
    /// `next_int_bound` above.
    #[inline]
    pub fn next_float(&mut self) -> f32 {
        <Self as RandomSource>::next_float(self)
    }

    /// The remaining required `RandomSource` methods, in inherent form
    /// for the same reason as `next_long`/`next_int_bound`/`next_float`
    /// above. Only those three had inherent forms, so a concrete
    /// `LegacyRandom` caller without the trait in scope could draw a
    /// long, a bounded int, or a float but got E0599 for the plain
    /// int/boolean/double/gaussian draws, for reseeding, and for
    /// forking — the same compile failure the three existing wrappers
    /// were added to fix, left on the rest of the required surface.
    /// Each delegates to the trait method, so values, draws consumed,
    /// the cached gaussian, and the gated-lane sync are identical
    /// whichever form a caller resolves to.
    #[inline]
    pub fn set_seed(&mut self, seed: i64) {
        <Self as RandomSource>::set_seed(self, seed)
    }

    /// Inherent form of `RandomSource::next_int`; see `set_seed` above.
    #[inline]
    pub fn next_int(&mut self) -> i32 {
        <Self as RandomSource>::next_int(self)
    }

    /// Inherent form of `RandomSource::next_boolean`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_boolean(&mut self) -> bool {
        <Self as RandomSource>::next_boolean(self)
    }

    /// Inherent form of `RandomSource::next_double`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_double(&mut self) -> f64 {
        <Self as RandomSource>::next_double(self)
    }

    /// Inherent form of `RandomSource::next_gaussian`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        <Self as RandomSource>::next_gaussian(self)
    }

    /// Inherent form of `RandomSource::fork`; see `set_seed` above.
    #[inline]
    pub fn fork(&mut self) -> Self {
        <Self as RandomSource>::fork(self)
    }

    /// Inherent form of `RandomSource::fork_positional`; see
    /// `set_seed` above.
    #[inline]
    pub fn fork_positional(&mut self) -> LegacyPositionalRandom {
        <Self as RandomSource>::fork_positional(self)
    }

    /// The trait's default methods, in inherent form for the same
    /// reason as the required methods above. Only the required
    /// surface had inherent forms, so a concrete `LegacyRandom`
    /// caller without `RandomSource` in scope could draw every
    /// primitive yet got E0599 for `consume_count` (the End-island
    /// sampler imports the trait solely for that one call on a
    /// concrete legacy stream), the between/triangle helpers, and
    /// `shuffle`. Each delegates to the trait default, so values,
    /// draws consumed (including the no-draw invalid/single-value
    /// cases), and the gated-lane sync are identical whichever form
    /// a caller resolves to.
    #[inline]
    pub fn consume_count(&mut self, count: i32) {
        <Self as RandomSource>::consume_count(self, count)
    }

    /// Inherent form of `RandomSource::next_int_between_inclusive`;
    /// see `consume_count` above.
    #[inline]
    pub fn next_int_between_inclusive(
        &mut self,
        min: i32,
        max: i32,
    ) -> Result<i32, InvalidBound> {
        <Self as RandomSource>::next_int_between_inclusive(self, min, max)
    }

    /// Inherent form of `RandomSource::next_int_between`; see
    /// `consume_count` above.
    #[inline]
    pub fn next_int_between(&mut self, origin: i32, bound: i32) -> Result<i32, InvalidBound> {
        <Self as RandomSource>::next_int_between(self, origin, bound)
    }

    /// Inherent form of `RandomSource::triangle`; see
    /// `consume_count` above.
    #[inline]
    pub fn triangle(&mut self, mean: f64, deviation: f64) -> f64 {
        <Self as RandomSource>::triangle(self, mean, deviation)
    }

    /// Inherent form of `RandomSource::triangle_float`; see
    /// `consume_count` above.
    #[inline]
    pub fn triangle_float(&mut self, mean: f32, deviation: f32) -> f32 {
        <Self as RandomSource>::triangle_float(self, mean, deviation)
    }

    /// Inherent form of `RandomSource::shuffle`; see
    /// `consume_count` above.
    #[inline]
    pub fn shuffle<T>(&mut self, values: &mut [T]) -> Result<(), InvalidBound> {
        <Self as RandomSource>::shuffle(self, values)
    }
}

// The hot draw surface (both generators, inherent wrappers and trait
// impls alike) is `#[inline]`: these are called from other crates
// (worldgen/loot/mob tick), where a non-generic `pub fn` in an rlib is
// otherwise an opaque call — the gated-lane test, the bound branch,
// and `trailing_zeros` paid per draw, and a literal bound at the call
// site (the common worldgen `next_int_bound(16)`) could not fold to
// the single stepped shift it is. The hint only makes the MIR
// available; each call site's inlining stays the compiler's call.
// The gaussian/consume/shuffle *bodies* stay out (loop-and-`log`
// work whose callers gain nothing from a copy per site), but their
// inherent wrappers are one delegating call each, as are the small
// triangle/between defaults: leaving those wrappers un-inlined made
// a concrete cross-crate caller pay an extra opaque call layer
// before reaching the body, and kept literal triangle/between
// arguments from folding into the draws they feed.
impl RandomSource for LegacyRandom {
    type Positional = LegacyPositionalRandom;
    #[inline]
    fn fork_positional(&mut self) -> Self::Positional {
        LegacyPositionalRandom::new(self.next_long())
    }
    #[inline]
    fn set_seed(&mut self, seed: i64) {
        // LegacyRandomSource.setSeed resets the stream and its gaussian cache, not the lane.
        // Reseeding is an ordered mutation even when this item makes no draws afterwards.
        self.sync();
        self.state = Self::seeded_state(seed);
        self.gaussian = None;
    }

    #[inline]
    fn next_int(&mut self) -> i32 {
        self.bits(32)
    }

    #[inline]
    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        if bound <= 0 {
            return Err(InvalidBound);
        }
        self.sync();
        Ok(self.bound_stepped::<true>(bound))
    }

    #[inline]
    fn next_long(&mut self) -> i64 {
        self.sync();
        self.long_stepped()
    }

    #[inline]
    fn next_boolean(&mut self) -> bool {
        self.bits(1) != 0
    }
    #[inline]
    fn next_float(&mut self) -> f32 {
        self.sync();
        self.float_stepped()
    }
    #[inline]
    fn next_double(&mut self) -> f64 {
        self.sync();
        self.double_stepped()
    }
    fn next_gaussian(&mut self) -> f64 {
        self.sync();
        let mut cache = self.gaussian.take();
        let value = marsaglia_polar(&mut cache, || self.double_stepped());
        self.gaussian = cache;
        value
    }

    /// Vanilla `consumeCount` is `count` discarded `nextInt`s. One LCG step
    /// is the affine map `x -> MULTIPLIER*x + 11 (mod 2^48)`, so `count`
    /// steps are that map raised to `count`, composed by squaring in
    /// O(log count) instead of stepping (the End-island sampler alone
    /// discards 17,292 draws per construction). The end state, the cached
    /// gaussian (untouched by `nextInt`), and the gated-lane contract are
    /// exactly the loop's: a non-positive count draws nothing and does not
    /// take a lane's turn, a positive count syncs once, as its first draw
    /// would. Under `rng-trace` the loop stays, so every discarded draw is
    /// still recorded.
    fn consume_count(&mut self, count: i32) {
        if count <= 0 {
            return;
        }
        #[cfg(feature = "rng-trace")]
        {
            for _ in 0..count {
                self.next_int();
            }
        }
        #[cfg(not(feature = "rng-trace"))]
        {
            self.sync();
            // `(base_a, base_b)` is the step map `x -> base_a*x + base_b`
            // squared for the current bit, i.e. the step raised to that
            // bit's power. Powers of one map commute, so each set bit's
            // map applies straight to the state in bit order instead of
            // accumulating a composed map first: one multiply per set
            // bit rather than two, no final apply, and no squaring after
            // the top bit, whose square nothing would read. The map is
            // mod 2^48, but the low 48 bits of a sum or product depend
            // only on the operands' low 48 bits, so the composition runs
            // unmasked in wrapping u64 (in a local, stored back once)
            // and a single mask at the end keeps the exact low 48,
            // instead of masking every apply and squaring on the way.
            let (mut base_a, mut base_b) = (Self::MULTIPLIER, 11u64);
            let mut state = self.state;
            let mut n = count as u32;
            while n > 0 {
                if n & 1 == 1 {
                    state = base_a.wrapping_mul(state).wrapping_add(base_b);
                }
                n >>= 1;
                if n > 0 {
                    base_b = base_a.wrapping_mul(base_b).wrapping_add(base_b);
                    base_a = base_a.wrapping_mul(base_a);
                }
            }
            self.state = state & Self::MASK;
        }
    }

    /// The multi-draw trait defaults, under one gated-lane sync.
    /// The defaults draw through `next_int_bound`/`next_double`/
    /// `next_float`/`next_int`, each of which re-tests the gate
    /// (`Option<Box<Gate>>` deref plus `held()`) before stepping:
    /// a `shuffle` paid that test once per element, `triangle` and
    /// `triangle_float` twice per call, and an over-wide
    /// `next_int_between` once per rejection draw, although the
    /// first draw already took the lane's turn and every later
    /// sync in the same call is a no-op. These overrides sync
    /// once and step directly (`bound_stepped`/`double_stepped`/
    /// `float_stepped`/`stepped`), with the defaults' values,
    /// draw order, and draws consumed unchanged — including the
    /// no-draw cases, which must not take a lane's turn either:
    /// an empty/inverted `next_int_between` range and a
    /// length-0/1 (or over-long) `shuffle` return before syncing,
    /// exactly as the defaults returned before their first draw.
    /// Under `rng-trace` every stepped draw is still recorded
    /// with the same bit count the default's draw recorded.
    /// `next_int_between_inclusive` is single-draw, but the
    /// default still routed it through `next_int_bound`, paying
    /// the gate test twice per call; it joins the overrides
    /// here, with its no-draw cases (single/inverted range,
    /// over-wide width) returning before the sync, as the
    /// default returned before its draw.
    #[inline]
    fn next_int_between_inclusive(
        &mut self,
        min: i32,
        max: i32,
    ) -> Result<i32, InvalidBound> {
        if min >= max {
            return Ok(min);
        }
        let width = i64::from(max) - i64::from(min) + 1;
        if width > i64::from(i32::MAX) {
            return Err(InvalidBound);
        }
        self.sync();
        Ok(self.bound_stepped::<true>(width as i32).wrapping_add(min))
    }

    #[inline]
    fn next_int_between(&mut self, origin: i32, bound: i32) -> Result<i32, InvalidBound> {
        if origin >= bound {
            return Err(InvalidBound);
        }
        self.sync();
        let width = i64::from(bound) - i64::from(origin);
        if width > i64::from(i32::MAX) {
            loop {
                let value = self.stepped(32);
                if value >= origin && value < bound {
                    return Ok(value);
                }
            }
        }
        Ok(self.bound_stepped::<true>(width as i32).wrapping_add(origin))
    }

    #[inline]
    fn triangle(&mut self, mean: f64, deviation: f64) -> f64 {
        self.sync();
        mean + deviation * (self.double_stepped() - self.double_stepped())
    }

    #[inline]
    fn triangle_float(&mut self, mean: f32, deviation: f32) -> f32 {
        self.sync();
        mean + deviation * (self.float_stepped() - self.float_stepped())
    }

    fn shuffle<T>(&mut self, values: &mut [T]) -> Result<(), InvalidBound> {
        if values.len() > i32::MAX as usize {
            return Err(InvalidBound);
        }
        if values.len() < 2 {
            return Ok(());
        }
        self.sync();
        for i in (2..=values.len()).rev() {
            let j = self.bound_stepped::<false>(i as i32) as usize;
            values.swap(i - 1, j);
        }
        Ok(())
    }

    #[inline]
    fn fork(&mut self) -> Self {
        Self::new(self.next_long())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct XoroshiroRandom {
    lo: u64,
    hi: u64,
    gaussian: Option<f64>,
}

impl XoroshiroRandom {
    const GOLDEN_RATIO: u64 = 0x9e37_79b9_7f4a_7c15;
    const SILVER_RATIO: u64 = 0x6a09_e667_f3bc_c909;

    #[inline]
    pub fn new(seed: i64) -> Self {
        let lo = seed as u64 ^ Self::SILVER_RATIO;
        Self::from_state(
            mix_stafford13(lo),
            mix_stafford13(lo.wrapping_add(Self::GOLDEN_RATIO)),
        )
    }

    /// The generator's two state words (`Xoroshiro128PlusPlus.CODEC`).
    #[inline]
    pub fn state_words(&self) -> (u64, u64) {
        (self.lo, self.hi)
    }

    #[inline]
    pub fn from_state(lo: u64, hi: u64) -> Self {
        if lo | hi == 0 {
            Self {
                lo: Self::GOLDEN_RATIO,
                hi: Self::SILVER_RATIO,
                gaussian: None,
            }
        } else {
            Self {
                lo,
                hi,
                gaussian: None,
            }
        }
    }
}

impl XoroshiroRandom {
    /// One xoroshiro128++ state transition, without the output word:
    /// the single owner for `next_long` (which computes its result
    /// from the pre-step state, then steps through here) and
    /// `consume_count` (which needs only the steps).
    #[inline]
    fn stepped_state(lo: u64, hi: u64) -> (u64, u64) {
        let hi = hi ^ lo;
        (lo.rotate_left(49) ^ hi ^ (hi << 21), hi.rotate_left(28))
    }

    /// Vanilla's fork/forkPositional seed pair: two successive
    /// `nextLong` draws, in that order.
    #[inline]
    fn next_state_pair(&mut self) -> (u64, u64) {
        let lo = self.next_long() as u64;
        let hi = self.next_long() as u64;
        (lo, hi)
    }

    /// `next_int_bound` with the bound already validated into
    /// `1..=i32::MAX`: the trait method validates once and delegates
    /// here, and the `shuffle`/`next_int_between` overrides below,
    /// whose bounds are positive by construction (a list length
    /// already checked against `i32::MAX`, a width already checked
    /// against it), draw straight through here instead of paying
    /// the trait method's `bound <= 0` test and `Result` branch on
    /// every element/draw — the xoroshiro counterpart of
    /// `LegacyRandom::bound_stepped`. Values and draws consumed
    /// are the trait method's exactly.
    #[inline]
    fn bound_positive(&mut self, bound: u32) -> i32 {
        debug_assert!(bound >= 1 && bound <= i32::MAX as u32);
        if bound & (bound - 1) == 0 {
            // Lemire with a power-of-two bound never rejects (the
            // threshold `(-bound) mod bound` is 0) and its high word
            // is the top `log2(bound)` bits of the one `nextInt`
            // draw, so extracting those bits replaces the 64-bit
            // multiply and the rejection test. Rotating left by
            // `log2(bound)` brings exactly those top bits into the
            // low positions the mask keeps, with no `32 - log2`
            // subtraction in the draw's dependency chain (the
            // right-shift form paid it on every variable-bound
            // draw; a literal bound folds either form away).
            // `bound == 1` stays on the same path: the rotation is
            // by 0 and the mask 0 returns 0, still consuming
            // exactly one draw.
            return ((self.next_int() as u32).rotate_left(bound.trailing_zeros())
                & (bound - 1)) as i32;
        }
        loop {
            let product = u64::from(self.next_int() as u32) * u64::from(bound);
            let low = product as u32;
            // Lemire's rejection threshold `(-bound) mod bound` is
            // always below `bound`, so a low word at or above `bound`
            // is accepted without computing it. Computing it up front
            // put a `u32` division on every bounded draw, although
            // the slow path below is taken with probability only
            // `bound / 2^32` (near never for the small bounds worldgen
            // and loot draw). The accept/reject decision, the result,
            // and the draws consumed are exactly the threshold form's.
            if low >= bound || low >= bound.wrapping_neg() % bound {
                return (product >> 32) as i32;
            }
        }
    }

    /// The required `RandomSource` methods, in inherent form for the
    /// same reason as `LegacyRandom`'s inherent surface above:
    /// concrete `XoroshiroRandom` callers (including anyone holding
    /// the value `create_seeded` returns) need not import the trait
    /// merely to draw. Only `LegacyRandom` had these wrappers, so a
    /// concrete xoroshiro caller without `RandomSource` in scope got
    /// E0599 for every draw, reseed, and fork — the compile failure
    /// the legacy wrappers were added to fix, left on the other
    /// generator. Each delegates to the trait method, so values,
    /// draws consumed, the cached gaussian, and `InvalidBound` on
    /// bound <= 0 are identical whichever form a caller resolves to.
    #[inline]
    pub fn set_seed(&mut self, seed: i64) {
        <Self as RandomSource>::set_seed(self, seed)
    }

    /// Inherent form of `RandomSource::next_int`; see `set_seed` above.
    #[inline]
    pub fn next_int(&mut self) -> i32 {
        <Self as RandomSource>::next_int(self)
    }

    /// Inherent form of `RandomSource::next_int_bound`; see
    /// `set_seed` above.
    #[inline]
    pub fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        <Self as RandomSource>::next_int_bound(self, bound)
    }

    /// Inherent form of `RandomSource::next_long`; see `set_seed` above.
    #[inline]
    pub fn next_long(&mut self) -> i64 {
        <Self as RandomSource>::next_long(self)
    }

    /// Inherent form of `RandomSource::next_boolean`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_boolean(&mut self) -> bool {
        <Self as RandomSource>::next_boolean(self)
    }

    /// Inherent form of `RandomSource::next_float`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_float(&mut self) -> f32 {
        <Self as RandomSource>::next_float(self)
    }

    /// Inherent form of `RandomSource::next_double`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_double(&mut self) -> f64 {
        <Self as RandomSource>::next_double(self)
    }

    /// Inherent form of `RandomSource::next_gaussian`; see `set_seed`
    /// above.
    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        <Self as RandomSource>::next_gaussian(self)
    }

    /// Inherent form of `RandomSource::fork`; see `set_seed` above.
    #[inline]
    pub fn fork(&mut self) -> Self {
        <Self as RandomSource>::fork(self)
    }

    /// Inherent form of `RandomSource::fork_positional`; see
    /// `set_seed` above.
    #[inline]
    pub fn fork_positional(&mut self) -> XoroshiroPositionalRandom {
        <Self as RandomSource>::fork_positional(self)
    }

    /// The trait's default methods, in inherent form for the same
    /// reason as `LegacyRandom`'s defaults above: a concrete
    /// `XoroshiroRandom` caller (including anyone holding the value
    /// `create_seeded` returns) without `RandomSource` in scope got
    /// E0599 for `consume_count`, the between/triangle helpers, and
    /// `shuffle`, despite every required draw resolving inherently.
    /// Each delegates to the trait method, so values and draws
    /// consumed (including the no-draw invalid/single-value cases)
    /// are identical whichever form a caller resolves to.
    #[inline]
    pub fn consume_count(&mut self, count: i32) {
        <Self as RandomSource>::consume_count(self, count)
    }

    /// Inherent form of `RandomSource::next_int_between_inclusive`;
    /// see `consume_count` above.
    #[inline]
    pub fn next_int_between_inclusive(
        &mut self,
        min: i32,
        max: i32,
    ) -> Result<i32, InvalidBound> {
        <Self as RandomSource>::next_int_between_inclusive(self, min, max)
    }

    /// Inherent form of `RandomSource::next_int_between`; see
    /// `consume_count` above.
    #[inline]
    pub fn next_int_between(&mut self, origin: i32, bound: i32) -> Result<i32, InvalidBound> {
        <Self as RandomSource>::next_int_between(self, origin, bound)
    }

    /// Inherent form of `RandomSource::triangle`; see
    /// `consume_count` above.
    #[inline]
    pub fn triangle(&mut self, mean: f64, deviation: f64) -> f64 {
        <Self as RandomSource>::triangle(self, mean, deviation)
    }

    /// Inherent form of `RandomSource::triangle_float`; see
    /// `consume_count` above.
    #[inline]
    pub fn triangle_float(&mut self, mean: f32, deviation: f32) -> f32 {
        <Self as RandomSource>::triangle_float(self, mean, deviation)
    }

    /// Inherent form of `RandomSource::shuffle`; see
    /// `consume_count` above.
    #[inline]
    pub fn shuffle<T>(&mut self, values: &mut [T]) -> Result<(), InvalidBound> {
        <Self as RandomSource>::shuffle(self, values)
    }
}

impl RandomSource for XoroshiroRandom {
    type Positional = XoroshiroPositionalRandom;
    #[inline]
    fn fork_positional(&mut self) -> Self::Positional {
        let (lo, hi) = self.next_state_pair();
        XoroshiroPositionalRandom::new(lo, hi)
    }
    #[inline]
    fn set_seed(&mut self, seed: i64) {
        *self = Self::new(seed);
    }
    #[inline]
    fn next_int(&mut self) -> i32 {
        self.next_long() as i32
    }

    #[inline]
    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        if bound <= 0 {
            return Err(InvalidBound);
        }
        Ok(self.bound_positive(bound as u32))
    }

    #[inline]
    fn next_long(&mut self) -> i64 {
        let lo = self.lo;
        let result = lo.wrapping_add(self.hi).rotate_left(17).wrapping_add(lo);
        (self.lo, self.hi) = Self::stepped_state(lo, self.hi);
        result as i64
    }

    #[inline]
    fn next_boolean(&mut self) -> bool {
        self.next_long() & 1 != 0
    }
    #[inline]
    fn next_float(&mut self) -> f32 {
        // Vanilla `BitRandomSource.nextFloat` is
        // `(nextInt() >>> 8) * 5.9604645E-8F`: bits 8..32 of the
        // `nextLong` (whose low word `nextInt` truncates to), not the
        // long's top 24 bits. The `>> 40` form drew the same count but
        // returned a different float, so xoroshiro `nextFloat`
        // consumers (loot fill via `create_seeded`, plain
        // `WorldgenRandom<XoroshiroRandom>` decoration) diverged.
        ((self.next_int() as u32) >> 8) as f32 * (1.0 / 16_777_216.0)
    }
    #[inline]
    fn next_double(&mut self) -> f64 {
        ((self.next_long() as u64) >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }
    fn next_gaussian(&mut self) -> f64 {
        let mut cache = self.gaussian.take();
        let value = marsaglia_polar(&mut cache, || self.next_double());
        self.gaussian = cache;
        value
    }

    /// Vanilla `consumeCount` is `count` discarded `nextInt`s, and a
    /// xoroshiro `nextInt` is one state transition plus an output
    /// word nobody reads. The trait default paid for that word (the
    /// add/rotate/add of `next_long`) on every discarded draw — 262
    /// of them per skipped noise octave. Stepping the state words
    /// in locals skips the dead output computation; the end state
    /// and the cached gaussian (untouched by `nextInt`) are exactly
    /// the discarded-draw loop's, and a non-positive count steps
    /// nothing, as the default's empty range drew nothing: it
    /// returns before touching the state words at all, instead of
    /// loading them into locals and storing the same pair back.
    fn consume_count(&mut self, count: i32) {
        if count <= 0 {
            return;
        }
        let (mut lo, mut hi) = (self.lo, self.hi);
        for _ in 0..count {
            (lo, hi) = Self::stepped_state(lo, hi);
        }
        (self.lo, self.hi) = (lo, hi);
    }

    /// The bounded trait defaults, drawing through
    /// `bound_positive`: each default first proves its bound
    /// positive and within `i32::MAX` (a checked width, a checked
    /// list length), then routed the draw through
    /// `next_int_bound`, which re-tested `bound <= 0` and wrapped
    /// the value in a `Result` the caller immediately unwrapped —
    /// once per `shuffle` element. These overrides keep the
    /// defaults' checks, values, draw order, and draws consumed
    /// (including the no-draw invalid/single-value/empty cases,
    /// which return before any draw, as the defaults did) and
    /// skip only that redundant re-validation.
    #[inline]
    fn next_int_between_inclusive(
        &mut self,
        min: i32,
        max: i32,
    ) -> Result<i32, InvalidBound> {
        if min >= max {
            return Ok(min);
        }
        let width = i64::from(max) - i64::from(min) + 1;
        if width > i64::from(i32::MAX) {
            return Err(InvalidBound);
        }
        Ok(self.bound_positive(width as u32).wrapping_add(min))
    }

    #[inline]
    fn next_int_between(&mut self, origin: i32, bound: i32) -> Result<i32, InvalidBound> {
        if origin >= bound {
            return Err(InvalidBound);
        }
        let width = i64::from(bound) - i64::from(origin);
        if width > i64::from(i32::MAX) {
            loop {
                let value = self.next_int();
                if value >= origin && value < bound {
                    return Ok(value);
                }
            }
        }
        Ok(self.bound_positive(width as u32).wrapping_add(origin))
    }

    fn shuffle<T>(&mut self, values: &mut [T]) -> Result<(), InvalidBound> {
        if values.len() > i32::MAX as usize {
            return Err(InvalidBound);
        }
        for i in (2..=values.len()).rev() {
            let j = self.bound_positive(i as u32) as usize;
            values.swap(i - 1, j);
        }
        Ok(())
    }

    #[inline]
    fn fork(&mut self) -> Self {
        let (lo, hi) = self.next_state_pair();
        Self::from_state(lo, hi)
    }
}

/// MarsagliaPolarGaussian.nextGaussian with an external second-value cache.
fn marsaglia_polar(cache: &mut Option<f64>, mut next_double: impl FnMut() -> f64) -> f64 {
    if let Some(value) = cache.take() {
        return value;
    }
    loop {
        let x = 2.0 * next_double() - 1.0;
        let y = 2.0 * next_double() - 1.0;
        let radius = x * x + y * y;
        if radius >= 1.0 || radius == 0.0 {
            continue;
        }
        let multiplier = (-2.0 * crate::jmath::log(radius) / radius).sqrt();
        *cache = Some(y * multiplier);
        return x * multiplier;
    }
}

pub const fn mix_stafford13(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// `RandomSupport.SEED_UNIQUIFIER`'s start and multiplier. Horizon keeps
/// unseeded creation in its client layer; in the Bedrock tree this module is
/// the single owner, and the client-lib shim delegates here instead of
/// carrying a second uniquifier.
const UNIQUIFIER_START: i64 = 8_682_522_807_148_012;
const UNIQUIFIER_STEP: i64 = 1_181_783_497_276_652_981;
static UNIQUIFIER: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(UNIQUIFIER_START);

const fn next_uniquifier(current: i64) -> i64 {
    current.wrapping_mul(UNIQUIFIER_STEP)
}

/// Vanilla's clock here is `System.nanoTime()`: monotonic, with an
/// arbitrary (boot-relative) origin that differs between process starts,
/// never the wall clock. Bedrock harmonization: the wall clock is read
/// exactly once, at first use, to fix the origin, and only monotonic
/// elapsed time is added after that, so a later wall-clock step (NTP,
/// user change) cannot repeat or rewind the XOR term and collide two
/// unseeded streams whose uniquifier steps happen to land alike. A purely
/// process-relative origin (elapsed since first use, starting near zero)
/// broke the other half of the contract: the uniquifier also restarts
/// from `UNIQUIFIER_START` every process, so the first unseeded stream
/// after every restart XORed `START` with a near-zero clock and entity /
/// level randoms (`create_random`'s production callers) replayed nearly
/// the same seed each boot, where vanilla's boot-relative origin makes
/// that first seed differ per start.
fn nano_time() -> i64 {
    static BASE: std::sync::OnceLock<(std::time::Instant, i64)> = std::sync::OnceLock::new();
    let (base, offset) = BASE.get_or_init(|| {
        let offset = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            Ok(since_epoch) => since_epoch.as_nanos() as i64,
            Err(before_epoch) => (before_epoch.duration().as_nanos() as i64).wrapping_neg(),
        };
        (std::time::Instant::now(), offset)
    });
    offset.wrapping_add(base.elapsed().as_nanos() as i64)
}

/// One `SEED_UNIQUIFIER.getAndUpdate(l -> l * STEP)` step: atomically
/// replace the uniquifier by its product with the step multiplier and
/// return the *previous* value, as Java's `getAndUpdate` does. Returning
/// the stepped value instead shifted the whole uniquifier sequence by
/// one multiplication, so the first unseeded stream XORed
/// `START * STEP` where vanilla XORs `START` itself. The orderings match
/// `AtomicLong`'s volatile semantics (`getAndUpdate` is a volatile
/// read-modify-write), not merely atomicity: `Relaxed` would still hand
/// out each uniquifier value once, but would not publish the stepped
/// value to other threads with the happens-before edge Java gives.
fn uniquifier_step(uniquifier: &std::sync::atomic::AtomicI64) -> i64 {
    use std::sync::atomic::Ordering;

    let mut current = uniquifier.load(Ordering::Acquire);
    loop {
        let next = next_uniquifier(current);
        match uniquifier.compare_exchange_weak(
            current,
            next,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return current,
            Err(actual) => current = actual,
        }
    }
}

/// Vanilla `RandomSupport.generateUniqueSeed`:
/// `SEED_UNIQUIFIER.getAndUpdate(l -> l * STEP) ^ System.nanoTime()`.
fn unique_seed() -> i64 {
    uniquifier_step(&UNIQUIFIER) ^ nano_time()
}

/// Vanilla `RandomSource.create()`: an unseeded legacy stream. Entity and
/// level owners wrap this stream in their owner types; draws from it never
/// consume a seeded worldgen stream.
pub fn create_random() -> LegacyRandom {
    LegacyRandom::new(unique_seed())
}

/// Vanilla `RandomSource.create(seed)`: a *seeded* stream, and unlike
/// [`create_random`] it is xoroshiro, not legacy — the two factories
/// return different generators. Callers that name `create(seed)` in
/// vanilla (`LootTable.fill`'s seed, the End spike cache key) must draw
/// from this stream; constructing a [`LegacyRandom`] from the same seed
/// silently rolls a different sequence. This module is the single owner
/// of the factory-to-generator mapping, so callers name the factory
/// instead of restating (and possibly misstating) the type.
#[inline]
pub fn create_seeded(seed: i64) -> XoroshiroRandom {
    XoroshiroRandom::new(seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_jdk_sequence_and_sign_extended_low_word() {
        let mut rng = LegacyRandom::new(0);
        assert_eq!(rng.next_int(), -1_155_484_576);
        assert_eq!(rng.next_int(), -723_955_400);
        assert_eq!(LegacyRandom::new(0).next_long(), -4_962_768_465_676_381_896);
    }

    #[test]
    fn legacy_long_and_double_match_the_two_stepped_draws() {
        // `long_stepped`/`double_stepped` compute the second LCG
        // state straight from the starting state through the
        // squared step map instead of chaining it off the first
        // state. Oracle: the two primitive `next_int` draws Java's
        // forms are built from, replayed on a clone — a long is
        // the first draw shifted into the high word plus the
        // sign-extended second, a double is the top 26 bits of
        // the first draw (`next_int() >>> 6`) shifted by 27 plus
        // the top 27 of the second (`>>> 5`), scaled by 2^-53.
        // Longs and doubles interleave on one stream, so a wrong
        // squared-map coefficient (which would still produce a
        // plausible first value) diverges in the state comparison
        // after the very first pair, not just eventually.
        for seed in [0, 1, -1, 42, 0x5EED_2026, i64::MIN, i64::MAX] {
            let mut actual = LegacyRandom::new(seed);
            let mut oracle = LegacyRandom::new(seed);
            for draw in 0..256 {
                if draw % 2 == 0 {
                    let expected = (i64::from(oracle.next_int()) << 32)
                        .wrapping_add(i64::from(oracle.next_int()));
                    assert_eq!(actual.next_long(), expected, "seed {seed} draw {draw}");
                } else {
                    let high = i64::from((oracle.next_int() as u32 >> 6) as i32);
                    let low = i64::from((oracle.next_int() as u32 >> 5) as i32);
                    let expected = ((high << 27) + low) as f64 * (1.0 / 9_007_199_254_740_992.0);
                    assert_eq!(
                        actual.next_double().to_bits(),
                        expected.to_bits(),
                        "seed {seed} draw {draw}"
                    );
                }
                assert_eq!(actual.state(), oracle.state(), "seed {seed} draw {draw}");
            }
        }
    }

    #[test]
    fn legacy_inherent_next_long_matches_trait_stream() {
        // The inherent form (resolved by concrete callers without the
        // trait in scope) must be the trait draw exactly: same values
        // over a sequence and same end state, for edge seeds too.
        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            let mut inherent = LegacyRandom::new(seed);
            let mut via_trait = LegacyRandom::new(seed);
            for _ in 0..8 {
                assert_eq!(
                    inherent.next_long(),
                    <LegacyRandom as RandomSource>::next_long(&mut via_trait),
                    "seed {seed}"
                );
            }
            assert_eq!(inherent.state(), via_trait.state(), "seed {seed}");
        }
    }

    #[test]
    fn legacy_inherent_surface_matches_trait_stream_without_trait_import() {
        // The nested module imports only the concrete types, never
        // `RandomSource`: every call in it resolves to an inherent
        // method or does not compile at all (the E0599 shape the
        // `next_long`/`next_int_bound`/`next_float` wrappers fixed for
        // those three methods, left on the rest of the required
        // surface). The values must still be the trait stream exactly,
        // including the cached second gaussian and the fork draws.
        mod concrete {
            use crate::random::{LegacyPositionalRandom, LegacyRandom};

            pub(crate) fn draw(rng: &mut LegacyRandom) -> (i32, bool, u64, u64, i64) {
                (
                    rng.next_int(),
                    rng.next_boolean(),
                    rng.next_double().to_bits(),
                    rng.next_gaussian().to_bits(),
                    rng.fork().next_long(),
                )
            }

            pub(crate) fn reseed(rng: &mut LegacyRandom, seed: i64) {
                rng.set_seed(seed);
            }

            pub(crate) fn fork_positional(rng: &mut LegacyRandom) -> LegacyPositionalRandom {
                rng.fork_positional()
            }
        }

        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            let mut inherent = LegacyRandom::new(seed);
            let mut via_trait = LegacyRandom::new(seed);
            assert_eq!(
                concrete::draw(&mut inherent),
                (
                    <LegacyRandom as RandomSource>::next_int(&mut via_trait),
                    <LegacyRandom as RandomSource>::next_boolean(&mut via_trait),
                    <LegacyRandom as RandomSource>::next_double(&mut via_trait).to_bits(),
                    <LegacyRandom as RandomSource>::next_gaussian(&mut via_trait).to_bits(),
                    <LegacyRandom as RandomSource>::fork(&mut via_trait).next_long(),
                ),
                "seed {seed}"
            );
            // The cached second gaussian survives the inherent draw and
            // is the trait stream's next value.
            assert_eq!(
                inherent.next_gaussian().to_bits(),
                via_trait.next_gaussian().to_bits(),
                "seed {seed}"
            );
            assert_eq!(
                concrete::fork_positional(&mut inherent),
                <LegacyRandom as RandomSource>::fork_positional(&mut via_trait),
                "seed {seed}"
            );
            assert_eq!(inherent.state(), via_trait.state(), "seed {seed}");
            // Reseeding through the inherent form resets stream and
            // gaussian cache exactly as the trait form does.
            concrete::reseed(&mut inherent, 7);
            via_trait.set_seed(7);
            assert_eq!(inherent.state(), via_trait.state(), "seed {seed}");
            assert_eq!(
                inherent.next_gaussian().to_bits(),
                via_trait.next_gaussian().to_bits(),
                "seed {seed}"
            );
            assert_eq!(inherent.next_long(), via_trait.next_long(), "seed {seed}");
        }
    }

    fn invalid_bounds_do_not_consume_state<R: RandomSource + Clone>(mut rng: R) {
        let mut reference = rng.clone();
        for bound in [0, -1, i32::MIN] {
            assert_eq!(rng.next_int_bound(bound), Err(InvalidBound));
        }
        rng.consume_count(-1);
        assert_eq!(rng.next_long(), reference.next_long());
    }

    #[test]
    fn between_inclusive_single_or_inverted_range_draws_nothing() {
        // Vanilla: `min >= max ? min : min + nextInt(max - min + 1)`.
        fn check<R: RandomSource + Clone>(mut rng: R) {
            let mut reference = rng.clone();
            assert_eq!(rng.next_int_between_inclusive(5, 5), Ok(5));
            assert_eq!(rng.next_int_between_inclusive(5, 4), Ok(5));
            assert_eq!(rng.next_int_between_inclusive(i32::MAX, i32::MIN), Ok(i32::MAX));
            // Over-wide: vanilla's bound overflows non-positive and throws.
            assert_eq!(
                rng.next_int_between_inclusive(i32::MIN, i32::MAX),
                Err(InvalidBound)
            );
            assert_eq!(rng.next_long(), reference.next_long());
        }
        check(LegacyRandom::new(0));
        check(XoroshiroRandom::new(0));
    }

    #[test]
    fn invalid_inputs_preserve_both_streams() {
        invalid_bounds_do_not_consume_state(LegacyRandom::new(0));
        invalid_bounds_do_not_consume_state(XoroshiroRandom::new(0));
    }

    #[test]
    fn legacy_consume_count_matches_the_discarded_draw_loop() {
        // Oracle: vanilla's loop of discarded nextInt draws, replayed on a
        // clone. 262 and 17_292 are the production counts (skipped noise
        // octaves, the End-island sampler); 16 and 256 pin the single
        // set-bit path of the squared-map fast-forward, 4..=9 the small
        // multi-bit counts around it (the composition now masks only
        // once at the end, so every count's low 48 bits are pinned
        // against the stepping loop), and the non-positive counts
        // (down to `i32::MIN`) the no-step return.
        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            for count in [
                i32::MIN,
                -1,
                0,
                1,
                2,
                3,
                4,
                5,
                6,
                7,
                8,
                9,
                16,
                17,
                256,
                262,
                17_292,
                100_003,
            ] {
                let mut fast = LegacyRandom::new(seed);
                fast.next_gaussian(); // A cached gaussian must survive.
                let mut reference = fast.clone();
                fast.consume_count(count);
                for _ in 0..count {
                    reference.next_int();
                }
                assert_eq!(fast.state(), reference.state(), "seed {seed} count {count}");
                assert_eq!(
                    fast.cached_gaussian().map(f64::to_bits),
                    reference.cached_gaussian().map(f64::to_bits),
                );
                assert_eq!(fast.next_long(), reference.next_long());
            }
        }
        // The widest count splits exactly, so the u32 exponent path cannot
        // overflow or drop the top bit.
        let mut whole = LegacyRandom::new(7);
        whole.consume_count(i32::MAX);
        let mut split = LegacyRandom::new(7);
        split.consume_count(i32::MAX - 1);
        split.consume_count(1);
        assert_eq!(whole.state(), split.state());
        // A gated lane publishes the fast-forwarded stream at end_item,
        // exactly as the loop's draws would have left it.
        let shared = OrderedDraws::new(&LegacyRandom::new(9), 1);
        let mut lane = shared.lane(0);
        lane.begin_item(0);
        lane.consume_count(17_292);
        lane.end_item();
        lane.finish_lane();
        let mut serial = LegacyRandom::new(9);
        for _ in 0..17_292 {
            serial.next_int();
        }
        assert_eq!(shared.finish().state(), serial.state());
    }

    #[test]
    fn xoroshiro_consume_count_matches_the_discarded_draw_loop() {
        // Oracle: vanilla's loop of discarded nextInt draws, replayed
        // on a clone. 262 is the production count (skipped noise
        // octaves); 0, -1, and `i32::MIN` pin the no-step return
        // (which must not touch the state words), and a cached
        // gaussian must survive, as nextInt never touches it.
        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            for count in [i32::MIN, -1, 0, 1, 2, 3, 8, 9, 262, 17_292] {
                let mut fast = XoroshiroRandom::new(seed);
                fast.next_gaussian();
                let mut reference = fast.clone();
                <XoroshiroRandom as RandomSource>::consume_count(&mut fast, count);
                for _ in 0..count {
                    reference.next_int();
                }
                assert_eq!(
                    fast.state_words(),
                    reference.state_words(),
                    "seed {seed} count {count}"
                );
                assert_eq!(
                    fast.gaussian.map(f64::to_bits),
                    reference.gaussian.map(f64::to_bits),
                );
                assert_eq!(fast.next_long(), reference.next_long());
            }
        }
    }

    #[test]
    fn legacy_next_int_bound_matches_java_rejection_stream() {
        // Oracle: Java's nextInt(bound) replayed over the same bits(31)
        // stream, drawn as `next_int() >>> 1` (one LCG step apiece, as in
        // Java), with Java's signed-overflow rejection rule verbatim.
        fn java_next_int_bound(rng: &mut LegacyRandom, bound: i32) -> i32 {
            let bits = (rng.next_int() as u32 >> 1) as i32;
            if bound & (bound - 1) == 0 {
                return ((i64::from(bound) * i64::from(bits)) >> 31) as i32;
            }
            let mut bits = bits;
            loop {
                let value = bits % bound;
                if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                    return value;
                }
                bits = (rng.next_int() as u32 >> 1) as i32;
            }
        }
        // (1 << 30) + 1 rejects about half its draws and 715_827_883 about a
        // third, so the rejection redraws (and the draws they consume) are
        // exercised, not just the common accept path.
        for seed in [0, 1, -1, 42, 0x5EED_2026, i64::MIN, i64::MAX] {
            for bound in [
                1,
                2,
                3,
                5,
                6,
                7,
                16,
                17,
                33,
                100,
                129,
                1000,
                1 << 30,
                (1 << 30) + 1,
                715_827_883,
                1_073_741_825,
                i32::MAX,
            ] {
                let mut actual = LegacyRandom::new(seed);
                let mut expected = LegacyRandom::new(seed);
                for draw in 0..64 {
                    assert_eq!(
                        actual.next_int_bound(bound).unwrap(),
                        java_next_int_bound(&mut expected, bound),
                        "seed {seed} bound {bound} draw {draw}",
                    );
                }
                assert_eq!(
                    actual.state(),
                    expected.state(),
                    "seed {seed} bound {bound}"
                );
                assert_eq!(actual.next_long(), expected.next_long());
            }
        }
    }

    #[test]
    fn legacy_next_int_bound_magic_memo_tracks_the_bound() {
        // The multiplier memo must be keyed by the bound: reusing a
        // stale multiplier for a different bound would put the
        // quotient estimate far from the true quotient, beyond the
        // one correction step, and return values outside the bound
        // or off Java's stream. Oracle: Java's `nextInt(bound)`
        // replayed over the same bits(31) stream (as in the test
        // above), driven through one stream whose bound alternates,
        // repeats, and crosses a power of two, so hits, misses, and
        // the no-overwrite power-of-two path all occur. The memo
        // itself is pinned too: empty at construction, untouched by
        // invalid and power-of-two bounds, carried by a clone, and
        // still valid after a reseed (it is a function of the bound,
        // not of the stream state). The two parity slots are pinned
        // resident together after the alternating rounds: with the
        // old single slot each even draw evicted the odd multiplier
        // and vice versa, so an alternating even/odd pair paid the
        // division on every draw.
        fn java_next_int_bound(rng: &mut LegacyRandom, bound: i32) -> i32 {
            let bits = (rng.next_int() as u32 >> 1) as i32;
            if bound & (bound - 1) == 0 {
                return ((i64::from(bound) * i64::from(bits)) >> 31) as i32;
            }
            let mut bits = bits;
            loop {
                let value = bits % bound;
                if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                    return value;
                }
                bits = (rng.next_int() as u32 >> 1) as i32;
            }
        }
        let bounds = [3, 3, 1000, 3, 7, 16, 7, 1000, 715_827_883, 3];
        for seed in [0, 42, -1, i64::MIN, i64::MAX] {
            let mut actual = LegacyRandom::new(seed);
            let mut oracle = LegacyRandom::new(seed);
            assert_eq!(actual.bound_magics, [(0, 0); 2], "seed {seed}");
            for round in 0..32 {
                for bound in bounds {
                    let value = actual.next_int_bound(bound).unwrap();
                    assert!(
                        (0..bound).contains(&value),
                        "seed {seed} bound {bound} round {round}"
                    );
                    assert_eq!(
                        value,
                        java_next_int_bound(&mut oracle, bound),
                        "seed {seed} bound {bound} round {round}"
                    );
                    if bound & (bound - 1) != 0 {
                        assert_eq!(
                            actual.bound_magics[(bound & 1) as usize],
                            (bound, ((1u64 << 32) / bound as u64) as u32),
                            "seed {seed} bound {bound} round {round}"
                        );
                    }
                }
            }
            assert_eq!(actual.state(), oracle.state(), "seed {seed}");
            assert_eq!(actual.next_long(), oracle.next_long(), "seed {seed}");
            // Both parity slots stayed resident through the
            // alternating rounds: the last even bound (1000) and the
            // last odd bound (3) are memoized together, so neither
            // draw of the pair recomputes its multiplier.
            assert_eq!(
                actual.bound_magics,
                [(1000, ((1u64 << 32) / 1000) as u32), (3, ((1u64 << 32) / 3) as u32)],
                "seed {seed}"
            );
            // An invalid bound errors without drawing or poisoning
            // the memo, and a power-of-two bound leaves it in place
            // for the next draw of the memoized bound.
            let memo = actual.bound_magics;
            assert_eq!(actual.next_int_bound(0), Err(InvalidBound));
            assert_eq!(actual.bound_magics, memo, "seed {seed}");
            actual.next_int_bound(16).unwrap();
            assert_eq!(actual.bound_magics, memo, "seed {seed}");
            // A clone carries the memo and draws on identically; a
            // reseed keeps it valid for the reseeded stream.
            let mut copy = actual.clone();
            assert_eq!(copy.bound_magics, memo, "seed {seed}");
            for slot in memo {
                assert_eq!(
                    copy.next_int_bound(slot.0).unwrap(),
                    actual.next_int_bound(slot.0).unwrap(),
                    "seed {seed}"
                );
            }
            actual.set_seed(7);
            assert_eq!(actual.bound_magics, memo, "seed {seed}");
            let mut fresh = LegacyRandom::new(7);
            for _ in 0..16 {
                for slot in memo {
                    assert_eq!(
                        actual.next_int_bound(slot.0).unwrap(),
                        java_next_int_bound(&mut fresh, slot.0),
                        "seed {seed}"
                    );
                }
            }
            assert_eq!(actual.state(), fresh.state(), "seed {seed}");
        }
    }

    #[test]
    fn xoroshiro_next_int_bound_matches_vanilla_lemire_stream() {
        // Oracle: vanilla `BitRandomSource.nextInt(bound)` (Lemire) replayed
        // over the same `nextInt` stream: unsigned product, redraw while the
        // low word is below `(-bound) mod bound`, result is the high word.
        // The jar oracle in `worldgen::oracle_tests` pins only power-of-two
        // bounds; `(1 << 30) + 1` and `715_827_883` reject a large share of
        // draws, so the redraws (and the draws they consume) are exercised.
        fn vanilla_next_int_bound(
            rng: &mut XoroshiroRandom,
            bound: i32,
            branches: &mut (usize, usize),
        ) -> i32 {
            let bound = bound as u32;
            let threshold = bound.wrapping_neg() % bound;
            loop {
                let product = u64::from(rng.next_int() as u32) * u64::from(bound);
                let low = product as u32;
                if low >= threshold {
                    // The production fast path accepts `low >= bound`
                    // without the threshold division; count the draws
                    // only the slow path can decide (`threshold <= low
                    // < bound`), so a fast path that wrongly accepted
                    // every `low < bound` draw is caught below.
                    if low < bound {
                        branches.0 += 1;
                    }
                    return (product >> 32) as i32;
                }
                branches.1 += 1;
            }
        }
        let mut branches = (0usize, 0usize);
        for seed in [0, 1, -1, 42, 0x5EED_2026, i64::MIN, i64::MAX] {
            // 1_610_612_736 = 3 * 2^29 has threshold 2^30, so about an
            // eighth of its draws land in `threshold <= low < bound`
            // (slow-path accepts) and a quarter are rejected. The
            // power-of-two bounds (1, 2, 16, 256, 1 << 30) pin the
            // production rotate form against this Lemire oracle,
            // including that bound 1 still consumes its one draw
            // (the state comparison below catches a skipped draw).
            for bound in [
                1,
                2,
                16,
                256,
                1 << 30,
                3,
                6,
                7,
                17,
                100,
                1000,
                (1 << 30) + 1,
                715_827_883,
                1_610_612_736,
                i32::MAX,
            ] {
                let mut actual = XoroshiroRandom::new(seed);
                let mut expected = XoroshiroRandom::new(seed);
                for draw in 0..64 {
                    let value = actual.next_int_bound(bound).unwrap();
                    assert!((0..bound).contains(&value), "seed {seed} bound {bound}");
                    assert_eq!(
                        value,
                        vanilla_next_int_bound(&mut expected, bound, &mut branches),
                        "seed {seed} bound {bound} draw {draw}",
                    );
                }
                assert_eq!(actual.state_words(), expected.state_words());
                assert_eq!(actual.next_long(), expected.next_long());
            }
        }
        // Every power-of-two bound the `i32` surface admits
        // (1..=1 << 30), not just the sampled ones above: the
        // production rotate-left extraction must reproduce
        // Lemire's high word at each rotation count, including
        // bound 1 (rotation by 0, mask 0, still one draw consumed,
        // as the state comparison pins) and 1 << 30 (rotation by
        // 30). A rotation in the wrong direction, or by
        // `32 - log2(bound)`, diverges from the oracle at every
        // bound except where the two counts coincide.
        for seed in [0, 42, -1] {
            for exponent in 0..=30 {
                let bound = 1i32 << exponent;
                let mut actual = XoroshiroRandom::new(seed);
                let mut expected = XoroshiroRandom::new(seed);
                for draw in 0..64 {
                    assert_eq!(
                        actual.next_int_bound(bound).unwrap(),
                        vanilla_next_int_bound(&mut expected, bound, &mut branches),
                        "seed {seed} bound {bound} draw {draw}",
                    );
                }
                assert_eq!(
                    actual.state_words(),
                    expected.state_words(),
                    "seed {seed} bound {bound}"
                );
            }
        }
        // Both slow-path decisions really occurred: accepting every
        // `low < bound` draw (skipping the threshold check entirely)
        // would diverge on the rejected draws, and rejecting every
        // `low < bound` draw would diverge on the slow-path accepts.
        assert!(branches.0 > 0, "no slow-path accept was exercised");
        assert!(branches.1 > 0, "no rejection was exercised");
    }

    #[test]
    fn next_int_between_is_exclusive_and_invalid_ranges_draw_nothing() {
        fn check<R: RandomSource + Clone>(mut rng: R) {
            let mut reference = rng.clone();
            // Empty/inverted ranges error without consuming a draw.
            // (Over-wide ranges draw; see the rejection-sampling test.)
            for (origin, bound) in [(5, 5), (5, 4), (0, i32::MIN), (i32::MAX, i32::MIN)] {
                assert_eq!(rng.next_int_between(origin, bound), Err(InvalidBound));
            }
            assert_eq!(rng.next_long(), reference.next_long());
            // Upper end exclusive: a width-1 range always returns `origin`
            // (and still draws, as `nextInt(1)` does).
            for _ in 0..16 {
                assert_eq!(rng.next_int_between(3600, 3601), Ok(3600));
            }
            for _ in 0..256 {
                let value = rng.next_int_between(-3, 4).unwrap();
                assert!((-3..4).contains(&value));
            }
        }
        check(LegacyRandom::new(0));
        check(XoroshiroRandom::new(0));
    }

    #[test]
    fn next_int_between_over_wide_range_rejection_samples_like_java() {
        // Oracle: Java `RandomGenerator.nextInt(origin, bound)` replayed
        // on a clone. A width above i32::MAX cannot be the bound of
        // `nextInt(bound)`, so Java rejection-samples raw `nextInt`
        // draws until one lands in `origin..bound`; the old form
        // returned InvalidBound for these ranges and consumed nothing.
        // Pin the values and the stream position (the rejected draws
        // are consumed), and that a rejected draw really occurred, so
        // an accept-everything shortcut cannot pass. The widest
        // expressible width stays on the bounded-draw path.
        fn check<R: RandomSource + Clone>(mut rng: R) {
            let mut oracle = rng.clone();
            let mut rejected = 0usize;
            for (origin, bound) in [
                (i32::MIN, i32::MAX),
                (i32::MIN, 0),
                (-1, i32::MAX),
                (i32::MIN, i32::MAX - 1),
            ] {
                for _ in 0..64 {
                    let expected = loop {
                        let value = oracle.next_int();
                        if value >= origin && value < bound {
                            break value;
                        }
                        rejected += 1;
                    };
                    assert_eq!(
                        rng.next_int_between(origin, bound),
                        Ok(expected),
                        "range {origin}..{bound}"
                    );
                }
            }
            assert!(rejected > 0, "no rejection draw was exercised");
            // Width exactly i32::MAX: `origin + nextInt(width)`, one
            // bounded draw, not the rejection loop.
            for _ in 0..16 {
                assert_eq!(
                    rng.next_int_between(i32::MIN, -1),
                    oracle
                        .next_int_bound(i32::MAX)
                        .map(|v| v.wrapping_add(i32::MIN))
                );
            }
            assert_eq!(rng.next_long(), oracle.next_long());
        }
        check(LegacyRandom::new(42));
        check(XoroshiroRandom::new(42));
    }

    #[test]
    fn frogspawn_delay_is_mth_next_int_inclusive() {
        // Vanilla `FrogspawnBlock` schedules its hatch tick with
        // `Mth.nextInt(random, 3600, 12000)` = `3600 + nextInt(8401)`, both
        // ends inclusive. Pin the exact stream against that oracle and
        // that the 12000 end is reachable (the exclusive helper drew
        // `nextInt(8400)` and could never return it).
        fn check<R: RandomSource + Clone>(mut rng: R) {
            let mut oracle = rng.clone();
            for _ in 0..64 {
                assert_eq!(
                    rng.next_int_between_inclusive(3600, 12000),
                    oracle.next_int_bound(8401).map(|v| v + 3600)
                );
            }
            assert_eq!(rng.next_long(), oracle.next_long());
        }
        check(LegacyRandom::new(42));
        check(XoroshiroRandom::new(42));
        let mut rng = LegacyRandom::new(42);
        let mut saw_max = false;
        for _ in 0..200_000 {
            let delay = rng.next_int_between_inclusive(3600, 12000).unwrap();
            assert!((3600..=12000).contains(&delay));
            saw_max |= delay == 12000;
        }
        assert!(saw_max, "12000 must be reachable");
    }

    #[test]
    fn legacy_reseed_resets_the_gaussian_cache_and_stream() {
        let mut rng = LegacyRandom::new(42);
        for seed in [i64::MIN, -1, 0, 42, i64::MAX] {
            // Leave a cached second gaussian before reseeding.
            rng.next_gaussian();
            rng.set_seed(seed);
            let mut fresh = LegacyRandom::new(seed);
            for _ in 0..3 {
                assert_eq!(
                    rng.next_gaussian().to_bits(),
                    fresh.next_gaussian().to_bits()
                );
                assert_eq!(rng.next_long(), fresh.next_long());
            }
        }
    }

    #[test]
    fn restore_replays_the_dumped_stream() {
        let mut source = LegacyRandom::new(4242);
        source.next_gaussian();
        source.next_long();
        let mut replayed = LegacyRandom::new(0);
        replayed.restore(source.state() | (7 << 48), source.cached_gaussian());
        assert_eq!(replayed.state(), source.state());
        for _ in 0..4 {
            assert_eq!(
                replayed.next_gaussian().to_bits(),
                source.next_gaussian().to_bits()
            );
            assert_eq!(replayed.next_long(), source.next_long());
        }
    }

    #[test]
    fn gated_lane_clone_while_holding_copies_the_stream() {
        let shared = OrderedDraws::new(&LegacyRandom::new(9), 1);
        let mut lane = shared.lane(0);
        lane.begin_item(0);
        lane.next_gaussian(); // First draw: the lane now holds the stream.
        let mut copy = lane.clone();
        let dumped: (u64, Option<f64>) = (&lane).into();
        assert_eq!(dumped.0, lane.state());
        assert_eq!(
            dumped.1.map(f64::to_bits),
            lane.cached_gaussian().map(f64::to_bits)
        );
        assert_eq!(copy.next_gaussian().to_bits(), lane.next_gaussian().to_bits());
        assert_eq!(copy.next_long(), lane.next_long());
        lane.end_item();
        lane.finish_lane();
    }

    #[test]
    #[should_panic(expected = "not holding the shared stream")]
    fn gated_lane_clone_before_first_draw_is_refused() {
        // The lane's local state is still the placeholder: copying it would
        // silently restart the stream from state 0 instead of the shared one.
        let shared = OrderedDraws::new(&LegacyRandom::new(9), 1);
        let lane = shared.lane(0);
        let _ = lane.clone();
    }

    #[test]
    #[should_panic(expected = "not holding the shared stream")]
    fn gated_lane_tuple_dump_after_end_item_is_refused() {
        // After `end_item` the local state is only what this lane last
        // published; other lanes may have advanced the shared stream since.
        let shared = OrderedDraws::new(&LegacyRandom::new(9), 1);
        let mut lane = shared.lane(0);
        lane.begin_item(0);
        lane.next_long();
        lane.end_item();
        let _: (u64, Option<f64>) = (&lane).into();
    }

    #[test]
    fn xoroshiro_next_float_is_bit_random_source_next_int_shifted() {
        // Oracle: vanilla `BitRandomSource.nextFloat` replayed over the
        // same stream, `(nextInt() >>> 8) * 5.9604645E-8F`. The old
        // top-24-bits-of-nextLong form consumed the same draw but
        // returned different floats; pin value and stream position.
        for seed in [0, 1, -1, 42, 0x5EED_2026, i64::MIN, i64::MAX] {
            let mut actual = XoroshiroRandom::new(seed);
            let mut oracle = XoroshiroRandom::new(seed);
            let mut top_bits = XoroshiroRandom::new(seed);
            let mut differs_from_top_bits = false;
            for draw in 0..64 {
                let value = actual.next_float();
                let expected = ((oracle.next_int() as u32) >> 8) as f32
                    * (1.0 / 16_777_216.0);
                assert_eq!(
                    value.to_bits(),
                    expected.to_bits(),
                    "seed {seed} draw {draw}"
                );
                assert!((0.0..1.0).contains(&value), "seed {seed} draw {draw}");
                differs_from_top_bits |= value.to_bits()
                    != (((top_bits.next_long() as u64) >> 40) as f32
                        * (1.0 / 16_777_216.0))
                        .to_bits();
            }
            assert!(differs_from_top_bits, "seed {seed}");
            assert_eq!(actual.state_words(), oracle.state_words(), "seed {seed}");
            assert_eq!(actual.next_long(), oracle.next_long(), "seed {seed}");
        }
    }

    #[test]
    fn zero_state_fallback_and_reseed() {
        let mut a = XoroshiroRandom::from_state(0, 0);
        let mut b = XoroshiroRandom::from_state(
            XoroshiroRandom::GOLDEN_RATIO,
            XoroshiroRandom::SILVER_RATIO,
        );
        for _ in 0..100 {
            assert_eq!(a.next_long(), b.next_long());
        }
        a.set_seed(-1);
        assert_eq!(a.next_long(), XoroshiroRandom::new(-1).next_long());
    }

    #[test]
    fn uniquifier_multiplies_and_returns_the_previous_value() {
        // RandomSupport.generateUniqueSeed is
        // `SEED_UNIQUIFIER.getAndUpdate(l -> l * STEP) ^ nanoTime()`:
        // steps by multiplication, not by adding the step, and
        // `getAndUpdate` returns the value *before* the update, so the
        // clock is XORed with START, then START * STEP, and so on.
        let first = next_uniquifier(UNIQUIFIER_START);
        let second = next_uniquifier(first);
        let third = next_uniquifier(second);
        assert_eq!(first, 3_447_679_086_515_839_964);
        assert_eq!(second, -2_942_033_378_085_796_212);
        assert_eq!(third, 9_105_146_733_113_736_444);

        // The atomic step itself, on a local uniquifier so the global
        // sequence other tests draw from is untouched: each call returns
        // the previous value and leaves the stepped value stored.
        let uniquifier = std::sync::atomic::AtomicI64::new(UNIQUIFIER_START);
        assert_eq!(uniquifier_step(&uniquifier), UNIQUIFIER_START);
        assert_eq!(uniquifier_step(&uniquifier), first);
        assert_eq!(uniquifier_step(&uniquifier), second);
        assert_eq!(
            uniquifier.load(std::sync::atomic::Ordering::Relaxed),
            third
        );
    }

    #[test]
    fn nano_time_is_monotonic_like_system_nano_time() {
        // The XOR term of `generateUniqueSeed` is `System.nanoTime()`, not
        // the wall clock: it never rewinds, whatever the system time does.
        let first = nano_time();
        assert!(first >= 0);
        // The origin must not reset to ~0 per process (epoch nanoseconds
        // passed 10^18 in 2001): with the uniquifier also restarting from
        // START, a near-zero first clock would replay nearly the same
        // first unseeded seed after every restart.
        assert!(first > 1_000_000_000_000_000_000, "{first}");
        let mut last = first;
        for _ in 0..1_000 {
            let now = nano_time();
            assert!(now >= last, "{now} < {last}");
            last = now;
        }
        // And it advances: an unseeded stream created later XORs a later
        // clock value, not a frozen base.
        while nano_time() == first {
            std::hint::spin_loop();
        }
    }

    #[test]
    fn next_gaussian_matches_vanilla_java_bits() {
        // Double.doubleToRawLongBits from vanilla 26.3 LegacyRandomSource and
        // XoroshiroRandomSource (first pair, second pair, and forked stream).
        let legacy_cases: &[(i64, [u64; 4], [u64; 3])] = &[
            (
                0,
                [
                    0x3fe9_ae59_d1d6_f861,
                    0xbfec_d977_2eb2_e0c8,
                    0x4000_a5b9_cca3_a4b8,
                    0x3fe8_70cf_6502_6a96,
                ],
                [
                    0x3fd8_69e6_3cbd_17c0,
                    0x3fef_f985_c795_ea37,
                    0xbff0_395c_c4af_c729,
                ],
            ),
            (
                42,
                [
                    0x3ff2_453e_8211_5d87,
                    0x3fed_6bca_3812_0848,
                    0xbfee_654e_b7a0_40c2,
                    0xbff1_b63b_7251_3280,
                ],
                [
                    0x3fb9_f1cf_5823_3c9e,
                    0xbffb_87df_a90f_6221,
                    0xbff8_0034_e6c0_adad,
                ],
            ),
            (
                -1,
                [
                    0x3ffc_90b7_b379_0a3a,
                    0xbfed_740e_27d7_f93c,
                    0x3fdf_2a03_38e4_5a13,
                    0x3fdd_3daa_8a17_80ed,
                ],
                [
                    0xbfea_fc2d_6c38_54f0,
                    0xbff7_843c_956d_8637,
                    0x3fe0_bccf_87ef_924a,
                ],
            ),
        ];
        for &(seed, expected, expected_fork) in legacy_cases {
            let mut rng = LegacyRandom::new(seed);
            let draws = [
                rng.next_gaussian().to_bits(),
                rng.next_gaussian().to_bits(),
                rng.next_gaussian().to_bits(),
                rng.next_gaussian().to_bits(),
            ];
            assert_eq!(draws, expected, "LegacyRandom({seed})");
            let mut forked = rng.fork();
            let fork_draws = [
                forked.next_gaussian().to_bits(),
                forked.next_gaussian().to_bits(),
                forked.next_gaussian().to_bits(),
            ];
            assert_eq!(fork_draws, expected_fork, "LegacyRandom({seed}).fork()");
        }

        let xoroshiro_cases: &[(i64, [u64; 4], [u64; 3])] = &[
            (
                0,
                [
                    0xbfdf_10e8_21b3_b757,
                    0x3fdb_c687_8972_70ba,
                    0xbfd5_034d_41ee_3932,
                    0xbfe0_2b01_6f6c_d997,
                ],
                [
                    0xbff0_bec1_7b36_ddb4,
                    0x3fd2_77e2_c2b9_8435,
                    0xbfd8_3133_8003_ed50,
                ],
            ),
            (
                42,
                [
                    0x3ff7_7d68_4b37_57f5,
                    0xbfe3_8681_9688_b030,
                    0x3fe3_2692_7277_ed25,
                    0xbff8_b209_1c41_d9ce,
                ],
                [
                    0x3ff3_ea1c_8d00_1a96,
                    0x3ff0_0497_eed6_d3c6,
                    0xc007_114a_38fe_6514,
                ],
            ),
            (
                -1,
                [
                    0x3fa4_ce48_9927_0884,
                    0x3fe3_ddca_bef9_4609,
                    0x3fd4_40a2_9f6f_5899,
                    0x3fe9_0e23_f3ce_43a6,
                ],
                [
                    0x4007_3879_a949_ae03,
                    0x3ff3_4618_a8e4_3866,
                    0xbfe7_970b_8ccd_8c43,
                ],
            ),
        ];
        for &(seed, expected, expected_fork) in xoroshiro_cases {
            let mut rng = XoroshiroRandom::new(seed);
            let draws = [
                rng.next_gaussian().to_bits(),
                rng.next_gaussian().to_bits(),
                rng.next_gaussian().to_bits(),
                rng.next_gaussian().to_bits(),
            ];
            assert_eq!(draws, expected, "XoroshiroRandom({seed})");
            let mut forked = rng.fork();
            let fork_draws = [
                forked.next_gaussian().to_bits(),
                forked.next_gaussian().to_bits(),
                forked.next_gaussian().to_bits(),
            ];
            assert_eq!(fork_draws, expected_fork, "XoroshiroRandom({seed}).fork()");
        }
    }

    #[test]
    fn trait_defaults_draw_in_vanilla_order() {
        // Oracle: vanilla's own formulas replayed on a clone, so the draw
        // count and order of each default are pinned, not just its range:
        // `triangle`/`triangle_float` are `mean + deviation * (d1 - d2)`
        // (production: consumable/food pitch via `triangle_float`), and
        // `nextIntBetweenInclusive(min, max)` is `min + nextInt(width)`.
        fn check<R: RandomSource + Clone>(mut rng: R) {
            let mut oracle = rng.clone();
            assert_eq!(
                rng.triangle(1.0, 0.5).to_bits(),
                (1.0 + 0.5 * (oracle.next_double() - oracle.next_double())).to_bits()
            );
            assert_eq!(
                rng.triangle_float(1.0, 0.2).to_bits(),
                (1.0f32 + 0.2 * (oracle.next_float() - oracle.next_float())).to_bits()
            );
            assert_eq!(
                rng.next_int_between_inclusive(-3, 4),
                oracle.next_int_bound(8).map(|v| v - 3)
            );
            assert_eq!(rng.next_long(), oracle.next_long());
        }
        check(LegacyRandom::new(42));
        check(XoroshiroRandom::new(42));

        // `from_state` masks to the 48-bit invariant, as `restore` does.
        assert_eq!(
            LegacyRandom::from_state(u64::MAX).state(),
            (1 << 48) - 1
        );
        // Reseeding xoroshiro drops the cached gaussian, as legacy's does:
        // a pending second value must not leak into the reseeded stream.
        let mut rng = XoroshiroRandom::new(42);
        rng.next_gaussian();
        rng.set_seed(7);
        let mut fresh = XoroshiroRandom::new(7);
        assert_eq!(rng.next_gaussian().to_bits(), fresh.next_gaussian().to_bits());
        assert_eq!(rng.next_long(), fresh.next_long());
        // The bound error names Java's rule (`bound must be positive`).
        assert_eq!(InvalidBound.to_string(), "bound must be positive");
    }

    #[test]
    fn shuffle_is_util_shuffle_fisher_yates_from_the_end() {
        // Oracle: vanilla `Util.shuffle` replayed on a clone —
        // `for i = size; i > 1; i--: swap(i - 1, nextInt(i))`. Pin the
        // permutation and the stream position, not just that the result
        // is a permutation: a forward Fisher-Yates (or `nextInt(i - 1)`)
        // is also a permutation but consumes a different sequence.
        fn check<R: RandomSource + Clone>(mut rng: R) {
            for len in [0usize, 1, 2, 3, 6, 17, 64] {
                let mut actual: Vec<usize> = (0..len).collect();
                let mut expected = actual.clone();
                let mut oracle = rng.clone();
                for i in (2..=len).rev() {
                    let j = oracle.next_int_bound(i as i32).unwrap() as usize;
                    expected.swap(i - 1, j);
                }
                assert_eq!(rng.shuffle(&mut actual), Ok(()), "len {len}");
                assert_eq!(actual, expected, "len {len}");
                let mut sorted = actual.clone();
                sorted.sort_unstable();
                assert_eq!(sorted, (0..len).collect::<Vec<_>>(), "len {len}");
                assert_eq!(rng.next_long(), oracle.next_long(), "len {len}");
            }
        }
        check(LegacyRandom::new(42));
        check(XoroshiroRandom::new(42));
        // Length 0/1 draws nothing (the loop body never runs).
        fn no_draw<R: RandomSource + Clone>(mut rng: R) {
            let mut reference = rng.clone();
            assert_eq!(rng.shuffle(&mut [] as &mut [i32]), Ok(()));
            assert_eq!(rng.shuffle(&mut [7]), Ok(()));
            assert_eq!(rng.next_long(), reference.next_long());
        }
        no_draw(LegacyRandom::new(0));
        no_draw(XoroshiroRandom::new(0));
    }

    #[test]
    fn gated_lane_multi_draw_defaults_match_the_primitive_stream() {
        // `LegacyRandom` overrides the multi-draw defaults
        // (`shuffle`, `triangle`, `triangle_float`,
        // `next_int_between`) to sync a gated lane once and step
        // directly, instead of re-testing the gate per element/
        // draw through the defaults' primitive draws. Oracle: the
        // same sequence replayed by hand over the primitive draws
        // of an ungated stream with the same seed, so the values,
        // the draw order, and the stream position after the whole
        // sequence are pinned — a sync taken after (or instead of)
        // the first draw, or a stepped draw of the wrong width,
        // would diverge from it. The no-draw calls come first, on
        // a lane that has not taken its turn yet.
        for seed in [0, 42, -1] {
            let shared = OrderedDraws::new(&LegacyRandom::new(seed), 1);
            let mut lane = shared.lane(0);
            lane.begin_item(0);
            let mut oracle = LegacyRandom::new(seed);

            assert_eq!(lane.shuffle(&mut [] as &mut [i32]), Ok(()));
            assert_eq!(lane.shuffle(&mut [7]), Ok(()));
            assert_eq!(lane.next_int_between(5, 5), Err(InvalidBound));
            assert_eq!(lane.next_int_between(6, 5), Err(InvalidBound));

            let mut actual: Vec<usize> = (0..17).collect();
            let mut expected = actual.clone();
            for i in (2..=expected.len()).rev() {
                let j = oracle.next_int_bound(i as i32).unwrap() as usize;
                expected.swap(i - 1, j);
            }
            assert_eq!(lane.shuffle(&mut actual), Ok(()), "seed {seed}");
            assert_eq!(actual, expected, "seed {seed}");

            assert_eq!(
                lane.triangle(1.0, 0.5).to_bits(),
                (1.0 + 0.5 * (oracle.next_double() - oracle.next_double())).to_bits(),
                "seed {seed}"
            );
            assert_eq!(
                lane.triangle_float(1.0, 0.2).to_bits(),
                (1.0f32 + 0.2 * (oracle.next_float() - oracle.next_float())).to_bits(),
                "seed {seed}"
            );
            assert_eq!(
                lane.next_int_between(-5, 100),
                oracle.next_int_bound(105).map(|v| v - 5),
                "seed {seed}"
            );
            // Over-wide range: rejection-sampled raw `nextInt`
            // draws, as the default (and Java) draws them.
            let (origin, bound) = (-1_000_000_000, i32::MAX);
            let expected = loop {
                let value = oracle.next_int();
                if value >= origin && value < bound {
                    break value;
                }
            };
            assert_eq!(
                lane.next_int_between(origin, bound),
                Ok(expected),
                "seed {seed}"
            );
            assert_eq!(lane.next_long(), oracle.next_long(), "seed {seed}");
            lane.end_item();
            lane.finish_lane();
        }
    }

    #[test]
    fn gated_lane_no_draw_defaults_do_not_take_the_turn() {
        // The one-sync overrides return before syncing on their
        // no-draw cases, as the defaults returned before their
        // first draw: after an empty/single `shuffle`, an invalid
        // `next_int_between`/`next_int_bound`, and a non-positive
        // `consume_count`, the lane still does not hold the shared
        // stream, so copying it is still refused. A sync taken up
        // front would make the clone succeed (and would block the
        // lane on its turn for a call that draws nothing). The
        // refusal is caught rather than `#[should_panic]` so the
        // test can also pin that the lane then draws and publishes
        // exactly the serial stream.
        let shared = OrderedDraws::new(&LegacyRandom::new(9), 1);
        let mut lane = shared.lane(0);
        lane.begin_item(0);
        assert_eq!(lane.shuffle(&mut [] as &mut [i32]), Ok(()));
        assert_eq!(lane.shuffle(&mut [7]), Ok(()));
        assert_eq!(lane.next_int_between(5, 5), Err(InvalidBound));
        assert_eq!(lane.next_int_between_inclusive(5, 5), Ok(5));
        assert_eq!(
            lane.next_int_between_inclusive(i32::MIN, i32::MAX),
            Err(InvalidBound)
        );
        assert_eq!(lane.next_int_bound(0), Err(InvalidBound));
        lane.consume_count(0);
        lane.consume_count(-3);
        // Copying is still refused: none of the calls above took the
        // turn, so the lane's local state is still the placeholder.
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lane.clone()));
        let payload = refused.expect_err("clone before the first draw must be refused");
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("");
        assert!(
            message.contains("not holding the shared stream"),
            "{message}"
        );
        // The lane is unharmed by the refused copy and the no-draw
        // calls consumed nothing: its first real draw is the serial
        // stream's first draw, and what it publishes at `end_item`
        // is exactly where that draw left the serial stream.
        let mut serial = LegacyRandom::new(9);
        assert_eq!(lane.next_int(), serial.next_int());
        lane.end_item();
        lane.finish_lane();
        assert_eq!(shared.finish().state(), serial.state());
    }

    #[test]
    fn legacy_shuffle_bypasses_the_bound_magic_memo() {
        // Shuffle's bounds strictly decrease and are each drawn
        // once, so the multiplier memo could never hit for them:
        // every element paid a division and evicted the resident
        // multipliers. The shuffle now draws through
        // the unmemoized exact-remainder path; pin that the
        // values and stream position still match the memoized
        // primitive draws replayed by hand, and that both memo
        // slots survive the shuffle untouched. The inclusive
        // override is pinned on the same streams: its no-draw
        // cases consume nothing, and a real draw matches the
        // primitive bounded draw the trait default routed to.
        for seed in [0, 42, -1] {
            let mut rng = LegacyRandom::new(seed);
            rng.next_int_bound(100).unwrap();
            rng.next_int_bound(3).unwrap();
            let memo = rng.bound_magics;
            let mut oracle = rng.clone();

            let mut actual: Vec<usize> = (0..17).collect();
            let mut expected = actual.clone();
            for i in (2..=expected.len()).rev() {
                let j = oracle.next_int_bound(i as i32).unwrap() as usize;
                expected.swap(i - 1, j);
            }
            assert_eq!(rng.shuffle(&mut actual), Ok(()), "seed {seed}");
            assert_eq!(actual, expected, "seed {seed}");
            assert_eq!(rng.bound_magics, memo, "seed {seed}");
            assert_eq!(rng.next_int(), oracle.next_int(), "seed {seed}");

            assert_eq!(rng.next_int_between_inclusive(5, 5), Ok(5));
            assert_eq!(
                rng.next_int_between_inclusive(i32::MIN, i32::MAX),
                Err(InvalidBound)
            );
            assert_eq!(
                rng.next_int_between_inclusive(-3, 4),
                oracle.next_int_bound(8).map(|v| v - 3),
                "seed {seed}"
            );
            assert_eq!(rng.next_int(), oracle.next_int(), "seed {seed}");
        }
    }

    #[test]
    fn xoroshiro_validated_bound_overrides_match_primitive_stream() {
        // The xoroshiro `shuffle`/`next_int_between`/
        // `next_int_between_inclusive` overrides draw through
        // `bound_positive`, skipping the trait defaults' redundant
        // re-validation of a bound already proven positive. Oracle:
        // the same sequence replayed by hand over the primitive
        // `next_int_bound`/`next_int` draws of a clone, interleaved
        // with the no-draw cases, so the values, the draw order,
        // and the stream position after the whole sequence are
        // pinned — a bound cast or width slip in an override would
        // diverge from it. The trait method's own validation is
        // pinned on the same streams: a non-positive bound still
        // errors and consumes no draw.
        for seed in [0, 42, -1] {
            let mut rng = XoroshiroRandom::new(seed);
            let mut oracle = rng.clone();

            assert_eq!(rng.shuffle(&mut [] as &mut [i32]), Ok(()));
            assert_eq!(rng.shuffle(&mut [7]), Ok(()));
            assert_eq!(rng.next_int_bound(0), Err(InvalidBound));
            assert_eq!(rng.next_int_bound(-3), Err(InvalidBound));
            assert_eq!(rng.next_int_between(5, 5), Err(InvalidBound));
            assert_eq!(rng.next_int_between(6, 5), Err(InvalidBound));
            assert_eq!(rng.next_int_between_inclusive(5, 5), Ok(5));
            assert_eq!(rng.next_int_between_inclusive(6, 5), Ok(6));
            assert_eq!(
                rng.next_int_between_inclusive(i32::MIN, i32::MAX),
                Err(InvalidBound)
            );
            assert_eq!(rng.state_words(), oracle.state_words(), "seed {seed}");

            for len in [2usize, 3, 16, 17, 64] {
                let mut actual: Vec<usize> = (0..len).collect();
                let mut expected = actual.clone();
                for i in (2..=len).rev() {
                    let j = oracle.next_int_bound(i as i32).unwrap() as usize;
                    expected.swap(i - 1, j);
                }
                assert_eq!(rng.shuffle(&mut actual), Ok(()), "seed {seed} len {len}");
                assert_eq!(actual, expected, "seed {seed} len {len}");
            }

            assert_eq!(
                rng.next_int_between_inclusive(-3, 4),
                oracle.next_int_bound(8).map(|v| v - 3),
                "seed {seed}"
            );
            assert_eq!(
                rng.next_int_between(-5, 100),
                oracle.next_int_bound(105).map(|v| v - 5),
                "seed {seed}"
            );
            // Over-wide range: rejection-sampled raw `nextInt`
            // draws, as the default (and Java) draws them.
            let (origin, bound) = (-1_000_000_000, i32::MAX);
            let expected = loop {
                let value = oracle.next_int();
                if value >= origin && value < bound {
                    break value;
                }
            };
            assert_eq!(
                rng.next_int_between(origin, bound),
                Ok(expected),
                "seed {seed}"
            );
            assert_eq!(rng.next_long(), oracle.next_long(), "seed {seed}");
        }
    }

    #[test]
    fn xoroshiro_inherent_surface_matches_trait_stream_without_trait_import() {
        // The nested module imports only the concrete types, never
        // `RandomSource`: every call in it resolves to an inherent
        // method or does not compile at all (the E0599 shape
        // `LegacyRandom`'s inherent wrappers fixed for that
        // generator, left on this one — including for the value
        // `create_seeded` returns). The values must still be the
        // trait stream exactly, including the cached second gaussian
        // and the fork draws.
        mod concrete {
            use crate::random::{XoroshiroPositionalRandom, XoroshiroRandom};

            pub(crate) fn draw(
                rng: &mut XoroshiroRandom,
            ) -> (i32, Result<i32, crate::random::InvalidBound>, bool, u32, u64, u64, i64) {
                (
                    rng.next_int(),
                    rng.next_int_bound(1000),
                    rng.next_boolean(),
                    rng.next_float().to_bits(),
                    rng.next_double().to_bits(),
                    rng.next_gaussian().to_bits(),
                    rng.fork().next_long(),
                )
            }

            pub(crate) fn reseed(rng: &mut XoroshiroRandom, seed: i64) {
                rng.set_seed(seed);
            }

            pub(crate) fn fork_positional(
                rng: &mut XoroshiroRandom,
            ) -> XoroshiroPositionalRandom {
                rng.fork_positional()
            }
        }

        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            let mut inherent = XoroshiroRandom::new(seed);
            let mut via_trait = XoroshiroRandom::new(seed);
            assert_eq!(
                concrete::draw(&mut inherent),
                (
                    <XoroshiroRandom as RandomSource>::next_int(&mut via_trait),
                    <XoroshiroRandom as RandomSource>::next_int_bound(&mut via_trait, 1000),
                    <XoroshiroRandom as RandomSource>::next_boolean(&mut via_trait),
                    <XoroshiroRandom as RandomSource>::next_float(&mut via_trait).to_bits(),
                    <XoroshiroRandom as RandomSource>::next_double(&mut via_trait).to_bits(),
                    <XoroshiroRandom as RandomSource>::next_gaussian(&mut via_trait).to_bits(),
                    <XoroshiroRandom as RandomSource>::fork(&mut via_trait).next_long(),
                ),
                "seed {seed}"
            );
            // The cached second gaussian survives the inherent draw and
            // is the trait stream's next value.
            assert_eq!(
                inherent.next_gaussian().to_bits(),
                via_trait.next_gaussian().to_bits(),
                "seed {seed}"
            );
            assert_eq!(
                concrete::fork_positional(&mut inherent),
                <XoroshiroRandom as RandomSource>::fork_positional(&mut via_trait),
                "seed {seed}"
            );
            assert_eq!(inherent.state_words(), via_trait.state_words(), "seed {seed}");
            // An invalid bound through the inherent form errors and
            // consumes no draw, as the trait form does.
            assert_eq!(inherent.next_int_bound(0), Err(InvalidBound), "seed {seed}");
            assert_eq!(inherent.next_long(), via_trait.next_long(), "seed {seed}");
            // Reseeding through the inherent form resets stream and
            // gaussian cache exactly as the trait form does.
            concrete::reseed(&mut inherent, 7);
            via_trait.set_seed(7);
            assert_eq!(inherent.state_words(), via_trait.state_words(), "seed {seed}");
            assert_eq!(
                inherent.next_gaussian().to_bits(),
                via_trait.next_gaussian().to_bits(),
                "seed {seed}"
            );
            assert_eq!(inherent.next_long(), via_trait.next_long(), "seed {seed}");
        }
    }

    #[test]
    fn create_seeded_is_the_xoroshiro_stream_not_legacy() {
        // Vanilla's factories differ by generator: `create()` is an
        // unseeded legacy stream, `create(seed)` is xoroshiro. Pin both
        // halves: draw-for-draw the xoroshiro stream, and not the legacy
        // stream from the same seed (the loot-fill mix-up this prevents).
        for seed in [0, 42, -1, i64::MIN, i64::MAX] {
            let mut created = create_seeded(seed);
            let mut xoroshiro = XoroshiroRandom::new(seed);
            for _ in 0..8 {
                assert_eq!(created.next_long(), xoroshiro.next_long(), "seed {seed}");
                assert_eq!(
                    created.next_int_bound(1000),
                    xoroshiro.next_int_bound(1000),
                    "seed {seed}"
                );
            }
            assert_eq!(created.state_words(), xoroshiro.state_words());
        }
        assert_ne!(
            create_seeded(0).next_long(),
            LegacyRandom::new(0).next_long()
        );
    }

    #[test]
    fn xoroshiro_state_words_round_trip_is_the_codec_stream() {
        // `state_words`/`from_state` are the production codec pair
        // (`random_sequences` persists and restores them): the restored
        // generator must draw exactly as a fresh one built from the same
        // words, and the pending cached gaussian is not part of the
        // words, so it does not survive the round-trip (vanilla's
        // Xoroshiro128PlusPlus codec likewise stores only the two words).
        let mut source = XoroshiroRandom::new(42);
        source.next_gaussian(); // Leaves a cached second value pending.
        source.next_long();
        let (lo, hi) = source.state_words();
        let mut restored = XoroshiroRandom::from_state(lo, hi);
        let mut fresh = XoroshiroRandom::from_state(lo, hi);
        assert_eq!(restored.state_words(), (lo, hi));
        for _ in 0..4 {
            assert_eq!(
                restored.next_gaussian().to_bits(),
                fresh.next_gaussian().to_bits()
            );
            assert_eq!(restored.next_long(), fresh.next_long());
        }
        assert_eq!(restored.state_words(), fresh.state_words());
    }

    type Exercise = (i32, i32, i32, Result<i32, InvalidBound>, u64, u32, Vec<i32>);

    #[test]
    fn inherent_default_methods_match_trait_stream_without_trait_import() {
        // The nested modules import only the concrete types, never
        // `RandomSource`: every default-method call in them resolves
        // to an inherent method or does not compile at all (the
        // E0599 shape the required-method wrappers fixed, left on
        // the trait defaults — `consume_count` alone forced the
        // End-island sampler to import the trait for a concrete
        // `LegacyRandom`). The values and the stream position must
        // still be the trait defaults exactly, including the
        // no-draw single-value/invalid cases in the sequence.
        mod legacy_concrete {
            use crate::random::{InvalidBound, LegacyRandom};

            pub(crate) fn exercise(rng: &mut LegacyRandom) -> super::Exercise {
                rng.consume_count(262);
                let inclusive = rng.next_int_between_inclusive(-3, 4).unwrap();
                let single = rng.next_int_between_inclusive(5, 5).unwrap();
                let exclusive = rng.next_int_between(3600, 12000).unwrap();
                let invalid: Result<i32, InvalidBound> = rng.next_int_between(5, 5);
                let triangle = rng.triangle(1.0, 0.5).to_bits();
                let triangle_float = rng.triangle_float(1.0, 0.2).to_bits();
                let mut values: Vec<i32> = (0..17).collect();
                rng.shuffle(&mut values).unwrap();
                rng.consume_count(-1);
                (
                    inclusive,
                    single,
                    exclusive,
                    invalid,
                    triangle,
                    triangle_float,
                    values,
                )
            }
        }

        mod xoroshiro_concrete {
            use crate::random::{InvalidBound, XoroshiroRandom};

            pub(crate) fn exercise(rng: &mut XoroshiroRandom) -> super::Exercise {
                rng.consume_count(262);
                let inclusive = rng.next_int_between_inclusive(-3, 4).unwrap();
                let single = rng.next_int_between_inclusive(5, 5).unwrap();
                let exclusive = rng.next_int_between(3600, 12000).unwrap();
                let invalid: Result<i32, InvalidBound> = rng.next_int_between(5, 5);
                let triangle = rng.triangle(1.0, 0.5).to_bits();
                let triangle_float = rng.triangle_float(1.0, 0.2).to_bits();
                let mut values: Vec<i32> = (0..17).collect();
                rng.shuffle(&mut values).unwrap();
                rng.consume_count(-1);
                (
                    inclusive,
                    single,
                    exclusive,
                    invalid,
                    triangle,
                    triangle_float,
                    values,
                )
            }
        }

        fn trait_exercise<R: RandomSource>(rng: &mut R) -> Exercise {
            rng.consume_count(262);
            let inclusive = rng.next_int_between_inclusive(-3, 4).unwrap();
            let single = rng.next_int_between_inclusive(5, 5).unwrap();
            let exclusive = rng.next_int_between(3600, 12000).unwrap();
            let invalid = rng.next_int_between(5, 5);
            let triangle = rng.triangle(1.0, 0.5).to_bits();
            let triangle_float = rng.triangle_float(1.0, 0.2).to_bits();
            let mut values: Vec<i32> = (0..17).collect();
            rng.shuffle(&mut values).unwrap();
            rng.consume_count(-1);
            (
                inclusive,
                single,
                exclusive,
                invalid,
                triangle,
                triangle_float,
                values,
            )
        }

        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            let mut inherent = LegacyRandom::new(seed);
            let mut via_trait = LegacyRandom::new(seed);
            assert_eq!(
                legacy_concrete::exercise(&mut inherent),
                trait_exercise(&mut via_trait),
                "legacy seed {seed}"
            );
            assert_eq!(inherent.state(), via_trait.state(), "legacy seed {seed}");
            assert_eq!(inherent.next_long(), via_trait.next_long(), "legacy seed {seed}");

            let mut inherent = XoroshiroRandom::new(seed);
            let mut via_trait = XoroshiroRandom::new(seed);
            assert_eq!(
                xoroshiro_concrete::exercise(&mut inherent),
                trait_exercise(&mut via_trait),
                "xoroshiro seed {seed}"
            );
            assert_eq!(
                inherent.state_words(),
                via_trait.state_words(),
                "xoroshiro seed {seed}"
            );
            assert_eq!(
                inherent.next_long(),
                via_trait.next_long(),
                "xoroshiro seed {seed}"
            );
        }
    }

    #[test]
    fn mixed_hot_draws_inherent_and_trait_streams_agree() {
        // Regression guard for the `#[inline]` hot surface: inlining
        // must not change a single value or draw. One interleaved
        // sequence (not one method at a time) so the interactions are
        // pinned too: the bound-magic memo across alternating
        // bounds, the cached second gaussian across intervening
        // draws, and literal power-of-two/non-power-of-two bounds —
        // the call shape constant-folding acts on. The nested
        // modules import only the concrete types, so their calls
        // resolve inherently or do not compile.
        mod legacy_concrete {
            use crate::random::LegacyRandom;

            pub(crate) fn exercise(rng: &mut LegacyRandom) -> Vec<u64> {
                vec![
                    rng.next_int() as u64,
                    rng.next_int_bound(16).unwrap() as u64,
                    rng.next_int_bound(1000).unwrap() as u64,
                    rng.next_boolean() as u64,
                    u64::from(rng.next_float().to_bits()),
                    rng.next_double().to_bits(),
                    rng.next_long() as u64,
                    rng.next_gaussian().to_bits(),
                    rng.next_int_bound(3).unwrap() as u64,
                    rng.next_gaussian().to_bits(),
                    rng.next_int_between_inclusive(-3, 4).unwrap() as u64,
                    rng.triangle(1.0, 0.5).to_bits(),
                    rng.fork().next_long() as u64,
                ]
            }
        }

        mod xoroshiro_concrete {
            use crate::random::XoroshiroRandom;

            pub(crate) fn exercise(rng: &mut XoroshiroRandom) -> Vec<u64> {
                vec![
                    rng.next_int() as u64,
                    rng.next_int_bound(16).unwrap() as u64,
                    rng.next_int_bound(1000).unwrap() as u64,
                    rng.next_boolean() as u64,
                    u64::from(rng.next_float().to_bits()),
                    rng.next_double().to_bits(),
                    rng.next_long() as u64,
                    rng.next_gaussian().to_bits(),
                    rng.next_int_bound(3).unwrap() as u64,
                    rng.next_gaussian().to_bits(),
                    rng.next_int_between_inclusive(-3, 4).unwrap() as u64,
                    rng.triangle(1.0, 0.5).to_bits(),
                    rng.fork().next_long() as u64,
                ]
            }
        }

        fn trait_exercise<R: RandomSource>(rng: &mut R) -> Vec<u64> {
            vec![
                rng.next_int() as u64,
                rng.next_int_bound(16).unwrap() as u64,
                rng.next_int_bound(1000).unwrap() as u64,
                rng.next_boolean() as u64,
                u64::from(rng.next_float().to_bits()),
                rng.next_double().to_bits(),
                rng.next_long() as u64,
                rng.next_gaussian().to_bits(),
                rng.next_int_bound(3).unwrap() as u64,
                rng.next_gaussian().to_bits(),
                rng.next_int_between_inclusive(-3, 4).unwrap() as u64,
                rng.triangle(1.0, 0.5).to_bits(),
                rng.fork().next_long() as u64,
            ]
        }

        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            let mut inherent = LegacyRandom::new(seed);
            let mut via_trait = LegacyRandom::new(seed);
            assert_eq!(
                legacy_concrete::exercise(&mut inherent),
                trait_exercise(&mut via_trait),
                "legacy seed {seed}"
            );
            assert_eq!(inherent.state(), via_trait.state(), "legacy seed {seed}");
            assert_eq!(inherent.next_long(), via_trait.next_long(), "legacy seed {seed}");

            let mut inherent = XoroshiroRandom::new(seed);
            let mut via_trait = XoroshiroRandom::new(seed);
            assert_eq!(
                xoroshiro_concrete::exercise(&mut inherent),
                trait_exercise(&mut via_trait),
                "xoroshiro seed {seed}"
            );
            assert_eq!(
                inherent.state_words(),
                via_trait.state_words(),
                "xoroshiro seed {seed}"
            );
            assert_eq!(
                inherent.next_long(),
                via_trait.next_long(),
                "xoroshiro seed {seed}"
            );
        }
    }


    #[test]
    fn inlined_default_wrappers_match_trait_stream_over_repeated_draws() {
        // Regression guard for `#[inline]` on the inherent
        // gaussian/consume/triangle/between/shuffle wrappers (and the
        // triangle/between trait defaults): inlining must not change
        // a single value or draw. Repeated interleaved calls, not one
        // shot, so the cached second gaussian, the bound-magic
        // memo across alternating bounds, and consume/shuffle stream
        // positions are pinned across iterations. The nested modules
        // import only the concrete types, so their calls resolve
        // inherently or do not compile; literal arguments are the
        // call shape constant-folding acts on.
        mod legacy_concrete {
            use crate::random::LegacyRandom;

            pub(crate) fn exercise(rng: &mut LegacyRandom) -> Vec<u64> {
                let mut out = Vec::new();
                for _ in 0..32 {
                    out.push(rng.triangle(1.0, 0.5).to_bits());
                    out.push(u64::from(rng.triangle_float(1.0, 0.2).to_bits()));
                    out.push(rng.next_int_between_inclusive(-3, 4).unwrap() as u64);
                    out.push(rng.next_int_between(3600, 12000).unwrap() as u64);
                    out.push(rng.next_gaussian().to_bits());
                    rng.consume_count(3);
                    let mut values: Vec<i32> = (0..9).collect();
                    rng.shuffle(&mut values).unwrap();
                    out.extend(values.iter().map(|v| *v as u64));
                }
                out
            }
        }

        mod xoroshiro_concrete {
            use crate::random::XoroshiroRandom;

            pub(crate) fn exercise(rng: &mut XoroshiroRandom) -> Vec<u64> {
                let mut out = Vec::new();
                for _ in 0..32 {
                    out.push(rng.triangle(1.0, 0.5).to_bits());
                    out.push(u64::from(rng.triangle_float(1.0, 0.2).to_bits()));
                    out.push(rng.next_int_between_inclusive(-3, 4).unwrap() as u64);
                    out.push(rng.next_int_between(3600, 12000).unwrap() as u64);
                    out.push(rng.next_gaussian().to_bits());
                    rng.consume_count(3);
                    let mut values: Vec<i32> = (0..9).collect();
                    rng.shuffle(&mut values).unwrap();
                    out.extend(values.iter().map(|v| *v as u64));
                }
                out
            }
        }

        fn trait_exercise<R: RandomSource>(rng: &mut R) -> Vec<u64> {
            let mut out = Vec::new();
            for _ in 0..32 {
                out.push(rng.triangle(1.0, 0.5).to_bits());
                out.push(u64::from(rng.triangle_float(1.0, 0.2).to_bits()));
                out.push(rng.next_int_between_inclusive(-3, 4).unwrap() as u64);
                out.push(rng.next_int_between(3600, 12000).unwrap() as u64);
                out.push(rng.next_gaussian().to_bits());
                rng.consume_count(3);
                let mut values: Vec<i32> = (0..9).collect();
                rng.shuffle(&mut values).unwrap();
                out.extend(values.iter().map(|v| *v as u64));
            }
            out
        }

        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX] {
            let mut inherent = LegacyRandom::new(seed);
            let mut via_trait = LegacyRandom::new(seed);
            assert_eq!(
                legacy_concrete::exercise(&mut inherent),
                trait_exercise(&mut via_trait),
                "legacy seed {seed}"
            );
            assert_eq!(inherent.state(), via_trait.state(), "legacy seed {seed}");
            assert_eq!(inherent.next_long(), via_trait.next_long(), "legacy seed {seed}");

            let mut inherent = XoroshiroRandom::new(seed);
            let mut via_trait = XoroshiroRandom::new(seed);
            assert_eq!(
                xoroshiro_concrete::exercise(&mut inherent),
                trait_exercise(&mut via_trait),
                "xoroshiro seed {seed}"
            );
            assert_eq!(
                inherent.state_words(),
                via_trait.state_words(),
                "xoroshiro seed {seed}"
            );
            assert_eq!(
                inherent.next_long(),
                via_trait.next_long(),
                "xoroshiro seed {seed}"
            );
        }
    }

    #[cfg(feature = "rng-trace")]
    #[test]
    fn trace_records_draws_only_while_on() {
        // This test's own frames live in `random.rs`, which the frame
        // filter excludes, so only the `bits=value:` head is asserted.
        let _ = trace::take();
        LegacyRandom::new(0).next_int();
        assert!(trace::take().is_empty());
        trace::set(true);
        let mut rng = LegacyRandom::new(0);
        rng.next_int();
        rng.next_boolean();
        trace::set(false);
        let lines = trace::take();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("32="), "{}", lines[0]);
        assert!(lines[1].starts_with("1="), "{}", lines[1]);
        assert!(trace::take().is_empty());
        // Locations carry `line:col`; both suffixes are stripped, and a
        // location without a column still parses.
        assert_eq!(trace::short_file("crates/x/src/y.rs:12:34"), "y.rs");
        assert_eq!(trace::short_file("crates/x/src/y.rs:12"), "y.rs");
        assert_eq!(trace::short_file("y.rs"), "y.rs");
        // Caller frames: horizon crates and the root Bedrock crate
        // (absolute or relative path) count; this module's own frames
        // and std frames do not. The root-crate shapes are the
        // regression: `bedrock-horizon/src/...` has no `horizon-`,
        // so the old filter dropped every root production caller.
        assert!(trace::is_caller_frame(
            "crates/horizon-world/src/level/mod.rs:10:5"
        ));
        assert!(trace::is_caller_frame(
            "/home/x/workspace/bedrock-horizon/src/block_tick.rs:1203:9"
        ));
        assert!(trace::is_caller_frame("src/entities.rs:21281:13"));
        assert!(!trace::is_caller_frame(
            "crates/horizon-core/src/random.rs:300:9"
        ));
        assert!(!trace::is_caller_frame(
            "crates/horizon-core/src/random/ordered.rs:70:9"
        ));
        assert!(!trace::is_caller_frame(
            "/rustc/abc/library/std/src/thread/mod.rs:1:1"
        ));
        // Windows backtraces: `\` separators and a drive colon. The
        // `/`-only tests matched none of these shapes, so trace lines
        // on the exe target carried no caller frames at all, and
        // `short_file` returned just `C`.
        assert_eq!(
            trace::short_file(r"C:\work\bedrock-horizon\src\block_tick.rs:12:34"),
            "block_tick.rs"
        );
        assert_eq!(trace::short_file(r"src\entities.rs:21281"), "entities.rs");
        assert!(trace::is_caller_frame(
            r"crates\horizon-world\src\level\mod.rs:10:5"
        ));
        assert!(trace::is_caller_frame(
            r"C:\work\bedrock-horizon\src\block_tick.rs:1203:9"
        ));
        assert!(trace::is_caller_frame(r"src\entities.rs:21281:13"));
        assert!(!trace::is_caller_frame(
            r"crates\horizon-core\src\random.rs:300:9"
        ));
        assert!(!trace::is_caller_frame(
            r"crates\horizon-core\src\random\ordered.rs:70:9"
        ));
        assert!(!trace::is_caller_frame(
            r"C:\rustc\abc\library\std\src\thread\mod.rs:1:1"
        ));
        // The own-module exclusion is `random.rs`/`random/` exactly:
        // a horizon-core caller whose file merely starts with
        // `random` is a caller frame, not this module.
        assert!(trace::is_caller_frame(
            "crates/horizon-core/src/random_foo.rs:10:5"
        ));
        // A relative root-crate path recorded with a leading `./`
        // (`.\` on Windows) is the same caller as plain `src/...`;
        // the prefix test alone dropped it. The own module stays
        // excluded under that shape too.
        assert!(trace::is_caller_frame("./src/entities.rs:21281:13"));
        assert!(trace::is_caller_frame(r".\src\entities.rs:21281:13"));
        assert!(!trace::is_caller_frame(
            "./crates/horizon-core/src/random.rs:300:9"
        ));
        // Short symbol names: plain, generic, and trait-impl shapes.
        // The generic and trait-impl forms used to record an empty
        // name (` @file.rs`).
        assert_eq!(trace::short_name("bedrock_horizon::entities::tick"), "tick");
        assert_eq!(
            trace::short_name("horizon_world::loot::fill::<u32>"),
            "fill"
        );
        assert_eq!(
            trace::short_name("<horizon_world::level::Level as horizon_core::random::RandomSource>::next_int"),
            "next_int"
        );
        assert_eq!(
            trace::short_name("<horizon_world::level::Level as horizon_core::random::RandomSource>::shuffle::<i32>"),
            "shuffle"
        );
        // Closure and async bodies carry a trailing `::{closure#0}`
        // segment (nested closures stack them); the recorded name is
        // the enclosing function, not `{closure#0}`. A generic
        // function's closure resolves through the generic strip too.
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{closure#0}"),
            "tick"
        );
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{closure#0}::{closure#1}"),
            "tick"
        );
        assert_eq!(
            trace::short_name("horizon_world::loot::fill::<u32>::{closure#0}"),
            "fill"
        );
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{{closure}}"),
            "tick"
        );
        // An async body named separately from a closure
        // (`{async_block#0}`, legacy `{{async_block}}`) is stripped
        // the same way, including a closure nested inside it; the
        // closure-only test recorded `{async_block#0}` as the name.
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{async_block#0}"),
            "tick"
        );
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{{async_block}}"),
            "tick"
        );
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{async_block#0}::{closure#0}"),
            "tick"
        );
        // The other compiler-generated body segments (`async fn`,
        // async closure, coroutine/gen bodies) sit in the same
        // trailing position and are stripped the same way; the
        // closure/async-block-only test recorded the segment itself
        // as the caller name.
        for body in [
            "{async_fn#0}",
            "{async_closure#0}",
            "{coroutine#0}",
            "{coroutine_closure#1}",
            "{{async_fn}}",
        ] {
            assert_eq!(
                trace::short_name(&format!("bedrock_horizon::entities::tick::{body}")),
                "tick",
                "{body}"
            );
        }
        // A body segment carrying the instantiation's generic
        // arguments after it (`::{closure#0}::<u32>`, nested
        // generics included, and the legacy double-brace form):
        // the tail ends in `>`, not `}`, so it used to survive
        // both strips and be recorded as the caller.
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{closure#0}::<u32>"),
            "tick"
        );
        assert_eq!(
            trace::short_name(
                "bedrock_horizon::entities::tick::{async_fn#0}::<alloc::vec::Vec<u32>>"
            ),
            "tick"
        );
        assert_eq!(
            trace::short_name("bedrock_horizon::entities::tick::{{closure}}::<u32>"),
            "tick"
        );
        assert_eq!(
            trace::short_name(
                "bedrock_horizon::entities::tick::{closure#0}::<u32>::{closure#1}"
            ),
            "tick"
        );
        // An inherent method of a generic type in the bare shape
        // (`crate::Foo<u32>::tick`, as legacy mangling names it):
        // cutting at the first `<` recorded the type name and lost
        // the method. The angle-wrapped shape, the method's own
        // generic arguments, and a closure inside such a method
        // resolve to the method too, and a function-pointer generic
        // argument's `->` does not close the argument list early
        // and promote its return type to the recorded name.
        assert_eq!(
            trace::short_name(
                "horizon_core::random::worldgen::WorldgenRandom<horizon_core::random::XoroshiroRandom>::next_int"
            ),
            "next_int"
        );
        assert_eq!(
            trace::short_name("<horizon_core::random::worldgen::WorldgenRandom<horizon_core::random::XoroshiroRandom>>::next_int"),
            "next_int"
        );
        assert_eq!(
            trace::short_name("crate::Foo<u32>::tick::<i32>"),
            "tick"
        );
        assert_eq!(
            trace::short_name("crate::Foo<u32>::tick::{closure#0}"),
            "tick"
        );
        assert_eq!(
            trace::short_name("horizon_world::loot::fill::<fn() -> horizon_world::Item>"),
            "fill"
        );
    }
}

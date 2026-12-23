//! Palette indices packed into padded 64-bit words, not a continuous bitstream.
//!
//! Bedrock production callers (verified in tree, not phone-proven):
//! `PackedStorage` is the resident section storage of horizon-world's
//! `BlockSection` and the height storage of its `Heightmap`; both sit
//! inside the `TerrainChunk` that `src/worldgen.rs` `Gen::staged_chunk`
//! fills via `live48::terrain::fill_into`/`fill_into_no_caves` and the
//! surface walk, then extracts into the Bedrock `ChunkData` that is
//! encoded for the client — so packed section/heightmap values decide
//! generated block output. Separately, [`mask`] serves `paletted`'s
//! resident reads on the Bedrock encode path: the subchunk encoder
//! (`src/worldgen.rs` `paletted_storage_into`, called from chunk payload
//! encoding in `src/worldgen.rs`/`src/dimensions.rs`/`src/server.rs`)
//! builds a `PalettedContainer` per encode and exports indices through
//! `canonical_palette_ids`, whose 1-3-bit list path and >256-distinct
//! global path (32 bits for Bedrock hashes) both unpack word by word
//! via [`mask`]. [`locate`] serves `paletted`'s per-entry resident
//! reads/writes and palette-resize repacking, not that export.
//!
//! Remaining seams (not this file's to close): Bedrock resident chunk
//! storage is still `ChunkData.blocks: Vec<i32>` (the container above is
//! built per encode, not held per section), and horizon-world's
//! `chunk.rs` carries its own Tag-based `PalettedContainer` beside
//! horizon-core `paletted`. The 32-bit word packing in
//! `paletted_storage_into` is Bedrock wire harmonization, not a second
//! owner of this 64-bit padded packing.
//!
//! Visibility is compile-enforced to the caller set (grep over `src/` +
//! `crates/`): `len`/`is_empty`/`fill` are private `#[cfg(test)]` (no
//! caller outside this file's tests at all), `locate`/`mask` are
//! `pub(crate)` (only `paletted` inside this crate calls them), and the
//! multiply-shift table `MAGIC`/`MAGIC_LEN` and the construction
//! shape table `SHAPE` (with `shape`/`word_count`) are private (no
//! caller outside this file at all). Every remaining `pub` item has a
//! horizon-world production caller — `PackedStorage`/`StorageError` in
//! `chunk.rs`/`heightmap.rs`, its methods across section/heightmap
//! read/write/repack/save paths, and `Slot`/`WordRun` (with
//! `write_back`) as the return types of `slot_of`/`word_run` — so none
//! can be demoted from this file alone.

/// `n / per_word` for `n < MAGIC_LEN` by multiplication: `MAGIC[bits].0 =
/// ceil(2^20 / (64 / bits))` is exact while `n * (64 / bits) < 2^20`. `.1` is
/// the bits a word's entries fill (`64 / bits * bits`): looked up, not divided
/// for, as a division by a run-time value costs tens of cycles on x86.
/// Sized to the whole `u8` width index, not just `1..=32`: the resident
/// per-block path (`PackedStorage::slot`) indexes it with a stored width
/// whose range the compiler cannot see, so a 33-entry table charged every
/// non-power-width read/write (9-bit heightmaps, 5-12-bit sections) a
/// bounds-check compare and panic branch. Entries past 32 stay `(0, 0)`
/// and are unreachable — [`locate`] asserts its width and construction
/// validates the stored one, and `locate_table` is private to those
/// two callers — so the guard is those checks, not the table's length.
/// The entries actually read sit in the first 256 bytes either way; on
/// arm64 the table branch is const-folded out entirely.
const MAGIC: [(u32, u32); 256] = {
    let mut table = [(0, 0); 256];
    let mut bits = 1;
    while bits <= 32 {
        let per = 64 / bits as u32;
        table[bits] = ((1u32 << 20).div_ceil(per), per * bits as u32);
        bits += 1;
    }
    table
};
/// Entries `locate` handles exactly for every width: the smallest width (1 bit,
/// 64 per word) gives the bound `2^20 / 64`.
const MAGIC_LEN: usize = 1 << 14;
/// The multiply-shift replaces a ~20-26 cycle x86 divide, but arm64's divider
/// is as cheap as the table lookup: measured on an Apple M-series CPU, 65k
/// reads took 1.5 ms with the division and 2.5 ms with the table (bits 4-16),
/// so only the x86 targets take the table.
const MAGIC_BEATS_DIVISION: bool = cfg!(any(target_arch = "x86", target_arch = "x86_64"));
/// The word and bit shift of entry `i`, exact for every `i`: the
/// multiply-shift table below is only exact for `i < MAGIC_LEN`, so past
/// that bound non-power widths fall back to division (power widths
/// shift, exact at every index) instead of silently naming the
/// wrong word. `bits` must be in `1..=32` (the widths [`PackedStorage`]
/// accepts): 0 has no per-word count and wider widths overflow the
/// table/shift arithmetic. Release check, as in
/// [`PackedStorage::read`]: `paletted` calls this directly, and without
/// it an out-of-contract width is arch-dependent in release — a cryptic
/// table-index panic on x86, but on arm64 (the phone APK) the division
/// path silently names a wrong word (64 bits: every entry in its own
/// word at shift 0).
#[inline]
pub(crate) fn locate(bits: u8, i: usize) -> (usize, u32) {
    if !(1..=32).contains(&bits) {
        panic_bit_width("locate", bits);
    }
    if bits.is_power_of_two() {
        // Exact at every index, so neither the table bound below nor a
        // division applies — on arm64 (the phone APK) this is the
        // common 4-bit section width, which the division path below
        // charged a runtime `udiv`/`umod` pair per entry because the
        // shift arm lived only under the x86 table path.
        return locate_power_of_two(bits, i);
    }
    if !MAGIC_BEATS_DIVISION || i >= MAGIC_LEN {
        // `paletted` calls `locate` directly, so the arch choice lives
        // here: on arm64 (the phone APK) division is the cheaper path at
        // every index, and on x86 it is the exact path past `MAGIC_LEN`.
        // Resident callers stay far below the bound (4096-entry sections,
        // 256-entry heightmaps), so the bound check is one predictable
        // branch on the live path.
        let per_word = 64 / usize::from(bits);
        return (i / per_word, ((i % per_word) * usize::from(bits)) as u32);
    }
    locate_table(bits, i)
}

/// [`locate`] for a power-of-two width (1, 2, 4, 8, 16, 32): `64 / bits`
/// is a power of two, so shifts name the word/shift exactly at every
/// index on every arch — no table bound, no division.
#[inline]
fn locate_power_of_two(bits: u8, i: usize) -> (usize, u32) {
    debug_assert!(bits.is_power_of_two() && bits <= 32);
    let log = bits.trailing_zeros();
    let word = i >> (6 - log);
    // The entry shift is `(i % per_word) * bits`, which is the low six
    // bits of `i << log`: whole words contribute multiples of 64 and
    // vanish under the mask. That replaces deriving the per-word mask
    // (`64 >> log`, then `- 1`) and masking before shifting with one
    // shift and one mask on every `paletted` entry access.
    // `wrapping_shl`, as `locate` accepts any index: a plain `i << log`
    // overflows (debug panic, release wrap) for indices near
    // `usize::MAX`, while the masked low bits stay exact either way.
    (word, (i.wrapping_shl(log) & 63) as u32)
}

/// The multiply-shift arm of [`locate`], for a caller that already
/// guarantees a non-power `bits` in `1..=32`, `i < MAGIC_LEN` and
/// `MAGIC_BEATS_DIVISION`: `locate` decides all three above, and
/// `PackedStorage::slot` decides them from its cached width shape, so
/// the per-block x86 path pays none of those re-checks on every
/// read/write.
#[inline]
fn locate_table(bits: u8, i: usize) -> (usize, u32) {
    debug_assert!(
        (1..=32).contains(&bits) && !bits.is_power_of_two() && i < MAGIC_LEN && MAGIC_BEATS_DIVISION
    );
    let (magic, filled) = MAGIC[usize::from(bits)];
    // The product needs 64 bits: at 17-31 bits `magic` is large
    // enough that `i * magic` overflows u32 well inside MAGIC_LEN
    // (31 bits from i = 8192), which wrapped the word index in
    // release and panicked on overflow checks in debug.
    let word = ((i as u64 * u64::from(magic)) >> 20) as u32;
    (word as usize, i as u32 * u32::from(bits) - word * filled)
}

/// `PackedStorage::log_bits` for a width that is not a power of two:
/// no shift names its entries, so the sentinel routes `slot` to the
/// division/table arms instead.
const NON_POWER_LOG_BITS: u8 = u8::MAX;

/// `PackedStorage::per_word_log` for a per-word count that is not a
/// power of two: no shift divides by it, so the sentinel routes
/// `word_count`/`fixed_shift`/`word_run` to their table/division arms.
const NON_POWER_PER_WORD_LOG: u8 = u8::MAX;

/// The construction shape of every accepted width, derived once at
/// compile time: `(per_word, log_bits, word_shift, per_word_log)`,
/// where `log_bits`/`word_shift` are the pair a resident storage
/// caches (see `PackedStorage::log_bits`/`word_shift`) —
/// `([`NON_POWER_LOG_BITS`], 0)` at a non-power width, where no shift
/// names the word and `slot` never reads the word shift — and
/// `per_word_log` is `log2(per_word)`, or
/// [`NON_POWER_PER_WORD_LOG`] where `per_word` is not a power of two
/// (the 5-12-bit grown-palette sections and 9-bit heightmaps among
/// them). Deriving these per construction paid a 64-bit `64 / bits`
/// division plus two `is_power_of_two`/`trailing_zeros` pairs, and
/// generation, repack and save construct a storage per section and
/// heightmap; one 4-byte table load replaces all of it. Sized to the
/// accepted widths only, unlike `MAGIC`: `shape` range-checks the
/// width before indexing, so the compiler sees the index is in
/// bounds and no second bounds check rides along. Entry 0 is the
/// unreachable sentinel shape that check excludes.
const SHAPE: [(u8, u8, u8, u8); 33] = {
    let mut table = [(0, NON_POWER_LOG_BITS, 0, NON_POWER_PER_WORD_LOG); 33];
    let mut bits = 1u32;
    while bits <= 32 {
        let per_word = 64 / bits;
        let (log_bits, word_shift) = if bits.is_power_of_two() {
            let log = bits.trailing_zeros() as u8;
            (log, 6 - log)
        } else {
            (NON_POWER_LOG_BITS, 0)
        };
        let per_word_log = if per_word.is_power_of_two() {
            per_word.trailing_zeros() as u8
        } else {
            NON_POWER_PER_WORD_LOG
        };
        table[bits as usize] = (per_word as u8, log_bits, word_shift, per_word_log);
        bits += 1;
    }
    table
};

/// The [`SHAPE`] of `bits`, or the width error construction reports:
/// the single validation both constructors share, so neither re-runs
/// the other's range check or re-derives a field the table holds.
fn shape(bits: u8) -> Result<(usize, u8, u8, u8), StorageError> {
    if !(1..=32).contains(&bits) {
        return Err(StorageError::InvalidBits(bits));
    }
    let (per_word, log_bits, word_shift, per_word_log) = SHAPE[usize::from(bits)];
    Ok((usize::from(per_word), log_bits, word_shift, per_word_log))
}

/// `len.div_ceil(per_word)` without the 64-bit division at the
/// lengths construction actually sees (256-entry heightmaps,
/// 4096-entry sections): a power-of-two `per_word` shifts at every
/// length — spelled as quotient-plus-remainder-flag, not
/// `(len + per_word - 1) >> log`, so a saved-data length near
/// `usize::MAX` cannot overflow the addition before the allocation
/// check rejects it — and a non-power `per_word` (which only a
/// non-power width produces: a power width's `64 / bits` is a power
/// of two) takes `locate_table`'s multiply-shift on x86 while the
/// ceiling numerator stays inside its exact bound. Past that bound,
/// and on arm64 where division is as cheap as the table (see
/// `MAGIC_BEATS_DIVISION`), the plain division answers, exact at
/// every length.
fn word_count(bits: u8, per_word: usize, per_word_log: u8, len: usize) -> usize {
    if per_word_log != NON_POWER_PER_WORD_LOG {
        (len >> per_word_log) + usize::from(len & (per_word - 1) != 0)
    } else if MAGIC_BEATS_DIVISION && len < MAGIC_LEN && len + per_word <= MAGIC_LEN {
        locate_table(bits, len + per_word - 1).0
    } else {
        len.div_ceil(per_word)
    }
}
/// The low `bits` bits set; `bits` must be in `1..=32` as for [`locate`].
/// Release check for the same reason: without it `mask(0)` silently
/// returns 0 (every extraction reads 0, every insertion clears the
/// entry) and widths 33..=63 return a mask wider than the u32 entry,
/// instead of naming the broken contract; only 64+ panicked, on the
/// shift, with a message naming neither.
#[inline]
pub(crate) fn mask(bits: u8) -> u64 {
    if !(1..=32).contains(&bits) {
        panic_bit_width("mask", bits);
    }
    (1u64 << bits) - 1
}

/// Cold panic outlines for the per-entry contract checks above and in
/// [`PackedStorage::read`]/[`write`](PackedStorage::write)/
/// [`slot_of`](PackedStorage::slot_of), `check_slot` and
/// [`WordRun::write_back`]. Spelled as `assert!(cond, "... {arg} ...")`
/// at each site, the panic-formatting setup rode into every inlined
/// copy: on x86 each such function opened a 24-104-byte stack frame
/// and spilled the message arguments on entry, before the check that
/// (almost) always passes, and the formatting code bloated the hot
/// block of every per-block/per-entry caller loop it inlined into
/// (`paletted`'s `locate`/`mask` calls, section read/write, column
/// fill). Outlining the panic itself — same check, same message —
/// leaves the hot path a compare and a never-taken branch to a shared
/// cold call, with no frame and no spill. Construction- and
/// section-level asserts (`word_run`, `unpack_into`) run once per
/// column/section, not per entry, so they stay inline at their sites.
#[cold]
#[inline(never)]
fn panic_bit_width(op: &str, bits: u8) -> ! {
    panic!("packed-storage {op} bit width {bits} outside 1..=32")
}

#[cold]
#[inline(never)]
fn panic_index_out_of_bounds(op: &str, index: usize, len: usize) -> ! {
    panic!("packed-storage {op} index {index} out of bounds for length {len}")
}

#[cold]
#[inline(never)]
fn panic_foreign_slot(slot: Slot, id: u64, bits: u8, len: usize) -> ! {
    panic!(
        "packed-storage slot for storage {} ({} bits / {} entries) used on storage {} ({} bits / {} entries)",
        slot.owner, slot.bits, slot.len, id, bits, len
    )
}

#[cold]
#[inline(never)]
fn panic_word_run_overrun(word: usize, step: usize) -> ! {
    panic!("word run overran its first entry (word {word}, step {step})")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    InvalidBits(u8),
    InvalidLength { expected: usize, actual: usize },
    OutOfBounds { index: usize, len: usize },
    ValueTooLarge { value: u32, bits: u8 },
    AllocationFailed { words: usize },
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Callers surface this to users/logs (e.g. chunk loading wraps it in
        // an io error), so name the offending values, not just the variant.
        match self {
            Self::InvalidBits(bits) => write!(f, "invalid packed-storage bit width {bits}"),
            Self::InvalidLength { expected, actual } => {
                write!(f, "packed storage has {actual} words, expected {expected}")
            }
            Self::OutOfBounds { index, len } => {
                write!(f, "packed-storage index {index} out of bounds for length {len}")
            }
            Self::ValueTooLarge { value, bits } => {
                write!(f, "value {value} does not fit {bits}-bit packed storage")
            }
            Self::AllocationFailed { words } => {
                write!(f, "could not allocate packed storage of {words} words")
            }
        }
    }
}

impl std::error::Error for StorageError {}

/// One entry's word and bit shift, so a read and the write that follows it
/// compute the position once.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    word: usize,
    shift: u32,
    /// Width the position was computed for, and `len` the entry count
    /// of the storage the slot came from: a slot taken before a palette
    /// repack changed either points at a different entry afterwards.
    /// `check_slot`'s identity check is what rejects such a slot in
    /// release (the repack is a different storage with a fresh id);
    /// these two name the foreign shape in its panic message and are
    /// debug-asserted against the owner's, whose shape never mutates.
    bits: u8,
    len: usize,
    /// Identity of the storage the slot came from: width and length still
    /// cannot reject a slot from a *different* storage of the same shape —
    /// the common case, since every block section holds 4096 entries and
    /// neighbouring sections often share a width — so without this a slot
    /// minted for one section silently reads/writes the same position in
    /// another section (or in a same-shape repack/clone of its own), and
    /// the wrong block is what gets encoded for the Bedrock client.
    owner: u64,
}

/// Next unreserved [`PackedStorage`] identity. Identities only need
/// uniqueness, not ordering, so the per-access slot check stays one
/// integer comparison.
static NEXT_STORAGE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Identities one thread reserves at a time. Every construction and
/// clone mints an identity, and generation builds section/heightmap
/// storages on many threads at once: one relaxed CAS per storage put
/// all of those threads on the same cache line, retrying under
/// contention for a value only uniqueness matters for. Reserving a
/// block per thread takes that atomic once per block instead; ids a
/// thread never issues (it exits holding the rest of its block) are
/// simply skipped, which uniqueness allows.
const STORAGE_ID_BLOCK: u64 = 1024;

thread_local! {
    /// This thread's unissued identities: the next id and how many of
    /// its reserved block remain, counting that id. A count rather
    /// than an end id, as a block truncated at `u64::MAX` has no end
    /// id inside the range. `(0, 0)` holds none: 0 is never issued.
    static STORAGE_ID_RESERVE: std::cell::Cell<(u64, u64)> =
        const { std::cell::Cell::new((0, 0)) };
}

/// Reserve up to `block` consecutive identities, returning the first
/// and how many were reserved.
fn reserve_storage_ids(counter: &std::sync::atomic::AtomicU64, block: u64) -> (u64, u64) {
    assert!(block > 0, "packed-storage identity block is empty");
    // Never wrap: a reused identity would let a stale slot pass
    // `check_slot` on an unrelated storage of the same shape and
    // silently read/write the wrong section. The counter holds the
    // next id to hand out and starts at 1, so 0 is free as the
    // exhausted sentinel: reserving `u64::MAX` sets it to 0, and
    // every later reservation panics instead of minting a reused id.
    // A block reaching past `u64::MAX` is truncated to the ids that
    // remain, so the last ids are handed out rather than skipped.
    // (`checked_add` alone panicked *on* `u64::MAX`, so the last id
    // was never handed out and the boundary tests contradicted each
    // other: one expected `MAX` returned, the other expected a panic
    // from a counter already at `MAX`.)
    let first = counter
        .try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |current| {
                if current == 0 {
                    return None;
                }
                let remaining = u64::MAX - current + 1;
                let take = block.min(remaining);
                Some(if take == remaining {
                    0
                } else {
                    current + take
                })
            },
        )
        .expect("packed-storage identity exhausted");
    (first, block.min(u64::MAX - first + 1))
}

/// One identity straight from `counter`: the boundary tests drive the
/// exhaustion arithmetic through this, without a thread's reserve
/// (whose block would hide which id a given counter value yields).
#[cfg(test)]
fn next_storage_id(counter: &std::sync::atomic::AtomicU64) -> u64 {
    reserve_storage_ids(counter, 1).0
}

fn fresh_storage_id() -> u64 {
    STORAGE_ID_RESERVE.with(|reserve| {
        let (next, remaining) = reserve.get();
        if remaining > 0 {
            // `wrapping_add`: issuing `u64::MAX` stores 0 as the next
            // id, but the remaining count reaches 0 with it, so that
            // 0 is never issued and the next call reserves (and
            // panics on exhaustion) instead.
            reserve.set((next.wrapping_add(1), remaining - 1));
            return next;
        }
        let (first, count) = reserve_storage_ids(&NEXT_STORAGE_ID, STORAGE_ID_BLOCK);
        reserve.set((first.wrapping_add(1), count - 1));
        first
    })
}

/// A run of entries `stride` apart that all keep the same bit shift, which is
/// the case for its own stride when a word divides it. A vertical fill walks
/// [`write_back`](Self::write_back) instead of locating every block again.
pub struct WordRun<'a> {
    words: &'a mut [u64],
    /// The word of the next entry down, and the words between entries.
    word: usize,
    step: usize,
    shift: u32,
    /// The entry's bits in a word, and the value pre-shifted into them.
    entry: u64,
    value: u64,
}

impl WordRun<'_> {
    /// Writes the run's value at the next entry down and returns the entry it
    /// replaced. A word that already holds the value ends up unchanged.
    #[inline]
    pub fn write_back(&mut self) -> u32 {
        // Overrunning the run underflows `word`: fail loudly in release
        // too instead of wrapping to a huge word index (which then
        // panics indexing `words` with a message that names neither the
        // run nor the overrun). Construction alone must stay legal for
        // an empty run whose head is below one stride — horizon-world's
        // column fill builds the run before counting how many writes
        // remain, and a one-block fill at y = 0 has head < stride and
        // writes none — so the check lives here, on the write that
        // would overrun. No zero-step check rides along: `word_run` is
        // the only constructor (the fields are private) and its
        // `fixed_shift` assert requires a non-zero stride that is a
        // multiple of `per_word`, so `step = stride / per_word >= 1`
        // by construction; re-testing it here charged every write of
        // the column fill a compare-and-branch the constructor already
        // decided. The debug assert keeps a future second constructor
        // honest in tests.
        let (word, step) = (self.word, self.step);
        debug_assert!(step > 0, "word run step is zero");
        self.word = match word.checked_sub(step) {
            Some(word) => word,
            None => panic_word_run_overrun(word, step),
        };
        let cell = &mut self.words[self.word];
        // `old_shifted` and `value` hold only the entry's bits, so
        // xoring both into the word flips exactly the entry bits that
        // differ and leaves neighbours and padding untouched — one
        // operation fewer per write of the column fill than extracting
        // through `!keep` and clearing/reinserting through `keep`
        // (not+and+shift+and+or against and+shift+xor+xor), and the
        // entry mask is what the constructor already computes for the
        // pre-shifted value, so no inverted copy is derived per write.
        let old_shifted = *cell & self.entry;
        let old = (old_shifted >> self.shift) as u32;
        *cell ^= old_shifted ^ self.value;
        old
    }
}

#[derive(Debug)]
pub struct PackedStorage {
    bits: u8,
    /// `log2(bits)` at a power-of-two width, [`NON_POWER_LOG_BITS`]
    /// otherwise, cached at construction: `slot` otherwise recomputed
    /// it per read/write (`is_power_of_two` plus `trailing_zeros`),
    /// and the word index — hence the word load behind it — waited on
    /// that chain on the common 4-bit section path. One compare
    /// against the sentinel now decides the arm, and the shift comes
    /// straight from the cache; the field sits in the struct's
    /// existing padding, so the storage does not grow.
    log_bits: u8,
    /// `6 - log_bits` at a power-of-two width, 0 otherwise, cached
    /// beside `log_bits` in the same padding: `slot` otherwise
    /// recomputed it (`6 - log`) in front of the word index — hence
    /// in front of the word load — on every power-width read/write,
    /// the common 4-bit section path included, for a value fixed at
    /// construction.
    word_shift: u8,
    /// `log2(per_word)` where `per_word` is a power of two,
    /// [`NON_POWER_PER_WORD_LOG`] otherwise, cached from [`SHAPE`]
    /// beside `log_bits`/`word_shift` in the same padding:
    /// `fixed_shift` otherwise re-ran `per_word.is_power_of_two()` on
    /// every column-fill check and `word_run` re-ran it plus
    /// `trailing_zeros` on every construction, for a value fixed at
    /// construction. One compare against the sentinel now decides
    /// both arms, and the step shift comes straight from the cache.
    per_word_log: u8,
    len: usize,
    per_word: usize,
    mask: u64,
    words: Vec<u64>,
    /// Identity a [`Slot`] is checked against (see `Slot::owner`); not
    /// part of the storage's value, so equality and cloning below treat
    /// it separately from the packed entries.
    id: u64,
}

impl Clone for PackedStorage {
    /// A clone is a different storage holding the same entries, so it
    /// takes a fresh identity: a slot minted for the original must not
    /// silently read/write the clone (or vice versa).
    fn clone(&self) -> Self {
        Self {
            bits: self.bits,
            log_bits: self.log_bits,
            word_shift: self.word_shift,
            per_word_log: self.per_word_log,
            len: self.len,
            per_word: self.per_word,
            mask: self.mask,
            words: self.words.clone(),
            id: fresh_storage_id(),
        }
    }
}

impl PartialEq for PackedStorage {
    /// Value equality over the packed entries (`per_word`/`mask`/
    /// `log_bits`/`word_shift`/`per_word_log` follow from `bits`); identity is excluded, so two
    /// storages holding the same entries compare equal even though
    /// their slots are not interchangeable. Padding is excluded too:
    /// `from_words` retains
    /// the per-word padding and unused tail bits of imported (saved)
    /// words, so a loaded storage and a freshly packed one holding the
    /// same entries routinely differ there — comparing raw words made
    /// them unequal (and likewise any `Heightmap` wrapping them),
    /// contradicting the entry-value equality above. `words()` still
    /// exports the retained padding unchanged for re-saving.
    fn eq(&self, other: &Self) -> bool {
        if self.bits != other.bits || self.len != other.len {
            return false;
        }
        // Entries fill each word contiguously from bit 0; only the last
        // word may hold fewer than `per_word` of them, so split it off
        // instead of re-deciding its mask (and re-deriving `full`) on
        // every word of an enumerated loop: that per-word branch kept
        // the common widths off the slice-equality path below and
        // charged the masked widths a branch per word for a mask that
        // is constant across all but one of them. Same bits/length
        // above means both sides hold the same word count.
        let valid_mask = |valid_bits: usize| {
            if valid_bits >= 64 {
                u64::MAX
            } else {
                (1u64 << valid_bits) - 1
            }
        };
        let Some((&a_last, a_full)) = self.words.split_last() else {
            return true;
        };
        let Some((&b_last, b_full)) = other.words.split_last() else {
            return false;
        };
        // The last word first: the full-word scan below only stops
        // early at a differing full word, so a storage differing only
        // in its last entries (one changed block at a section's end)
        // paid the whole scan — 255 words at 4 bits — before the
        // compare that actually decided it. Checking the split-off
        // word first decides that case in one masked compare; equal
        // storages and full-word differences pay that same compare
        // extra and then scan exactly as before.
        let entries = self.len - a_full.len() * self.per_word;
        let last = valid_mask(entries * usize::from(self.bits));
        if a_last & last != b_last & last {
            return false;
        }
        let full = valid_mask(self.per_word * usize::from(self.bits));
        // Widths dividing 64 (the 4-bit section floor included) fill
        // every full word, so those words compare as raw slices
        // (`memcmp`) and only the last word's tail needs its mask.
        if full == u64::MAX {
            a_full == b_full
        } else {
            a_full
                .iter()
                .zip(b_full)
                .all(|(&a, &b)| a & full == b & full)
        }
    }
}

impl Eq for PackedStorage {}

impl PackedStorage {
    /// The heap bytes of the packed words (`horizon-ctl memory`).
    #[inline]
    pub fn heap_bytes(&self) -> usize {
        self.words.capacity() * std::mem::size_of::<u64>()
    }
    pub fn new(bits: u8, len: usize) -> Result<Self, StorageError> {
        let (per_word, log_bits, word_shift, per_word_log) = shape(bits)?;
        let words = word_count(bits, per_word, per_word_log, len);
        // This constructor is checked, so an impossible or unavailable
        // allocation is an error rather than `vec!`'s panic/abort. The
        // production lengths are small (256/4096), but callers feeding a
        // length from saved data must not be able to crash the server here.
        let mut storage = Vec::new();
        storage
            .try_reserve_exact(words)
            .map_err(|_| StorageError::AllocationFailed { words })?;
        storage.resize(words, 0);
        // Construct directly instead of routing through `from_words`:
        // the shape is already looked up and the word count already
        // computed above, so that route re-ran both on every
        // construction — and generation, repack and save construct a
        // storage per section and heightmap. The identity is still
        // minted only after the allocation succeeds, as there. The
        // mask is likewise spelled out, not taken from `mask()`:
        // `shape` above already validated the width, so that
        // helper's range assert would only re-check it.
        Ok(Self {
            bits,
            log_bits,
            word_shift,
            per_word_log,
            len,
            per_word,
            mask: (1u64 << bits) - 1,
            words: storage,
            id: fresh_storage_id(),
        })
    }

    /// Retains padding and unused tail bits from input, as the Java long[] does.
    pub fn from_words(bits: u8, len: usize, words: Vec<u64>) -> Result<Self, StorageError> {
        let (per_word, log_bits, word_shift, per_word_log) = shape(bits)?;
        let expected = word_count(bits, per_word, per_word_log, len);
        if words.len() != expected {
            return Err(StorageError::InvalidLength {
                expected,
                actual: words.len(),
            });
        }
        // As in `new`: `shape` already validated the width, so the
        // mask needs no second range assert from `mask()`.
        Ok(Self {
            bits,
            log_bits,
            word_shift,
            per_word_log,
            len,
            per_word,
            mask: (1u64 << bits) - 1,
            words,
            id: fresh_storage_id(),
        })
    }

    #[inline]
    pub fn bits(&self) -> u8 {
        self.bits
    }
    // No production caller in `src/`/`crates/` (resident callers hold the
    // 4096/256 entry counts themselves): test-only, so no dead-code
    // allowance masks a future orphan in production builds.
    #[inline]
    #[cfg(test)]
    fn len(&self) -> usize {
        self.len
    }
    #[inline]
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.len == 0
    }
    #[inline]
    pub fn words(&self) -> &[u64] {
        &self.words
    }

    /// The word and bit shift of an in-range index.
    #[inline]
    fn slot(&self, index: usize) -> (usize, u32) {
        // `locate` owns the position arithmetic for callers that hold only
        // a width (`paletted`); a resident storage already caches
        // `per_word` and `log_bits`, so its division path (arm64
        // non-power widths, and any non-power index past `MAGIC_LEN`)
        // must not pay `locate`'s second division recomputing
        // `64 / bits` on every per-block read/write. The x86 table path
        // below `MAGIC_LEN` goes through `locate_table`: construction
        // already validated `bits` and the sentinel below already
        // decided it is non-power, so routing through `locate`
        // re-asserted the width and re-checked the bound/arch this
        // branch just decided, on every per-block read/write.
        // Power-of-two widths (the common 4-bit section) shift on every
        // arch and at every index, by the cached log: recomputing it
        // (`is_power_of_two` plus `trailing_zeros`) put that chain in
        // front of the word load on every read/write, and routing them
        // through the arm64 division charged the phone a runtime
        // `udiv`/`umod` pair per block for a shift. The word shift
        // comes from the cached `word_shift` beside the log, not a
        // fresh `6 - log`, and the entry shift is the low six bits
        // of `index << log` (see `locate_power_of_two`), not a
        // per-word mask derived (`64 >> log`, then `- 1`), applied
        // and only then shifted: both derivations sat in front of
        // the word load on every power-width read/write.
        let log = self.log_bits;
        if log != NON_POWER_LOG_BITS {
            (
                index >> self.word_shift,
                (index.wrapping_shl(u32::from(log)) & 63) as u32,
            )
        } else if !MAGIC_BEATS_DIVISION || index >= MAGIC_LEN {
            (
                index / self.per_word,
                ((index % self.per_word) * usize::from(self.bits)) as u32,
            )
        } else {
            locate_table(self.bits, index)
        }
    }

    #[inline]
    fn location(&self, index: usize) -> Result<(usize, u32), StorageError> {
        if index >= self.len {
            return Err(StorageError::OutOfBounds {
                index,
                len: self.len,
            });
        }
        Ok(self.slot(index))
    }

    /// The single owner of entry extraction/insertion: the checked,
    /// unchecked and slotted paths below differ only in how they obtain
    /// `(word, shift)` and validate, not in the bit surgery. Insertion
    /// masks `value` to the entry width, so an out-of-contract wider
    /// value truncates instead of bleeding into neighbouring entries
    /// or the word's padding (`set` rejects such values before here).
    #[inline]
    fn entry(&self, word: usize, shift: u32) -> u32 {
        ((self.words[word] >> shift) & self.mask) as u32
    }
    #[inline]
    fn replace_entry(&mut self, word: usize, shift: u32, value: u32) -> u32 {
        // One indexing of `words`, not `entry`'s load plus two more:
        // this is the per-block write path, and the bounds check/load
        // pair must not depend on the optimiser merging three separate
        // `self.words[word]` accesses across the mask arithmetic.
        let mask = self.mask;
        let cell = &mut self.words[word];
        let old = ((*cell >> shift) & mask) as u32;
        *cell = (*cell & !(mask << shift)) | ((u64::from(value) & mask) << shift);
        old
    }

    // `#[inline]`: the checked read is the per-block path of
    // horizon-world's `BlockSection`/`Heightmap` in another crate,
    // where a non-generic fn otherwise stays a call (unlike the
    // already-inlined unchecked `read`/`write`).
    #[inline]
    pub fn get(&self, index: usize) -> Result<u32, StorageError> {
        let (word, shift) = self.location(index)?;
        Ok(self.entry(word, shift))
    }

    /// Reads `index`, which must be less than `len`. Callers use this once
    /// they hold a slice length or a section index they have already
    /// validated, but the bound is a release check, as in
    /// [`slot_of`](Self::slot_of): an index in the last word's padding
    /// would otherwise silently read padding bits instead of an entry,
    /// and only an index past the words would panic on its own.
    #[inline]
    pub fn read(&self, index: usize) -> u32 {
        if index >= self.len {
            panic_index_out_of_bounds("read", index, self.len);
        }
        let (word, shift) = self.slot(index);
        self.entry(word, shift)
    }

    /// Writes `value` at `index`, which must be less than `len` (release
    /// check, as in [`read`](Self::read)). Callers pass a section palette index from the same
    /// container, so `value` fits `bits`; it is masked before shifting (as in
    /// [`word_run`](Self::word_run)) regardless, so a wider value truncates to
    /// this entry instead of bleeding into neighbouring entries or the word's
    /// padding. Returns the previous value. [`set`](Self::set) is the checked
    /// path that rejects a too-wide value instead.
    #[inline]
    pub fn write(&mut self, index: usize, value: u32) -> u32 {
        // Release check, as in `read`: a padding index would silently
        // write bits `words()` then exports instead of an entry.
        if index >= self.len {
            panic_index_out_of_bounds("write", index, self.len);
        }
        let (word, shift) = self.slot(index);
        self.replace_entry(word, shift, value)
    }

    /// The word and bit shift of an entry: [`read_at`](Self::read_at) and
    /// [`write_at`](Self::write_at) take it in place of an index, so a read
    /// followed by a write computes the position once. `index` must be less
    /// than `len`: an index in the last word's padding would otherwise
    /// mint a slot that silently reads/writes padding bits (which
    /// `words()` then exports) instead of an entry, so this one-time
    /// check is a release check, like the per-block
    /// [`read`](Self::read)/[`write`](Self::write) index contract.
    #[inline]
    pub fn slot_of(&self, index: usize) -> Slot {
        if index >= self.len {
            panic_index_out_of_bounds("slot", index, self.len);
        }
        let (word, shift) = self.slot(index);
        Slot {
            word,
            shift,
            bits: self.bits,
            len: self.len,
            owner: self.id,
        }
    }
    /// Whether a run of entries `stride` apart keeps one bit shift: true when
    /// the stride spans a whole number of words, which the widths that divide
    /// 64 bits per entry (`per_word` 64, 32, 16, 8, 4 and 2) do for a stride
    /// of 256 entries. Other widths move the shift along the run.
    #[inline]
    pub fn fixed_shift(&self, stride: usize) -> bool {
        // A zero stride trivially keeps its shift but never advances, so a
        // word run over it would rewrite one entry forever; report it as
        // not fixed so callers take their general per-entry path.
        // `is_multiple_of` is a runtime modulo (a division instruction):
        // when `per_word` is a power of two — the 4-bit section floor
        // included (`per_word` 16) — a mask decides the same question,
        // and `word_run` below asks it on every construction. The
        // non-power widths keep the modulo for strides that could be
        // multiples; the cached `per_word_log` sentinel decides the
        // arm, so neither path re-runs `per_word.is_power_of_two()`
        // per column-fill check.
        stride != 0
            && if self.per_word_log != NON_POWER_PER_WORD_LOG {
                stride & (self.per_word - 1) == 0
            } else {
                // A power-of-two stride — the 256-entry column stride
                // above all — has only power-of-two divisors, so a
                // non-power `per_word` cannot divide it: that test
                // answers the column-fill check at the grown-palette
                // section widths (5-7 and 9-12 bits) without the
                // modulo division it otherwise paid per column, and
                // only a stride that could actually be a multiple
                // reaches the division.
                !stride.is_power_of_two() && stride.is_multiple_of(self.per_word)
            }
    }
    /// The run of entries `stride` apart starting **one stride before**
    /// `index`, which must keep one bit shift ([`fixed_shift`](Self::fixed_shift))
    /// and hold `value`. Its calls write `index - stride`, then `index - 2 *
    /// stride` and so on; the caller must stop before that underflows.
    /// `index` must be less than `len`, but may be below `stride` when no
    /// [`write_back`](WordRun::write_back) call follows (an empty run):
    /// horizon-world's column fill constructs the run for a one-block
    /// fill at y = 0, whose head is below the 256-entry stride and which
    /// writes nothing through it. A write that would pass the first
    /// entry panics in `write_back` instead.
    pub fn word_run(&mut self, index: usize, stride: usize, value: u32) -> WordRun<'_> {
        // Release asserts, as in `slot_of`: construction runs once per
        // column fill, not per block. A non-fixed stride would truncate
        // `stride / per_word` below and walk the head's shift over entries
        // whose shift actually moves, and a head at/past `len` (e.g. in
        // the last word's padding, one stride past a real entry) would
        // step back onto a real entry or padding — both silently write
        // the wrong cells in release if only debug-asserted. The value
        // stays masked below rather than asserted, as in `write`.
        assert!(
            self.fixed_shift(stride),
            "packed-storage word run stride {stride} does not keep one shift at {} bits",
            self.bits
        );
        assert!(
            index < self.len,
            "packed-storage word run head {index} out of bounds for length {}",
            self.len
        );
        let (word, shift) = self.slot(index);
        let mask = self.mask;
        WordRun {
            words: &mut self.words,
            word,
            // The assert above already paid `fixed_shift`'s question;
            // at a power-of-two `per_word` the step is then a shift by
            // the cached `per_word_log`, not a second runtime division
            // (or a fresh `trailing_zeros`) per construction.
            step: if self.per_word_log != NON_POWER_PER_WORD_LOG {
                stride >> self.per_word_log
            } else {
                stride / self.per_word
            },
            shift,
            entry: mask << shift,
            // Mask once here (not per write) so an out-of-contract value
            // cannot bleed into neighbouring entries in release builds.
            value: (u64::from(value) & mask) << shift,
        }
    }
    /// Reject a slot minted for another storage (e.g. taken before a
    /// palette repack replaced this storage, or taken from a neighbouring
    /// section of the same width/length): its word/shift then name a
    /// different entry or the last word's padding, so using it would
    /// silently read/write the wrong cell. The identity check is a
    /// release check — it runs once per slotted access, not per block
    /// in a scan. Identity alone decides in release: ids are never
    /// reused (see `reserve_storage_ids`), a clone takes a fresh one, and
    /// no method mutates `bits`/`len`/`id`, so a slot whose owner
    /// matches necessarily carries this storage's width and length —
    /// comparing them again on every slotted access only re-proved
    /// that invariant. They stay in the panic message (a foreign
    /// slot's shape is the useful diagnostic) and in a debug assert,
    /// so a future shape mutator trips tests instead of silently
    /// relying on the reasoning above. The word/shift bounds the
    /// identity implies for a slot `slot_of` minted stay debug-only.
    #[inline]
    fn check_slot(&self, slot: Slot) {
        if slot.owner != self.id {
            panic_foreign_slot(slot, self.id, self.bits, self.len);
        }
        debug_assert!(slot.bits == self.bits && slot.len == self.len);
        debug_assert!(
            slot.word < self.words.len() && slot.shift + u32::from(self.bits) <= 64
        );
    }
    /// [`read`](Self::read) at a slot `slot_of` returned for the same index
    /// of this storage.
    #[inline]
    pub fn read_at(&self, slot: Slot) -> u32 {
        self.check_slot(slot);
        self.entry(slot.word, slot.shift)
    }
    /// [`write`](Self::write) at a slot `slot_of` returned for the same index
    /// of this storage. The value is masked as in `write`, so it cannot bleed
    /// past this entry.
    #[inline]
    pub fn write_at(&mut self, slot: Slot, value: u32) -> u32 {
        self.check_slot(slot);
        self.replace_entry(slot.word, slot.shift, value)
    }

    /// Validation fails before mutation. Any value that fits `bits` is
    /// accepted, including the full u32 range at 32 bits: `get`/`write`
    /// already round-trip those bit patterns from imported words, so
    /// rejecting them here (a leftover of Java's signed `int`) would make a
    /// value readable but not writable back.
    #[inline]
    pub fn set(&mut self, index: usize, value: u32) -> Result<u32, StorageError> {
        let (word, shift) = self.location(index)?;
        if u64::from(value) > self.mask {
            return Err(StorageError::ValueTooLarge {
                value,
                bits: self.bits,
            });
        }
        Ok(self.replace_entry(word, shift, value))
    }

    /// Vanilla's doubling fill also writes padding and unused tail slots.
    /// No production caller in `src/`/`crates/` (uniform sections are
    /// `storage: None` in horizon-world, never a filled storage):
    /// test-only, as `len`/`is_empty` above.
    #[cfg(test)]
    fn fill(&mut self, value: u32) -> Result<(), StorageError> {
        if u64::from(value) > self.mask {
            return Err(StorageError::ValueTooLarge {
                value,
                bits: self.bits,
            });
        }
        let mut word = u64::from(value);
        let mut shift = u32::from(self.bits);
        while shift < 64 {
            word |= word << shift;
            shift *= 2;
        }
        self.words.fill(word);
        Ok(())
    }

    /// Writes every slot of `out` (`out.len()` entries, `words` holding
    /// the `ceil(out.len() / PER_WORD)` words behind them): the
    /// destination is `MaybeUninit` so [`unpack`](Self::unpack) can
    /// fill fresh capacity directly instead of zeroing a `Vec` that
    /// this then overwrites slot for slot.
    #[inline(always)]
    fn unpack_fixed<const BITS: u32, const PER_WORD: usize>(
        words: &[u64],
        out: &mut [u32],
    ) {
        let mask = (1u64 << BITS) - 1;
        let (chunks, tail) = out.as_chunks_mut::<PER_WORD>();
        for (&word, chunk) in words.iter().zip(chunks.iter_mut()) {
            let mut w = word;
            for dst in chunk {
                *dst = (w & mask) as u32;
                w >>= BITS;
            }
        }
        if !tail.is_empty() {
            let mut w = words[chunks.len()];
            for dst in tail {
                *dst = (w & mask) as u32;
                w >>= BITS;
            }
        }
    }

    /// [`unpack`](Self::unpack) into `out` (the first `len` slots), without
    /// allocating. Panics if `out` holds fewer than `len` slots, rather
    /// than silently truncating a section/heightmap.
    pub fn unpack_into(&self, out: &mut [u32]) {
        assert!(
            out.len() >= self.len,
            "unpack_into output has {} slots, storage holds {} entries",
            out.len(),
            self.len
        );
        let out = &mut out[..self.len];
        if out.is_empty() {
            return;
        }
        // 4 bits is the common block-section width (the 4-bit floor, a
        // palette of at most 16 states), and horizon-simd already
        // accelerates exactly this extraction for `paletted`: its
        // mapped kernel under the identity map is this unpack, SIMD on
        // AVX2/SSE4.1/NEON and the same scalar loop elsewhere, where
        // `unpack_fixed` stayed scalar on every target. The kernel
        // takes an initialised slice, so this width stays on it here
        // (and in `unpack` below) instead of joining the
        // uninitialised-capacity path.
        if self.bits == 4 {
            horizon_simd::unpack::unpack_u4_mapped_u32(
                &self.words,
                &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
                out,
            );
            return;
        }
        self.unpack_uninit(out);
    }

    /// Writes every slot of `out`, which must hold exactly `len`
    /// slots: the shared body behind [`unpack_into`](Self::unpack_into)
    /// (initialised destination, 4 bits routed to the SIMD kernel
    /// above) and [`unpack`](Self::unpack) (fresh capacity). The
    /// widths resident callers produce are specialised, so the
    /// per-word count and mask are compile-time constants on the live
    /// section extraction path (`BlockSection::fill_states`): block
    /// sections reach 12 bits (4,096 distinct states) and biome
    /// containers start at 2, and the wider arms below cover every
    /// other width `from_words` can import. The 4-bit arm is the
    /// scalar shape of the same extraction, kept so this match covers
    /// every width construction accepts; neither caller reaches it
    /// while the kernel route above stands.
    fn unpack_uninit(&self, out: &mut [u32]) {
        debug_assert_eq!(out.len(), self.len);
        match self.bits {
            1 => Self::unpack_fixed::<1, 64>(&self.words, out),
            2 => Self::unpack_fixed::<2, 32>(&self.words, out),
            3 => Self::unpack_fixed::<3, 21>(&self.words, out),
            4 => Self::unpack_fixed::<4, 16>(&self.words, out),
            5 => Self::unpack_fixed::<5, 12>(&self.words, out),
            6 => Self::unpack_fixed::<6, 10>(&self.words, out),
            7 => Self::unpack_fixed::<7, 9>(&self.words, out),
            8 => Self::unpack_fixed::<8, 8>(&self.words, out),
            9 => Self::unpack_fixed::<9, 7>(&self.words, out),
            10 => Self::unpack_fixed::<10, 6>(&self.words, out),
            11 => Self::unpack_fixed::<11, 5>(&self.words, out),
            12 => Self::unpack_fixed::<12, 5>(&self.words, out),
            // 13/14 bits hold the same 4 entries per word as 15/16
            // below; leaving them to the generic arm charged imported
            // storages of those widths a runtime per-word count, shift
            // and mask for a shape that is fixed here.
            13 => Self::unpack_fixed::<13, 4>(&self.words, out),
            14 => Self::unpack_fixed::<14, 4>(&self.words, out),
            15 => Self::unpack_fixed::<15, 4>(&self.words, out),
            16 => Self::unpack_fixed::<16, 4>(&self.words, out),
            // 17-21 bits hold 3 entries per word and 22-31 hold 2, the
            // same shapes as each other within each group; leaving them
            // to the generic arm charged imported storages of those
            // widths a runtime per-word count, shift and mask (and a
            // runtime chunk size the inner loop cannot unroll) for a
            // shape that is fixed here, as 13/14 above. With these,
            // every width construction accepts is specialised and the
            // generic arm below is only the match's catch-all for a
            // width the invariant already excludes.
            17 => Self::unpack_fixed::<17, 3>(&self.words, out),
            18 => Self::unpack_fixed::<18, 3>(&self.words, out),
            19 => Self::unpack_fixed::<19, 3>(&self.words, out),
            20 => Self::unpack_fixed::<20, 3>(&self.words, out),
            21 => Self::unpack_fixed::<21, 3>(&self.words, out),
            22 => Self::unpack_fixed::<22, 2>(&self.words, out),
            23 => Self::unpack_fixed::<23, 2>(&self.words, out),
            24 => Self::unpack_fixed::<24, 2>(&self.words, out),
            25 => Self::unpack_fixed::<25, 2>(&self.words, out),
            26 => Self::unpack_fixed::<26, 2>(&self.words, out),
            27 => Self::unpack_fixed::<27, 2>(&self.words, out),
            28 => Self::unpack_fixed::<28, 2>(&self.words, out),
            29 => Self::unpack_fixed::<29, 2>(&self.words, out),
            30 => Self::unpack_fixed::<30, 2>(&self.words, out),
            31 => Self::unpack_fixed::<31, 2>(&self.words, out),
            32 => Self::unpack_fixed::<32, 2>(&self.words, out),
            bits => {
                let per_word = self.per_word;
                let mask = self.mask;
                let shift = u32::from(bits);
                let full_words = out.len() / per_word;
                let (full, tail) = out.split_at_mut(full_words * per_word);
                for (&word, chunk) in self.words[..full_words]
                    .iter()
                    .zip(full.chunks_exact_mut(per_word))
                {
                    let mut w = word;
                    for dst in chunk {
                        *dst = (w & mask) as u32;
                        w >>= shift;
                    }
                }
                if !tail.is_empty() {
                    let mut w = self.words[full_words];
                    for dst in tail {
                        *dst = (w & mask) as u32;
                        w >>= shift;
                    }
                }
            }
        }
    }
    pub fn unpack(&self) -> Vec<u32> {
        // 4 bits keeps the zero-filled route into `unpack_into`'s SIMD
        // kernel, which takes an initialised slice; every other width
        // fills fresh capacity directly, instead of `vec![0; len]`
        // zeroing the whole output (16 KiB at a 4,096-entry section)
        // for `unpack_into` to overwrite slot for slot.
        if self.bits == 4 {
            let mut values = vec![0u32; self.len];
            self.unpack_into(&mut values);
            return values;
        }
        // Safe route (crate forbids unsafe): zero-filled buffer,
        // overwritten slot for slot by `unpack_uninit`.
        let mut values = vec![0u32; self.len];
        self.unpack_uninit(&mut values);
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An out-of-contract width must be named in release too, not only
    /// under debug assertions: `mask(0)` otherwise silently zeroes every
    /// extraction/insertion through it, and `locate` past 32 bits is
    /// arch-dependent (table-index panic on x86, silently wrong word
    /// from the arm64 division path). The full messages are pinned, as
    /// for the index checks below: the panics are outlined into shared
    /// cold helpers (`panic_bit_width` and friends) so the formatting
    /// setup stays out of the per-entry hot path, and a helper that
    /// named the wrong operation or dropped a value would otherwise
    /// pass a substring check.
    #[test]
    #[should_panic(expected = "packed-storage locate bit width 0 outside 1..=32")]
    fn locate_zero_bits_is_rejected() {
        locate(0, 0);
    }

    #[test]
    #[should_panic(expected = "packed-storage locate bit width 64 outside 1..=32")]
    fn locate_wide_bits_is_rejected() {
        locate(64, 3);
    }

    #[test]
    #[should_panic(expected = "packed-storage mask bit width 0 outside 1..=32")]
    fn mask_zero_bits_is_rejected() {
        mask(0);
    }

    #[test]
    #[should_panic(expected = "packed-storage mask bit width 33 outside 1..=32")]
    fn mask_wide_bits_is_rejected() {
        mask(33);
    }

    #[test]
    fn padded_words_never_split_entries() {
        let mut storage = PackedStorage::new(5, 13).unwrap();
        assert_eq!(storage.words().len(), 2);
        storage.set(11, 31).unwrap();
        storage.set(12, 7).unwrap();
        assert_eq!(storage.words(), &[31 << 55, 7]);
    }

    /// `write`/`write_at` mask the value to the entry width: a wider value
    /// truncates instead of overwriting the next entry or the padding bits
    /// above the last entry of a word (5-bit entries: index 11 ends at bit
    /// 60, bits 60..64 are padding, index 12 starts the next word).
    #[test]
    fn unchecked_writes_mask_value_to_entry_width() {
        let mut storage = PackedStorage::from_words(5, 13, vec![u64::MAX << 60, 7]).unwrap();
        assert_eq!(storage.write(11, u32::MAX), 0);
        assert_eq!(storage.read(11), 31);
        assert_eq!(storage.words(), &[(u64::MAX << 60) | (31 << 55), 7]);
        let slot = storage.slot_of(12);
        assert_eq!(storage.write_at(slot, u32::MAX), 7);
        assert_eq!(storage.read(12), 31);
        assert_eq!(storage.words()[1], 31);
        // At 32 bits the mask is the whole u32, so nothing truncates.
        let mut wide = PackedStorage::new(32, 2).unwrap();
        wide.write(1, u32::MAX);
        assert_eq!(wide.read(1), u32::MAX);
        assert_eq!(wide.read(0), 0);
    }

    /// A slot read and written at the position `slot_of` gave holds what
    /// `read`/`write` hold, and a word run steps exactly where `write` would.
    #[test]
    fn slots_and_word_runs_write_where_index_writes() {
        for bits in 1..=32u8 {
            let mut indexed = PackedStorage::new(bits, 4096).unwrap();
            let mut slotted = indexed.clone();
            let mask = (1u64 << bits) - 1;
            let mut rng = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(bits);
            let mut next = || {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                rng
            };
            for _ in 0..500 {
                let index = (next() % 4096) as usize;
                let value = ((next() >> 20) & mask) as u32;
                let slot = slotted.slot_of(index);
                assert_eq!(slotted.read_at(slot), slotted.read(index));
                assert_eq!(slotted.write_at(slot, value), indexed.write(index, value));
            }
            assert_eq!(indexed, slotted);
            if !slotted.fixed_shift(256) {
                continue;
            }
            // The top entry of a column at x = z = 15, then down it.
            let top = 0xfff;
            let value = ((next() >> 20) & mask) as u32;
            let mut run = slotted.word_run(top, 256, value);
            for step in 1..16 {
                assert_eq!(run.write_back(), indexed.write(top - step * 256, value));
            }
            assert_eq!(indexed, slotted);
        }
    }

    /// A slot computed at one width must not be used after a repack to
    /// another width: its shift then names a different entry. Rejected
    /// in release too, not only under debug assertions.
    #[test]
    #[should_panic]
    fn stale_slot_from_other_width_is_rejected() {
        let narrow = PackedStorage::new(4, 4096).unwrap();
        let slot = narrow.slot_of(100);
        let mut wide = PackedStorage::new(5, 4096).unwrap();
        wide.write_at(slot, 1);
    }

    /// Same width, different length: the slot's word/shift still land
    /// inside the shorter storage (its last word's padding), so only the
    /// recorded length rejects it.
    #[test]
    #[should_panic]
    fn stale_slot_from_other_length_is_rejected() {
        let long = PackedStorage::new(4, 4096).unwrap();
        // Entry 255 is past the short storage's 250 entries but inside
        // its last word's padding, so no bounds check catches it.
        let slot = long.slot_of(255);
        let mut short = PackedStorage::new(4, 250).unwrap();
        short.write_at(slot, 1);
    }

    /// Same width and length, different storage: the slot's word/shift
    /// land on a real entry of the other storage (two 4096-entry 4-bit
    /// sections are the common case), so only the recorded identity
    /// rejects it — otherwise the write silently lands in the wrong
    /// section and that block is encoded for the client. Rejected in
    /// release too, not only under debug assertions. The shape in the
    /// message is pinned (the identities in it are not known here):
    /// the panic is outlined into `panic_foreign_slot`, so a helper
    /// that swapped the slot's shape for the storage's would otherwise
    /// pass a bare substring check.
    #[test]
    #[should_panic(expected = "(4 bits / 4096 entries) used on storage")]
    fn slot_from_other_storage_same_shape_is_rejected() {
        let mut first = PackedStorage::new(4, 4096).unwrap();
        first.write(100, 7);
        let slot = first.slot_of(100);
        let mut second = PackedStorage::new(4, 4096).unwrap();
        second.write_at(slot, 9);
    }

    /// A clone holds the same entries but is a different storage, so a
    /// slot minted for the original must not write the clone; the clone
    /// still compares equal by value and its own slots work.
    #[test]
    #[should_panic(expected = "used on storage")]
    fn slot_from_original_is_rejected_on_clone() {
        let original = PackedStorage::new(4, 4096).unwrap();
        let slot = original.slot_of(100);
        let mut clone = original.clone();
        assert_eq!(clone, original);
        let own = clone.slot_of(100);
        assert_eq!(clone.read_at(own), 0);
        clone.write_at(slot, 9);
    }

    /// Moving a storage (as horizon-world's repack does when it installs
    /// the replacement section storage) keeps its identity, so a slot
    /// minted before the move still names its entry afterwards.
    #[test]
    fn slot_survives_storage_move() {
        let mut storage = PackedStorage::new(4, 4096).unwrap();
        storage.write(100, 7);
        let slot = storage.slot_of(100);
        let mut moved = storage;
        assert_eq!(moved.read_at(slot), 7);
        assert_eq!(moved.write_at(slot, 9), 7);
        assert_eq!(moved.read(100), 9);
    }

    /// A word run called past its first entry underflows its word index;
    /// the overrun is named instead of wrapping, in release too.
    #[test]
    #[should_panic]
    fn word_run_overrun_is_rejected() {
        let mut storage = PackedStorage::new(4, 4096).unwrap();
        let mut run = storage.word_run(256, 256, 1);
        run.write_back();
        run.write_back();
    }

    /// `write_back` no longer re-tests `step > 0` per write: it rests
    /// on `word_run`'s `fixed_shift` assert making the smallest legal
    /// stride exactly one word (`step == 1`), never zero. Pin that
    /// boundary at a power width (4 bits, stride 16) and a non-power
    /// width (5 bits, stride 12): one step back lands on entry 0 with
    /// the head's shift, and the next write is the overrun panic, not
    /// a rewrite of the same entry.
    #[test]
    #[should_panic(expected = "word run overran its first entry")]
    fn word_run_minimal_stride_steps_one_word_then_overruns() {
        for (bits, stride) in [(4u8, 16usize), (5, 12)] {
            let mut storage = PackedStorage::new(bits, 4096).unwrap();
            assert!(storage.fixed_shift(stride));
            storage.write(0, 3);
            storage.write(stride, 5);
            let mut run = storage.word_run(stride, stride, 7);
            assert_eq!(run.write_back(), 3, "bits {bits}");
            drop(run);
            assert_eq!(storage.read(0), 7, "bits {bits}");
            assert_eq!(storage.read(stride), 5, "bits {bits}");
        }
        // The overrun itself, at the minimal stride: entry 0 is the
        // first entry, so a second step back has nowhere to land.
        let mut storage = PackedStorage::new(4, 4096).unwrap();
        let mut run = storage.word_run(16, 16, 1);
        run.write_back();
        run.write_back();
    }

    /// An index in the last word's padding must not mint a slot: entry
    /// 255 of a 250-entry 4-bit storage lands in padding that `words()`
    /// exports, so a slot for it would silently write there. The full
    /// message is pinned, as in the width checks above: the panic is
    /// outlined into the shared `panic_index_out_of_bounds`, so a
    /// helper call naming the wrong operation would otherwise pass.
    #[test]
    #[should_panic(expected = "packed-storage slot index 255 out of bounds for length 250")]
    fn slot_of_padding_index_is_rejected() {
        let storage = PackedStorage::new(4, 250).unwrap();
        storage.slot_of(255);
    }

    /// An index in the last word's padding must not read or write
    /// either: entry 255 of a 250-entry 4-bit storage lands in padding
    /// that `words()` exports, so an unchecked access there would
    /// silently touch padding instead of an entry. Rejected in
    /// release too, not only under debug assertions, with the full
    /// message pinned as in `slot_of_padding_index_is_rejected`.
    #[test]
    #[should_panic(expected = "packed-storage read index 255 out of bounds for length 250")]
    fn read_padding_index_is_rejected() {
        let storage = PackedStorage::new(4, 250).unwrap();
        storage.read(255);
    }

    #[test]
    #[should_panic(expected = "packed-storage write index 255 out of bounds for length 250")]
    fn write_padding_index_is_rejected() {
        let mut storage = PackedStorage::new(4, 250).unwrap();
        storage.write(255, 1);
    }

    /// Constructing a run whose head is below one stride is legal when
    /// no write follows — horizon-world's column fill builds exactly
    /// that for a one-block fill at y = 0 — and writes nothing.
    #[test]
    fn empty_word_run_below_one_stride_constructs() {
        let mut storage = PackedStorage::new(4, 4096).unwrap();
        storage.write(0, 7);
        let run = storage.word_run(0, 256, 1);
        drop(run);
        assert_eq!(storage.read(0), 7);
        assert_eq!(storage.unpack().iter().filter(|&&v| v != 0).count(), 1);
    }

    /// A stride that moves the shift must not mint a run: at 4 bits
    /// (`per_word` 16) a stride of 20 truncates to a one-word step at the
    /// head's shift, so release writes would land on entries 20 apart in
    /// name only. Rejected at construction, in release too.
    #[test]
    #[should_panic]
    fn word_run_non_fixed_stride_is_rejected() {
        let mut storage = PackedStorage::new(4, 4096).unwrap();
        assert!(!storage.fixed_shift(20));
        storage.word_run(4095, 20, 1);
    }

    /// A zero stride keeps its shift trivially but never advances, so it
    /// must not mint a run either: `fixed_shift` reports it as not fixed
    /// (callers take their general per-entry path) and `word_run` over it
    /// is rejected at construction instead of rewriting one entry forever.
    #[test]
    #[should_panic(expected = "does not keep one shift")]
    fn word_run_zero_stride_is_rejected() {
        let mut storage = PackedStorage::new(4, 4096).unwrap();
        assert!(!storage.fixed_shift(0));
        storage.word_run(4095, 0, 1);
    }

    /// `fixed_shift` decides power-of-two `per_word` widths by mask
    /// and the rest by modulo, and `word_run` derives its step by
    /// shift at the former: both must agree with plain division at
    /// every width and stride, zero included, or a run would step
    /// over the wrong words while claiming one shift.
    #[test]
    fn fixed_shift_and_word_run_step_match_division_at_all_widths() {
        for bits in 1..=32u8 {
            let per_word = 64 / usize::from(bits);
            let mut storage = PackedStorage::new(bits, 4096).unwrap();
            for stride in 0..=512usize {
                assert_eq!(
                    storage.fixed_shift(stride),
                    stride != 0 && stride % per_word == 0,
                    "bits {bits} stride {stride}"
                );
            }
            // Minimal and column strides: the step is exactly the
            // division the shift replaces.
            for stride in [per_word, per_word * 2, 256] {
                if !storage.fixed_shift(stride) {
                    continue;
                }
                let run = storage.word_run(4095, stride, 1);
                assert_eq!(run.step, stride / per_word, "bits {bits} stride {stride}");
                drop(run);
            }
        }
    }

    /// A power-of-two stride at a non-power `per_word` width is
    /// answered without the modulo division: its only divisors are
    /// powers of two, so it is never fixed there — the 256-entry
    /// column stride at the grown-palette section widths (5-7 and
    /// 9-12 bits) included — while a non-power multiple of
    /// `per_word` still is, so the shortcut cannot turn a real run
    /// away. (The exhaustive test above pins the same answers
    /// against division at every width and stride; this pins the
    /// seam the shortcut decides.)
    #[test]
    fn fixed_shift_power_of_two_stride_is_never_fixed_at_non_power_per_word() {
        for bits in 1..=32u8 {
            let per_word = 64 / usize::from(bits);
            let storage = PackedStorage::new(bits, 4096).unwrap();
            for stride in [1usize, 2, 4, 8, 16, 32, 64, 128, 256, 512] {
                assert_eq!(
                    storage.fixed_shift(stride),
                    per_word.is_power_of_two() && stride % per_word == 0,
                    "bits {bits} stride {stride}"
                );
            }
            if !per_word.is_power_of_two() {
                // The smallest non-power multiples still keep one shift.
                assert!(storage.fixed_shift(per_word), "bits {bits}");
                assert!(storage.fixed_shift(per_word * 3), "bits {bits}");
                assert!(!storage.fixed_shift(256), "bits {bits}");
            }
        }
    }

    /// A word run masks its value once at construction, as `write` does:
    /// a too-wide value truncates to the entry instead of bleeding into
    /// the next entry, and the word's imported padding survives the
    /// write (5-bit entries: stride 12 is one word, head 12 steps back
    /// onto entry 0, bits 60..64 of its word are padding).
    #[test]
    fn word_run_masks_value_and_preserves_padding() {
        let mut storage =
            PackedStorage::from_words(5, 13, vec![(u64::MAX << 60) | 7, 0]).unwrap();
        let mut run = storage.word_run(12, 12, u32::MAX);
        assert_eq!(run.write_back(), 7);
        drop(run);
        assert_eq!(storage.read(0), 31);
        assert_eq!(storage.read(1), 0);
        assert_eq!(storage.words(), &[(u64::MAX << 60) | 31, 0]);
    }

    /// `write_back` flips exactly the entry bits that differ (the
    /// old entry and the pre-shifted value xored into the word), so
    /// pin both flip directions and the no-change case against a
    /// word whose neighbour entry and padding are all set: a flip
    /// that leaked outside the entry would clear them, and one that
    /// only set or only cleared bits would fail one direction.
    /// 5-bit entries: stride 12 is one word, head 12 steps back onto
    /// entry 0, entry 1 sits at bits 5..10, bits 60..64 are padding.
    #[test]
    fn word_run_write_back_flips_only_the_entry_bits() {
        let untouched = (u64::MAX << 60) | (31 << 5);
        let mut storage = PackedStorage::from_words(5, 13, vec![untouched, 0]).unwrap();
        for (value, expected_old) in [(31u32, 0u32), (0, 31), (0, 0), (u32::MAX, 0)] {
            let mut run = storage.word_run(12, 12, value);
            assert_eq!(run.write_back(), expected_old, "value {value}");
            drop(run);
            assert_eq!(storage.read(0), value & 31, "value {value}");
            assert_eq!(storage.read(1), 31, "value {value}");
            assert_eq!(
                storage.words(),
                &[untouched | u64::from(value & 31), 0],
                "value {value}"
            );
        }
    }

    /// A head past `len` must not mint a run either: entry 511 of a
    /// 250-entry 4-bit storage is one stride past entry 255, so stepping
    /// back from it would silently write that padding cell (and export
    /// it via `words()`) instead of an entry.
    #[test]
    #[should_panic]
    fn word_run_head_past_len_is_rejected() {
        let mut storage = PackedStorage::new(4, 250).unwrap();
        storage.word_run(511, 256, 1);
    }

    #[test]
    fn all_widths_survive_overwrites_and_unpack() {
        for bits in 1..=32 {
            let mut storage = PackedStorage::new(bits, 4096).unwrap();
            let mut expected = vec![0; 4096];
            for pass in 0..3 {
                for (i, item) in expected.iter_mut().enumerate() {
                    let value = ((i as u64 * 7 + pass) & storage.mask) as u32;
                    assert_eq!(storage.set(i, value).unwrap(), *item);
                    *item = value;
                }
                assert_eq!(storage.unpack(), expected);
            }
        }
    }

    /// The shared multiply-shift index equals division for every width at the
    /// sizes that use `PackedStorage`: 4,096-cell sections and 256-cell
    /// heightmaps. A storage past the table's exact bound keeps working
    /// through `locate`'s division fallback.
    #[test]
    fn multiply_shift_matches_division_at_section_and_heightmap_sizes() {
        for bits in 1..=32u8 {
            for len in [256usize, 4096] {
                let per = 64 / usize::from(bits);
                let mut storage = PackedStorage::new(bits, len).unwrap();
                let mask = storage.mask;
                for i in 0..len {
                    assert_eq!(
                        storage.slot(i),
                        (i / per, ((i % per) * usize::from(bits)) as u32),
                        "bits {bits} len {len} index {i}"
                    );
                    let value = (i as u64 & mask) as u32;
                    assert_eq!(storage.write(i, value), 0);
                    assert_eq!(storage.read(i), value);
                    assert_eq!(storage.get(i).unwrap(), value);
                }
            }
        }
        let mut wide = PackedStorage::new(1, MAGIC_LEN + 1).unwrap();
        wide.write(MAGIC_LEN, 1);
        assert_eq!(wide.read(MAGIC_LEN), 1);
        assert_eq!(wide.get(MAGIC_LEN).unwrap(), 1);
    }

    /// `locate` stays exact at every width, inside and past the table's
    /// bound: at 17-31 bits the multiply-shift product overflows u32
    /// inside `MAGIC_LEN` (31 bits from index 8192), so a storage of
    /// exactly `MAGIC_LEN` entries read and wrote the wrong word there,
    /// and past `MAGIC_LEN` the table alone names the wrong word — the
    /// division fallback must answer there instead. `paletted` calls
    /// `locate` directly, so its exactness cannot rest on a length flag
    /// only `PackedStorage` maintained.
    #[test]
    fn locate_exact_to_magic_len_at_wide_widths() {
        for bits in 1..=32u8 {
            let per = 64 / usize::from(bits);
            for i in (0..MAGIC_LEN).chain([MAGIC_LEN, MAGIC_LEN + 1, 3 * MAGIC_LEN + 7]) {
                assert_eq!(
                    locate(bits, i),
                    (i / per, ((i % per) * usize::from(bits)) as u32),
                    "bits {bits} index {i}"
                );
            }
        }
        for bits in [17u8, 22, 31] {
            let mut storage = PackedStorage::new(bits, MAGIC_LEN + 1).unwrap();
            for index in [8191, 8192, 12287, 12288, MAGIC_LEN - 1, MAGIC_LEN] {
                let value = (index as u64 & storage.mask) as u32;
                storage.write(index, value);
                assert_eq!(storage.read(index), value, "bits {bits} index {index}");
                assert_eq!(storage.get(index).unwrap(), value);
            }
        }
    }

    /// `MAGIC` is sized to the whole `u8` width index so the x86
    /// per-block table lookup needs no bounds check against a stored
    /// width whose range the compiler cannot see; shrinking it back to
    /// the valid widths would silently re-add that compare and panic
    /// branch to every non-power-width read/write. Entries past 32 are
    /// unreachable padding (`locate` asserts its width, construction
    /// validates the stored one), and the table-path widths — the
    /// 9-bit heightmap and grown-palette section widths, up to the
    /// largest non-power width — still locate, read and write exactly
    /// at the word and table boundaries.
    #[test]
    fn magic_table_is_sized_to_the_u8_width_index() {
        assert_eq!(MAGIC.len(), 256);
        assert!(MAGIC[33..].iter().all(|&entry| entry == (0, 0)));
        for bits in [3u8, 5, 9, 12, 31] {
            let per = 64 / usize::from(bits);
            let mut storage = PackedStorage::new(bits, MAGIC_LEN).unwrap();
            for index in [0, 1, per - 1, per, 4095, MAGIC_LEN - 1] {
                assert_eq!(
                    storage.slot(index),
                    (index / per, ((index % per) * usize::from(bits)) as u32),
                    "bits {bits} index {index}"
                );
                let value = (index as u64 & storage.mask) as u32;
                storage.write(index, value);
                assert_eq!(storage.read(index), value, "bits {bits} index {index}");
            }
        }
    }

    /// Power-of-two widths take the shift path on every arch (arm64
    /// included, where they previously paid a runtime division per
    /// entry) and at every index, past `MAGIC_LEN` included: the shift
    /// formula has no table bound, so `locate` and a resident storage
    /// must agree with division there, not only below the bound.
    #[test]
    fn power_of_two_widths_locate_exactly_past_magic_len() {
        for bits in [1u8, 2, 4, 8, 16, 32] {
            let per = 64 / usize::from(bits);
            for i in [
                0,
                1,
                per - 1,
                per,
                4095,
                MAGIC_LEN - 1,
                MAGIC_LEN,
                MAGIC_LEN + 1,
                3 * MAGIC_LEN + 7,
            ] {
                assert_eq!(
                    locate(bits, i),
                    (i / per, ((i % per) * usize::from(bits)) as u32),
                    "bits {bits} index {i}"
                );
            }
            let mut storage = PackedStorage::new(bits, MAGIC_LEN + 1).unwrap();
            for index in [0, 4095, MAGIC_LEN - 1, MAGIC_LEN] {
                let value = (index as u64 & storage.mask) as u32;
                storage.write(index, value);
                assert_eq!(storage.read(index), value, "bits {bits} index {index}");
                assert_eq!(storage.slot(index), locate(bits, index));
            }
        }
    }

    /// `slot` shifts by the `log_bits` cached at construction instead
    /// of recomputing `is_power_of_two`/`trailing_zeros` per access,
    /// so every constructor must cache the width's own log (the
    /// sentinel at non-power widths): a stale or default cache would
    /// shift power-width entries into the wrong word while `locate`
    /// stayed exact. Pin the cache at all three constructors and the
    /// entries it names, at word boundaries and past `MAGIC_LEN`.
    #[test]
    fn cached_log_bits_matches_width_at_every_constructor() {
        for bits in 1..=32u8 {
            let expected = if bits.is_power_of_two() {
                bits.trailing_zeros() as u8
            } else {
                NON_POWER_LOG_BITS
            };
            let per_word = 64 / usize::from(bits);
            let mut storage = PackedStorage::new(bits, MAGIC_LEN + 1).unwrap();
            let imported = PackedStorage::from_words(
                bits,
                MAGIC_LEN + 1,
                vec![0; (MAGIC_LEN + 1).div_ceil(per_word)],
            )
            .unwrap();
            assert_eq!(storage.log_bits, expected, "bits {bits} new");
            assert_eq!(imported.log_bits, expected, "bits {bits} from_words");
            assert_eq!(storage.clone().log_bits, expected, "bits {bits} clone");
            let value = storage.mask as u32;
            for index in [0, 1, per_word - 1, per_word, 4095, MAGIC_LEN - 1, MAGIC_LEN] {
                assert_eq!(
                    storage.slot(index),
                    (index / per_word, ((index % per_word) * usize::from(bits)) as u32),
                    "bits {bits} index {index}"
                );
                storage.write(index, value);
                assert_eq!(storage.read(index), value, "bits {bits} index {index}");
                storage.write(index, 0);
            }
        }
        // The cache rides in the struct's existing padding: growing
        // the storage would charge every resident section for it.
        #[cfg(target_pointer_width = "64")]
        assert!(std::mem::size_of::<PackedStorage>() <= 64);
    }

    /// `slot` shifts by the `word_shift` cached beside `log_bits`
    /// instead of recomputing `6 - log`, and both it and
    /// `locate_power_of_two` take the entry shift as the low six
    /// bits of `index << log` instead of masking with a derived
    /// per-word mask first, so every constructor must cache the
    /// width's own word shift (0 at non-power widths, where `slot`
    /// never reads it) and the masked shift must stay exact where
    /// a plain `index << log` would overflow: `locate` accepts any
    /// index, so the power widths are pinned against division at
    /// `usize::MAX` as well as at word boundaries and the tail
    /// entry of a storage whose last word is partial.
    #[test]
    fn cached_word_shift_and_masked_entry_shift_match_division() {
        for bits in 1..=32u8 {
            let expected = if bits.is_power_of_two() {
                6 - bits.trailing_zeros() as u8
            } else {
                0
            };
            let per_word = 64 / usize::from(bits);
            // 4095 entries: the last word is partial at every width
            // whose per-word count does not divide it.
            let mut storage = PackedStorage::new(bits, 4095).unwrap();
            let imported =
                PackedStorage::from_words(bits, 4095, vec![0; 4095usize.div_ceil(per_word)])
                    .unwrap();
            assert_eq!(storage.word_shift, expected, "bits {bits} new");
            assert_eq!(imported.word_shift, expected, "bits {bits} from_words");
            assert_eq!(storage.clone().word_shift, expected, "bits {bits} clone");
            let value = storage.mask as u32;
            for index in [0, 1, per_word - 1, per_word, 4094] {
                assert_eq!(
                    storage.slot(index),
                    (index / per_word, ((index % per_word) * usize::from(bits)) as u32),
                    "bits {bits} index {index}"
                );
                storage.write(index, value);
                assert_eq!(storage.read(index), value, "bits {bits} index {index}");
                storage.write(index, 0);
            }
        }
        for bits in [1u8, 2, 4, 8, 16, 32] {
            let per_word = 64 / usize::from(bits);
            for index in [0, 1, per_word - 1, per_word, usize::MAX - 1, usize::MAX] {
                assert_eq!(
                    locate(bits, index),
                    (
                        index / per_word,
                        ((index % per_word) * usize::from(bits)) as u32
                    ),
                    "bits {bits} index {index}"
                );
            }
        }
        // Both caches ride in the struct's existing padding.
        #[cfg(target_pointer_width = "64")]
        assert!(std::mem::size_of::<PackedStorage>() <= 64);
    }

    /// Construction derives the cached `(log_bits, word_shift)` pair
    /// in one pass and spells the mask out instead of calling
    /// `mask()` (whose range assert `per_word` already decided), so
    /// pin the pair's consistency and the mask field itself at every
    /// constructor and width: the sentinel pairs only with a zero
    /// word shift, a power width's shift is `6 - log`, and the mask
    /// is exactly the width's low bits — several tests above read
    /// expected values back out of `storage.mask`, so a mask field
    /// that drifted from the width would pass them vacuously while
    /// extraction/insertion silently truncated or bled entries.
    #[test]
    fn cached_shape_pair_and_mask_field_match_width_at_every_constructor() {
        for bits in 1..=32u8 {
            let expected_shape = if bits.is_power_of_two() {
                let log = bits.trailing_zeros() as u8;
                (log, 6 - log)
            } else {
                (NON_POWER_LOG_BITS, 0)
            };
            let per_word = 64 / usize::from(bits);
            let mut storage = PackedStorage::new(bits, 4096).unwrap();
            let imported =
                PackedStorage::from_words(bits, 4096, vec![0; 4096usize.div_ceil(per_word)])
                    .unwrap();
            for (label, candidate) in [
                ("new", &storage),
                ("from_words", &imported),
                ("clone", &storage.clone()),
            ] {
                assert_eq!(
                    (candidate.log_bits, candidate.word_shift),
                    expected_shape,
                    "bits {bits} {label}"
                );
                assert_eq!(candidate.mask, (1u64 << bits) - 1, "bits {bits} {label}");
                assert_eq!(candidate.mask, mask(bits), "bits {bits} {label}");
            }
            // The pinned mask is the one entry surgery uses: the
            // widest value round-trips at the last entry without
            // touching its neighbour.
            let widest = storage.mask as u32;
            storage.write(4095, widest);
            assert_eq!(storage.read(4095), widest, "bits {bits}");
            assert_eq!(storage.read(4094), 0, "bits {bits}");
        }
    }

    /// Construction reads its whole shape from the compile-time
    /// [`SHAPE`] table instead of dividing `64 / bits` and re-deriving
    /// the power-of-two logs, and counts words by shift/table instead
    /// of `div_ceil`, so pin the table itself, the cached
    /// `per_word`/`per_word_log` at every constructor, and the word
    /// count at every seam of the three `word_count` arms: the
    /// table arm's exact bound (a non-power width at lengths whose
    /// ceiling numerator crosses `MAGIC_LEN`), the division fallback
    /// past it, and lengths near `usize::MAX` on both the shift arm
    /// (where `(len + per_word - 1) >> log` would overflow) and the
    /// division arm — a wrong count there would mis-size the
    /// allocation or accept a saved word array of the wrong length.
    #[test]
    fn shape_table_and_word_count_match_division_at_every_seam() {
        assert_eq!(SHAPE.len(), 33);
        assert_eq!(SHAPE[0], (0, NON_POWER_LOG_BITS, 0, NON_POWER_PER_WORD_LOG));
        for bits in 1..=32u8 {
            let per_word = 64 / usize::from(bits);
            let expected_log = if per_word.is_power_of_two() {
                per_word.trailing_zeros() as u8
            } else {
                NON_POWER_PER_WORD_LOG
            };
            assert_eq!(SHAPE[usize::from(bits)].0, per_word as u8, "bits {bits}");
            assert_eq!(SHAPE[usize::from(bits)].3, expected_log, "bits {bits}");
            let storage = PackedStorage::new(bits, 4096).unwrap();
            let imported =
                PackedStorage::from_words(bits, 4096, vec![0; 4096usize.div_ceil(per_word)])
                    .unwrap();
            for (label, candidate) in [
                ("new", &storage),
                ("from_words", &imported),
                ("clone", &storage.clone()),
            ] {
                assert_eq!(candidate.per_word, per_word, "bits {bits} {label}");
                assert_eq!(candidate.per_word_log, expected_log, "bits {bits} {label}");
            }
            for len in [
                0usize,
                1,
                per_word - 1,
                per_word,
                per_word + 1,
                255,
                256,
                4095,
                4096,
                MAGIC_LEN - per_word,
                MAGIC_LEN - per_word + 1,
                MAGIC_LEN - 1,
                MAGIC_LEN,
                MAGIC_LEN + 1,
                3 * MAGIC_LEN + 7,
            ] {
                assert_eq!(
                    word_count(bits, per_word, expected_log, len),
                    len.div_ceil(per_word),
                    "bits {bits} len {len}"
                );
            }
        }
        // The shift arm at the top of the range: 32 bits (per_word 2)
        // and 13 bits (per_word 4, a non-power width) must report the
        // exact ceiling in the allocation error, not an overflowed
        // count; the division arm (5 bits, per_word 12) likewise.
        for bits in [32u8, 13, 5] {
            let per_word = 64 / usize::from(bits);
            assert_eq!(
                PackedStorage::new(bits, usize::MAX),
                Err(StorageError::AllocationFailed {
                    words: usize::MAX.div_ceil(per_word)
                }),
                "bits {bits}"
            );
            assert_eq!(
                word_count(bits, per_word, SHAPE[usize::from(bits)].3, usize::MAX - 1),
                (usize::MAX - 1).div_ceil(per_word),
                "bits {bits}"
            );
        }
        // Both caches still ride in the struct's existing padding.
        #[cfg(target_pointer_width = "64")]
        assert!(std::mem::size_of::<PackedStorage>() <= 64);
    }

    /// `fill`'s doubling writes the value into every entry at every
    /// width (including widths that do not divide 64, where the last
    /// doubling step must still reach the final partial slot), and a
    /// too-wide value is rejected without mutating the words.
    #[test]
    fn fill_covers_every_entry_at_all_widths() {
        for bits in 1..=32u8 {
            let mask = (1u64 << bits) - 1;
            for value in [0, 1, (mask / 2 + 1) as u32, mask as u32] {
                let mut storage = PackedStorage::new(bits, 4096).unwrap();
                storage.fill(value).unwrap();
                assert!(
                    storage.unpack().iter().all(|&v| v == value),
                    "bits {bits} value {value}"
                );
            }
            if bits < 32 {
                let mut storage = PackedStorage::new(bits, 13).unwrap();
                storage.fill(1).unwrap();
                let unchanged = storage.clone();
                assert!(storage.fill((mask + 1) as u32).is_err());
                assert_eq!(storage, unchanged);
            }
        }
    }

    /// A too-wide value's error must name the width it did not fit, not
    /// just the value: callers surface it in logs (chunk loading wraps
    /// it in an io error), where "value 32 does not fit" alone cannot
    /// tell a 5-bit section from any other width. Both checked paths
    /// (`set` and `fill`) report it, and neither mutates the words.
    #[test]
    fn value_too_large_error_names_the_bit_width() {
        let mut storage = PackedStorage::new(5, 13).unwrap();
        storage.set(0, 31).unwrap();
        let unchanged = storage.clone();
        let expected = StorageError::ValueTooLarge {
            value: 32,
            bits: 5,
        };
        assert_eq!(storage.set(0, 32), Err(expected.clone()));
        assert_eq!(storage.fill(32), Err(expected.clone()));
        assert_eq!(
            expected.to_string(),
            "value 32 does not fit 5-bit packed storage"
        );
        assert_eq!(storage, unchanged);
        // The same value fits a wider storage, so the width in the
        // error is the storage's, not a property of the value.
        let mut wider = PackedStorage::new(6, 13).unwrap();
        assert_eq!(wider.set(0, 32).unwrap(), 0);
    }

    #[test]
    fn imported_padding_is_preserved_and_invalid_writes_are_atomic() {
        let mut storage = PackedStorage::from_words(5, 1, vec![u64::MAX]).unwrap();
        assert_eq!(storage.set(0, 0).unwrap(), 31);
        assert_eq!(storage.words(), &[u64::MAX << 5]);
        let unchanged = storage.clone();
        assert!(storage.set(1, 0).is_err());
        assert!(storage.set(0, 32).is_err());
        assert_eq!(storage, unchanged);
        assert!(PackedStorage::new(0, 1).is_err());
        assert!(PackedStorage::new(33, 1).is_err());
        assert!(PackedStorage::from_words(5, 13, vec![0]).is_err());
        assert!(PackedStorage::new(1, 0).unwrap().unpack().is_empty());
        assert!(PackedStorage::new(1, 0).unwrap().is_empty());
        assert_eq!(storage.len(), 1);
        assert!(!storage.is_empty());
        // Checked construction reports an impossible allocation instead of
        // panicking or aborting inside `vec!`.
        assert!(matches!(
            PackedStorage::new(32, usize::MAX),
            Err(StorageError::AllocationFailed { .. })
        ));
    }

    /// `new` constructs directly (no `from_words` revalidation), so pin
    /// what that route guaranteed: at every width and tail shape the
    /// words are exactly the zero words `from_words` would import, the
    /// entry count and width survive, and the checked errors still
    /// name the offending width and word count.
    #[test]
    fn new_matches_imported_zero_words_at_all_widths() {
        for bits in 1..=32u8 {
            let per_word = 64 / usize::from(bits);
            for len in [0usize, 1, 13, 255, 256, 4095, 4096] {
                let storage = PackedStorage::new(bits, len).unwrap();
                let words = len.div_ceil(per_word);
                assert_eq!(storage.bits(), bits, "bits {bits} len {len}");
                assert_eq!(storage.len(), len, "bits {bits} len {len}");
                assert_eq!(
                    storage.words(),
                    vec![0u64; words].as_slice(),
                    "bits {bits} len {len}"
                );
                assert_eq!(
                    storage,
                    PackedStorage::from_words(bits, len, vec![0u64; words]).unwrap(),
                    "bits {bits} len {len}"
                );
                assert!(
                    storage.unpack().iter().all(|&v| v == 0),
                    "bits {bits} len {len}"
                );
            }
        }
        assert_eq!(PackedStorage::new(0, 4096), Err(StorageError::InvalidBits(0)));
        assert_eq!(
            PackedStorage::new(33, 4096),
            Err(StorageError::InvalidBits(33))
        );
        assert_eq!(
            PackedStorage::new(32, usize::MAX),
            Err(StorageError::AllocationFailed {
                words: usize::MAX.div_ceil(2)
            })
        );
    }

    /// Equality is over entries, not raw words: imported padding (the
    /// high bits of each 5-bit word and the unused tail slots of the
    /// last) is retained for re-saving via `words()`, but a loaded
    /// storage holding the same entries as a freshly packed one must
    /// compare equal to it, and a differing entry must not.
    #[test]
    fn equality_ignores_imported_padding_but_not_entries() {
        let loaded = PackedStorage::from_words(5, 13, vec![u64::MAX, u64::MAX]).unwrap();
        let mut packed = PackedStorage::new(5, 13).unwrap();
        for index in 0..13 {
            packed.set(index, 31).unwrap();
        }
        assert_ne!(loaded.words(), packed.words());
        assert_eq!(loaded, packed);
        packed.set(12, 30).unwrap();
        assert_ne!(loaded, packed);
        // Width is part of the persisted form, so it still distinguishes
        // storages whose entries happen to match.
        assert_ne!(
            PackedStorage::new(4, 13).unwrap(),
            PackedStorage::new(5, 13).unwrap()
        );
        assert_eq!(
            PackedStorage::new(5, 0).unwrap(),
            PackedStorage::from_words(5, 0, vec![]).unwrap()
        );
    }

    /// Equality splits the last word off the full words (raw slice
    /// equality at widths dividing 64, one constant mask otherwise),
    /// so pin every seam of that split: a width dividing 64 whose
    /// only difference is the last word's unused tail slots, the same
    /// width at an exact word multiple (the last word is full, so its
    /// top entry counts), a masked width differing only in full-word
    /// padding, and a single-word storage (no full words at all).
    #[test]
    fn equality_last_word_split_ignores_only_padding() {
        // 4 bits, 250 entries: 15 full words plus a last word holding
        // 10 entries; bits 40..64 of it are unused tail slots.
        let mut packed = PackedStorage::new(4, 250).unwrap();
        packed.set(249, 9).unwrap();
        let mut loaded = packed.clone();
        loaded.words[15] |= u64::MAX << 40;
        assert_ne!(loaded.words(), packed.words());
        assert_eq!(loaded, packed);
        loaded.set(249, 8).unwrap();
        assert_ne!(loaded, packed);
        // A differing entry in a full word is not padding either.
        let mut other = packed.clone();
        other.set(0, 1).unwrap();
        assert_ne!(other, packed);

        // 4 bits, 256 entries: the last word is full, so flipping its
        // top entry (bits 60..64) must compare unequal, not be masked
        // away as tail padding.
        let exact = PackedStorage::new(4, 256).unwrap();
        let mut top = exact.clone();
        top.set(255, 1).unwrap();
        assert_ne!(top, exact);
        assert_eq!(exact.clone(), exact);

        // 5 bits, 25 entries: two full words (12 entries each, bits
        // 60..64 padding) plus a one-entry last word. Padding in a
        // full word and tail slots in the last are both ignored; an
        // entry in either is not.
        let mut packed = PackedStorage::new(5, 25).unwrap();
        packed.set(24, 31).unwrap();
        let mut loaded = packed.clone();
        loaded.words[0] |= u64::MAX << 60;
        loaded.words[2] |= u64::MAX << 5;
        assert_eq!(loaded, packed);
        loaded.set(11, 1).unwrap();
        assert_ne!(loaded, packed);

        // One word total: the split leaves no full words, and only
        // the entry bits of that word decide.
        let single = PackedStorage::from_words(5, 1, vec![u64::MAX]).unwrap();
        let mut entry = PackedStorage::new(5, 1).unwrap();
        entry.set(0, 31).unwrap();
        assert_eq!(single, entry);
        entry.set(0, 30).unwrap();
        assert_ne!(single, entry);
    }

    /// Equality decides the split-off last word before scanning the
    /// full words, so pin that order at section size for every width:
    /// a difference only in the last entry is unequal, padding above
    /// the last word's entries is still ignored, and a difference
    /// only in the first entry is still found by the full-word scan
    /// that runs when the last word matches.
    #[test]
    fn equality_last_word_first_at_all_widths() {
        for bits in 1..=32u8 {
            let per_word = 64 / usize::from(bits);
            let len = 4096usize;
            let mut packed = PackedStorage::new(bits, len).unwrap();
            packed.set(len - 1, 1).unwrap();
            // Padding above the last word's entries, all set.
            let entries = len - (packed.words.len() - 1) * per_word;
            let valid_bits = entries * usize::from(bits);
            let mut loaded = packed.clone();
            if valid_bits < 64 {
                let last = loaded.words.len() - 1;
                loaded.words[last] |= u64::MAX << valid_bits;
                assert_ne!(loaded.words(), packed.words(), "bits {bits}");
            }
            assert_eq!(loaded, packed, "bits {bits}");
            loaded.set(len - 1, 0).unwrap();
            assert_ne!(loaded, packed, "bits {bits}");
            let mut first = packed.clone();
            first.set(0, 1).unwrap();
            assert_ne!(first, packed, "bits {bits}");
            assert_eq!(packed.clone(), packed, "bits {bits}");
        }
    }

    /// Identities are never reused: the last two ids are handed out in
    /// order, and exhaustion panics rather than wrapping onto an id a
    /// stale slot might still carry.
    #[test]
    fn storage_ids_do_not_wrap() {
        let counter = std::sync::atomic::AtomicU64::new(u64::MAX - 1);
        assert_eq!(next_storage_id(&counter), u64::MAX - 1);
        assert_eq!(next_storage_id(&counter), u64::MAX);
    }

    #[test]
    #[should_panic(expected = "identity exhausted")]
    fn storage_id_exhaustion_is_rejected() {
        // `u64::MAX` itself is handed out (see above); the construction
        // after it is the one that must panic rather than wrap to an id
        // a stale slot might still carry.
        let counter = std::sync::atomic::AtomicU64::new(u64::MAX);
        assert_eq!(next_storage_id(&counter), u64::MAX);
        next_storage_id(&counter);
    }

    /// A reserved block is consecutive and advances the counter past
    /// the whole block, so the next thread's block cannot overlap it;
    /// a block reaching past `u64::MAX` truncates to the ids that
    /// remain and leaves the counter at the exhausted sentinel.
    #[test]
    fn storage_id_blocks_reserve_consecutive_ids_and_truncate_at_max() {
        let counter = std::sync::atomic::AtomicU64::new(1);
        assert_eq!(reserve_storage_ids(&counter, 4), (1, 4));
        assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), 5);
        assert_eq!(reserve_storage_ids(&counter, 4), (5, 4));
        let counter = std::sync::atomic::AtomicU64::new(u64::MAX - 2);
        assert_eq!(reserve_storage_ids(&counter, STORAGE_ID_BLOCK), (u64::MAX - 2, 3));
        assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[test]
    #[should_panic(expected = "identity exhausted")]
    fn storage_id_block_after_exhaustion_is_rejected() {
        // The truncated block still hands out `u64::MAX` itself; the
        // reservation after it panics rather than wrapping onto ids a
        // stale slot might still carry.
        let counter = std::sync::atomic::AtomicU64::new(u64::MAX);
        assert_eq!(reserve_storage_ids(&counter, STORAGE_ID_BLOCK), (u64::MAX, 1));
        reserve_storage_ids(&counter, STORAGE_ID_BLOCK);
    }

    /// Identities one thread mints strictly increase, across reserve
    /// refills included: a refill starts past every block reserved
    /// before it (this thread's previous block and any other
    /// thread's), so no refill can reissue an id this thread held.
    #[test]
    fn fresh_storage_ids_increase_across_reserve_refills() {
        let mut previous = fresh_storage_id();
        for _ in 0..STORAGE_ID_BLOCK * 2 {
            let id = fresh_storage_id();
            assert!(id > previous, "id {id} after {previous}");
            previous = id;
        }
    }

    /// Blocks reserved concurrently are disjoint: threads minting
    /// past several refills each never receive an id another thread
    /// received, which is the whole of what `check_slot` rests on.
    #[test]
    fn fresh_storage_ids_are_unique_across_threads() {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| (0..3000).map(|_| fresh_storage_id()).collect::<Vec<_>>())
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        for handle in handles {
            for id in handle.join().unwrap() {
                assert!(seen.insert(id), "id {id} issued twice");
            }
        }
        assert_eq!(seen.len(), 8 * 3000);
    }

    fn baseline_unpack_into(storage: &PackedStorage, out: &mut [u32]) {
        let mut i = 0;
        for &word in &storage.words {
            for slot in 0..storage.per_word.min(storage.len - i) {
                out[i] = ((word >> (slot * usize::from(storage.bits))) & storage.mask) as u32;
                i += 1;
            }
        }
    }

    #[test]
    fn unpack_into_matches_baseline_across_all_widths_and_tail_lengths() {
        for bits in 1..=32u8 {
            for len in [0usize, 1, 7, 13, 64, 256, 4095, 4096] {
                let mut storage = PackedStorage::new(bits, len).unwrap();
                for i in 0..len {
                    let value = ((i as u64 * 17 + u64::from(bits)) & storage.mask) as u32;
                    storage.write(i, value);
                }
                let mut expected = vec![u32::MAX; len + 3];
                let mut actual = vec![u32::MAX; len + 3];
                baseline_unpack_into(&storage, &mut expected);
                storage.unpack_into(&mut actual);
                assert_eq!(actual, expected, "bits={bits} len={len}");
                assert_eq!(storage.unpack(), expected[..len]);
            }
        }
    }

    /// The 4-bit arm of `unpack_into` is horizon-simd's mapped kernel
    /// under the identity map, not `unpack_fixed`: pin it against the
    /// per-entry `read` path at a section size with a tail word
    /// (4,095 entries = 255 full words + 15), imported words whose
    /// nibbles cover the whole identity map, and output slots past
    /// `len` left untouched.
    #[test]
    fn unpack_into_4bit_kernel_matches_entry_reads() {
        for len in [13usize, 4095, 4096] {
            let words: Vec<u64> = (0..len.div_ceil(16))
                .map(|w| {
                    let mut word = 0u64;
                    for slot in 0..16 {
                        word |= (((w + slot) % 16) as u64) << (slot * 4);
                    }
                    word
                })
                .collect();
            let storage = PackedStorage::from_words(4, len, words).unwrap();
            let mut out = vec![u32::MAX; len + 3];
            storage.unpack_into(&mut out);
            for i in 0..len {
                assert_eq!(out[i], storage.read(i), "len {len} index {i}");
            }
            assert_eq!(&out[len..], &[u32::MAX; 3], "len {len}");
        }
    }

    /// 13/14-bit storages take the specialised `unpack_fixed::<_, 4>`
    /// arm (the same 4 entries per word as 15/16), not the generic
    /// runtime-shift arm: pin it against imported words whose padding
    /// bits above the entries are all set — the baseline test's
    /// zero padding cannot catch padding leaking into an entry — at
    /// lengths with a tail word, with output slots past `len` left
    /// untouched.
    #[test]
    fn unpack_into_13_14bit_ignores_imported_padding() {
        for bits in [13u8, 14] {
            let mask = (1u64 << bits) - 1;
            for len in [1usize, 5, 13, 4095] {
                let expected: Vec<u32> = (0..len)
                    .map(|i| ((i as u64 * 37 + 11) & mask) as u32)
                    .collect();
                // Padding above the 4 entries of each word, all set.
                let mut words = vec![u64::MAX << (u32::from(bits) * 4); len.div_ceil(4)];
                for (i, &value) in expected.iter().enumerate() {
                    words[i / 4] |= u64::from(value) << ((i % 4) * usize::from(bits));
                }
                let storage = PackedStorage::from_words(bits, len, words).unwrap();
                let mut out = vec![u32::MAX; len + 3];
                storage.unpack_into(&mut out);
                assert_eq!(&out[..len], expected.as_slice(), "bits {bits} len {len}");
                assert_eq!(&out[len..], &[u32::MAX; 3], "bits {bits} len {len}");
                assert_eq!(storage.unpack(), expected, "bits {bits} len {len}");
            }
        }
    }

    /// 17-31-bit storages take the specialised `unpack_fixed` arms
    /// (3 entries per word at 17-21 bits, 2 at 22-31), not the generic
    /// runtime-shift arm: pin every one against imported words whose
    /// padding bits above the entries are all set — the baseline
    /// test's zero padding cannot catch padding leaking into an
    /// entry, and a wrong per-word count in an arm would misplace
    /// every entry after the first word — at lengths with a tail
    /// word, with output slots past `len` left untouched. Values
    /// span the full entry width, top bit included.
    #[test]
    fn unpack_into_17_to_31bit_ignores_imported_padding() {
        for bits in 17..=31u8 {
            let per_word = 64 / usize::from(bits);
            let mask = (1u64 << bits) - 1;
            for len in [1usize, 5, 13, 4095] {
                let expected: Vec<u32> = (0..len)
                    .map(|i| ((i as u64 * 0x9e37_79b9 + 11) & mask) as u32)
                    .collect();
                // Padding above the entries of each word, all set.
                let mut words =
                    vec![u64::MAX << (usize::from(bits) * per_word); len.div_ceil(per_word)];
                for (i, &value) in expected.iter().enumerate() {
                    words[i / per_word] |=
                        u64::from(value) << ((i % per_word) * usize::from(bits));
                }
                let storage = PackedStorage::from_words(bits, len, words).unwrap();
                let mut out = vec![u32::MAX; len + 3];
                storage.unpack_into(&mut out);
                assert_eq!(&out[..len], expected.as_slice(), "bits {bits} len {len}");
                assert_eq!(&out[len..], &[u32::MAX; 3], "bits {bits} len {len}");
                assert_eq!(storage.unpack(), expected, "bits {bits} len {len}");
            }
        }
    }

    /// `unpack` fills uninitialised capacity at every width but 4
    /// (whose SIMD kernel takes an initialised slice, so it keeps the
    /// zero-filled route), so pin that every slot comes back written:
    /// imported words with every bit set make each entry the width's
    /// widest value — a slot the uninitialised path skipped would not
    /// reliably hold it, and the zero-filled route's zeros would fail
    /// outright — at empty, tail and exact-multiple lengths, and a
    /// patterned import matches the per-entry `read` path at a tail
    /// length, 4 bits included, so the two routes cannot diverge.
    #[test]
    fn unpack_writes_every_slot_at_all_widths() {
        for bits in 1..=32u8 {
            let per_word = 64 / usize::from(bits);
            let widest = ((1u64 << bits) - 1) as u32;
            for len in [0usize, 1, 13, 255, 256, 4095, 4096] {
                let storage =
                    PackedStorage::from_words(bits, len, vec![u64::MAX; len.div_ceil(per_word)])
                        .unwrap();
                assert_eq!(storage.unpack(), vec![widest; len], "bits {bits} len {len}");
            }
            let len = 4095usize;
            let words: Vec<u64> = (0..len.div_ceil(per_word))
                .map(|w| (w as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xa5a5_5a5a_1234_5678)
                .collect();
            let storage = PackedStorage::from_words(bits, len, words).unwrap();
            let unpacked = storage.unpack();
            assert_eq!(unpacked.len(), len, "bits {bits}");
            for (i, &value) in unpacked.iter().enumerate() {
                assert_eq!(value, storage.read(i), "bits {bits} index {i}");
            }
        }
    }

    #[test]
    // cargo test --release -p horizon-core --lib storage::tests::benchmark_unpack -- --ignored --nocapture
    #[ignore = "microbenchmark; run with --ignored --nocapture"]
    fn benchmark_unpack() {
        use std::hint::black_box;
        use std::time::Instant;

        const ROUNDS: u32 = 31;
        const ITERS: usize = 2000;
        for bits in [4u8, 5, 6, 8, 9, 15] {
            let mut storage = PackedStorage::new(bits, 4096).unwrap();
            let mut rng = 0x517c_c1b7_2722_0a95u64 ^ u64::from(bits);
            for i in 0..4096 {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                storage.write(i, (rng & storage.mask) as u32);
            }
            let mut out = [0u32; 4096];
            let mut times = [Vec::new(), Vec::new()];
            for round in 0..ROUNDS {
                for optimized in [round % 2 == 0, round % 2 != 0] {
                    let started = Instant::now();
                    for _ in 0..ITERS {
                        if optimized {
                            black_box(&storage).unpack_into(black_box(&mut out));
                        } else {
                            baseline_unpack_into(black_box(&storage), black_box(&mut out));
                        }
                        black_box(out[4095]);
                    }
                    if round > 0 {
                        times[usize::from(optimized)]
                            .push(started.elapsed().as_secs_f64() * 1e9 / ITERS as f64);
                    }
                }
            }
            for v in &mut times {
                v.sort_by(f64::total_cmp);
            }
            let median = |v: &[f64]| v[v.len() / 2];
            println!(
                "unpack_into {bits:2}-bit (4096): baseline {:8.1} ns/op  optimized {:8.1} ns/op  speedup {:5.2}x",
                median(&times[0]),
                median(&times[1]),
                median(&times[0]) / median(&times[1])
            );
        }
    }
}

//! Resident `PalettedContainer` of Java Edition 26.3: single-value, linear and
//! hash-map palettes with vanilla's bit-width thresholds, and the global
//! palette beyond them, over `SimpleBitStorage` words (values never span
//! longs). One container type serves blocks (16^3 entries) and biomes (4^3).
//!
//! Growth follows `PalettedContainer.onResize`: a full palette asks for one
//! more bit, the new configuration is built by re-adding the distinct values
//! in index order, and the value that did not fit is added last. Palettes
//! never shrink while resident; `pack` writes the canonical saved form.
//!
//! Bedrock status (honest, not a fully-live claim): the Bedrock server's
//! subchunk encoder (`src/worldgen.rs` `paletted_storage_into`, the production
//! caller for block and biome storages in overworld/nether/end chunk payloads)
//! builds a resident [`PalettedContainer`] per 4096-entry storage and takes its
//! palette and per-entry indices from
//! [`PalettedContainer::canonical_palette_ids`], with [`ceil_log2`] as the
//! bit-width authority. Bedrock values are full `i32` block hashes, so that
//! caller uses `Strategy::blocks(32)`: past 256 distinct values the global
//! palette must hold all 32 bits, where Java's 15/16-bit global width would
//! truncate a hash. What stays Bedrock-local there is only the wire
//! harmonization Java does not have — the allowed-width clamp
//! (1/2/3/4/5/6/8/16), the `(bits << 1) | 1` header and 32-bit little-endian
//! words — so the emitted bytes are the ones the previous local palette
//! builder emitted (first-occurrence palette order either way). Remaining
//! seams, queued as defects: resident chunk storage is still
//! `ChunkData.blocks: Vec<i32>` (the container is built per encode, not held
//! per section), `horizon-world`'s chunk code still carries its own
//! Tag-based container, and the Java wire/NBT surfaces (`to_wire`,
//! `from_wire`, `pack_nbt`) still have no Bedrock caller. Not phone-proven.
//!
//! Visibility is compile-enforced to that caller set (grep over `src/` +
//! `crates/`): the only `pub` surfaces are
//! `PalettedContainer::from_values`,
//! `PalettedContainer::canonical_palette_ids`, `Strategy::blocks` and
//! `ceil_log2`, plus the `PalettedContainer` / `Strategy` types they
//! name — the surfaces with a Bedrock production caller. The Java
//! wire/NBT and resident-edit surfaces with no Bedrock production
//! caller — `Strategy::biomes` / `Strategy::entries` /
//! `Strategy::wire_has_palette`, `PalettedContainer::new` /
//! `PalettedContainer::strategy` / `PalettedContainer::bits` /
//! `PalettedContainer::get` / `PalettedContainer::set` /
//! `PalettedContainer::from_wire` / `PalettedContainer::to_wire` /
//! `PalettedContainer::pack` / `PalettedContainer::from_packed`, and
//! `Packed` (with its fields) / `PaletteError` as their return types —
//! are `pub(crate)` in production and public only under
//! `test`/`test-support` (compile-enforced; the `paletted_fixture`
//! example, their only external caller, requires the `test-support`
//! feature). Everything else formerly `pub` — `Kind`, `Strategy`'s
//! fields, `storage_len`, `SavedPaletteBudget` / `SavedPaletteStats`,
//! and the container's `stamp` / `palette` / `palette_len` /
//! `is_global` / `get_run` / `uniform` / `same_storage` /
//! `is_uniform` / `unpack` / `unpack_ids*` / `pack_nbt` /
//! `maybe_has` / `has` / `heap_bytes` — is `pub(crate)`, with
//! `allow(dead_code)` where only tests call it (or, for `stamp` and
//! `palette`, nothing yet).

use crate::fast_hash::FxHashMap;
use crate::nbt::Tag;
use crate::storage::{locate, mask};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `Strategy.createForBlockStates`: 4096 entries, linear palettes up to 4
    /// bits and hash-map palettes from 5 to 8.
    Blocks,
    /// `Strategy.createForBiomes`: 64 entries, linear palettes up to 3 bits.
    Biomes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strategy {
    pub(crate) kind: Kind,
    /// `ceillog2` of the registry size: the width of the global palette.
    pub(crate) global_bits: u8,
}
/// `getConfigurationForBitCount`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Config {
    Single,
    /// Palette of up to `1 << bits` entries, stored in `bits` bits.
    List(u8),
    Global,
}
impl Strategy {
    pub const fn blocks(global_bits: u8) -> Self {
        // Values are `u32` and the word locate/mask arithmetic only
        // covers up to 32 bits: a wider global width would silently
        // truncate values or panic deep inside a read, so reject it
        // where the strategy is made. The width must also lie past
        // the list range (blocks >8, biomes >3): `to_wire` emits it
        // as the leading byte, so a global width inside that range
        // would re-read as a list palette and a global container
        // could not round-trip. Java's widths are 15/16 (blocks)
        // and ~7 (biomes); the Bedrock caller uses 32.
        assert!(
            global_bits >= 9 && global_bits <= 32,
            "blocks global_bits must be in 9..=32"
        );
        Self {
            kind: Kind::Blocks,
            global_bits,
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub const fn biomes(global_bits: u8) -> Self {
        Self::biomes_impl(global_bits)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) const fn biomes(global_bits: u8) -> Self {
        Self::biomes_impl(global_bits)
    }
    const fn biomes_impl(global_bits: u8) -> Self {
        assert!(
            global_bits >= 4 && global_bits <= 32,
            "biomes global_bits must be in 4..=32"
        );
        Self {
            kind: Kind::Biomes,
            global_bits,
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub const fn entries(self) -> usize {
        self.entries_impl()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) const fn entries(self) -> usize {
        self.entries_impl()
    }
    const fn entries_impl(self) -> usize {
        match self.kind {
            Kind::Blocks => 4096,
            Kind::Biomes => 64,
        }
    }
    fn config(self, bits: u8) -> Config {
        match (self.kind, bits) {
            (_, 0) => Config::Single,
            (Kind::Blocks, 1..=4) => Config::List(4),
            (Kind::Blocks, 5..=8) => Config::List(bits),
            (Kind::Biomes, 1..=3) => Config::List(bits),
            _ => Config::Global,
        }
    }
    /// Reject a struct literal that bypassed the constructors' check, at
    /// container construction rather than only on a later resize to the
    /// global palette (where the invalid width would first be read).
    fn validate(self) {
        let range = match self.kind {
            Kind::Blocks => 9..=32,
            Kind::Biomes => 4..=32,
        };
        assert!(
            range.contains(&self.global_bits),
            "global_bits must lie past the list range and within 32 bits"
        );
    }
    /// Whether a container written with leading byte `bits` lists its palette
    /// (all but the global one).
    #[cfg(any(test, feature = "test-support"))]
    pub fn wire_has_palette(self, bits: u8) -> bool {
        self.wire_has_palette_impl(bits)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn wire_has_palette(self, bits: u8) -> bool {
        self.wire_has_palette_impl(bits)
    }
    fn wire_has_palette_impl(self, bits: u8) -> bool {
        self.config(bits) != Config::Global
    }
    /// Bits of the storage a configuration keeps in memory.
    fn storage_bits(self, config: Config) -> u8 {
        match config {
            Config::Single => 0,
            Config::List(bits) => bits,
            // Fields are `pub(crate)`, so a crate-local struct literal
            // can bypass the constructors' check; fail here rather
            // than in locate/mask.
            Config::Global => {
                self.validate();
                self.global_bits
            }
        }
    }
}
/// `Mth.ceillog2`.
pub fn ceil_log2(n: usize) -> u8 {
    if n <= 1 {
        0
    } else {
        (usize::BITS - (n - 1).leading_zeros()) as u8
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(any(test, feature = "test-support"))]
pub enum PaletteError {
    /// A palette bigger than its configuration allows, or empty.
    BadPalette { len: usize },
    /// Storage with the wrong number of longs.
    BadStorage { expected: usize, actual: usize },
    /// A stored index past the palette.
    BadIndex { index: u32, palette: usize },
    /// A used palette value wider than the global palette that would
    /// hold it: storing it would silently truncate it to `bits`.
    BadValue { value: u32, bits: u8 },
}
#[cfg(not(any(test, feature = "test-support")))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PaletteError {
    BadPalette { len: usize },
    BadStorage { expected: usize, actual: usize },
    BadIndex { index: u32, palette: usize },
    BadValue { value: u32, bits: u8 },
}
impl std::fmt::Display for PaletteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PaletteError {}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Palette {
    Single(u32),
    /// Linear and hash-map palettes alike: ids in insertion order.
    List(Vec<u32>),
    Global,
}
/// Words of `bits`-wide values: `entries.div_ceil(64 / bits)`.
pub(crate) fn storage_len(bits: u8, entries: usize) -> usize {
    // Wider than a word has no per-word count; without this the
    // `64 / bits` below divides by zero instead of naming the defect.
    assert!(bits <= 64, "bits must be in 0..=64");
    if bits == 0 {
        0
    } else {
        entries.div_ceil(64 / usize::from(bits))
    }
}
#[cfg_attr(not(test), allow(dead_code))] // production reads go through `raw`
fn read(words: &[u64], bits: u8, i: usize) -> u32 {
    let (word, shift) = locate(bits, i);
    ((words[word] >> shift) & mask(bits)) as u32
}
fn write(words: &mut [u64], bits: u8, i: usize, value: u32) {
    let (word, shift) = locate(bits, i);
    // Mask to the field width (as `SimpleBitStorage.set` does): a value
    // wider than the field truncates in place instead of spilling into
    // the neighbouring entry.
    words[word] =
        (words[word] & !(mask(bits) << shift)) | ((u64::from(value) & mask(bits)) << shift);
}
/// [`write`] at the widths a resident section carries, specialised as
/// `PalettedContainer::raw` is for reads (block list palettes 4-8,
/// biome list palettes 1-3, and the 15/16-bit and Bedrock 32-bit
/// global palettes): with `bits` and the entries per word compile-time
/// constants the word index is a shift or a constant multiply and the
/// field mask an immediate, where [`locate`] tests the width for a
/// power of two, loads its multiply-shift pair from a table and
/// [`mask`] re-derives the field mask, on every resident edit. Other
/// widths keep the general form. Masking matches [`write`] exactly.
fn write_fixed(words: &mut [u64], bits: u8, i: usize, value: u32) {
    #[inline(always)]
    fn write_const<const BITS: u32, const PER: usize>(words: &mut [u64], i: usize, value: u32) {
        let word = i / PER;
        let shift = (i - word * PER) as u32 * BITS;
        let field = ((1u64 << BITS) - 1) << shift;
        words[word] = (words[word] & !field) | ((u64::from(value) << shift) & field);
    }
    match bits {
        4 => write_const::<4, 16>(words, i, value),
        8 => write_const::<8, 8>(words, i, value),
        5 => write_const::<5, 12>(words, i, value),
        6 => write_const::<6, 10>(words, i, value),
        7 => write_const::<7, 9>(words, i, value),
        16 => write_const::<16, 4>(words, i, value),
        15 => write_const::<15, 4>(words, i, value),
        1 => write_const::<1, 64>(words, i, value),
        2 => write_const::<2, 32>(words, i, value),
        3 => write_const::<3, 21>(words, i, value),
        32 => write_const::<32, 2>(words, i, value),
        _ => write(words, bits, i, value),
    }
}
/// `word + add`, bit by bit: which bits carried out of their position. The
/// carry out of bit `i` is `a & b | (a | b) & !sum` for `sum = a + b`.
#[inline]
fn carry_out(word: u64, add: u64, sum: u64) -> u64 {
    (word & add) | ((word | add) & !sum)
}
/// One in the low bit of each `bits`-wide field of a word (`bits >= 1`):
/// the pattern `check_indices`, `has` and `all_equal` scale by a field
/// value. The resident widths (list palettes 1-8, the 15/16-bit and
/// Bedrock 32-bit global palettes, as in `raw`/`write_fixed`) are
/// constants, where folding `1 << (field * bits)` over every field
/// re-derived the same word in up to 64 shift/or steps on each call —
/// for a biome section, whose whole storage is a word or two, that fold
/// was most of the work those checks did. Other widths keep the fold.
#[inline]
fn field_ones(bits: usize) -> u64 {
    match bits {
        1 => 0xFFFF_FFFF_FFFF_FFFF,
        2 => 0x5555_5555_5555_5555,
        3 => 0x1249_2492_4924_9249,
        4 => 0x1111_1111_1111_1111,
        5 => 0x0084_2108_4210_8421,
        6 => 0x0041_0410_4104_1041,
        7 => 0x0102_0408_1020_4081,
        8 => 0x0101_0101_0101_0101,
        15 => 0x0000_2000_4000_8001,
        16 => 0x0001_0001_0001_0001,
        32 => 0x0000_0001_0000_0001,
        _ => (0..64 / bits).fold(0u64, |a, field| a | 1 << (field * bits)),
    }
}
/// The first of `count` `bits`-wide fields of `word` that is `len` or more.
fn first_bad(word: u64, count: usize, bits: usize, len: usize) -> PaletteError {
    for slot in 0..count {
        let index = ((word >> (slot * bits)) & ((1 << bits) - 1)) as u32;
        if index as usize >= len {
            return PaletteError::BadIndex {
                index,
                palette: len,
            };
        }
    }
    unreachable!("check_indices found no field past the palette")
}
/// Values below this are looked up in a table indexed by value once a
/// palette outgrows the scan: every block state and biome id of 26.3.
const DENSE_VALUES: u32 = 1 << 16;
thread_local! {
    /// `palette_ids`' table: 1 + the id of each value seen, 0 for the others.
    /// Only the entries of the palette being built are set, and they are
    /// cleared again before it returns.
    static DENSE_IDS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// How many entries at the head of `values` (non-empty) hold its first
/// value: the whole slice for a uniform section, else the opening run
/// before the first differing entry. Eight entries are compared at once
/// as an array, which the compiler vectorizes, where a per-entry
/// predicate scan (`all`/`position` over the run) walks a uniform
/// section or a long opening run of air one entry at a time.
fn opening_run(values: &[u32]) -> usize {
    let first = values[0];
    let want = [first; 8];
    let (chunks, tail) = values.as_chunks::<8>();
    for (n, chunk) in chunks.iter().enumerate() {
        if *chunk != want {
            return n * 8
                + chunk
                    .iter()
                    .position(|&value| value != first)
                    .expect("chunk differs from the opening value");
        }
    }
    chunks.len() * 8
        + tail
            .iter()
            .position(|&value| value != first)
            .unwrap_or(tail.len())
}
/// The distinct `values` in first-occurrence order and each value's index in
/// them. A run of one value (most of a section) is matched once, a scan finds
/// up to 16 distinct values faster than any lookup, and past that a table
/// indexed by value finds them without hashing. Wide values (the Bedrock
/// caller's full i32 block hashes, past the dense table) go through the
/// stack [`SeenTable`] while the palette fits a list palette, so building
/// a resident section allocates no hash map; only a palette past 256
/// distinct values — the global palette — falls back to one.
fn palette_ids(values: &[u32]) -> (Vec<u32>, Vec<u32>) {
    palette_ids_seeded(
        Vec::new(),
        Vec::with_capacity(values.len()),
        None,
        values,
    )
}
/// [`palette_ids`] for a section whose opening run is already known
/// (`run` entries of `values[0]`, then a differing entry): the run's ids
/// are all zero and are filled in one `resize`, so the scan below starts
/// at the first differing entry instead of re-walking a run the caller
/// just measured — a section that is one value for its first thousands
/// of entries (air over a surface, stone under it) paid that walk twice,
/// once to prove it mixed and once to assign the run its id entry by
/// entry. The palette starts at the capacity the unseeded scan's first
/// push allocates, so a short run retains no extra capacity either.
fn palette_ids_after_opening_run(values: &[u32], run: usize) -> (Vec<u32>, Vec<u32>) {
    debug_assert!(run >= 1 && run < values.len());
    debug_assert_eq!(values[run - 1], values[0]);
    debug_assert_ne!(values[run], values[0]);
    let mut palette = Vec::with_capacity(4);
    palette.push(values[0]);
    let mut ids = Vec::with_capacity(values.len());
    ids.resize(run, 0);
    palette_ids_seeded(palette, ids, Some((values[0], 0)), &values[run..])
}
fn palette_ids_seeded(
    mut palette: Vec<u32>,
    mut ids: Vec<u32>,
    mut last: Option<(u32, u32)>,
    mut rest: &[u32],
) -> (Vec<u32>, Vec<u32>) {
    while let Some((&value, tail)) = rest.split_first() {
        let id = match last {
            Some((v, id)) if v == value => id,
            _ if palette.len() > 16 => break,
            _ => match palette.iter().position(|&v| v == value) {
                Some(id) => id as u32,
                None => {
                    palette.push(value);
                    palette.len() as u32 - 1
                }
            },
        };
        last = Some((value, id));
        ids.push(id);
        rest = tail;
    }
    if rest.is_empty() {
        return (palette, ids);
    }
    if palette.iter().all(|&v| v < DENSE_VALUES) {
        // The palette so far is dense, so start on the dense table
        // without first scanning all of `rest` to prove it dense too:
        // that pre-scan walked every remaining entry (up to a whole
        // section) only for the table loop below to walk them again.
        // A wide value later in `rest` instead stops the table loop
        // where it stands — the dense prefix is already assigned, the
        // table is cleared as usual — and the wide path below takes
        // over from that value, so no entry is scanned twice either
        // way and first-occurrence order is unchanged.
        let wide_at = DENSE_IDS.with(|table| {
            let mut table = table.borrow_mut();
            // Size the table once, to the whole dense range: growing it
            // value by value (`resize(v + 1)` per new maximum) reallocates
            // and copies the table at every step — megabytes of copying
            // the first time a thread meets spread-out dense values — and
            // puts a length check on every entry of every later section.
            // The table is thread-local scratch, cleared below, so the
            // full range costs one zeroing per thread and no per-entry
            // check after it.
            if table.len() < DENSE_VALUES as usize {
                table.resize(DENSE_VALUES as usize, 0);
            }
            for (id, &v) in palette.iter().enumerate() {
                table[v as usize] = id as u32 + 1;
            }
            let mut wide_at = None;
            // A run of one value is matched once, as in the scan
            // above and the wide path below: without this the dense
            // loop re-read the 256 KiB table for every entry of a
            // run (the air/stone stretches of a section past 16
            // distinct values), where the other two paths answer
            // from the previous entry. The cache starts empty
            // because the scan stopped on a value differing from
            // its last entry, and a wide value differs from every
            // dense one, so it cannot leak into the handover below.
            let mut last: Option<(u32, u32)> = None;
            for (offset, &value) in rest.iter().enumerate() {
                if value >= DENSE_VALUES {
                    wide_at = Some(offset);
                    break;
                }
                let id = match last {
                    Some((v, id)) if v == value => id,
                    _ => {
                        let v = value as usize;
                        let id = match table[v] {
                            0 => {
                                palette.push(value);
                                table[v] = palette.len() as u32;
                                palette.len() as u32 - 1
                            }
                            slot => slot - 1,
                        };
                        last = Some((value, id));
                        id
                    }
                };
                ids.push(id);
            }
            for &v in &palette {
                table[v as usize] = 0;
            }
            wide_at
        });
        match wide_at {
            None => return (palette, ids),
            Some(offset) => rest = &rest[offset..],
        }
    }
    // Lookup only — palette order comes from `palette` itself, so the
    // table or hasher cannot change the output. On the Bedrock encode
    // path these keys are full i32 block hashes (past `DENSE_VALUES`),
    // deduplicated for every subchunk storage built, and a section
    // that stays a list palette holds at most 256 of them: the stack
    // table (512 slots, so probing stays short at that load) finds
    // them with no hash-map allocation, and a run of one value is
    // matched once, as in the scan above. The 257th distinct value
    // is the global palette's territory; only then is a map built,
    // with the crate's fast integer hasher instead of SipHash. The
    // dense prefix above may already have grown the palette past
    // 256 distinct values before its first wide value, so that case
    // builds the map outright instead of seeding the stack table
    // past the load it is sized for.
    let mut table = SeenTable::empty();
    let mut lookup: Option<FxHashMap<u32, u32>> = None;
    if palette.len() < 256 {
        for (id, &value) in palette.iter().enumerate() {
            table.insert(value, id as u32);
        }
    } else {
        lookup = Some(
            palette
                .iter()
                .enumerate()
                .map(|(i, &v)| (v, i as u32))
                .collect(),
        );
    }
    // The value the scan stopped at differs from `last`, and a wide
    // value differs from the dense prefix's last entry, so the run
    // cache starts empty rather than carrying a stale pair over.
    let mut last: Option<(u32, u32)> = None;
    for &value in rest {
        let id = match last {
            Some((v, id)) if v == value => id,
            _ if lookup.is_some() => {
                let lookup = lookup.as_mut().expect("checked above");
                *lookup.entry(value).or_insert_with(|| {
                    palette.push(value);
                    palette.len() as u32 - 1
                })
            }
            _ => match table.find_or_empty(value) {
                (_, Some(id)) => id,
                (slot, None) if palette.len() < 256 => {
                    let id = palette.len() as u32;
                    palette.push(value);
                    table.insert_at(slot, value, id);
                    id
                }
                (_, None) => {
                    let mut map: FxHashMap<u32, u32> = palette
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| (v, i as u32))
                        .collect();
                    let id = palette.len() as u32;
                    palette.push(value);
                    map.insert(value, id);
                    lookup = Some(map);
                    id
                }
            },
        };
        last = Some((value, id));
        ids.push(id);
    }
    (palette, ids)
}
/// Words holding `ids` in `bits`-wide slots, assembled one 64-bit word at a
/// time instead of locating and read-modify-writing each slot individually.
fn pack_words(bits: u8, entries: usize, mut ids: impl Iterator<Item = u32>) -> Vec<u64> {
    let word_count = storage_len(bits, entries);
    if word_count == 0 {
        return Vec::new();
    }
    let per = 64 / usize::from(bits);
    let step = u32::from(bits);
    // Mask each id to the field width, as in `write`: an over-wide value
    // (a global-palette value past `global_bits`) truncates in its own
    // field instead of corrupting the next entry.
    let field = if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    let mut words = Vec::with_capacity(word_count);
    let mut remaining = entries;
    while remaining > 0 {
        let count = remaining.min(per);
        let mut word = 0u64;
        let mut shift = 0u32;
        for _ in 0..count {
            let Some(id) = ids.next() else {
                break;
            };
            word |= (u64::from(id) & field) << shift;
            shift += step;
        }
        words.push(word);
        remaining -= count;
    }
    words
}
/// [`pack_words`] for an id slice at a list-palette width (blocks 4-8
/// bits, biomes 1-3): the widths a resident section is built at on the
/// Bedrock encode path (`build` from `from_values`, 4,096 ids a
/// section) and re-packed at by `pack`. Specialised per width, as
/// `unpack_ids` is in the other direction: with `bits` and the entries
/// per word compile-time constants each word is assembled from a
/// fixed-size chunk with immediate shifts and mask, where the general
/// iterator form re-derives the per-word count, the running shift and
/// the field mask from a run-time width and polls the iterator for
/// every entry. Wider widths (a global palette's saved form past 256
/// distinct values) and width 0 keep the general form. Masking and
/// zero padding match [`pack_words`] exactly.
fn pack_id_words(bits: u8, ids: &[u32]) -> Vec<u64> {
    #[inline(always)]
    fn pack_fixed<const BITS: u32, const PER: usize>(ids: &[u32]) -> Vec<u64> {
        let field = (1u64 << BITS) - 1;
        let mut words = Vec::with_capacity(ids.len().div_ceil(PER));
        let (chunks, tail) = ids.as_chunks::<PER>();
        for chunk in chunks {
            let mut word = 0u64;
            for (slot, &id) in chunk.iter().enumerate() {
                word |= (u64::from(id) & field) << (slot as u32 * BITS);
            }
            words.push(word);
        }
        if !tail.is_empty() {
            let mut word = 0u64;
            for (slot, &id) in tail.iter().enumerate() {
                word |= (u64::from(id) & field) << (slot as u32 * BITS);
            }
            words.push(word);
        }
        words
    }
    match bits {
        1 => pack_fixed::<1, 64>(ids),
        2 => pack_fixed::<2, 32>(ids),
        3 => pack_fixed::<3, 21>(ids),
        4 => pack_fixed::<4, 16>(ids),
        5 => pack_fixed::<5, 12>(ids),
        6 => pack_fixed::<6, 10>(ids),
        7 => pack_fixed::<7, 9>(ids),
        8 => pack_fixed::<8, 8>(ids),
        _ => pack_words(bits, ids.len(), ids.iter().copied()),
    }
}
/// The saved form: distinct values in index order, and the packed indices
/// when there is more than one value.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(any(test, feature = "test-support"))]
pub struct Packed {
    pub palette: Vec<u32>,
    /// Bits per index in `data` (0 when `data` is absent).
    pub bits: u8,
    pub data: Option<Vec<u64>>,
}
#[cfg(not(any(test, feature = "test-support")))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Packed {
    pub(crate) palette: Vec<u32>,
    pub(crate) bits: u8,
    pub(crate) data: Option<Vec<u64>>,
}

/// A container's identity for a reader that remembers what it read: `uid` is unique among every
/// container ever made (a clone, which is copy-on-write's way of editing a shared one, gets a new
/// one), `edits` counts the `set` calls of this container since it was made. A reader that kept
/// `(uid, edits)` and finds the same pair later knows the entries are the ones it read.
#[derive(Debug)]
struct Identity {
    uid: u64,
    edits: u32,
}
impl Default for Identity {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            uid: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            edits: 0,
        }
    }
}
impl Clone for Identity {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Byte budget for cached canonical section palettes held by resident
/// [`PalettedContainer`]s, shared by every save folder that holds the `Arc`.
#[derive(Debug)]
pub(crate) struct SavedPaletteBudget {
    limit: usize,
    used: AtomicUsize,
    stats: SavedPaletteCounters,
}

#[derive(Debug, Default)]
struct SavedPaletteCounters {
    /// Saves answered from a cached copy.
    hits: AtomicUsize,
    /// Saves answered from the container's own storage, nothing retained.
    resident: AtomicUsize,
    /// Saves that packed the container from scratch.
    packs: AtomicUsize,
    /// Copies admitted, and copies refused for want of budget.
    admitted: AtomicUsize,
    rejected: AtomicUsize,
    /// Copies dropped (an edit, or the last owner going away).
    released: AtomicUsize,
    /// Highest `used` seen.
    peak: AtomicUsize,
}

/// A snapshot of [`SavedPaletteBudget::stats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct SavedPaletteStats {
    pub(crate) hits: usize,
    pub(crate) resident: usize,
    pub(crate) packs: usize,
    pub(crate) admitted: usize,
    pub(crate) rejected: usize,
    pub(crate) released: usize,
    pub(crate) used: usize,
    pub(crate) peak: usize,
}

impl SavedPaletteBudget {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            used: AtomicUsize::new(0),
            stats: SavedPaletteCounters::default(),
        }
    }

    /// Cache activity since the budget was made.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn stats(&self) -> SavedPaletteStats {
        let c = &self.stats;
        SavedPaletteStats {
            hits: c.hits.load(Ordering::Relaxed),
            resident: c.resident.load(Ordering::Relaxed),
            packs: c.packs.load(Ordering::Relaxed),
            admitted: c.admitted.load(Ordering::Relaxed),
            rejected: c.rejected.load(Ordering::Relaxed),
            released: c.released.load(Ordering::Relaxed),
            used: self.used(),
            peak: c.peak.load(Ordering::Relaxed),
        }
    }

    /// Bytes currently reserved by live cached section palettes.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn used(&self) -> usize {
        self.used.load(Ordering::Relaxed)
    }

    /// Maximum bytes this budget admits.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn limit(&self) -> usize {
        self.limit
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn reserve(&self, charge: usize) -> bool {
        let mut used = self.used.load(Ordering::Relaxed);
        loop {
            let Some(next) = used.checked_add(charge).filter(|&next| next <= self.limit) else {
                return false;
            };
            match self
                .used
                .compare_exchange_weak(used, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => {
                    self.stats.peak.fetch_max(next, Ordering::Relaxed);
                    return true;
                }
                Err(actual) => used = actual,
            }
        }
    }
}

#[derive(Debug)]
struct SavedNbt {
    budget: Arc<SavedPaletteBudget>,
    charge: usize,
    ids: Box<[u32]>,
    words: Box<[i64]>,
}

impl Drop for SavedNbt {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.charge, Ordering::Relaxed);
        self.budget.stats.released.fetch_add(1, Ordering::Relaxed);
    }
}

/// How a container's canonical saved form is found.
#[derive(Debug, Clone)]
enum Saved {
    /// The container's own palette and words already are the saved form: a
    /// save reads them in place and nothing is kept beside them.
    Resident,
    /// A copy of the saved form, counted against a budget.
    Owned(Arc<SavedNbt>),
}

/// Whether a save has packed this container since its last edit. A copy is
/// kept only for a container saved twice unchanged: one saved once, then
/// unloaded, never earns the bytes. A clone starts unseen.
#[derive(Debug, Default)]
struct Seen(std::sync::atomic::AtomicBool);
impl Clone for Seen {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Value → index lookup for the dedupes that outgrow a linear scan:
/// `canonical_remap`'s canonical indices and `palette_ids`' wide-value
/// palette ids. 512 slots against at most 256 distinct list values
/// (8-bit palettes), so probing stays short. Callers insert each value
/// once and never past 256 entries. An empty slot
/// is `canon == u32::MAX` — stored indices stay under 256, so no
/// separate occupancy array is zeroed on construction (this table is
/// built per mixed section on the Bedrock encode path) or touched on
/// every probe. Key and index share one slot pair, so a probe reads
/// both from a single cache line instead of touching two arrays 2 KiB
/// apart on every step of the chain.
struct SeenTable {
    slots: [(u32, u32); 512],
}
impl SeenTable {
    fn empty() -> Self {
        Self {
            slots: [(0, u32::MAX); 512],
        }
    }
    fn slot(value: u32) -> usize {
        (value.wrapping_mul(0x9E37_79B1) >> 23) as usize
    }
    fn find(&self, value: u32) -> Option<u32> {
        self.find_or_empty(value).1
    }
    /// The slot `value` occupies, or the empty slot it would occupy:
    /// one probe chain answers both, where a `find` miss followed by
    /// `insert` walked the same chain twice for every new distinct
    /// value (up to 256 a section on the Bedrock encode path, in
    /// `palette_ids` and again in `canonical_remap`). The returned
    /// empty slot stays valid until the next insertion, so a caller
    /// may grow its palette in between and then `insert_at` it.
    fn find_or_empty(&self, value: u32) -> (usize, Option<u32>) {
        let mut i = Self::slot(value);
        loop {
            let (key, canon) = self.slots[i];
            if canon == u32::MAX {
                return (i, None);
            }
            if key == value {
                return (i, Some(canon));
            }
            i = (i + 1) & 511;
        }
    }
    fn insert(&mut self, value: u32, canon: u32) {
        let (slot, found) = self.find_or_empty(value);
        debug_assert!(found.is_none());
        self.insert_at(slot, value, canon);
    }
    fn insert_at(&mut self, slot: usize, value: u32, canon: u32) {
        debug_assert!(canon != u32::MAX);
        debug_assert_eq!(self.slots[slot].1, u32::MAX);
        self.slots[slot] = (value, canon);
    }
}

/// The canonical palette of a list palette — its distinct values in
/// first-use order over `resident_ids` — and the remap from each resident
/// id to its canonical index (`u32::MAX` for a resident entry no cell
/// uses). The one owner of this dedupe: `PalettedContainer::pack` (the
/// saved form) and [`PalettedContainer::canonical_palette_ids`] (the
/// Bedrock subchunk export) both read their palette from here, so the
/// two exports cannot drift apart. Duplicate resident values (two saved
/// names resolving to one id on load) share one canonical entry; past a
/// small palette the duplicate lookup goes through [`SeenTable`], since a
/// linear `position` scan per first-seen resident id is quadratic in the
/// distinct count (256 ids on the Bedrock encode path).
fn canonical_remap(
    list: &[u32],
    resident_ids: impl Iterator<Item = usize>,
) -> (Vec<u32>, Vec<u32>) {
    let mut remap = vec![u32::MAX; list.len()];
    let mut palette: Vec<u32> = Vec::with_capacity(list.len());
    let mut seen: Option<SeenTable> = None;
    // Resident ids still unremapped. Once every one has been seen, the
    // palette and remap are final — later entries can only repeat ids
    // already decided — so stop instead of walking the rest of the
    // section (4,096 ids on the encode/save paths, where a small
    // palette is usually fully seen within the first rows).
    let mut unseen = list.len();
    for id in resident_ids {
        if remap[id] != u32::MAX {
            continue;
        }
        unseen -= 1;
        let value = list[id];
        remap[id] = if palette.len() <= 16 {
            match palette.iter().position(|&v| v == value) {
                Some(canon) => canon as u32,
                None => {
                    palette.push(value);
                    palette.len() as u32 - 1
                }
            }
        } else {
            let table = seen.get_or_insert_with(|| {
                let mut table = SeenTable::empty();
                for (canon, &v) in palette.iter().enumerate() {
                    table.insert(v, canon as u32);
                }
                table
            });
            match table.find_or_empty(value) {
                (_, Some(canon)) => canon,
                (slot, None) => {
                    let canon = palette.len() as u32;
                    palette.push(value);
                    table.insert_at(slot, value, canon);
                    canon
                }
            }
        };
        if unseen == 0 {
            break;
        }
    }
    (palette, remap)
}

/// Storage words as the `i64`s the saved form's long array holds: the one
/// owner of this conversion for every `pack_nbt` path.
#[cfg_attr(not(test), allow(dead_code))]
fn words_to_i64(words: &[u64]) -> Vec<i64> {
    words.iter().map(|&word| word as i64).collect()
}

/// The canonical palette and per-entry ids `palette_ids` computed for a
/// global-palette container built by `from_values`, retained instead of
/// dropped: the global storage keeps the values themselves, so without
/// this the canonical export (the Bedrock encode path, which builds the
/// container from the values and exports it straight back) would dedupe
/// the same entries a second time through a hash map. Only that
/// construction earns it — a loaded or grown-into global palette has no
/// first-occurrence palette at hand — a changed cell clears it in `set`,
/// and clones share it until one of them edits. `heap_bytes` counts each
/// holder's share.
#[derive(Debug)]
struct CanonicalGlobal {
    palette: Vec<u32>,
    ids: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct PalettedContainer {
    strategy: Strategy,
    bits: u8,
    palette: Palette,
    words: Vec<u64>,
    /// Which container this is, and how many writes it has had (see [`Identity`]).
    identity: Identity,
    saved_nbt: OnceLock<Saved>,
    packed_once: Seen,
    canonical_global: OnceLock<Arc<CanonicalGlobal>>,
}
impl PalettedContainer {
    /// `(uid, edits)`: equal to an earlier answer only if this is the same container and none of
    /// its entries was written since (`edits` wraps after 2^32 writes; a reader that keeps a
    /// stamp for that long is not one this serves).
    #[inline]
    #[allow(dead_code)] // vendored-only; no caller yet (see module header)
    pub(crate) fn stamp(&self) -> (u64, u32) {
        (self.identity.uid, self.identity.edits)
    }
    /// `new PalettedContainer(initialValue, strategy)`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(strategy: Strategy, value: u32) -> Self {
        Self::new_impl(strategy, value)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn new(strategy: Strategy, value: u32) -> Self {
        Self::new_impl(strategy, value)
    }
    fn new_impl(strategy: Strategy, value: u32) -> Self {
        strategy.validate();
        Self {
            strategy,
            bits: 0,
            palette: Palette::Single(value),
            words: Vec::new(),
            identity: Identity::default(),
            saved_nbt: OnceLock::new(),
            packed_once: Seen::default(),
            canonical_global: OnceLock::new(),
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn strategy(&self) -> Strategy {
        self.strategy_impl()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn strategy(&self) -> Strategy {
        self.strategy_impl()
    }
    fn strategy_impl(&self) -> Strategy {
        self.strategy
    }
    /// Bits per stored index (`BitStorage.getBits`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn bits(&self) -> u8 {
        self.bits_impl()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn bits(&self) -> u8 {
        self.bits_impl()
    }
    fn bits_impl(&self) -> u8 {
        self.bits
    }
    /// What the stored ids stand for — the values of the list palette, `None`
    /// for a single value (`uniform()`) and for the global palette, whose
    /// stored ids are the values.
    #[allow(dead_code)] // vendored-only; no caller yet (see module header)
    pub(crate) fn palette(&self) -> Option<&[u32]> {
        match &self.palette {
            Palette::List(list) => Some(list),
            _ => None,
        }
    }
    /// Entries in the palette (the global palette reports its bit capacity).
    #[inline]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn palette_len(&self) -> usize {
        match &self.palette {
            Palette::Single(_) => 1,
            Palette::List(list) => list.len(),
            // Exact capacity, including the Bedrock 32-bit global palette
            // (2^32 values); saturates only past the word size.
            Palette::Global => 1usize
                .checked_shl(u32::from(self.bits))
                .unwrap_or(usize::MAX),
        }
    }
    #[inline]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_global(&self) -> bool {
        matches!(self.palette, Palette::Global)
    }
    /// The stored id of entry `i`. The widths a resident section carries
    /// (block list palettes 4-8, biome list palettes 1-3, and the 15/16-bit
    /// and Bedrock 32-bit global palettes) are specialised: with `bits`
    /// and the entries per word compile-time constants the word index
    /// is a shift or a constant
    /// multiply and the mask an immediate, where [`locate`] tests the width
    /// for a power of two, loads its multiply-shift pair from a table and
    /// shifts by a run-time mask. Other widths keep the general path.
    #[inline]
    fn raw(&self, i: usize) -> usize {
        #[inline(always)]
        fn read_fixed<const BITS: u32, const PER: usize>(words: &[u64], i: usize) -> usize {
            let word = i / PER;
            ((words[word] >> ((i - word * PER) as u32 * BITS)) & ((1u64 << BITS) - 1)) as usize
        }
        match self.bits {
            4 => read_fixed::<4, 16>(&self.words, i),
            8 => read_fixed::<8, 8>(&self.words, i),
            5 => read_fixed::<5, 12>(&self.words, i),
            6 => read_fixed::<6, 10>(&self.words, i),
            7 => read_fixed::<7, 9>(&self.words, i),
            16 => read_fixed::<16, 4>(&self.words, i),
            15 => read_fixed::<15, 4>(&self.words, i),
            1 => read_fixed::<1, 64>(&self.words, i),
            2 => read_fixed::<2, 32>(&self.words, i),
            3 => read_fixed::<3, 21>(&self.words, i),
            32 => read_fixed::<32, 2>(&self.words, i),
            _ => {
                let (word, shift) = locate(self.bits, i);
                ((self.words[word] >> shift) & mask(self.bits)) as usize
            }
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    #[inline]
    pub fn get(&self, i: usize) -> u32 {
        self.get_impl(i)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[inline]
    pub(crate) fn get(&self, i: usize) -> u32 {
        self.get_impl(i)
    }
    fn get_impl(&self, i: usize) -> u32 {
        // A single value stores no words to index, so without this check
        // an out-of-range read would silently return it where the list
        // and global palettes panic on the word index.
        assert!(
            i < self.strategy.entries(),
            "entry index {i} out of range for {} entries",
            self.strategy.entries()
        );
        match &self.palette {
            Palette::Single(value) => *value,
            Palette::List(list) => list[self.raw(i)],
            Palette::Global => self.raw(i) as u32,
        }
    }
    /// `get` of the entries `start..start + out.len()`, the palette matched once.
    #[inline]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn get_run(&self, start: usize, out: &mut [u32]) {
        // As in `get`: the single-value fill (and an empty `out`) would
        // otherwise accept a range past the last entry.
        assert!(
            start
                .checked_add(out.len())
                .is_some_and(|end| end <= self.strategy.entries()),
            "entry range {start}..{} out of range for {} entries",
            start.saturating_add(out.len()),
            self.strategy.entries()
        );
        match &self.palette {
            Palette::Single(value) => {
                out.fill(*value);
                return;
            }
            Palette::List(list) if self.bits == 4 && out.len() == 16 && (start & 15) == 0 => {
                let word = self.words[start >> 4];
                for (k, cell) in out.iter_mut().enumerate() {
                    *cell = list[((word >> (k * 4)) & 15) as usize];
                }
                return;
            }
            _ => {}
        }
        if out.len() == 2 && !matches!(self.palette, Palette::Single(_)) {
            let bits = usize::from(self.bits);
            let per = 64 / bits;
            let slot = start % per;
            if slot + 1 < per {
                let word = self.words[start / per] >> (slot * bits);
                let mask = mask(self.bits);
                let a = (word & mask) as usize;
                let b = ((word >> bits) & mask) as usize;
                match &self.palette {
                    Palette::List(list) => {
                        out[0] = list[a];
                        out[1] = list[b];
                    }
                    Palette::Global => {
                        out[0] = a as u32;
                        out[1] = b as u32;
                    }
                    Palette::Single(_) => unreachable!(),
                }
                return;
            }
        }
        match &self.palette {
            Palette::Single(_) => unreachable!("single value returned above"),
            Palette::List(list) => {
                for (k, cell) in out.iter_mut().enumerate() {
                    *cell = list[self.raw(start + k)];
                }
            }
            Palette::Global => {
                for (k, cell) in out.iter_mut().enumerate() {
                    *cell = self.raw(start + k) as u32;
                }
            }
        }
    }
    /// The value when every entry is equal, without the palette having to be
    /// minimal.
    pub(crate) fn uniform(&self) -> Option<u32> {
        match &self.palette {
            Palette::Single(value) => Some(*value),
            Palette::List(list) if list.len() == 1 => Some(list[0]),
            Palette::Global => self.all_equal(self.get(0)).then(|| self.get(0)),
            Palette::List(list) => {
                let first = list[self.raw(0)];
                self.all_equal(first).then_some(first)
            }
        }
    }
    /// Whether `other` is stored the same way (bits, palette and words): then
    /// it holds the same values, found without unpacking either. (Containers
    /// stored differently can still hold the same values.)
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn same_storage(&self, other: &Self) -> bool {
        // A single value stores no words at either size, so the entry count
        // must agree too: a uniform block section is not a uniform biome one.
        self.strategy.entries() == other.strategy.entries()
            && self.bits == other.bits
            && self.palette == other.palette
            && self.words == other.words
    }
    /// Whether all entries equal `value`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_uniform(&self, value: u32) -> bool {
        match &self.palette {
            Palette::Single(v) => *v == value,
            Palette::List(list) => match list.iter().position(|&v| v == value) {
                None => false,
                Some(_) if list.len() == 1 => true,
                Some(_) => self.all_equal(value),
            },
            Palette::Global => self.all_equal(value),
        }
    }
    fn all_equal(&self, value: u32) -> bool {
        let id = match &self.palette {
            Palette::Single(v) => return *v == value,
            Palette::List(list) => {
                let mut positions = list.iter().enumerate().filter(|&(_, &v)| v == value);
                match (positions.next(), positions.next()) {
                    (None, _) => return false,
                    (Some((id, _)), None) => id as u64,
                    // Duplicate resident entries (saved names resolving to one
                    // id on load) hold the same value under two ids, so no
                    // single-id word pattern decides it: scan the entries.
                    (Some(_), Some(_)) => {
                        return (0..self.strategy.entries())
                            .all(|i| list[self.raw(i)] == value);
                    }
                }
            }
            Palette::Global => {
                // A value wider than the storage cannot be any entry; the
                // pattern below would spill it into neighbouring fields.
                if self.bits == 0 || (self.bits < 32 && value >> self.bits != 0) {
                    return false;
                }
                u64::from(value)
            }
        };
        let bits = usize::from(self.bits);
        let per = 64 / bits;
        // `id` fits its field (a palette index, or a global value the
        // width check above admitted), so scaling the field ones by it
        // fills each field with `id` and carries into no neighbour.
        let pattern = field_ones(bits) * id;
        let entries = self.strategy.entries();
        let full = entries / per;
        // Bits above a full word's entries are padding, not entries: a
        // container loaded from the wire or the saved form may carry them
        // set (the loaders preserve them), and they must not make a
        // uniform section read as mixed. The tail word below is masked
        // the same way, to its own entry count.
        let mask_below = |used_bits: usize| {
            if used_bits >= 64 {
                u64::MAX
            } else {
                (1u64 << used_bits) - 1
            }
        };
        let used = mask_below(per * bits);
        if self.words[..full].iter().any(|&w| w & used != pattern) {
            return false;
        }
        let tail = entries - full * per;
        tail == 0 || {
            let used = mask_below(tail * bits);
            self.words[full] & used == pattern & used
        }
    }
    /// `getAndSet`: stores `value` and returns the previous one.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set(&mut self, i: usize, value: u32) -> u32 {
        self.set_impl(i, value)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn set(&mut self, i: usize, value: u32) -> u32 {
        self.set_impl(i, value)
    }
    fn set_impl(&mut self, i: usize, value: u32) -> u32 {
        // Reject before the edit count, the saved-form cache, or a
        // palette resize is touched: a single-value container would
        // otherwise accept (or grow for) an index it does not hold,
        // and a list/global one would panic only after mutating.
        assert!(
            i < self.strategy.entries(),
            "entry index {i} out of range for {} entries",
            self.strategy.entries()
        );
        // The global palette stores the value itself at `bits` width,
        // where `write` masks: a value wider than that (a registry id
        // past Java's width) would silently truncate into a different
        // cell, as on the growth/construction paths guarded in
        // `resize`/`build`. Reject before the edit count or the
        // saved-form cache is touched. The Bedrock caller's 32-bit
        // width holds every hash and is unaffected; single/list
        // palettes hold wide values exactly until growth.
        if matches!(self.palette, Palette::Global) {
            assert!(
                self.bits == 32 || value >> self.bits == 0,
                "global palette value {value} does not fit in {} bits",
                self.bits
            );
        }
        // Read the previous value once, before resolving the new
        // id: a successful `id_for` only grows the palette or
        // rebuilds the storage around the same entries, so the
        // value read here is still the pre-write cell after it, and
        // it answers both the cache-clear comparison below and the
        // return value. Reading the cell again after `id_for` for
        // that comparison, and a third time to return it, repeated
        // the palette match and the word locate on every edit. The
        // id is still resolved before the edit count and the
        // saved-form cache are touched, for the same reason:
        // growth from a full list palette into the global palette
        // panics in `resize` when a resident value (or `value`) is
        // wider than the global width, and `resize` builds its
        // replacement locally, so that panic leaves every entry
        // unchanged -- the stamp and cache must say so too, not
        // report an edit that never landed. Any palette/storage
        // change `id_for` made means `value` was new to the palette
        // and so differs from `old`, which is exactly when the
        // cache is dropped.
        let old = match &self.palette {
            Palette::Single(old) => *old,
            Palette::List(list) => list[self.raw(i)],
            Palette::Global => self.raw(i) as u32,
        };
        let id = self.id_for(value);
        self.identity.edits = self.identity.edits.wrapping_add(1);
        if (self.saved_nbt.get().is_some()
            || self.packed_once.0.load(Ordering::Relaxed)
            || self.canonical_global.get().is_some())
            && old != value
        {
            self.saved_nbt.take();
            self.packed_once.0.store(false, Ordering::Relaxed);
            self.canonical_global.take();
        }
        // A single value already holds `value` (a different one
        // grew the container in `id_for`); every other form stores
        // the resolved id in the cell.
        if !matches!(self.palette, Palette::Single(_)) {
            write_fixed(&mut self.words, self.bits, i, id as u32);
        }
        old
    }
    /// `Palette.idFor`, growing the container when the palette is full.
    fn id_for(&mut self, value: u32) -> usize {
        match &mut self.palette {
            Palette::Single(v) if *v == value => 0,
            Palette::Single(_) => self.resize(1, value),
            Palette::List(list) => {
                if let Some(id) = list.iter().position(|&v| v == value) {
                    id
                } else if list.len() < 1 << self.bits {
                    list.push(value);
                    list.len() - 1
                } else {
                    self.resize(self.bits + 1, value)
                }
            }
            Palette::Global => value as usize,
        }
    }
    /// `PalettedContainer.onResize`: rebuild with the configuration for
    /// `bits` by re-adding the resident palette's values in index order
    /// (Java's `copyFrom`, so an entry no cell uses any more keeps its
    /// place and `maybe_has` still sees it), then add `last` and return
    /// its id.
    fn resize(&mut self, bits: u8, last: u32) -> usize {
        let strategy = self.strategy;
        let config = strategy.config(bits);
        let storage_bits = strategy.storage_bits(config);
        let entries = strategy.entries();
        let mut palette = match config {
            Config::Single => Palette::Single(last),
            Config::List(_) => Palette::List(Vec::new()),
            Config::Global => Palette::Global,
        };
        // Assigned by the branch that builds the new storage: the
        // list branch's `pack_words` allocates its own words, so a
        // zeroed vec made up front would be allocated, zeroed and
        // thrown away on every growth from a list palette.
        let mut words;
        let id_in = |palette: &mut Palette, value: u32| -> u32 {
            match palette {
                Palette::Single(_) => 0,
                Palette::List(list) => match list.iter().position(|&v| v == value) {
                    Some(id) => id as u32,
                    None => {
                        list.push(value);
                        list.len() as u32 - 1
                    }
                },
                // Growing into the global palette stores the values
                // themselves at `storage_bits` width, where `write`
                // masks: a list value wider than that was held
                // exactly until now and must not silently truncate
                // on growth (the Bedrock caller builds at 32 bits,
                // where every hash fits).
                Palette::Global => {
                    assert!(
                        storage_bits == 32 || value >> storage_bits == 0,
                        "global palette value {value} does not fit in {storage_bits} bits"
                    );
                    value
                }
            }
        };
        if let Palette::Single(only) = self.palette {
            words = vec![0u64; storage_len(storage_bits, entries)];
            let id = id_in(&mut palette, only);
            if storage_bits > 0 && id != 0 {
                for i in 0..entries {
                    write(&mut words, storage_bits, i, id);
                }
            }
        } else if let Palette::List(list) = &self.palette {
            // Re-add in palette index order, not in the order cells
            // first use each value: the two orders differ whenever a
            // later palette entry is used before an earlier one, and
            // a first-use scan also drops entries no cell uses, where
            // Java's `copyFrom` keeps them (its storage copy is only
            // valid because ids are preserved this way). The remap
            // then rewrites every cell in O(1) instead of a palette
            // scan per run change. Duplicate resident values share
            // the first index's id, as `idFor` dedupes them. Into the
            // global palette the remap is the values themselves; the
            // width assert in the repack below fires only for a value
            // a cell actually uses, so an unused entry past the
            // global width stays tolerated, as on load.
            let remap: Vec<u32> = if matches!(palette, Palette::Global) {
                list.clone()
            } else {
                list.iter().map(|&value| id_in(&mut palette, value)).collect()
            };
            // `u64` so the 32-bit global palette's limit is 2^32 and
            // a used `u32::MAX` hash is not rejected by its own bound.
            let wide_limit = if matches!(palette, Palette::Global) {
                1u64 << storage_bits
            } else {
                u64::MAX
            };
            words = pack_words(
                storage_bits,
                entries,
                (0..entries).map(|i| {
                    let id = remap[self.raw(i)];
                    assert!(
                        u64::from(id) < wide_limit,
                        "global palette value {id} does not fit in {storage_bits} bits"
                    );
                    id
                }),
            );
        } else {
            // `id_for` never resizes the global palette (its ids are
            // the values); fail before `self` is touched rather than
            // installing the zeroed words above.
            unreachable!("resize from the global palette");
        }
        let id = id_in(&mut palette, last);
        self.palette = palette;
        self.bits = storage_bits;
        self.words = words;
        id as usize
    }
    #[inline(always)]
    fn unpack_mapped_fixed<const BITS: u32, const PER: usize, T: Copy>(
        words: &[u64],
        out: &mut [T],
        map: &[T],
    ) {
        let m = (1u64 << BITS) - 1;
        let (chunks, tail) = out.as_chunks_mut::<PER>();
        for (&word, chunk) in words.iter().zip(chunks.iter_mut()) {
            let mut w = word;
            for cell in chunk {
                *cell = map[(w & m) as usize];
                w >>= BITS;
            }
        }
        if !tail.is_empty() {
            let mut w = words[chunks.len()];
            for cell in tail {
                *cell = map[(w & m) as usize];
                w >>= BITS;
            }
        }
    }

    /// Fixed-width fields through `convert`, one word at a time: the one
    /// owner for the global-palette value unpack and the list-palette id
    /// unpack, which differ only in the output element type.
    #[inline(always)]
    fn unpack_fixed<const BITS: u32, const PER: usize, T>(
        words: &[u64],
        out: &mut [T],
        convert: impl Fn(u64) -> T,
    ) {
        let m = (1u64 << BITS) - 1;
        let (chunks, tail) = out.as_chunks_mut::<PER>();
        for (&word, chunk) in words.iter().zip(chunks.iter_mut()) {
            let mut w = word;
            for cell in chunk {
                *cell = convert(w & m);
                w >>= BITS;
            }
        }
        if !tail.is_empty() {
            let mut w = words[chunks.len()];
            for cell in tail {
                *cell = convert(w & m);
                w >>= BITS;
            }
        }
    }

    /// All values in index order. Every width a resident section is
    /// built at is specialised — biome list palettes 1-3 bits and
    /// block list palettes 4-8, the 15/16-bit global palette and the
    /// Bedrock caller's 32-bit one — so the per-word count, shift and
    /// mask are compile-time constants, as in `raw` and
    /// `pack_id_words`; only a global width between those (a registry
    /// width no caller here builds) keeps the general form.
    pub(crate) fn unpack(&self, out: &mut [u32]) {
        assert_eq!(out.len(), self.strategy.entries());
        match &self.palette {
            Palette::Single(value) => out.fill(*value),
            Palette::List(list) => match self.bits {
                1 => Self::unpack_mapped_fixed::<1, 64, u32>(&self.words, out, list),
                2 => Self::unpack_mapped_fixed::<2, 32, u32>(&self.words, out, list),
                3 => Self::unpack_mapped_fixed::<3, 21, u32>(&self.words, out, list),
                4 => horizon_simd::unpack::unpack_u4_mapped_u32(&self.words, list, out),
                5 => Self::unpack_mapped_fixed::<5, 12, u32>(&self.words, out, list),
                6 => Self::unpack_mapped_fixed::<6, 10, u32>(&self.words, out, list),
                7 => Self::unpack_mapped_fixed::<7, 9, u32>(&self.words, out, list),
                8 => Self::unpack_mapped_fixed::<8, 8, u32>(&self.words, out, list),
                bits => {
                    let per = 64 / usize::from(bits);
                    let m = mask(bits);
                    let shift = u32::from(bits);
                    for (chunk, &word) in out.chunks_mut(per).zip(&self.words) {
                        let mut w = word;
                        for cell in chunk {
                            *cell = list[(w & m) as usize];
                            w >>= shift;
                        }
                    }
                }
            },
            Palette::Global => match self.bits {
                15 => Self::unpack_fixed::<15, 4, _>(&self.words, out, |v| v as u32),
                16 => Self::unpack_fixed::<16, 4, _>(&self.words, out, |v| v as u32),
                32 => Self::unpack_fixed::<32, 2, _>(&self.words, out, |v| v as u32),
                bits => {
                    let per = 64 / usize::from(bits);
                    let m = mask(bits);
                    let shift = u32::from(bits);
                    for (chunk, &word) in out.chunks_mut(per).zip(&self.words) {
                        let mut w = word;
                        for cell in chunk {
                            *cell = (w & m) as u32;
                            w >>= shift;
                        }
                    }
                }
            },
        }
    }
    /// The stored ids through `map`: `out[i] = map[id of entry i]`, in index
    /// order, the id being a palette id for a list palette and the value
    /// itself for the global one (see `palette`). A single-value palette
    /// stores no ids: `out` is left as it is.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn unpack_ids_mapped<T: Copy>(&self, out: &mut [T], map: &[T]) {
        assert_eq!(out.len(), self.strategy.entries());
        match self.bits {
            0 => {}
            1 => Self::unpack_mapped_fixed::<1, 64, T>(&self.words, out, map),
            2 => Self::unpack_mapped_fixed::<2, 32, T>(&self.words, out, map),
            3 => Self::unpack_mapped_fixed::<3, 21, T>(&self.words, out, map),
            4 => Self::unpack_mapped_fixed::<4, 16, T>(&self.words, out, map),
            5 => Self::unpack_mapped_fixed::<5, 12, T>(&self.words, out, map),
            6 => Self::unpack_mapped_fixed::<6, 10, T>(&self.words, out, map),
            7 => Self::unpack_mapped_fixed::<7, 9, T>(&self.words, out, map),
            8 => Self::unpack_mapped_fixed::<8, 8, T>(&self.words, out, map),
            bits => {
                let per = 64 / usize::from(bits);
                let m = mask(bits);
                let shift = u32::from(bits);
                for (chunk, &word) in out.chunks_mut(per).zip(&self.words) {
                    let mut w = word;
                    for cell in chunk {
                        *cell = map[(w & m) as usize];
                        w >>= shift;
                    }
                }
            }
        }
    }
    /// Specialized `u32` version of [`Self::unpack_ids_mapped`] that uses SIMD for 4-bit storage.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn unpack_ids_mapped_u32(&self, out: &mut [u32], map: &[u32]) {
        assert_eq!(out.len(), self.strategy.entries());
        match self.bits {
            0 => {}
            4 => horizon_simd::unpack::unpack_u4_mapped_u32(&self.words, map, out),
            _ => self.unpack_ids_mapped(out, map),
        }
    }
    /// The palette id of every entry in index order, and the list palette
    /// they index (`get(i)` is `list[ids[i]]`), without looking the values
    /// up; `None` (and `ids` untouched) for a single-value or global palette.
    /// `ids` must hold one slot per entry either way, as in `unpack` and
    /// `canonical_palette_ids`: a wrong-length buffer is a caller defect
    /// even on the `None` path, not a buffer to silently leave as it was.
    pub(crate) fn unpack_ids(&self, ids: &mut [u16]) -> Option<&[u32]> {
        assert_eq!(ids.len(), self.strategy.entries());
        let Palette::List(list) = &self.palette else {
            return None;
        };
        match self.bits {
            1 => Self::unpack_fixed::<1, 64, _>(&self.words, ids, |v| v as u16),
            2 => Self::unpack_fixed::<2, 32, _>(&self.words, ids, |v| v as u16),
            3 => Self::unpack_fixed::<3, 21, _>(&self.words, ids, |v| v as u16),
            4 => horizon_simd::unpack::unpack_u4_to_u16(&self.words, ids),
            5 => Self::unpack_fixed::<5, 12, _>(&self.words, ids, |v| v as u16),
            6 => Self::unpack_fixed::<6, 10, _>(&self.words, ids, |v| v as u16),
            7 => Self::unpack_fixed::<7, 9, _>(&self.words, ids, |v| v as u16),
            8 => horizon_simd::unpack::unpack_u8_to_u16(&self.words, ids),
            bits => {
                let per = 64 / usize::from(bits);
                let m = mask(bits);
                let shift = u32::from(bits);
                for (chunk, &word) in ids.chunks_mut(per).zip(&self.words) {
                    let mut w = word;
                    for cell in chunk {
                        *cell = (w & m) as u16;
                        w >>= shift;
                    }
                }
            }
        }
        Some(list)
    }
    /// Distinct values in first-occurrence order and, in `ids`, each entry's
    /// index into that palette, whatever configuration is resident. This is
    /// the export a foreign wire format re-packs from: Bedrock subchunk
    /// storage packs these indices into its own 32-bit words at its own
    /// allowed widths, so palette construction and index assignment stay
    /// here and the caller owns only its word packing. Unlike `Self::pack`
    /// it hands back per-entry ids, not Java-width packed words. Unused or
    /// duplicate resident palette entries are dropped, as in `pack`; a
    /// single value yields a one-entry palette and all-zero ids.
    pub fn canonical_palette_ids(&self, ids: &mut [u16]) -> Vec<u32> {
        assert_eq!(ids.len(), self.strategy.entries());
        match &self.palette {
            Palette::Single(value) => {
                ids.fill(0);
                vec![*value]
            }
            Palette::List(list) => {
                // Resident ids first, then remap in place to
                // first-occurrence order through the shared dedupe —
                // unless the resident palette already is that canonical
                // form (the `Saved::Resident` marker: distinct values,
                // each used, first used in index order; `from_values`
                // builds exactly that and `set` clears the marker on a
                // changed cell). The Bedrock encode path builds the
                // container from the values and exports it straight
                // back, so re-deduping there would repeat the
                // first-occurrence scan `palette_ids` just did, plus a
                // remap allocation and a rewrite of every id.
                let resident = self.unpack_ids(ids).expect("list palette");
                debug_assert_eq!(resident.len(), list.len());
                if matches!(self.saved_nbt.get(), Some(Saved::Resident)) {
                    return list.clone();
                }
                let (palette, remap) =
                    canonical_remap(list, ids.iter().map(|&id| usize::from(id)));
                // Identity on every used entry (`u32::MAX` marks an
                // unused resident entry, which no stored id names):
                // the ids just unpacked already are the canonical
                // ids, so rewriting all 4,096 of them through the
                // remap below would store each one back unchanged.
                // That is the loaded-container case the resident
                // marker cannot cover -- a wider resident width than
                // the saved width, dirty padding, or unused entries
                // trailing the used ones each keep the marker from
                // being earned, so every export reached the rewrite.
                // The check reads at most the 256-entry remap and
                // stops at its first non-identity entry, where the
                // rewrite it can skip walks every entry.
                let identity = remap
                    .iter()
                    .enumerate()
                    .all(|(id, &canon)| canon == u32::MAX || canon == id as u32);
                // The dedupe just proved the resident palette distinct,
                // fully used and first-used in index order (identity
                // remap, nothing dropped); with the saved width and
                // zero padding that is exactly the saved form, so mark
                // it instead of re-deduping on every later export or
                // save of a loaded container. A changed cell clears
                // the marker in `set`, as for one earned any other way.
                // A palette as long as the list leaves no entry
                // unused, so the identity above has no `u32::MAX`
                // case here.
                if palette.len() == list.len()
                    && palette.len() >= 2
                    && identity
                    && matches!(
                        self.strategy.config(ceil_log2(list.len())),
                        Config::List(bits) if bits == self.bits
                    )
                    && self.padding_clean()
                {
                    let _ = self.saved_nbt.set(Saved::Resident);
                }
                if palette.len() == 1 {
                    // One distinct value in every cell, under
                    // whatever resident id (the rest of the palette
                    // stale): every canonical id is 0, found by a
                    // fill instead of a remap lookup per entry.
                    ids.fill(0);
                } else if !identity {
                    for id in ids.iter_mut() {
                        *id = remap[usize::from(*id)] as u16;
                    }
                }
                palette
            }
            Palette::Global => {
                // A container `from_values` built already holds the
                // first-occurrence palette and ids `palette_ids`
                // computed there (see `CanonicalGlobal`): copying the
                // ids out replaces deduping the same entries again
                // through the hash map below, which a loaded or
                // grown-into global palette still needs.
                if let Some(cache) = self.canonical_global.get() {
                    debug_assert_eq!(cache.ids.len(), ids.len());
                    for (out, &id) in ids.iter_mut().zip(&cache.ids) {
                        *out = id as u16;
                    }
                    return cache.palette.clone();
                }
                // Global means the distinct count already outgrew the
                // 8-bit list palette (>256 for blocks; the Bedrock caller
                // reaches here with full i32 hashes at 32 bits), so a
                // linear `position` scan per entry is quadratic in the
                // distinct count — up to ~4096 distinct values in one
                // subchunk. A hash lookup keeps first-occurrence palette
                // order and per-entry ids identical at linear cost; the
                // run cache still answers repeats of the previous value
                // without hashing.
                let mut palette: Vec<u32> = Vec::new();
                // As in `palette_ids`: lookup only, first-occurrence order
                // is `palette`'s, so the fast integer hasher is output-neutral.
                let mut lookup: FxHashMap<u32, u16> =
                    FxHashMap::with_capacity_and_hasher(512, Default::default());
                let mut last: Option<(u32, u16)> = None;
                // Stored ids are the values themselves, packed `per` to a
                // word: read them word by word instead of `get(i)` per
                // entry (bounds assert + `locate` each). At the Bedrock
                // caller's 32 bits that is two hashes per word, low half
                // first — the same entry order `get` returned.
                let per = 64 / usize::from(self.bits);
                let field = mask(self.bits);
                for (chunk, &word) in ids.chunks_mut(per).zip(&self.words) {
                    let mut rest = word;
                    for id in chunk {
                        let value = (rest & field) as u32;
                        rest >>= self.bits;
                        *id = match last {
                            Some((v, canon)) if v == value => canon,
                            _ => *lookup.entry(value).or_insert_with(|| {
                                palette.push(value);
                                palette.len() as u16 - 1
                            }),
                        };
                        last = Some((value, *id));
                    }
                }
                palette
            }
        }
    }
    /// A container holding `values` in the smallest configuration for their
    /// distinct count, with palette ids in first-occurrence order, like a
    /// container unpacked from disk.
    pub fn from_values(strategy: Strategy, values: &[u32]) -> Self {
        strategy.validate();
        assert_eq!(values.len(), strategy.entries());
        // A uniform section (air or stone, most of a column) is the
        // single-value container outright: `palette_ids` would build a
        // 4,096-entry id vector only for `build` to discard it. The
        // opening run is measured once, eight entries at a time: a
        // mixed section hands it to `palette_ids_after_opening_run`,
        // which starts past the run instead of re-walking it to assign
        // its zero ids one entry at a time.
        let run = opening_run(values);
        if run == values.len() {
            return Self::new(strategy, values[0]);
        }
        let (palette, ids) = palette_ids_after_opening_run(values, run);
        let (container, global_palette) = Self::build(strategy, palette, &ids);
        if matches!(container.palette, Palette::List(_)) {
            // `palette_ids` yields distinct values in first-occurrence
            // order with every entry used, `build` stores them at the
            // saved width and `pack_id_words` zeroes the padding: the
            // resident form already is the saved form, so mark it now
            // instead of letting the first save or canonical export
            // rediscover that by rescanning every entry. A changed
            // cell clears the marker in `set`, as for a marker earned
            // through `pack_nbt`.
            let _ = container.saved_nbt.set(Saved::Resident);
        } else if let Some(palette) = global_palette {
            // The global storage keeps the values, not the palette
            // and ids `palette_ids` just computed: retain both
            // (already allocated; `build` hands the palette back
            // instead of dropping it) so the canonical export and
            // `pack` read them instead of deduping the same entries
            // again. A changed cell clears the cache in `set`.
            let _ = container
                .canonical_global
                .set(Arc::new(CanonicalGlobal { palette, ids }));
        }
        container
    }
    /// A container over a distinct-value `palette` and an id per entry.
    /// The palette comes back only for the global configuration, whose
    /// storage does not hold it, so `from_values` can retain it as the
    /// canonical palette (see `CanonicalGlobal`); `from_packed`, whose
    /// palette may carry duplicate or unused entries and so is not
    /// canonical, drops it.
    fn build(strategy: Strategy, palette: Vec<u32>, ids: &[u32]) -> (Self, Option<Vec<u32>>) {
        let config = strategy.config(ceil_log2(palette.len()));
        match config {
            Config::Single => (Self::new(strategy, palette[0]), None),
            Config::List(bits) => (
                Self {
                    strategy,
                    bits,
                    words: pack_id_words(bits, ids),
                    identity: Identity::default(),
                    palette: Palette::List(palette),
                    saved_nbt: OnceLock::new(),
                    packed_once: Seen::default(),
                    canonical_global: OnceLock::new(),
                },
                None,
            ),
            Config::Global => {
                strategy.validate();
                let bits = strategy.global_bits;
                (
                    Self {
                        strategy,
                        bits,
                        // The global palette stores the values themselves at
                        // `bits` width, and `pack_words` masks each field:
                        // a used value wider than that (a registry id past
                        // Java's width, or a Bedrock hash built at less
                        // than the caller's 32) would silently truncate
                        // and read back as a different value, so name it
                        // here. Unused palette entries are never stored
                        // and stay tolerated, as in `from_packed`. At the
                        // Bedrock caller's 32 bits every `u32` hash fits,
                        // so that width packs two values per word directly
                        // (low half first, as `pack_words` lays them out)
                        // instead of polling the general iterator form,
                        // which re-derives the per-word count, the running
                        // shift and the field mask from the run-time width
                        // for every entry of the section.
                        words: if bits == 32 {
                            let (pairs, tail) = ids.as_chunks::<2>();
                            let mut words: Vec<u64> = pairs
                                .iter()
                                .map(|pair| {
                                    u64::from(palette[pair[0] as usize])
                                        | (u64::from(palette[pair[1] as usize]) << 32)
                                })
                                .collect();
                            if let [last] = tail {
                                words.push(u64::from(palette[*last as usize]));
                            }
                            words
                        } else {
                            pack_words(
                                bits,
                                ids.len(),
                                ids.iter().map(|&id| {
                                    let value = palette[id as usize];
                                    assert!(
                                        value >> bits == 0,
                                        "global palette value {value} does not fit in {bits} bits"
                                    );
                                    value
                                }),
                            )
                        },
                        identity: Identity::default(),
                        palette: Palette::Global,
                        saved_nbt: OnceLock::new(),
                        packed_once: Seen::default(),
                        canonical_global: OnceLock::new(),
                    },
                    Some(palette),
                )
            }
        }
    }
    /// `PalettedContainer.read`: the container as sent on the wire. `bits` is
    /// the leading byte, `palette` the VarInt entries (a single one for
    /// `bits == 0`, none for the global palette) and `words` the longs.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_wire(
        strategy: Strategy,
        bits: u8,
        palette: Vec<u32>,
        words: Vec<u64>,
    ) -> Result<Self, PaletteError> {
        Self::from_wire_impl(strategy, bits, palette, words)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn from_wire(
        strategy: Strategy,
        bits: u8,
        palette: Vec<u32>,
        words: Vec<u64>,
    ) -> Result<Self, PaletteError> {
        Self::from_wire_impl(strategy, bits, palette, words)
    }
    fn from_wire_impl(
        strategy: Strategy,
        bits: u8,
        palette: Vec<u32>,
        words: Vec<u64>,
    ) -> Result<Self, PaletteError> {
        strategy.validate();
        // Java `read` hands the leading byte to
        // `getConfigurationForBitCount` and builds the storage at the
        // configuration's width, so alias bytes are accepted and
        // normalized: 1-3 for blocks select the linear palette whose
        // storage is 4 bits, and any byte past the list range (blocks
        // >8, biomes >3) selects the global palette at `global_bits`.
        // `to_wire` then re-emits the canonical storage width, as
        // Java's `write` emits `storage.getBits()`. The palette cap
        // below is likewise the configuration's (a linear palette
        // holds 16 entries however small the leading byte was).
        let config = strategy.config(bits);
        let storage_bits = strategy.storage_bits(config);
        let expected = storage_len(storage_bits, strategy.entries());
        if words.len() != expected {
            return Err(PaletteError::BadStorage {
                expected,
                actual: words.len(),
            });
        }
        match config {
            Config::Single => {
                if palette.len() != 1 {
                    return Err(PaletteError::BadPalette { len: palette.len() });
                }
                Ok(Self::new(strategy, palette[0]))
            }
            Config::List(bits) => {
                if palette.is_empty() || palette.len() > 1 << bits {
                    return Err(PaletteError::BadPalette { len: palette.len() });
                }
                let container = Self {
                    strategy,
                    bits,
                    palette: Palette::List(palette),
                    words,
                    identity: Identity::default(),
                    saved_nbt: OnceLock::new(),
                    packed_once: Seen::default(),
                    canonical_global: OnceLock::new(),
                };
                container.check_indices()?;
                Ok(container)
            }
            Config::Global => {
                // The global palette lists no entries on the wire; a
                // non-empty `palette` here is caller error, not data to
                // silently drop.
                if !palette.is_empty() {
                    return Err(PaletteError::BadPalette { len: palette.len() });
                }
                Ok(Self {
                    strategy,
                    bits: storage_bits,
                    palette: Palette::Global,
                    words,
                    identity: Identity::default(),
                    saved_nbt: OnceLock::new(),
                    packed_once: Seen::default(),
                    canonical_global: OnceLock::new(),
                })
            }
        }
    }
    /// Rejects a stored index at or past the palette: the same inputs are
    /// accepted as an entry-by-entry scan accepts, and the same first offending
    /// entry is named. One whole word is checked at once: adding `2^bits - len`
    /// to a word lifts every field by that much, so a field carries out of its
    /// own bits exactly when its index is past the palette. A carry out of a
    /// field that a previous field's carry reached adds one more, so such a
    /// field can only look bad where a genuinely bad field precedes it in the
    /// same word; the word is then rescanned entry by entry for the error.
    fn check_indices(&self) -> Result<(), PaletteError> {
        let Palette::List(list) = &self.palette else {
            return Ok(());
        };
        let len = list.len();
        debug_assert!(len >= 1);
        debug_assert_eq!(
            self.words.len(),
            storage_len(self.bits, self.strategy.entries())
        );
        let bits = usize::from(self.bits);
        if len == 1 << bits {
            // Every field is a palette entry.
            return Ok(());
        }
        let per = 64 / bits;
        let entries = self.strategy.entries();
        // One in the low bit of each field of a word, the field's top bit, and
        // the bias that overflows a field whose index is `len` or more.
        let ones = field_ones(bits);
        let bias = ones * ((1u64 << bits) - len as u64);
        let top = ones << (bits - 1);
        let full = entries / per;
        let (whole, tail) = self.words.split_at(full);
        for &word in whole {
            let sum = word.wrapping_add(bias);
            if carry_out(word, bias, sum) & top != 0 {
                return Err(first_bad(word, per, bits, len));
            }
        }
        // The last word's fields past `entries` are padding: whatever they
        // hold, the scan never reads them.
        let rest = entries - full * per;
        if rest > 0
            && let Some(&word) = tail.first()
        {
            let used = (1u64 << (rest * bits)) - 1;
            let sum = word.wrapping_add(bias & used);
            if carry_out(word, bias & used, sum) & top & used != 0 {
                return Err(first_bad(word, rest, bits, len));
            }
        }
        Ok(())
    }
    /// `PalettedContainer.write`: the leading bits byte, the palette entries
    /// (none for the global palette) and the raw longs, exactly as resident.
    #[cfg(any(test, feature = "test-support"))]
    pub fn to_wire(&self) -> (u8, Vec<u32>, &[u64]) {
        self.to_wire_impl()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn to_wire(&self) -> (u8, Vec<u32>, &[u64]) {
        self.to_wire_impl()
    }
    fn to_wire_impl(&self) -> (u8, Vec<u32>, &[u64]) {
        let palette = match &self.palette {
            Palette::Single(value) => vec![*value],
            Palette::List(list) => list.clone(),
            Palette::Global => Vec::new(),
        };
        (self.bits, palette, &self.words)
    }
    /// `PalettedContainer.pack`: distinct values in index order, indices
    /// re-encoded for the saved bit width.
    #[cfg(any(test, feature = "test-support"))]
    pub fn pack(&self) -> Packed {
        self.pack_impl(true)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn pack(&self) -> Packed {
        self.pack_impl(true)
    }
    /// `mark_resident`: whether proving the resident form is the saved
    /// form may record the `Saved::Resident` marker. Direct `pack`
    /// (and a budgeted `pack_nbt`) may; an unbudgeted `pack_nbt` save
    /// records nothing, so it must not earn the marker as a side
    /// effect of packing — resident detection is the budgeted save's
    /// job, and `packed_once` likewise stays untouched there.
    fn pack_impl(&self, mark_resident: bool) -> Packed {
        // The resident marker (see `from_values`) already proves the
        // palette and words are the saved form — distinct values, each
        // used in index order, saved width, zero padding — so neither
        // the uniform scan nor `pack_list`'s dedupe has anything to
        // find. Two or more distinct used values also cannot be
        // uniform, so this cannot pre-empt the single-value form.
        if matches!(self.saved_nbt.get(), Some(Saved::Resident))
            && let Palette::List(list) = &self.palette
        {
            return Packed {
                palette: list.clone(),
                bits: self.bits,
                data: Some(self.words.clone()),
            };
        }
        // A global container `from_values` built holds its canonical
        // palette and ids (see `CanonicalGlobal`): its distinct count
        // already outgrew the list palette, so it cannot be uniform,
        // and packing from the cache replaces the unpack and second
        // dedupe at the tail of this function. A budgeted `pack_nbt`
        // still records its own copy from this result as before.
        if let Some(cache) = self.canonical_global.get() {
            let bits = match self.strategy.config(ceil_log2(cache.palette.len())) {
                Config::Single => 0,
                Config::List(bits) => bits,
                Config::Global => ceil_log2(cache.palette.len()),
            };
            return Packed {
                palette: cache.palette.clone(),
                bits,
                data: (bits != 0).then(|| pack_id_words(bits, &cache.ids)),
            };
        }
        let entries = self.strategy.entries();
        // One value in every cell (air, stone, a filled section): the packed
        // form is that value and no indices, which `uniform` reads off the
        // stored words. Unpacking the 4,096 cells first to discover the same
        // thing is most of a section's save cost, and most sections of a
        // column hold one value.
        if let Some(value) = self.uniform() {
            return Packed {
                palette: vec![value],
                bits: 0,
                data: None,
            };
        }
        if let Palette::List(list) = &self.palette {
            return self.pack_list(list, mark_resident);
        }
        let mut values = vec![0u32; entries];
        self.unpack(&mut values);
        let (palette, ids) = palette_ids(&values);
        let bits = match self.strategy.config(ceil_log2(palette.len())) {
            Config::Single => 0,
            Config::List(bits) => bits,
            Config::Global => ceil_log2(palette.len()),
        };
        let data = (bits != 0).then(|| pack_id_words(bits, &ids));
        Packed {
            palette,
            bits,
            data,
        }
    }

    /// Whether every word's padding bits — above a full word's entries
    /// at widths that do not divide 64, and the final word's tail — are
    /// zero, as the saved form writes them. The loaders preserve
    /// padding, so a resident word carrying any is not already saved
    /// form however canonical its palette is.
    fn padding_clean(&self) -> bool {
        let entries = self.strategy.entries();
        let bits = usize::from(self.bits);
        if bits == 0 {
            return self.words.is_empty();
        }
        if bits > 64 {
            // No field fits a word, so every word is all padding.
            return self.words.iter().all(|&word| word == 0);
        }
        // Every full word uses the same `per * bits` low bits, so the
        // used count is derived once instead of per word — and at the
        // widths that divide 64 (1/2/4/8, the common list palettes)
        // full words have no padding at all, leaving only the final
        // word's tail (and any words past the entries, which are all
        // padding) to check.
        let per = 64 / bits;
        let full = entries / per;
        let tail = entries - full * per;
        let (whole, rest) = self.words.split_at(full.min(self.words.len()));
        if per * bits < 64 && whole.iter().any(|&word| word >> (per * bits) != 0) {
            return false;
        }
        match rest.split_first() {
            None => true,
            Some((&word, extra)) => {
                let used = tail * bits;
                (used >= 64 || word >> used == 0) && extra.iter().all(|&word| word == 0)
            }
        }
    }

    /// `Self::pack` for a list palette: the canonical palette is the
    /// distinct resident values in first-use order, found by scanning the
    /// stored ids once (a remap table of at most 256 entries, `list.len()`
    /// by construction). A second scan re-packs the remapped ids at the
    /// saved width, or clones the resident words outright when the remap
    /// is the identity on every used entry at that same width: the stored
    /// ids already are the canonical ids, so only the padding bits the
    /// saved form zeroes need masking off each word (an unused resident
    /// entry past the used ones changes no stored id either). The
    /// resident marker is stricter — every entry used, no duplicates,
    /// zero padding — as below. No 4,096-value unpack or per-entry id
    /// vector either way.
    fn pack_list(&self, list: &[u32], mark_resident: bool) -> Packed {
        let entries = self.strategy.entries();
        let in_bits = usize::from(self.bits);
        debug_assert!(in_bits > 0 && in_bits < 64);
        let in_per = 64 / in_bits;
        let in_mask = (1u64 << in_bits) - 1;
        // Canonical palette and remap from the shared dedupe, fed the
        // stored ids word by word.
        let word_entries = |n: usize| in_per.min(entries.saturating_sub(n * in_per));
        let (palette, remap) = canonical_remap(
            list,
            self.words.iter().enumerate().flat_map(|(n, &word)| {
                (0..word_entries(n))
                    .map(move |k| ((word >> (k * in_bits)) & in_mask) as usize)
            }),
        );
        if palette.len() == 1 {
            return Packed {
                palette,
                bits: 0,
                data: None,
            };
        }
        let bits = match self.strategy.config(ceil_log2(palette.len())) {
            Config::Single => 0,
            Config::List(bits) => bits,
            Config::Global => ceil_log2(palette.len()),
        };
        // Identity on every used entry (`u32::MAX` marks an unused
        // resident entry, which no stored id names): at the resident
        // width the stored ids already are the canonical ids, so the
        // saved words are the resident words with their padding masked
        // off. Re-packing entry by entry here — the old path whenever
        // the padding was dirty or an entry had gone unused, however
        // canonical the ids — rewrote every cell to change only
        // padding bits, on every pack of such a container (the marker
        // below is never earned while either holds, so nothing later
        // short-circuits it).
        if bits == self.bits
            && self.words.len() == storage_len(self.bits, entries)
            && remap
                .iter()
                .enumerate()
                .all(|(id, &canon)| canon == u32::MAX || canon == id as u32)
        {
            // Padding is whatever sits above each word's entries
            // (full-word padding at widths that do not divide 64, and
            // the final word's tail) — the saved form zeroes all of
            // it, so a resident word carrying any is not already
            // saved form. Only this branch reads whether it is clean
            // (the marker below, and clone vs mask): the
            // single-value return above and the re-pack below zero
            // padding by construction, so scanning every word for it
            // before those paths was work whose answer was thrown
            // away on every such pack.
            let padding_clean = self.padding_clean();
            // The marker needs the exact saved form, stricter than
            // the clone above: every resident entry used (palette as
            // long as the list, which with the identity remap also
            // proves the values distinct) and zero padding. Record
            // it so the next pack, export or budgeted save reads it
            // in place instead of repeating this scan — unless the
            // caller is an unbudgeted save, which records nothing
            // (see `pack_impl`). If a budgeted copy already occupies
            // the slot the set simply fails and that copy keeps
            // serving saves.
            if mark_resident && padding_clean && palette.len() == list.len() {
                let _ = self.saved_nbt.set(Saved::Resident);
            }
            let data = if padding_clean {
                self.words.clone()
            } else {
                self.words
                    .iter()
                    .enumerate()
                    .map(|(n, &word)| {
                        let used = word_entries(n) * in_bits;
                        if used >= 64 {
                            word
                        } else {
                            word & ((1u64 << used) - 1)
                        }
                    })
                    .collect()
            };
            return Packed {
                palette,
                bits,
                data: Some(data),
            };
        }
        let out_bits = usize::from(bits);
        let out_per = 64 / out_bits;
        let mut words: Vec<u64> = Vec::with_capacity(storage_len(bits, entries));
        let mut src_word = 0usize;
        let mut src_shift = 0u32;
        let mut src_left = in_per;
        let mut produced = 0usize;
        while produced < entries {
            let count = (entries - produced).min(out_per);
            let mut word = 0u64;
            let mut shift = 0u32;
            for _ in 0..count {
                if src_left == 0 {
                    src_word += 1;
                    src_shift = 0;
                    src_left = in_per;
                }
                let id = ((self.words[src_word] >> src_shift) & in_mask) as usize;
                src_shift += in_bits as u32;
                src_left -= 1;
                word |= u64::from(remap[id]) << shift;
                shift += bits as u32;
            }
            words.push(word);
            produced += count;
        }
        Packed {
            palette,
            bits,
            data: Some(words),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn pack_nbt_fields(
        palette: &[u32],
        data: Option<Vec<i64>>,
        name: impl FnMut(u32) -> Tag,
    ) -> Tag {
        let mut fields = vec![(
            "palette",
            Tag::List(palette.iter().copied().map(name).collect()),
        )];
        if let Some(words) = data {
            fields.push(("data", Tag::LongArray(words)));
        }
        Tag::compound(fields)
    }

    /// Canonical `palette` and `data` NBT compound for a saved section.
    ///
    /// When `budget` is `Some`, a non-uniform container caches its canonical
    /// palette ids and packed `data` words lazily on a repeat save within the
    /// budget's byte cap. Repeated saves of an unchanged container (or clones
    /// sharing the entry) reuse those words and re-resolve `name` against the
    /// caller's current registry. Mutating a cell via `Self::set` drops the
    /// entry and releases its budget reservation when the last owner drops.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn pack_nbt(
        &self,
        budget: Option<&Arc<SavedPaletteBudget>>,
        name: impl FnMut(u32) -> Tag,
    ) -> Tag {
        let count = |pick: fn(&SavedPaletteCounters) -> &AtomicUsize| {
            if let Some(budget) = budget {
                pick(&budget.stats).fetch_add(1, Ordering::Relaxed);
            }
        };
        match self.saved_nbt.get() {
            Some(Saved::Resident) => {
                if let Palette::List(list) = &self.palette {
                    count(|c| &c.resident);
                    return Self::pack_nbt_fields(list, Some(words_to_i64(&self.words)), name);
                }
            }
            // The cached copy is already charged to the budget that admitted
            // it; reusing it under another budget (or none) allocates no new
            // retained copy, so it is a hit either way — as the `Resident`
            // arm above already is. Re-packing here would also leave
            // `packed_once` set with the stale entry still occupying the
            // slot, so the new budget could never admit its own copy.
            Some(Saved::Owned(saved)) => {
                count(|c| &c.hits);
                return Self::pack_nbt_fields(&saved.ids, Some(saved.words.to_vec()), name);
            }
            // `packed_once` is set only by a budgeted save that already
            // ran this check and packed instead (an edit or a clone resets
            // it, and an unbudgeted save never sets it), so a set flag
            // proves the resident form was already ruled out for the
            // current entries: rescanning every entry on each later save
            // -- the second save of a stale container, and every save of
            // a uniform one whose packed form has no `data` to cache --
            // would only rediscover that.
            None if budget.is_some()
                && !self.packed_once.0.load(Ordering::Relaxed)
                && self.resident_is_saved_form() =>
            {
                let _ = self.saved_nbt.set(Saved::Resident);
                if let Palette::List(list) = &self.palette {
                    count(|c| &c.resident);
                    return Self::pack_nbt_fields(list, Some(words_to_i64(&self.words)), name);
                }
            }
            None => {}
        }
        count(|c| &c.packs);
        // Only a budgeted save may record anything (the resident
        // marker here, `packed_once`/a cached copy below); an
        // unbudgeted save packs without earning the marker, so the
        // first budgeted save still runs resident detection itself.
        let Packed { palette, data, .. } = self.pack_impl(budget.is_some());
        let data = data.map(|words| words_to_i64(&words));
        if let (Some(budget), None) = (budget, self.saved_nbt.get()) {
            match data.as_deref() {
                // No `data` to cache (a uniform container): still record
                // the budgeted pack, so later saves skip the resident-form
                // scan above instead of repeating it forever. The packed
                // form cannot gain `data` without an edit, and an edit
                // clears the flag, so this cannot earn a copy early.
                None => self.packed_once.0.store(true, Ordering::Relaxed),
                // Keep a copy only once a save has seen this container
                // unchanged.
                Some(words) if self.packed_once.0.swap(true, Ordering::Relaxed) => {
                    let charge = std::mem::size_of::<SavedNbt>()
                        + 2 * std::mem::size_of::<usize>()
                        + std::mem::size_of_val(palette.as_slice())
                        + std::mem::size_of_val(words);
                    if budget.reserve(charge) {
                        budget.stats.admitted.fetch_add(1, Ordering::Relaxed);
                        let _ = self.saved_nbt.set(Saved::Owned(Arc::new(SavedNbt {
                            budget: Arc::clone(budget),
                            charge,
                            ids: palette.as_slice().into(),
                            words: words.into(),
                        })));
                    } else {
                        budget.stats.rejected.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Some(_) => {}
            }
        }
        Self::pack_nbt_fields(&palette, data, name)
    }

    /// Whether `palette` and `words` are exactly what `Self::pack` writes: a
    /// list palette of two or more distinct values, each used, first used in
    /// index order, in the width `pack` picks, with zero padding. Loaded
    /// containers are, until an edit leaves an unused or reordered entry.
    /// Duplicate values (different saved names resolving to one id on load)
    /// are not the saved form: `pack` canonicalizes them away.
    #[cfg_attr(not(test), allow(dead_code))]
    fn resident_is_saved_form(&self) -> bool {
        let Palette::List(list) = &self.palette else {
            return false;
        };
        let entries = self.strategy.entries();
        if list.len() < 2 || self.bits == 0 || self.words.len() != storage_len(self.bits, entries) {
            return false;
        }
        // The saved width for this palette length: a list width caps
        // the palette at 256 entries, which the distinct check below
        // relies on for its stack table.
        if !matches!(self.strategy.config(ceil_log2(list.len())), Config::List(b) if b == self.bits)
        {
            return false;
        }
        // `pack` writes distinct values only; a repeated value would come
        // back as a shorter palette (or a single value, with no data).
        // A scan finds a repeat in a small palette, the stack table in
        // a larger one — sorting a copy of the palette to look for
        // equal neighbours cost more than either on every first
        // budgeted save of a loaded container.
        let distinct = if list.len() <= 16 {
            list.iter()
                .enumerate()
                .all(|(i, &value)| !list[..i].contains(&value))
        } else {
            let mut seen = SeenTable::empty();
            list.iter().enumerate().all(|(i, &value)| {
                let (slot, found) = seen.find_or_empty(value);
                if found.is_some() {
                    false
                } else {
                    seen.insert_at(slot, value, i as u32);
                    true
                }
            })
        };
        if !distinct {
            return false;
        }
        // First use in index order: entry ids may repeat an id already
        // first-used or first-use exactly the next one. Once every
        // palette entry has been first-used that way the rest of the
        // section can only repeat ids already decided (stored ids are
        // palette indices by construction and load validation, as
        // `canonical_remap`'s callers already rely on), so stop there
        // instead of shifting out all 4,096 entries — a loaded saved
        // form usually first-uses its palette within the first rows.
        // The padding check still covers every word, including the
        // ones past where this scan stopped.
        let per = 64 / usize::from(self.bits);
        let slot_mask = (1u64 << self.bits) - 1;
        let mut next = 0u64;
        'scan: for (n, &word) in self.words.iter().enumerate() {
            let count = per.min(entries - n * per);
            let mut rest = word;
            for _ in 0..count {
                let id = rest & slot_mask;
                rest >>= self.bits;
                if id > next {
                    return false;
                }
                next += u64::from(id == next);
                if next == list.len() as u64 {
                    break 'scan;
                }
            }
        }
        next == list.len() as u64 && self.padding_clean()
    }

    /// `PalettedContainer.unpack`: a container from the saved form.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_packed(
        strategy: Strategy,
        palette: Vec<u32>,
        data: Option<&[u64]>,
    ) -> Result<Self, PaletteError> {
        Self::from_packed_impl(strategy, palette, data)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn from_packed(
        strategy: Strategy,
        palette: Vec<u32>,
        data: Option<&[u64]>,
    ) -> Result<Self, PaletteError> {
        Self::from_packed_impl(strategy, palette, data)
    }
    fn from_packed_impl(
        strategy: Strategy,
        palette: Vec<u32>,
        data: Option<&[u64]>,
    ) -> Result<Self, PaletteError> {
        strategy.validate();
        if palette.is_empty() {
            return Err(PaletteError::BadPalette { len: 0 });
        }
        let config = strategy.config(ceil_log2(palette.len()));
        let entries = strategy.entries();
        let disc_bits = match config {
            Config::Single => {
                // The saved form of a single value carries no `data`
                // (`pack` writes none): a non-empty array here is
                // corrupt saved data to name, not words to silently
                // drop, as a wrong-length array is for every other
                // configuration below. An empty array is no data.
                if let Some(data) = data
                    && !data.is_empty()
                {
                    return Err(PaletteError::BadStorage {
                        expected: 0,
                        actual: data.len(),
                    });
                }
                return Ok(Self::new(strategy, palette[0]));
            }
            Config::List(bits) => bits,
            Config::Global => ceil_log2(palette.len()),
        };
        let data = data.ok_or(PaletteError::BadStorage {
            expected: storage_len(disc_bits, entries),
            actual: 0,
        })?;
        let expected = storage_len(disc_bits, entries);
        if data.len() != expected {
            return Err(PaletteError::BadStorage {
                expected,
                actual: data.len(),
            });
        }
        if let Config::List(bits) = config {
            // List palettes already use the saved indices as resident storage.
            // Validate them without allocating an unpacked copy that is unused.
            let container = Self {
                strategy,
                bits,
                words: data.to_vec(),
                identity: Identity::default(),
                palette: Palette::List(palette),
                saved_nbt: OnceLock::new(),
                packed_once: Seen::default(),
                canonical_global: OnceLock::new(),
            };
            container.check_indices()?;
            return Ok(container);
        }
        // Read the saved indices word by word, as the global export
        // in `canonical_palette_ids` does, instead of `read` per
        // entry: `locate` re-derives the word and shift (a table
        // load and a multiply) for every one of the 4,096 entries,
        // where shifting each word's fields out in turn derives
        // them once per word. Entry order is unchanged, so the
        // first `BadIndex`/`BadValue` named is the same one, and
        // the last word's padding fields past `entries` stay
        // unread, as they were when the loop stopped at `entries`.
        // The global configuration puts `disc_bits` past the list
        // range (blocks at least 9, biomes at least 4), so the
        // per-word count below never divides by zero.
        let mut ids = Vec::with_capacity(entries);
        let per = 64 / usize::from(disc_bits);
        let field = mask(disc_bits);
        for (n, &word) in data.iter().enumerate() {
            let count = per.min(entries - n * per);
            let mut rest = word;
            for _ in 0..count {
                let index = (rest & field) as u32;
                rest >>= disc_bits;
                if index as usize >= palette.len() {
                    return Err(PaletteError::BadIndex {
                        index,
                        palette: palette.len(),
                    });
                }
                // `build` stores this cell's value in the global palette
                // at `global_bits` width: corrupt saved data naming a
                // value past that width is an error here, not a silently
                // truncated cell (an unused entry past the width is
                // never stored and stays tolerated).
                let value = palette[index as usize];
                if strategy.global_bits < 32 && value >> strategy.global_bits != 0 {
                    return Err(PaletteError::BadValue {
                        value,
                        bits: strategy.global_bits,
                    });
                }
                ids.push(index);
            }
        }
        Ok(Self::build(strategy, palette, &ids).0)
    }
    /// Whether any palette entry may satisfy `predicate` (`maybeHas`):
    /// entries no longer used by any position still count, and the global
    /// palette answers `true` unconditionally, as Java's `GlobalPalette`
    /// does — it holds no entry list to scan, and enumerating its id space
    /// would be 2^16 predicate calls at Java width and 2^32 at the Bedrock
    /// caller's 32-bit width. Use [`Self::has`] for the exact answer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn maybe_has(&self, mut predicate: impl FnMut(u32) -> bool) -> bool {
        match &self.palette {
            Palette::Single(value) => predicate(*value),
            Palette::List(list) => list.iter().any(|&v| predicate(v)),
            Palette::Global => true,
        }
    }
    /// Whether any entry satisfies `predicate`. Unlike [`Self::maybe_has`],
    /// palette entries no entry uses any more don't count.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn has(&self, mut predicate: impl FnMut(u32) -> bool) -> bool {
        let list = match &self.palette {
            Palette::Single(value) => return predicate(*value),
            Palette::List(list) => list,
            Palette::Global => {
                // Stored ids are the values, packed `per` to a word:
                // shift each word's fields out in turn instead of
                // `raw(i)` per entry (a word-index division and a
                // bounds check each), as the global export in
                // `canonical_palette_ids` already does. Fields past
                // `entries` in the last word are padding and stay
                // unread, so the predicate sees exactly the entries,
                // in entry order, stopping at the first match — the
                // same calls the per-entry scan made.
                let entries = self.strategy.entries();
                let per = 64 / usize::from(self.bits);
                let field = mask(self.bits);
                for (n, &word) in self.words.iter().enumerate() {
                    let count = per.min(entries.saturating_sub(n * per));
                    let mut rest = word;
                    for _ in 0..count {
                        let value = (rest & field) as u32;
                        rest >>= self.bits;
                        if predicate(value) {
                            return true;
                        }
                    }
                }
                return false;
            }
        };
        // A resident list palette holds at most 256 entries (the 8-bit
        // list width), so the matching flags live on the stack instead
        // of heap-allocating a `Vec<bool>` on every call, as the other
        // palette scans in this file already do. The heap fallback
        // keeps the predicate evaluated exactly once per palette entry
        // even for a palette past that bound.
        let mut stack = [false; 256];
        let heap;
        let matching: &[bool] = if list.len() <= stack.len() {
            for (slot, &value) in stack[..list.len()].iter_mut().zip(list) {
                *slot = predicate(value);
            }
            &stack[..list.len()]
        } else {
            heap = list.iter().map(|&v| predicate(v)).collect::<Vec<bool>>();
            &heap
        };
        let count = matching.iter().filter(|&&m| m).count();
        if count == 0 || count == list.len() {
            return count != 0;
        }
        let (bits, entries) = (usize::from(self.bits), self.strategy.entries());
        let per = 64 / bits;
        // The words whose fields all hold entries; the last may be partial.
        let full = entries / per;
        if count <= 4 {
            // A field-wise zero test of each word XORed with the matching
            // index in every field: `(v - lo) & !v & hi` is non-zero exactly
            // when some field of `v` is zero.
            let lo = field_ones(bits);
            let hi = lo << (bits - 1);
            let words = &self.words[..full];
            let found = matching
                .iter()
                .enumerate()
                .filter(|(_, m)| **m)
                .any(|(i, _)| {
                    let pattern = lo * i as u64;
                    words.iter().any(|&w| {
                        let v = w ^ pattern;
                        v.wrapping_sub(lo) & !v & hi != 0
                    })
                });
            return found || (full * per..entries).any(|i| matching[self.raw(i)]);
        }
        // Past four matching entries the scan reads every stored id:
        // shift each word's fields out in turn instead of `raw(i)`
        // per entry (a word-index division and a bounds check each
        // over the whole section), as the global branch above does.
        // Only each word's entry fields are read, so padding bits
        // above them — full-word padding at widths that do not
        // divide 64, and the final word's tail — never count as a
        // matching entry, exactly as the per-entry scan answered.
        let field = (1u64 << bits) - 1;
        for (n, &word) in self.words.iter().enumerate() {
            let count = per.min(entries.saturating_sub(n * per));
            let mut rest = word;
            for _ in 0..count {
                if matching[(rest & field) as usize] {
                    return true;
                }
                rest >>= bits;
            }
        }
        false
    }
    /// Heap bytes held by the palette, the storage, and this container's share
    /// of any cached canonical saved palette and of the retained global
    /// canonical palette/ids: clones share one entry, and each counts its
    /// charge divided by the number of containers holding it, rounded up,
    /// so summing them never undercounts the entry (it may overcount by
    /// less than one byte per holder when the charge does not divide
    /// evenly).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.storage_heap_bytes()
            + self.saved_nbt.get().map_or(0, |saved| match saved {
                Saved::Resident => 0,
                Saved::Owned(saved) => saved.charge.div_ceil(Arc::strong_count(saved)),
            })
            + self.canonical_global.get().map_or(0, |cache| {
                // The `Arc` allocation's two counters, as in the
                // `SavedNbt` charge above: without them the shares
                // summed over every holder undercount the retained
                // entry by `2 * size_of::<usize>()` bytes.
                (std::mem::size_of::<CanonicalGlobal>()
                    + 2 * std::mem::size_of::<usize>()
                    + cache.palette.capacity() * 4
                    + cache.ids.capacity() * 4)
                    .div_ceil(Arc::strong_count(cache))
            })
    }
    /// Heap bytes held by the palette and the storage.
    #[cfg_attr(not(test), allow(dead_code))]
    fn storage_heap_bytes(&self) -> usize {
        self.words.capacity() * 8
            + match &self.palette {
                Palette::List(list) => list.capacity() * 4,
                _ => 0,
            }
    }
}
impl PartialEq for PalettedContainer {
    /// Equal when every entry is. The same width, palette and words are the
    /// same entries, whatever they are: compared without reading each.
    fn eq(&self, other: &Self) -> bool {
        let entries = self.strategy.entries();
        if entries != other.strategy.entries() {
            return false;
        }
        let same_palette = match (&self.palette, &other.palette) {
            (Palette::Single(a), Palette::Single(b)) => a == b,
            (Palette::List(a), Palette::List(b)) => a == b,
            (Palette::Global, Palette::Global) => true,
            _ => false,
        };
        if same_palette && self.bits == other.bits && self.words == other.words {
            return true;
        }
        (0..entries).all(|i| self.get(i) == other.get(i))
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod wire_alias_tests {
    use super::*;

    /// Java `read` resolves the leading byte through
    /// `getConfigurationForBitCount`: alias bytes build the
    /// configuration's storage and `to_wire` re-emits its width.
    #[test]
    fn from_wire_accepts_and_normalizes_alias_bit_bytes() {
        // Blocks 1-3: linear palette, 4-bit storage (256 longs).
        for bits in 1..=3 {
            let mut words = vec![0u64; 256];
            words[0] = 0x10; // entry 0 -> palette 0, entry 1 -> palette 1
            let c = PalettedContainer::from_wire(Strategy::blocks(16), bits, vec![10, 20], words)
                .unwrap();
            assert_eq!(c.bits(), 4);
            assert_eq!((c.get(0), c.get(1), c.get(2)), (10, 20, 10));
            assert_eq!(c.to_wire().0, 4);
        }
        // Blocks past 8: global palette at the registry width.
        for bits in [9, 255] {
            let mut words = vec![0u64; storage_len(16, 4096)];
            words[0] = 7 | (9 << 16);
            let c = PalettedContainer::from_wire(Strategy::blocks(16), bits, Vec::new(), words)
                .unwrap();
            assert!(c.is_global());
            assert_eq!((c.bits(), c.get(0), c.get(1)), (16, 7, 9));
            assert_eq!(c.to_wire(), (16, Vec::new(), c.to_wire().2));
        }
        // Biomes past 3: global palette at the registry width.
        let mut words = vec![0u64; storage_len(7, 64)];
        words[0] = 3 | (5 << 7);
        let c = PalettedContainer::from_wire(Strategy::biomes(7), 4, Vec::new(), words).unwrap();
        assert!(c.is_global());
        assert_eq!((c.bits(), c.get(0), c.get(1)), (7, 3, 5));
    }

    /// Alias bytes do not relax the configuration's own validation:
    /// storage length, palette cap and the global palette's empty
    /// palette list are still checked at the resolved configuration.
    #[test]
    fn from_wire_alias_bytes_still_validate_the_configuration() {
        assert!(matches!(
            PalettedContainer::from_wire(Strategy::blocks(16), 1, vec![10, 20], vec![0; 255]),
            Err(PaletteError::BadStorage {
                expected: 256,
                actual: 255
            })
        ));
        assert!(matches!(
            PalettedContainer::from_wire(
                Strategy::blocks(16),
                2,
                (0..17).collect(),
                vec![0; 256]
            ),
            Err(PaletteError::BadPalette { len: 17 })
        ));
        assert!(matches!(
            PalettedContainer::from_wire(
                Strategy::blocks(16),
                9,
                vec![10],
                vec![0; storage_len(16, 4096)]
            ),
            Err(PaletteError::BadPalette { len: 1 })
        ));
    }
}

#[cfg(test)]
mod canonical_table_tests {
    use super::*;

    /// Past 16 distinct values the duplicate lookup uses `SeenTable`;
    /// duplicate resident entries (two saved names resolving to one id)
    /// still share one canonical entry and first-occurrence order holds.
    #[test]
    fn canonical_palette_ids_past_table_threshold_dedupes_duplicates() {
        // 40 resident entries holding 25 distinct values, cells cycling
        // through every resident id: canonical palette is 0..25 and each
        // cell's id is its value.
        let palette: Vec<u32> = (0..40).map(|i| i % 25).collect();
        let words = pack_words(6, 4096, (0..4096).map(|i| (i % 40) as u32));
        let container =
            PalettedContainer::from_packed(Strategy::blocks(32), palette, Some(&words)).unwrap();
        let mut ids = [0u16; 4096];
        let canonical = container.canonical_palette_ids(&mut ids);
        assert_eq!(canonical, (0..25).collect::<Vec<u32>>());
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(u32::from(id), (i % 40) as u32 % 25, "entry {i}");
            assert_eq!(canonical[usize::from(id)], container.get(i));
        }
        // The saved form reads the same shared dedupe: `pack`'s palette
        // is the canonical one above, and reloading it reproduces every
        // cell (25 distinct values save at the 5-bit list width).
        let packed = container.pack();
        assert_eq!(packed.palette, canonical);
        assert_eq!(packed.bits, 5);
        let reloaded = PalettedContainer::from_packed(
            Strategy::blocks(32),
            packed.palette,
            packed.data.as_deref(),
        )
        .unwrap();
        for i in 0..4096 {
            assert_eq!(reloaded.get(i), container.get(i), "entry {i}");
        }
    }

    /// Once every resident id has been remapped the palette and remap
    /// cannot change, so `canonical_remap` must stop polling the id
    /// iterator instead of walking the remaining entries of the
    /// section. The tail iterator panics if it is ever polled;
    /// duplicate resident values still share one canonical entry.
    #[test]
    fn canonical_remap_stops_once_every_resident_id_is_seen() {
        let list = [10, 20, 10, 30];
        let ids = [2usize, 0, 1, 3].into_iter().chain(std::iter::repeat_with(
            || -> usize { panic!("polled past the last unseen resident id") },
        ));
        let (palette, remap) = canonical_remap(&list, ids);
        assert_eq!(palette, vec![10, 20, 30]);
        assert_eq!(remap, vec![0, 1, 0, 2]);
    }

    /// The empty-slot sentinel is `canon == u32::MAX`, so the boundary
    /// keys `0` and `u32::MAX` themselves store and read back, and an
    /// absent key still misses.
    #[test]
    fn seen_table_holds_boundary_keys() {
        let mut table = SeenTable::empty();
        assert_eq!(table.find(0), None);
        table.insert(0, 0);
        table.insert(u32::MAX, 1);
        assert_eq!(table.find(0), Some(0));
        assert_eq!(table.find(u32::MAX), Some(1));
        assert_eq!(table.find(1), None);
    }

    /// Probing walks past occupied slots and wraps around the end of
    /// the table: 64 keys hashing to a slot near the end form one
    /// chain crossing slot 511 back to 0, and every one still finds
    /// its own index while a further key for the same slot misses.
    /// At the documented maximum load — 256 entries, the most either
    /// caller inserts — every wide key likewise reads back and an
    /// absent one still reaches an empty slot.
    #[test]
    fn seen_table_probes_past_collisions_and_holds_max_load() {
        // Keys sharing one home slot near the table's end.
        let home = 500;
        let colliding: Vec<u32> = (0u32..)
            .filter(|&v| SeenTable::slot(v) == home)
            .take(65)
            .collect();
        assert_eq!(colliding.len(), 65);
        let mut table = SeenTable::empty();
        for (canon, &key) in colliding[..64].iter().enumerate() {
            table.insert(key, canon as u32);
        }
        for (canon, &key) in colliding[..64].iter().enumerate() {
            assert_eq!(table.find(key), Some(canon as u32), "key {key}");
        }
        assert_eq!(table.find(colliding[64]), None);

        // Full documented load of distinct wide keys (an odd
        // multiplier keeps `i * 0x9E37_79B1` distinct for every `i`).
        let mut table = SeenTable::empty();
        for i in 0..256u32 {
            table.insert(i.wrapping_mul(0x9E37_79B1), i);
        }
        for i in 0..256u32 {
            assert_eq!(table.find(i.wrapping_mul(0x9E37_79B1)), Some(i));
        }
        assert_eq!(table.find(256u32.wrapping_mul(0x9E37_79B1)), None);
    }

    /// `find_or_empty` + `insert_at` is the one-probe form of the
    /// `find`-miss-then-`insert` pair both dedupe callers used: a miss
    /// names the empty slot the value then occupies (even with the
    /// caller's palette grown in between, as `palette_ids` and
    /// `canonical_remap` do), a hit names the occupied slot and its
    /// index, and chains crossing the table's end, the boundary keys
    /// and the full 256-entry load all read back exactly.
    #[test]
    fn seen_table_find_or_empty_insert_at_one_probe() {
        let mut table = SeenTable::empty();
        let mut palette: Vec<u32> = Vec::new();
        for (canon, &key) in [0u32, u32::MAX, 1].iter().enumerate() {
            let (slot, found) = table.find_or_empty(key);
            assert_eq!(found, None, "key {key}");
            assert_eq!(table.slots[slot].1, u32::MAX, "key {key}");
            palette.push(key);
            table.insert_at(slot, key, canon as u32);
            assert_eq!(table.find_or_empty(key), (slot, Some(canon as u32)));
            assert_eq!(table.find(key), Some(canon as u32));
        }
        assert_eq!(palette, vec![0, u32::MAX, 1]);

        // One chain of colliding keys wrapping past slot 511, each
        // inserted through its miss slot.
        let colliding: Vec<u32> = (0u32..)
            .filter(|&v| SeenTable::slot(v) == 500)
            .take(65)
            .collect();
        let mut table = SeenTable::empty();
        for (canon, &key) in colliding[..64].iter().enumerate() {
            let (slot, found) = table.find_or_empty(key);
            assert_eq!(found, None, "key {key}");
            assert_eq!(slot, (500 + canon) & 511, "key {key}");
            table.insert_at(slot, key, canon as u32);
        }
        for (canon, &key) in colliding[..64].iter().enumerate() {
            assert_eq!(
                table.find_or_empty(key),
                ((500 + canon) & 511, Some(canon as u32)),
                "key {key}"
            );
        }
        let (slot, found) = table.find_or_empty(colliding[64]);
        assert_eq!(found, None);
        assert_eq!(table.slots[slot].1, u32::MAX);

        // Full documented load through the one-probe path.
        let mut table = SeenTable::empty();
        for i in 0..256u32 {
            let key = i.wrapping_mul(0x9E37_79B1);
            let (slot, found) = table.find_or_empty(key);
            assert_eq!(found, None, "key {key}");
            table.insert_at(slot, key, i);
        }
        for i in 0..256u32 {
            let key = i.wrapping_mul(0x9E37_79B1);
            assert_eq!(table.find(key), Some(i), "key {key}");
        }
        let (slot, found) = table.find_or_empty(256u32.wrapping_mul(0x9E37_79B1));
        assert_eq!(found, None);
        assert_eq!(table.slots[slot].1, u32::MAX);
    }

    /// Past 16 distinct dense values spread over the whole dense range
    /// (up to `DENSE_VALUES - 1`), `palette_ids` takes the thread-local
    /// table path: first-occurrence order and per-entry ids hold, and
    /// a second call agrees — the table was cleared, not left holding
    /// the first call's ids.
    #[test]
    fn palette_ids_dense_table_spans_the_full_range_and_clears() {
        let distinct: Vec<u32> = (0..40)
            .map(|d| if d == 39 { DENSE_VALUES - 1 } else { d * 1600 })
            .collect();
        let values: Vec<u32> = (0..4096).map(|i| distinct[i % 40]).collect();
        for _ in 0..2 {
            let (palette, ids) = palette_ids(&values);
            assert_eq!(palette, distinct);
            for (i, &id) in ids.iter().enumerate() {
                assert_eq!(palette[id as usize], values[i], "entry {i}");
            }
        }
    }
}

#[cfg(test)]
mod uniform_padding_tests {
    use super::*;

    /// Padding bits above a word's entries are not entries: the loaders
    /// preserve them, so a section whose cells all hold one value must
    /// read as uniform however its padding is set, at every width that
    /// leaves padding (list, biome and global alike).
    #[test]
    fn uniform_ignores_word_padding_bits() {
        // Blocks, 5-bit list palette: 12 entries fill 60 of 64 bits.
        let padding = u64::MAX << 60;
        let words = vec![padding; storage_len(5, 4096)];
        let mut c =
            PalettedContainer::from_wire(Strategy::blocks(16), 5, vec![10, 20], words).unwrap();
        assert_eq!(c.uniform(), Some(10));
        assert!(c.is_uniform(10));
        assert!(!c.is_uniform(20));
        assert_eq!(
            c.pack(),
            Packed {
                palette: vec![10],
                bits: 0,
                data: None,
            }
        );
        // One differing cell is still mixed, padding notwithstanding.
        c.set(4095, 20);
        assert_eq!(c.get(4095), 20);
        assert_eq!(c.uniform(), None);
        assert!(!c.is_uniform(10));

        // The same section holding the second palette entry everywhere.
        let mut words = pack_words(5, 4096, std::iter::repeat(1).take(4096));
        for word in &mut words {
            *word |= padding;
        }
        let c =
            PalettedContainer::from_wire(Strategy::blocks(16), 5, vec![10, 20], words).unwrap();
        assert_eq!(c.uniform(), Some(20));

        // Biomes, 3-bit list palette: 21 entries fill 63 of 64 bits, and
        // the tail word holds a single entry under its padding bit.
        let words = vec![1u64 << 63; storage_len(3, 64)];
        let c =
            PalettedContainer::from_wire(Strategy::biomes(7), 3, vec![5, 6], words).unwrap();
        assert_eq!(c.uniform(), Some(5));
        assert!(c.is_uniform(5));

        // Global palette at Java width: 4 entries of 15 bits fill 60.
        let word = 7 | (7 << 15) | (7 << 30) | (7 << 45) | padding;
        let words = vec![word; storage_len(15, 4096)];
        let c =
            PalettedContainer::from_wire(Strategy::blocks(15), 15, Vec::new(), words).unwrap();
        assert!(c.is_global());
        assert_eq!(c.uniform(), Some(7));
        assert!(c.is_uniform(7));
        assert!(!c.is_uniform(8));
    }
}

#[cfg(test)]
mod canonical_resident_tests {
    use super::*;

    /// `from_values` builds the canonical palette itself, so the
    /// canonical export and `pack` read it back without re-deduping;
    /// a changed cell clears that marker and both exports fall back
    /// to the shared dedupe, with the same answers either way.
    #[test]
    fn from_values_exports_its_own_canonical_palette_until_edited() {
        // First-occurrence order is 30, 10, 20 — not sorted order.
        let mut values = [30u32; 4096];
        values[100] = 10;
        values[200] = 20;
        values[300] = 10;
        let mut c = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(matches!(c.saved_nbt.get(), Some(Saved::Resident)));
        let mut ids = [0u16; 4096];
        let palette = c.canonical_palette_ids(&mut ids);
        assert_eq!(palette, vec![30, 10, 20]);
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(palette[usize::from(id)], values[i], "entry {i}");
        }
        let packed = c.pack();
        assert_eq!(packed.palette, palette);
        assert_eq!(packed.bits, 4);
        let reloaded = PalettedContainer::from_packed(
            Strategy::blocks(32),
            packed.palette,
            packed.data.as_deref(),
        )
        .unwrap();
        assert_eq!(reloaded, c);

        // A no-op write keeps the marker; a changed cell clears it,
        // and the dedupe path then drops the now-unused 20 and
        // reorders by first use (40 at entry 0, then 30, then 10).
        c.set(100, 10);
        assert!(matches!(c.saved_nbt.get(), Some(Saved::Resident)));
        c.set(0, 40);
        c.set(200, 30);
        assert!(c.saved_nbt.get().is_none());
        let palette = c.canonical_palette_ids(&mut ids);
        assert_eq!(palette, vec![40, 30, 10]);
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(palette[usize::from(id)], c.get(i), "entry {i}");
        }
        assert_eq!(c.pack().palette, palette);
    }
}

#[cfg(test)]
mod resize_palette_order_tests {
    use super::*;

    /// Growth re-adds the resident palette in index order (Java
    /// `copyFrom`), not first-use order: here the cells use the
    /// 16-entry palette back to front when the 17th value grows it
    /// to 5 bits, so a first-use rebuild would reverse the palette
    /// `to_wire` emits while keeping every cell value.
    #[test]
    fn growth_keeps_palette_index_order_not_first_use_order() {
        let mut c = PalettedContainer::new(Strategy::blocks(16), 0);
        for value in 1..16u32 {
            c.set(value as usize, value);
        }
        assert_eq!((c.bits(), c.palette_len()), (4, 16));
        for i in 0..16usize {
            c.set(i, 15 - i as u32);
        }
        c.set(100, 100);
        assert_eq!(c.bits(), 5);
        let (bits, palette, _) = c.to_wire();
        assert_eq!(bits, 5);
        let mut want: Vec<u32> = (0..16).collect();
        want.push(100);
        assert_eq!(palette, want);
        for i in 0..16usize {
            assert_eq!(c.get(i), 15 - i as u32, "entry {i}");
        }
        assert_eq!(c.get(100), 100);
    }

    /// An entry no cell uses any more survives growth at its index,
    /// so `maybe_has` (which counts stale entries, as Java's
    /// `maybeHas` does) does not change across a resize; `has`
    /// stays exact either way.
    #[test]
    fn growth_keeps_unused_palette_entries() {
        let mut c = PalettedContainer::new(Strategy::blocks(16), 0);
        for value in 1..16u32 {
            c.set(value as usize, value);
        }
        c.set(7, 0); // 7 is now stale: in the palette, in no cell
        assert!(c.maybe_has(|v| v == 7) && !c.has(|v| v == 7));
        c.set(100, 100); // 17th distinct value: 4 -> 5 bits
        assert_eq!((c.bits(), c.palette_len()), (5, 17));
        assert_eq!(c.to_wire().1[7], 7);
        assert!(c.maybe_has(|v| v == 7) && !c.has(|v| v == 7));
    }

    /// At the Bedrock caller's 32-bit width a used `u32::MAX` hash
    /// (block hash -1) grows into the global palette exactly: the
    /// repack's width bound is 2^32, not `u32::MAX` itself.
    #[test]
    fn growth_into_bedrock_global_keeps_max_hash() {
        let mut values: Vec<u32> = (0..4096u32).map(|i| 1 + i % 255).collect();
        values[0] = u32::MAX;
        let mut c = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert_eq!((c.bits(), c.palette_len()), (8, 256));
        c.set(300, 1000); // 257th distinct value: list -> global
        assert!(c.is_global());
        assert_eq!((c.get(0), c.get(300)), (u32::MAX, 1000));
    }

    /// Growing into the global palette asserts the width only for
    /// values a cell uses: an unused entry past the width is never
    /// stored and stays tolerated, as on the `from_packed` load
    /// path (a used one panics; see `global_value_width_tests`).
    #[test]
    fn growth_into_global_tolerates_unused_wide_entry() {
        let mut palette: Vec<u32> = (0..255).collect();
        palette.push(1 << 15);
        let words = pack_words(8, 4096, (0..4096).map(|i| (i % 255) as u32));
        let mut c =
            PalettedContainer::from_packed(Strategy::blocks(15), palette, Some(&words)).unwrap();
        assert_eq!((c.bits(), c.palette_len()), (8, 256));
        c.set(0, 1000); // 257th distinct value: list -> global
        assert!(c.is_global());
        assert_eq!((c.get(0), c.get(1), c.get(254)), (1000, 1, 254));
    }
}

#[cfg(test)]
mod global_value_width_tests {
    use super::*;

    /// Past 256 distinct values the global palette stores the values
    /// themselves at `global_bits` width: a used value wider than
    /// that must be named, not silently truncated into a different
    /// cell value, on every construction path. The Bedrock caller's
    /// 32-bit width holds every hash and is unaffected.
    #[test]
    fn used_value_past_global_width_is_not_truncated() {
        // Saved form: 300-entry palette (9-bit saved indices) whose
        // last entry is one past the 15-bit global width, and a cell
        // uses it.
        let mut palette: Vec<u32> = (0..300).collect();
        palette[299] = 1 << 15;
        let words = pack_words(9, 4096, (0..4096).map(|i| (i % 300) as u32));
        assert_eq!(
            PalettedContainer::from_packed(Strategy::blocks(15), palette.clone(), Some(&words)),
            Err(PaletteError::BadValue {
                value: 1 << 15,
                bits: 15,
            })
        );
        // The same entry unused is never stored: the load succeeds
        // and every cell reads back exactly.
        let words = pack_words(9, 4096, (0..4096).map(|i| (i % 299) as u32));
        let loaded =
            PalettedContainer::from_packed(Strategy::blocks(15), palette, Some(&words)).unwrap();
        assert!(loaded.is_global());
        for i in 0..4096 {
            assert_eq!(loaded.get(i), (i % 299) as u32, "entry {i}");
        }
        // At the Bedrock width the wide value itself round-trips
        // through the canonical export the subchunk encoder reads.
        let values: Vec<u32> = (0..4096u32).map(|i| (1 << 15) + i % 300).collect();
        let container = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(container.is_global());
        let mut ids = [0u16; 4096];
        let canonical = container.canonical_palette_ids(&mut ids);
        assert_eq!(canonical.len(), 300);
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(canonical[usize::from(id)], values[i], "entry {i}");
        }
    }

    #[test]
    #[should_panic(expected = "does not fit in 15 bits")]
    fn from_values_past_global_width_panics_instead_of_truncating() {
        let values: Vec<u32> = (0..4096u32).map(|i| (1 << 15) + i % 300).collect();
        let _ = PalettedContainer::from_values(Strategy::blocks(15), &values);
    }

    #[test]
    #[should_panic(expected = "does not fit in 15 bits")]
    fn set_on_global_palette_panics_instead_of_truncating() {
        // Already global (>256 distinct values at Java width): a
        // direct `set` of a wider value must not mask it into the
        // cell, bypassing the growth/construction guards.
        let values: Vec<u32> = (0..4096u32).map(|i| i % 300).collect();
        let mut c = PalettedContainer::from_values(Strategy::blocks(15), &values);
        assert!(c.is_global());
        c.set(0, 1 << 15);
    }

    #[test]
    fn set_on_bedrock_width_global_palette_holds_full_hash() {
        // The Bedrock caller's 32-bit global palette: a full i32 hash
        // (sign bit set) set into an already-global container reads
        // back exactly and exports through the canonical palette.
        let values: Vec<u32> = (0..4096u32).map(|i| i % 300).collect();
        let mut c = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(c.is_global());
        assert_eq!(c.set(0, 0xFFFF_FFF0), 0);
        assert_eq!(c.get(0), 0xFFFF_FFF0);
        let mut ids = [0u16; 4096];
        let canonical = c.canonical_palette_ids(&mut ids);
        assert_eq!(canonical[usize::from(ids[0])], 0xFFFF_FFF0);
    }

    #[test]
    #[should_panic(expected = "does not fit in 15 bits")]
    fn growing_into_global_width_panics_instead_of_truncating() {
        // A wide value held exactly by the list palette, then growth
        // past 256 distinct values into the 15-bit global palette.
        let mut c = PalettedContainer::new(Strategy::blocks(15), 1 << 15);
        for i in 1..300 {
            c.set(i, i as u32);
        }
    }

    /// That growth panic lands no edit: `resize` builds its
    /// replacement locally, so the entries are the ones from before
    /// the failed `set`, and the stamp and saved-form cache must
    /// still describe them -- as on the already-global path, which
    /// rejects before either is touched.
    #[test]
    fn failed_growth_into_global_width_keeps_stamp_and_saved_cache() {
        // 256 distinct values fill the 8-bit list palette, the first
        // of them past the 15-bit global width; `from_values` marks
        // the resident form as the saved form.
        let mut values = [1u32; 4096];
        values[0] = 1 << 15;
        for (i, value) in values.iter_mut().enumerate().take(256).skip(1) {
            *value = i as u32;
        }
        let mut c = PalettedContainer::from_values(Strategy::blocks(15), &values);
        assert!(matches!(c.saved_nbt.get(), Some(Saved::Resident)));
        let stamp = c.stamp();

        // A 257th distinct value grows into the global palette,
        // where the resident wide value cannot be stored.
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            c.set(1, 1000);
        }));
        assert!(failed.is_err());
        assert_eq!(c.stamp(), stamp);
        assert!(matches!(c.saved_nbt.get(), Some(Saved::Resident)));
        assert_eq!((c.get(0), c.get(1)), (1 << 15, 1));
        // The retained cache still exports the unchanged section.
        let mut ids = [0u16; 4096];
        let palette = c.canonical_palette_ids(&mut ids);
        assert_eq!(palette.len(), 256);
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(palette[usize::from(id)], values[i], "entry {i}");
        }
    }
}

#[cfg(test)]
mod set_previous_value_tests {
    use super::*;

    /// `set` reads the previous value once, before `id_for` grows
    /// the palette or rebuilds the storage, and stores the resolved
    /// id through the fixed-width writer: the returned value and
    /// the neighbouring cells must stay exact for a single value,
    /// at every list width (the tail entry sits in the tail word
    /// at 5/6/7 bits), across a growth, in the Bedrock-width
    /// global palette, and for a same-value write.
    #[test]
    fn set_returns_previous_value_across_widths_and_growth() {
        let mut c = PalettedContainer::new(Strategy::blocks(32), 10);
        assert_eq!(c.set(4095, 10), 10);
        assert_eq!(c.set(4095, 20), 10);
        assert_eq!((c.get(4095), c.get(0)), (20, 10));
        assert_eq!(c.set(4095, 20), 20);

        for distinct in [2usize, 17, 33, 65, 129] {
            let values: Vec<u32> = (0..4096).map(|i| 1000 + (i % distinct) as u32).collect();
            let mut c = PalettedContainer::from_values(Strategy::blocks(32), &values);
            assert_eq!(c.set(4095, 1000), values[4095], "{distinct} distinct");
            assert_eq!(c.get(4095), 1000, "{distinct} distinct");
            assert_eq!(c.set(4095, 1000), 1000, "{distinct} distinct");
            assert_eq!(c.get(4094), values[4094], "{distinct} distinct");
        }

        // Growth 4 -> 5 bits on the 17th distinct value.
        let mut c = PalettedContainer::new(Strategy::blocks(16), 0);
        for value in 1..16u32 {
            assert_eq!(c.set(value as usize, value), 0);
        }
        assert_eq!(c.bits(), 4);
        assert_eq!(c.set(100, 100), 0);
        assert_eq!(c.bits(), 5);
        assert_eq!((c.get(100), c.get(15)), (100, 15));

        // The Bedrock caller's 32-bit global palette, sign-bit hash.
        let values: Vec<u32> = (0..4096).map(|i| 0xA000_0000 + (i % 300) as u32).collect();
        let mut c = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(c.is_global());
        assert_eq!(c.set(4095, 0xFFFF_FFF0), values[4095]);
        assert_eq!(c.get(4095), 0xFFFF_FFF0);
        assert_eq!(c.set(4095, 0xFFFF_FFF0), 0xFFFF_FFF0);
        assert_eq!(c.get(4094), values[4094]);

        // Biome tail entry: 64 entries at 3 bits leave entry 63
        // alone in the last word.
        let values: Vec<u32> = (0..64).map(|i| (i % 5) as u32).collect();
        let mut c = PalettedContainer::from_values(Strategy::biomes(7), &values);
        assert_eq!(c.bits(), 3);
        assert_eq!(c.set(63, 4), values[63]);
        assert_eq!((c.get(63), c.get(62)), (4, values[62]));
    }
}

#[cfg(test)]
mod global_width_range_tests {
    use super::*;

    /// The smallest legal global widths sit one past the list range,
    /// so the leading byte `to_wire` emits for a global container
    /// re-reads as global (not as a list palette with no entries).
    #[test]
    fn smallest_global_widths_round_trip_on_the_wire() {
        let mut words = vec![0u64; storage_len(9, 4096)];
        words[0] = 7 | (9 << 9);
        let c = PalettedContainer::from_wire(Strategy::blocks(9), 9, Vec::new(), words).unwrap();
        assert!(c.is_global());
        let (bits, palette, words) = c.to_wire();
        assert_eq!((bits, palette.len()), (9, 0));
        let reread =
            PalettedContainer::from_wire(Strategy::blocks(9), bits, palette, words.to_vec())
                .unwrap();
        assert_eq!(reread, c);
        assert_eq!((reread.get(0), reread.get(1)), (7, 9));

        let mut words = vec![0u64; storage_len(4, 64)];
        words[0] = 3 | (5 << 4);
        let c = PalettedContainer::from_wire(Strategy::biomes(4), 4, Vec::new(), words).unwrap();
        assert!(c.is_global());
        let (bits, palette, words) = c.to_wire();
        assert_eq!((bits, palette.len()), (4, 0));
        let reread =
            PalettedContainer::from_wire(Strategy::biomes(4), bits, palette, words.to_vec())
                .unwrap();
        assert_eq!(reread, c);
        assert_eq!((reread.get(0), reread.get(1)), (3, 5));
    }

    #[test]
    #[should_panic(expected = "blocks global_bits must be in 9..=32")]
    fn blocks_global_width_inside_list_range_is_rejected() {
        let _ = Strategy::blocks(8);
    }

    #[test]
    #[should_panic(expected = "biomes global_bits must be in 4..=32")]
    fn biomes_global_width_inside_list_range_is_rejected() {
        let _ = Strategy::biomes(3);
    }

    /// A crate-local struct literal bypassing the constructors is
    /// still rejected at container construction.
    #[test]
    #[should_panic(expected = "global_bits must lie past the list range")]
    fn struct_literal_global_width_inside_list_range_is_rejected() {
        let strategy = Strategy {
            kind: Kind::Blocks,
            global_bits: 8,
        };
        let _ = PalettedContainer::new(strategy, 0);
    }
}

#[cfg(test)]
mod pack_nbt_resident_scan_tests {
    use super::*;

    /// A uniform container with a stale palette entry has no `data` to
    /// cache, so it never earns a copy -- but its first budgeted save
    /// must still be recorded, or every later save repeats the
    /// full-entry resident-form scan that already ruled the resident
    /// form out. An edit clears that record, so a container edited
    /// into the resident form is detected on its next budgeted save;
    /// and an unbudgeted save records nothing, so the first budgeted
    /// save of a resident-form container still marks it resident.
    #[test]
    fn budgeted_uniform_save_records_the_resident_check_until_an_edit() {
        let name = |id| Tag::Int(id as i32);
        let budget = Arc::new(SavedPaletteBudget::new(1 << 20));
        let mut collapsed = PalettedContainer::new(Strategy::blocks(16), 5);
        collapsed.set(100, 9);
        collapsed.set(100, 5);
        assert!(!collapsed.resident_is_saved_form());

        let first = collapsed.pack_nbt(Some(&budget), name);
        assert!(collapsed.saved_nbt.get().is_none());
        assert_eq!(budget.used(), 0);
        assert!(
            collapsed.packed_once.0.load(Ordering::Relaxed),
            "a budgeted uniform save records that the resident form was ruled out"
        );
        assert_eq!(collapsed.pack_nbt(Some(&budget), name), first);
        let stats = budget.stats();
        assert_eq!((stats.packs, stats.admitted, stats.resident), (2, 0, 0));

        // The edit clears the record and leaves the resident form
        // (palette [5, 9], first used in index order): the next
        // budgeted save must run the check again and mark it.
        collapsed.set(100, 9);
        assert!(!collapsed.packed_once.0.load(Ordering::Relaxed));
        assert!(collapsed.resident_is_saved_form());
        collapsed.pack_nbt(Some(&budget), name);
        assert!(matches!(collapsed.saved_nbt.get(), Some(Saved::Resident)));
        assert_eq!(budget.stats().resident, 1);
        assert_eq!(budget.used(), 0);

        // An unbudgeted save first: nothing is recorded, so the first
        // budgeted save still detects the resident form.
        let words = pack_words(4, 4096, (0..4096).map(|i| u32::from(i == 1)));
        let distinct =
            PalettedContainer::from_packed(Strategy::blocks(16), vec![3, 4], Some(&words))
                .unwrap();
        distinct.pack_nbt(None, name);
        assert!(!distinct.packed_once.0.load(Ordering::Relaxed));
        assert!(distinct.saved_nbt.get().is_none());
        distinct.pack_nbt(Some(&budget), name);
        assert!(matches!(distinct.saved_nbt.get(), Some(Saved::Resident)));
    }

    /// Regression: `pack` earns the resident marker as a side effect
    /// of proving the saved form, and `pack_nbt` packs through it —
    /// an unbudgeted save of a loaded saved-form container used to
    /// record the marker that way, although unbudgeted saves record
    /// nothing and resident detection belongs to the first budgeted
    /// save. Direct `pack` still earns it.
    #[test]
    fn unbudgeted_save_earns_no_resident_marker_but_direct_pack_does() {
        let name = |id| Tag::Int(id as i32);
        let budget = Arc::new(SavedPaletteBudget::new(1 << 20));
        // Palette [30, 10, 20] first used in index order at the
        // 4-bit saved width, zero padding: the saved form, loaded.
        let words = pack_words(
            4,
            4096,
            (0..4096).map(|i| match i {
                100 => 1,
                200 => 2,
                _ => 0,
            }),
        );
        let loaded = || {
            PalettedContainer::from_packed(
                Strategy::blocks(32),
                vec![30, 10, 20],
                Some(&words),
            )
            .unwrap()
        };

        let saved = loaded();
        assert!(saved.resident_is_saved_form());
        let unbudgeted = saved.pack_nbt(None, name);
        assert_eq!(saved.pack_nbt(None, name), unbudgeted);
        assert!(
            saved.saved_nbt.get().is_none(),
            "an unbudgeted save records no resident marker"
        );
        assert!(!saved.packed_once.0.load(Ordering::Relaxed));

        // The first budgeted save detects and marks it itself,
        // keeping no copy and charging nothing.
        assert_eq!(saved.pack_nbt(Some(&budget), name), unbudgeted);
        assert!(matches!(saved.saved_nbt.get(), Some(Saved::Resident)));
        let stats = budget.stats();
        assert_eq!((stats.resident, stats.packs, stats.admitted), (1, 0, 0));
        assert_eq!(budget.used(), 0);

        // Direct `pack` on a fresh copy still earns the marker.
        let direct = loaded();
        assert_eq!(direct.pack().palette, vec![30, 10, 20]);
        assert!(matches!(direct.saved_nbt.get(), Some(Saved::Resident)));
    }
}

#[cfg(test)]
mod unpack_ids_length_tests {
    use super::*;

    /// The `None` path (single-value and global palettes) validates the
    /// buffer length like the list path and the other exports do, instead
    /// of silently returning with a wrong-length `ids` untouched.
    #[test]
    fn unpack_ids_none_path_still_checks_buffer_length() {
        let single = PalettedContainer::new(Strategy::blocks(32), 5);
        let mut ids = [7u16; 4096];
        assert_eq!(single.unpack_ids(&mut ids), None);
        assert_eq!(ids, [7u16; 4096]);

        let values: Vec<u32> = (0..4096u32).map(|i| i % 300).collect();
        let global = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(global.is_global());
        assert_eq!(global.unpack_ids(&mut ids), None);
        assert_eq!(ids, [7u16; 4096]);
    }

    #[test]
    #[should_panic(expected = "assertion `left == right` failed")]
    fn unpack_ids_single_value_rejects_wrong_length_buffer() {
        let single = PalettedContainer::new(Strategy::blocks(32), 5);
        let _ = single.unpack_ids(&mut [0u16; 4095]);
    }

    #[test]
    #[should_panic(expected = "assertion `left == right` failed")]
    fn unpack_ids_global_palette_rejects_wrong_length_buffer() {
        let values: Vec<u32> = (0..4096u32).map(|i| i % 300).collect();
        let global = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(global.is_global());
        let _ = global.unpack_ids(&mut [0u16; 4097]);
    }
}

#[cfg(test)]
mod resident_marker_earned_by_export_tests {
    use super::*;

    /// A loaded container whose resident form already is the saved
    /// form earns the `Saved::Resident` marker from the first export
    /// that proves it — `pack` or `canonical_palette_ids` — instead
    /// of re-deduping on every later export, and a changed cell
    /// clears it again.
    #[test]
    fn pack_and_canonical_export_mark_a_loaded_saved_form() {
        // Palette [30, 10, 20] first used in index order at the
        // 4-bit saved width, zero padding: the saved form, loaded.
        let words = pack_words(
            4,
            4096,
            (0..4096).map(|i| match i {
                100 => 1,
                200 => 2,
                _ => 0,
            }),
        );
        let loaded = || {
            PalettedContainer::from_packed(
                Strategy::blocks(32),
                vec![30, 10, 20],
                Some(&words),
            )
            .unwrap()
        };

        let mut by_pack = loaded();
        assert!(by_pack.saved_nbt.get().is_none());
        let packed = by_pack.pack();
        assert_eq!(packed.palette, vec![30, 10, 20]);
        assert_eq!(packed.data.as_deref(), Some(words.as_slice()));
        assert!(matches!(by_pack.saved_nbt.get(), Some(Saved::Resident)));
        assert_eq!(by_pack.pack(), packed);
        // A no-op write keeps the marker; a changed cell clears it.
        by_pack.set(100, 10);
        assert!(matches!(by_pack.saved_nbt.get(), Some(Saved::Resident)));
        by_pack.set(0, 40);
        assert!(by_pack.saved_nbt.get().is_none());

        let mut by_export = loaded();
        let mut ids = [0u16; 4096];
        assert_eq!(by_export.canonical_palette_ids(&mut ids), vec![30, 10, 20]);
        assert_eq!((ids[0], ids[100], ids[200]), (0, 1, 2));
        assert!(matches!(by_export.saved_nbt.get(), Some(Saved::Resident)));
        assert_eq!(by_export.pack().palette, vec![30, 10, 20]);
        by_export.set(200, 30);
        assert!(by_export.saved_nbt.get().is_none());
        // The dedupe path then drops the now-unused 20.
        assert_eq!(by_export.canonical_palette_ids(&mut ids), vec![30, 10]);
    }

    /// The marker is earned only by the exact saved form: dirty
    /// padding or a duplicate palette entry keeps every export on
    /// the dedupe path, with the same answers either way.
    #[test]
    fn dirty_padding_and_duplicate_palette_earn_no_marker() {
        // 5-bit list palette (17 entries) with padding bits set in
        // every word: canonical palette and order, but not saved
        // form until the padding is rewritten away.
        let mut words = pack_words(5, 4096, (0..4096).map(|i| (i % 17) as u32));
        for word in &mut words {
            *word |= u64::MAX << 60;
        }
        let dirty = PalettedContainer::from_wire(
            Strategy::blocks(16),
            5,
            (0..17).collect(),
            words,
        )
        .unwrap();
        let packed = dirty.pack();
        assert_eq!(packed.palette, (0..17).collect::<Vec<u32>>());
        assert!(
            packed
                .data
                .as_ref()
                .unwrap()
                .iter()
                .all(|&word| word >> 60 == 0)
        );
        assert!(dirty.saved_nbt.get().is_none());
        let mut ids = [0u16; 4096];
        assert_eq!(
            dirty.canonical_palette_ids(&mut ids),
            (0..17).collect::<Vec<u32>>()
        );
        assert!(dirty.saved_nbt.get().is_none());

        // Duplicate resident values share one canonical entry, so
        // the resident palette is never the saved form.
        let words = pack_words(4, 4096, (0..4096).map(|i| (i % 3) as u32));
        let duplicate = PalettedContainer::from_packed(
            Strategy::blocks(32),
            vec![30, 10, 30],
            Some(&words),
        )
        .unwrap();
        assert_eq!(duplicate.pack().palette, vec![30, 10]);
        assert!(duplicate.saved_nbt.get().is_none());
        assert_eq!(duplicate.canonical_palette_ids(&mut ids), vec![30, 10]);
        assert!(duplicate.saved_nbt.get().is_none());
    }

    /// Identity remap at the resident width packs by cloning the
    /// resident words and masking their padding, even when unused
    /// resident entries and dirty padding keep the container from
    /// being the saved form: the packed words are exactly the
    /// resident words with every padding bit (full-word and the
    /// final word's tail) zeroed, the unused entries drop out of
    /// the palette, and no resident marker is earned.
    #[test]
    fn pack_identity_remap_masks_padding_and_drops_unused_entries() {
        // 20 resident entries at 5 bits, only ids 0..17 used, in
        // first-use order; padding set above every word's entries
        // and in the final word's unused slots.
        let clean = pack_words(5, 4096, (0..4096).map(|i| (i % 17) as u32));
        let mut dirty = clean.clone();
        for word in &mut dirty {
            *word |= u64::MAX << 60;
        }
        *dirty.last_mut().unwrap() |= u64::MAX << 20;
        let container = PalettedContainer::from_wire(
            Strategy::blocks(16),
            5,
            (100..120).collect(),
            dirty,
        )
        .unwrap();
        let packed = container.pack();
        assert_eq!(packed.palette, (100..117).collect::<Vec<u32>>());
        assert_eq!(packed.bits, 5);
        assert_eq!(packed.data.as_deref(), Some(clean.as_slice()));
        assert!(container.saved_nbt.get().is_none());
        // The packed form loads back to the same entries.
        let loaded = PalettedContainer::from_packed(
            Strategy::blocks(16),
            packed.palette.clone(),
            packed.data.as_deref(),
        )
        .unwrap();
        for i in 0..4096 {
            assert_eq!(loaded.get(i), container.get(i), "entry {i}");
        }
    }

    /// A non-identity remap re-packs from the stored ids, which
    /// zeroes padding by construction: dirty full-word and tail
    /// padding must not leak into the saved words, change the
    /// first-use palette, or earn the resident marker, however the
    /// padding scan is scheduled around the re-pack.
    #[test]
    fn pack_non_identity_remap_repacks_past_dirty_padding() {
        // Biome section (64 entries) at 3 bits: 21 entries a word,
        // so every full word carries one padding bit and the final
        // word one entry. Entries are 30, 10, 20, then 10 — resident
        // ids 2, 0, 1, then 0 — with every padding bit set.
        let container = PalettedContainer::from_wire(
            Strategy::biomes(7),
            3,
            vec![10, 20, 30],
            vec![
                (1u64 << 63) | 2 | (1 << 6),
                1u64 << 63,
                1u64 << 63,
                u64::MAX << 3,
            ],
        )
        .unwrap();
        // Canonical ids are 0, 1, 2, then 1: at the saved 2-bit
        // width the first word is the all-ones field pattern with
        // slot 0 zeroed and slot 2 raised to 2, and the second
        // word is that pattern untouched.
        let packed = container.pack();
        assert_eq!(
            packed,
            Packed {
                palette: vec![30, 10, 20],
                bits: 2,
                data: Some(vec![0x5555_5555_5555_5564, 0x5555_5555_5555_5555]),
            }
        );
        assert!(container.saved_nbt.get().is_none());
        assert_eq!(container.pack(), packed);
        // The packed form loads back to the same entries.
        let loaded = PalettedContainer::from_packed(
            Strategy::biomes(7),
            packed.palette.clone(),
            packed.data.as_deref(),
        )
        .unwrap();
        for i in 0..64 {
            assert_eq!(loaded.get(i), container.get(i), "entry {i}");
        }
    }
}

#[cfg(test)]
mod resident_construction_tests {
    use super::*;

    /// First-occurrence palette and per-entry ids by a plain scan: the
    /// reference every construction path must agree with, whatever
    /// lookup (scan, dense table, stack table, hash map) found them.
    fn reference(values: &[u32]) -> (Vec<u32>, Vec<u16>) {
        let mut palette: Vec<u32> = Vec::new();
        let ids = values
            .iter()
            .map(|&value| match palette.iter().position(|&v| v == value) {
                Some(id) => id as u16,
                None => {
                    palette.push(value);
                    palette.len() as u16 - 1
                }
            })
            .collect();
        (palette, ids)
    }

    /// A wide value per distinct index: past the dense table, sign bit
    /// set, and distinct for every index (odd multiplier).
    fn wide(index: usize) -> u32 {
        0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
    }

    fn check_against_reference(values: &[u32]) -> PalettedContainer {
        let container = PalettedContainer::from_values(Strategy::blocks(32), values);
        let (palette, expected_ids) = reference(values);
        let mut ids = [0u16; 4096];
        assert_eq!(container.canonical_palette_ids(&mut ids), palette);
        assert_eq!(ids.as_slice(), expected_ids.as_slice());
        for (i, &value) in values.iter().enumerate() {
            assert_eq!(container.get(i), value, "entry {i}");
        }
        let packed = container.pack();
        assert_eq!(packed.palette, palette);
        let reloaded = PalettedContainer::from_packed(
            Strategy::blocks(32),
            packed.palette,
            packed.data.as_deref(),
        )
        .unwrap();
        assert_eq!(reloaded, container);
        container
    }

    /// A uniform section is the single-value container outright, at
    /// either strategy and however wide the value; a section differing
    /// only in its last entry still builds the two-entry list palette
    /// in first-occurrence order.
    #[test]
    fn uniform_sections_build_the_single_value_container() {
        let values = [0xFFFF_FFF0u32; 4096];
        let container = check_against_reference(&values);
        assert_eq!(container.bits(), 0);
        assert_eq!(container.palette_len(), 1);
        assert_eq!(container.uniform(), Some(0xFFFF_FFF0));
        assert_eq!(
            container.pack(),
            Packed {
                palette: vec![0xFFFF_FFF0],
                bits: 0,
                data: None,
            }
        );

        let biomes = PalettedContainer::from_values(Strategy::biomes(7), &[5u32; 64]);
        assert_eq!(biomes.bits(), 0);
        assert_eq!(biomes.uniform(), Some(5));
        assert_eq!(biomes.get(63), 5);

        let mut values = [7u32; 4096];
        values[4095] = 9;
        let container = check_against_reference(&values);
        assert_eq!(container.bits(), 4);
        assert_eq!(container.uniform(), None);
        assert!(matches!(container.saved_nbt.get(), Some(Saved::Resident)));
    }

    /// Wide values past the scan threshold dedupe through the stack
    /// table while the palette fits a list palette — runs matched
    /// once, earlier values found again on revisit — and the 257th
    /// distinct value hands over to the hash map and the global
    /// palette, with first-occurrence order unchanged either way.
    #[test]
    fn wide_values_dedupe_through_the_table_then_the_global_palette() {
        // 200 distinct wide values in runs of seven, revisited.
        let values: Vec<u32> = (0..4096).map(|i| wide((i / 7) % 200)).collect();
        let container = check_against_reference(&values);
        assert!(!container.is_global());
        assert_eq!(container.bits(), 8);
        assert_eq!(container.palette_len(), 200);

        // The list/global boundary itself.
        for distinct in [256usize, 257] {
            let values: Vec<u32> = (0..4096).map(|i| wide((i / 3) % distinct)).collect();
            let container = check_against_reference(&values);
            assert_eq!(container.is_global(), distinct > 256, "{distinct} distinct");
            if distinct <= 256 {
                assert_eq!(container.palette_len(), distinct);
            }
        }

        // Well past it: the saved form re-packs the 300-entry palette
        // at 9 bits, and reloading it reproduces every cell.
        let values: Vec<u32> = (0..4096).map(|i| wide((i / 5) % 300)).collect();
        let container = check_against_reference(&values);
        assert!(container.is_global());
        assert_eq!(container.bits(), 32);
        assert_eq!(container.pack().bits, 9);

        // Dense and wide values mixed: not all dense, so the table
        // path holds both kinds of key.
        let values: Vec<u32> = (0..4096)
            .map(|i| {
                let index = (i / 11) % 40;
                if index % 3 == 0 {
                    index as u32
                } else {
                    wide(index)
                }
            })
            .collect();
        let container = check_against_reference(&values);
        assert!(!container.is_global());
        assert_eq!(container.palette_len(), 40);
    }
}

#[cfg(test)]
mod from_packed_single_data_tests {
    use super::*;

    /// The saved form of a single value carries no `data`: a
    /// non-empty array beside a one-entry palette is corrupt saved
    /// data and must be named, not silently dropped while the
    /// section loads as uniform. No data, and an empty array as no
    /// data, still load the single value at either strategy.
    #[test]
    fn single_palette_rejects_nonempty_saved_data() {
        for data in [None, Some(&[] as &[u64])] {
            let blocks =
                PalettedContainer::from_packed(Strategy::blocks(32), vec![5], data).unwrap();
            assert_eq!(blocks.uniform(), Some(5));
            assert_eq!(blocks.get(4095), 5);
            let biomes =
                PalettedContainer::from_packed(Strategy::biomes(7), vec![5], data).unwrap();
            assert_eq!(biomes.uniform(), Some(5));
            assert_eq!(biomes.get(63), 5);
        }
        assert_eq!(
            PalettedContainer::from_packed(Strategy::blocks(32), vec![5], Some(&[0u64])),
            Err(PaletteError::BadStorage {
                expected: 0,
                actual: 1,
            })
        );
        assert_eq!(
            PalettedContainer::from_packed(Strategy::biomes(7), vec![5], Some(&[0u64, 0])),
            Err(PaletteError::BadStorage {
                expected: 0,
                actual: 2,
            })
        );
    }
}

#[cfg(test)]
mod has_exactness_tests {
    use super::*;

    /// `has` is exact where `maybe_has` is not: unused and duplicate
    /// palette entries, a match only in the tail word, dirty padding
    /// bits, and both the few-match word scan and the many-match entry
    /// scan all answer by the entries actually stored, with the
    /// predicate evaluated once per palette entry.
    #[test]
    fn has_answers_by_stored_entries_not_palette_entries() {
        // Unused palette entries do not count, however well they match.
        let words = pack_words(4, 4096, std::iter::repeat(0).take(4096));
        let unused =
            PalettedContainer::from_packed(Strategy::blocks(32), vec![10, 20, 30], Some(&words))
                .unwrap();
        assert!(unused.has(|value| value == 10));
        assert!(!unused.has(|value| value == 20));
        assert!(unused.maybe_has(|value| value == 20));

        // Duplicate resident entries share a value; either id counts.
        let words = pack_words(4, 4096, (0..4096).map(|i| (i % 3) as u32));
        let duplicate =
            PalettedContainer::from_packed(Strategy::blocks(32), vec![10, 20, 10], Some(&words))
                .unwrap();
        assert!(duplicate.has(|value| value == 10));
        assert!(duplicate.has(|value| value == 20));
        assert!(!duplicate.has(|value| value == 30));

        // A match only in the tail word: biomes at 3 bits hold 21
        // entries per word, so entry 63 sits alone in the last word
        // past the full words the few-match scan reads. Five palette
        // entries make the saved width 3 bits (`from_packed` derives
        // it from the palette length); four would be a 2-bit form
        // whose data is two words, not the four packed here.
        let words = pack_words(3, 64, (0..64).map(|i| u32::from(i == 63)));
        let tail = PalettedContainer::from_packed(
            Strategy::biomes(7),
            vec![5, 6, 7, 8, 9],
            Some(&words),
        )
        .unwrap();
        assert!(tail.has(|value| value == 6));
        assert!(!tail.has(|value| value == 7));

        // Padding bits above a word's entries are not entries: a
        // 5-bit section of palette entry 0 with every padding bit set
        // holds no entry 16, however the padding reads.
        let words = vec![u64::MAX << 60; storage_len(5, 4096)];
        let padded =
            PalettedContainer::from_wire(Strategy::blocks(16), 5, (0..17).collect(), words)
                .unwrap();
        assert!(padded.has(|value| value == 0));
        assert!(!padded.has(|value| value == 16));

        // Past four matching palette entries the entry scan answers,
        // and the predicate still runs once per palette entry.
        let words = pack_words(4, 4096, (0..4096).map(|i| (i % 10) as u32));
        let many =
            PalettedContainer::from_packed(Strategy::blocks(32), (0..10).collect(), Some(&words))
                .unwrap();
        let calls = std::cell::Cell::new(0usize);
        assert!(many.has(|value| {
            calls.set(calls.get() + 1);
            value >= 5
        }));
        assert_eq!(calls.get(), 10);
        assert!(!many.has(|value| value >= 10));
        assert!(many.has(|value| value < 10));

        // Single-value and global palettes answer exactly too.
        let single = PalettedContainer::new(Strategy::blocks(32), 5);
        assert!(single.has(|value| value == 5));
        assert!(!single.has(|value| value == 6));
        let values: Vec<u32> = (0..4096u32).map(|i| i % 300).collect();
        let global = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(global.is_global());
        assert!(global.has(|value| value == 299));
        assert!(!global.has(|value| value == 300));
    }

    /// The word-wise scans in `has` — the global palette's and the
    /// many-match list scan's — read only entry fields: padding bits
    /// never count as an entry, a match in the very last entry is
    /// still found, and the global predicate sees exactly the
    /// entries in order, stopping at the first match.
    #[test]
    fn has_word_scans_skip_padding_and_keep_predicate_order() {
        // Many-match list scan (five matching entries, past the
        // few-match word test): every entry is palette entry 0 and
        // every padding bit is set, so a scan that read padding
        // fields would invent a matching entry.
        let words = vec![u64::MAX << 60; storage_len(5, 4096)];
        let mut padded =
            PalettedContainer::from_wire(Strategy::blocks(16), 5, (0..17).collect(), words)
                .unwrap();
        let calls = std::cell::Cell::new(0usize);
        assert!(!padded.has(|value| {
            calls.set(calls.get() + 1);
            value >= 12
        }));
        assert_eq!(calls.get(), 17);
        // The last entry alone matching is found.
        padded.set(4095, 12);
        assert!(padded.has(|value| value >= 12));

        // Global palette at a width whose last word is mostly
        // padding (biomes, 7 bits, 9 entries per word, 64 entries):
        // the predicate records every value it sees.
        let mut values: Vec<u32> = (0..64u32).map(|i| i % 16).collect();
        values[63] = 99;
        let global = PalettedContainer::from_values(Strategy::biomes(7), &values);
        assert!(global.is_global());
        let seen = std::cell::RefCell::new(Vec::new());
        assert!(global.has(|value| {
            seen.borrow_mut().push(value);
            value == 99
        }));
        assert_eq!(*seen.borrow(), values);
        seen.borrow_mut().clear();
        assert!(!global.has(|value| {
            seen.borrow_mut().push(value);
            value == 100
        }));
        assert_eq!(*seen.borrow(), values);
        // Stopping at the first match: entry 1 holds 1, so exactly
        // the first two entries are evaluated.
        seen.borrow_mut().clear();
        assert!(global.has(|value| {
            seen.borrow_mut().push(value);
            value == 1
        }));
        assert_eq!(*seen.borrow(), values[..2]);
    }
}

#[cfg(test)]
mod heap_bytes_shared_cache_tests {
    use super::*;

    /// Clones sharing one cached saved palette each count a share of
    /// its charge: with three holders and a charge that does not
    /// divide by three, a floored share summed over the holders
    /// undercounts the entry the budget reserved, so the share
    /// rounds up instead.
    #[test]
    fn heap_bytes_shared_cache_share_rounds_up() {
        let name = |id| Tag::Int(id as i32);
        let budget = Arc::new(SavedPaletteBudget::new(1 << 20));
        // Palette [30, 10] first used in reverse order, so the
        // resident form is not the saved form and a repeat budgeted
        // save caches an owned copy (canonical palette [10, 30]).
        let words = pack_words(4, 4096, (0..4096).map(|i| u32::from(i != 1)));
        let container =
            PalettedContainer::from_packed(Strategy::blocks(32), vec![30, 10], Some(&words))
                .unwrap();
        container.pack_nbt(Some(&budget), name);
        container.pack_nbt(Some(&budget), name);
        assert!(matches!(container.saved_nbt.get(), Some(Saved::Owned(_))));
        let charge = budget.used();
        assert_ne!(charge % 3, 0, "the charge must leave a remainder");

        let holders = [container.clone(), container.clone(), container];
        let share = charge.div_ceil(holders.len());
        let mut summed = 0usize;
        let mut storage = 0usize;
        for holder in &holders {
            assert_eq!(holder.heap_bytes(), holder.storage_heap_bytes() + share);
            summed += holder.heap_bytes();
            storage += holder.storage_heap_bytes();
        }
        assert!(
            summed >= storage + charge,
            "summed shares must not undercount the reserved charge"
        );
    }
}

#[cfg(test)]
mod global_maybe_has_tests {
    use super::*;

    /// The global palette holds no entry list to scan, so `maybe_has`
    /// answers `true` unconditionally without evaluating the predicate
    /// at all — enumerating the id space would be 2^16 calls at Java
    /// width and the full 2^32 at the Bedrock caller's 32-bit width,
    /// sign-bit hashes included. `has` stays the exact answer.
    #[test]
    fn global_maybe_has_never_evaluates_the_predicate() {
        for strategy in [Strategy::blocks(16), Strategy::blocks(32)] {
            let values: Vec<u32> = (0..4096u32).map(|i| i % 300).collect();
            let mut container = PalettedContainer::from_values(strategy, &values);
            assert!(container.is_global());
            if strategy.global_bits == 32 {
                // A full i32 hash, sign bit set: part of the 2^32 id
                // space the unconditional answer covers.
                container.set(0, 0xFFFF_FFF0);
                assert!(container.has(|value| value == 0xFFFF_FFF0));
                #[cfg(target_pointer_width = "64")]
                {
                    assert_eq!(container.palette_len(), 1usize << 32);
                }
            }
            let calls = std::cell::Cell::new(0usize);
            assert!(container.maybe_has(|_| {
                calls.set(calls.get() + 1);
                false
            }));
            assert_eq!(calls.get(), 0, "global maybe_has evaluates nothing");
            assert!(container.has(|value| value == 299));
            assert!(!container.has(|value| value == 300));
        }
    }
}

#[cfg(test)]
mod palette_ids_dense_then_wide_tests {
    use super::*;

    /// `palette_ids` starts on the dense table as soon as the scan's
    /// palette is dense, without pre-scanning the rest of the section
    /// to prove it dense: a wide value arriving after that dense
    /// prefix hands over to the wide path where it stands. The
    /// handover must keep first-occurrence order and every id exact
    /// at each palette size it can meet — still a list palette (the
    /// stack table), exactly at its 256-entry edge, and already past
    /// it (the hash map built outright, never the stack table seeded
    /// past its load) — and the dense table must be cleared on the
    /// way out, so a second call agrees with the first.
    #[test]
    fn dense_prefix_then_wide_values_keep_first_occurrence_ids() {
        // Distinct dense values spread over the dense range (197 is
        // odd, so the products stay distinct below `DENSE_VALUES`)
        // and distinct wide values past it, sign bit set.
        let dense = |i: usize| (i as u32).wrapping_mul(197) % DENSE_VALUES;
        let wide = |i: usize| 0xA000_0000u32.wrapping_add((i as u32).wrapping_mul(0x0101_0101));
        for dense_distinct in [17usize, 255, 256, 257, 300] {
            let mut distinct: Vec<u32> = (0..dense_distinct).map(dense).collect();
            distinct.extend((0..40).map(wide));
            // Every distinct value once, in order — so the scan stops
            // on a dense palette and the first wide value is met only
            // after the whole dense prefix — then revisits of both
            // kinds for the rest of the section. The second pass
            // rotates the order by one, so a dense table left holding
            // the first pass's ids would answer with them and fail.
            let mut values = Vec::new();
            let mut want_palette = Vec::new();
            let mut want_ids = Vec::new();
            for rotation in [0usize, 1] {
                values = (0..4096)
                    .map(|i| distinct[(i + rotation) % distinct.len()])
                    .collect();
                // First-occurrence palette and ids by a plain scan.
                want_palette = Vec::new();
                want_ids = values
                    .iter()
                    .map(|&value| match want_palette.iter().position(|&v| v == value) {
                        Some(id) => id as u32,
                        None => {
                            want_palette.push(value);
                            want_palette.len() as u32 - 1
                        }
                    })
                    .collect();
                if rotation == 0 {
                    assert_eq!(want_palette, distinct, "{dense_distinct} dense first");
                }
                let (palette, ids) = palette_ids(&values);
                assert_eq!(palette, want_palette, "{dense_distinct} dense first");
                assert_eq!(ids, want_ids, "{dense_distinct} dense first");
            }
            // The same values through the resident container and its
            // canonical export (global past 256 distinct, list below).
            let container = PalettedContainer::from_values(Strategy::blocks(32), &values);
            assert_eq!(container.is_global(), distinct.len() > 256);
            let mut ids = [0u16; 4096];
            assert_eq!(container.canonical_palette_ids(&mut ids), want_palette);
            for (i, &id) in ids.iter().enumerate() {
                assert_eq!(u32::from(id), want_ids[i], "entry {i}");
                assert_eq!(container.get(i), values[i], "entry {i}");
            }
        }
    }
    /// Past 16 distinct dense values the table loop answers a run
    /// of one value from the previous entry, as the scan and the
    /// wide path do: a run of a value the table just added, a run
    /// returning to an earlier value, and a wide value after a
    /// dense run (the handover) must all keep first-occurrence
    /// order and exact ids, and a second call must agree (the
    /// table was cleared, run cache or not).
    #[test]
    fn dense_table_runs_and_wide_handover_keep_exact_ids() {
        let mut values: Vec<u32> = (0..40).map(|d| d * 1600).collect();
        values.extend([39 * 1600; 500]);
        values.extend([0; 300]);
        values.extend([12_345; 200]);
        values.extend([0xA000_0000; 100]);
        values.extend([39 * 1600; 50]);
        values.resize(4096, 7);
        let mut want_palette: Vec<u32> = Vec::new();
        let want_ids: Vec<u32> = values
            .iter()
            .map(|&value| match want_palette.iter().position(|&v| v == value) {
                Some(id) => id as u32,
                None => {
                    want_palette.push(value);
                    want_palette.len() as u32 - 1
                }
            })
            .collect();
        for _ in 0..2 {
            let (palette, ids) = palette_ids(&values);
            assert_eq!(palette, want_palette);
            assert_eq!(ids, want_ids);
        }
    }
}

#[cfg(test)]
mod pack_id_words_tests {
    use super::*;

    /// The specialised slice packer must stay byte-identical to the
    /// general iterator form it replaces on the build/pack paths:
    /// every list width, lengths around the per-word boundary and
    /// the section sizes (4,096 entries do not divide by the 5/6/7-bit
    /// per-word counts, 64 do not divide by the 3-bit count, so the
    /// tail word and its zero padding are exercised), and ids wider
    /// than the field, which both forms mask in place.
    #[test]
    fn pack_id_words_matches_pack_words_at_list_widths() {
        for bits in 1..=8u8 {
            let per = 64 / usize::from(bits);
            for len in [0, 1, per - 1, per, per + 1, 64, 4096] {
                let mut ids: Vec<u32> = (0..len)
                    .map(|i| (i as u32).wrapping_mul(0x9E37_79B1) >> 13)
                    .collect();
                if let Some(first) = ids.first_mut() {
                    *first = u32::MAX;
                }
                assert_eq!(
                    pack_id_words(bits, &ids),
                    pack_words(bits, len, ids.iter().copied()),
                    "{bits} bits, {len} ids"
                );
            }
        }
        // Width 0 and widths past the list range keep the general form.
        assert_eq!(pack_id_words(0, &[1, 2, 3]), Vec::<u64>::new());
        let ids: Vec<u32> = (0..4096).map(|i| (i % 300) as u32).collect();
        assert_eq!(
            pack_id_words(9, &ids),
            pack_words(9, ids.len(), ids.iter().copied())
        );
    }

    /// Every list width a resident container is built at — biomes
    /// 1-3 bits, blocks 4-8 — packs its ids through the specialised
    /// form and reads back exactly: first-occurrence palette,
    /// per-entry canonical ids and every cell, tail word included.
    #[test]
    fn containers_build_at_every_list_width() {
        let wide = |index: usize| {
            0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
        };
        let cases = [
            (Strategy::biomes(7), 2usize, 1u8),
            (Strategy::biomes(7), 3, 2),
            (Strategy::biomes(7), 5, 3),
            (Strategy::blocks(32), 2, 4),
            (Strategy::blocks(32), 17, 5),
            (Strategy::blocks(32), 33, 6),
            (Strategy::blocks(32), 65, 7),
            (Strategy::blocks(32), 129, 8),
        ];
        for (strategy, distinct, bits) in cases {
            let entries = strategy.entries();
            let values: Vec<u32> = (0..entries).map(|i| wide(i % distinct)).collect();
            let container = PalettedContainer::from_values(strategy, &values);
            assert_eq!(container.bits(), bits, "{distinct} distinct");
            assert!(!container.is_global(), "{distinct} distinct");
            let mut ids = vec![0u16; entries];
            assert_eq!(
                container.canonical_palette_ids(&mut ids),
                (0..distinct).map(wide).collect::<Vec<u32>>(),
                "{distinct} distinct"
            );
            for (i, &value) in values.iter().enumerate() {
                assert_eq!(usize::from(ids[i]), i % distinct, "entry {i}");
                assert_eq!(container.get(i), value, "entry {i}");
            }
            let packed = container.pack();
            assert_eq!(packed.bits, bits, "{distinct} distinct");
            assert_eq!(
                packed.data.as_deref(),
                Some(
                    pack_words(
                        bits,
                        entries,
                        (0..entries).map(|i| (i % distinct) as u32)
                    )
                    .as_slice()
                ),
                "{distinct} distinct"
            );
        }
    }
}

#[cfg(test)]
mod specialised_unpack_width_tests {
    use super::*;

    /// The biome list widths (1-3 bits) and the Bedrock 32-bit global
    /// width unpack through the same fixed-width forms as the block
    /// list and Java global widths, instead of the general
    /// run-time-width loop: every entry must still read back exactly
    /// — the 3-bit tail word (64 entries at 21 per word leaves entry
    /// 63 alone in the last word), sign-bit hashes in both halves of
    /// a 32-bit-global word, and the canonical export built on
    /// `unpack_ids`.
    #[test]
    fn biome_and_bedrock_global_widths_unpack_exactly() {
        let wide = |index: usize| {
            0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
        };
        // Biome list palettes at 1, 2 and 3 bits.
        for (distinct, bits) in [(2usize, 1u8), (3, 2), (5, 3)] {
            let values: Vec<u32> = (0..64).map(|i| wide(i % distinct)).collect();
            let container = PalettedContainer::from_values(Strategy::biomes(7), &values);
            assert_eq!(container.bits(), bits, "{distinct} distinct");
            assert!(!container.is_global(), "{distinct} distinct");

            let mut unpacked = [0u32; 64];
            container.unpack(&mut unpacked);
            assert_eq!(unpacked.as_slice(), values.as_slice(), "{bits} bits");

            let mut ids = [0u16; 64];
            let palette = container
                .unpack_ids(&mut ids)
                .expect("list palette")
                .to_vec();
            assert_eq!(palette, (0..distinct).map(wide).collect::<Vec<u32>>());
            for (i, &id) in ids.iter().enumerate() {
                assert_eq!(usize::from(id), i % distinct, "{bits} bits, entry {i}");
                assert_eq!(container.get(i), values[i], "{bits} bits, entry {i}");
            }

            // The mapped form reads the same stored ids through `map`.
            let map: Vec<u32> = (0..distinct).map(|id| id as u32 * 10 + 1).collect();
            let mut mapped = [0u32; 64];
            container.unpack_ids_mapped(&mut mapped, &map);
            for (i, &cell) in mapped.iter().enumerate() {
                assert_eq!(cell, map[i % distinct], "{bits} bits, entry {i}");
            }

            let mut canonical_ids = [0u16; 64];
            assert_eq!(
                container.canonical_palette_ids(&mut canonical_ids),
                palette,
                "{bits} bits"
            );
            assert_eq!(canonical_ids, ids, "{bits} bits");
        }

        // The Bedrock caller's global palette: 300 distinct sign-bit
        // hashes at 32 bits, two per word, low half first.
        let values: Vec<u32> = (0..4096).map(|i| wide(i % 300)).collect();
        let container = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(container.is_global());
        assert_eq!(container.bits(), 32);

        let mut unpacked = vec![0u32; 4096];
        container.unpack(&mut unpacked);
        assert_eq!(unpacked, values);
        for (i, &value) in values.iter().enumerate() {
            assert_eq!(container.get(i), value, "entry {i}");
        }
        assert!(container.has(|value| value == wide(299)));
        assert!(!container.has(|value| value == wide(300)));

        let mut ids = [0u16; 4096];
        assert_eq!(
            container.canonical_palette_ids(&mut ids),
            (0..300).map(wide).collect::<Vec<u32>>()
        );
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(usize::from(id), i % 300, "entry {i}");
        }
    }
}

#[cfg(test)]
mod canonical_identity_rewrite_tests {
    use super::*;

    /// A canonical-order resident palette that cannot earn the
    /// resident marker -- wider resident width than the saved
    /// width, or unused trailing entries under dirty padding --
    /// exports its unpacked ids unchanged (the identity remap is
    /// not rewritten entry by entry), a uniform list palette with
    /// stale entries exports all-zero ids, and a genuinely
    /// reordered palette still goes through the remap rewrite.
    #[test]
    fn canonical_export_identity_and_uniform_ids_are_exact() {
        let mut ids = [0u16; 4096];

        // Resident at 8 bits, saved width 4: first-use order is
        // already canonical, but the width mismatch earns no
        // marker, on either export.
        let words = pack_words(8, 4096, (0..4096).map(|i| (i % 3) as u32));
        let wide =
            PalettedContainer::from_wire(Strategy::blocks(16), 8, vec![30, 10, 20], words)
                .unwrap();
        for _ in 0..2 {
            assert_eq!(wide.canonical_palette_ids(&mut ids), vec![30, 10, 20]);
            for (i, &id) in ids.iter().enumerate() {
                assert_eq!(usize::from(id), i % 3, "entry {i}");
                assert_eq!(wide.get(i), [30, 10, 20][i % 3], "entry {i}");
            }
            assert!(wide.saved_nbt.get().is_none());
        }

        // Unused trailing entries and dirty padding: the used ids
        // are already canonical and the padding is not an entry.
        let mut words = pack_words(5, 4096, (0..4096).map(|i| (i % 17) as u32));
        for word in &mut words {
            *word |= u64::MAX << 60;
        }
        *words.last_mut().unwrap() |= u64::MAX << 20;
        let dirty = PalettedContainer::from_wire(
            Strategy::blocks(16),
            5,
            (100..120).collect(),
            words,
        )
        .unwrap();
        assert_eq!(
            dirty.canonical_palette_ids(&mut ids),
            (100..117).collect::<Vec<u32>>()
        );
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(usize::from(id), i % 17, "entry {i}");
            assert_eq!(dirty.get(i), 100 + (i % 17) as u32, "entry {i}");
        }
        assert!(dirty.saved_nbt.get().is_none());

        // Every cell holds resident id 2; entries 0 and 1 are
        // stale. The canonical palette is the one used value and
        // every canonical id is 0.
        let words = pack_words(4, 4096, std::iter::repeat(2).take(4096));
        let uniform = PalettedContainer::from_packed(
            Strategy::blocks(32),
            vec![10, 20, 30],
            Some(&words),
        )
        .unwrap();
        assert_eq!(uniform.canonical_palette_ids(&mut ids), vec![30]);
        assert_eq!(ids, [0u16; 4096]);
        assert!(uniform.saved_nbt.get().is_none());

        // First use reorders the palette (20, then 30, then 10):
        // the remap is not the identity and the rewrite must
        // still land on every entry.
        let words = pack_words(
            4,
            4096,
            (0..4096).map(|i| match i {
                0 => 2,
                1 => 0,
                _ => 1,
            }),
        );
        let reordered = PalettedContainer::from_packed(
            Strategy::blocks(32),
            vec![30, 10, 20],
            Some(&words),
        )
        .unwrap();
        let palette = reordered.canonical_palette_ids(&mut ids);
        assert_eq!(palette, vec![20, 30, 10]);
        assert_eq!((ids[0], ids[1], ids[2], ids[4095]), (0, 1, 2, 2));
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(palette[usize::from(id)], reordered.get(i), "entry {i}");
        }
    }
}

#[cfg(test)]
mod canonical_global_cache_tests {
    use super::*;

    /// A global container `from_values` builds retains the canonical
    /// palette and ids `palette_ids` computed, so the export and
    /// `pack` read them instead of deduping the same entries again:
    /// both must stay exact, a clone shares the cache, writing the
    /// same value keeps it, a changed cell drops it (the export then
    /// dedupes the edited entries and reorders the palette), the
    /// original is untouched by the clone's edit, and `heap_bytes`
    /// counts each holder's share. A list container earns no cache,
    /// and a biome global palette (past 8 distinct values) does.
    #[test]
    fn from_values_global_export_and_pack_read_the_retained_canonical_ids() {
        let wide = |index: usize| {
            0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
        };
        let values: Vec<u32> = (0..4096).map(|i| wide(i % 300)).collect();
        let container = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(container.is_global());
        let cache = container
            .canonical_global
            .get()
            .expect("from_values global container retains its canonical ids");
        assert_eq!(cache.palette, (0..300).map(wide).collect::<Vec<u32>>());
        assert_eq!(cache.ids.len(), 4096);

        let mut ids = [0u16; 4096];
        assert_eq!(
            container.canonical_palette_ids(&mut ids),
            (0..300).map(wide).collect::<Vec<u32>>()
        );
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(usize::from(id), i % 300, "entry {i}");
            assert_eq!(container.get(i), values[i], "entry {i}");
        }
        let packed = container.pack();
        assert_eq!(packed.palette, (0..300).map(wide).collect::<Vec<u32>>());
        assert_eq!(packed.bits, 9);
        assert_eq!(
            packed.data.as_deref(),
            Some(pack_words(9, 4096, (0..4096).map(|i| (i % 300) as u32)).as_slice())
        );

        // Clones share the cache and each counts a share of it.
        let mut clone = container.clone();
        assert!(Arc::ptr_eq(
            container.canonical_global.get().unwrap(),
            clone.canonical_global.get().unwrap()
        ));
        let cache_bytes = std::mem::size_of::<CanonicalGlobal>()
            + 2 * std::mem::size_of::<usize>()
            + cache.palette.capacity() * 4
            + cache.ids.capacity() * 4;
        let share = cache_bytes.div_ceil(2);
        assert_eq!(container.heap_bytes(), container.storage_heap_bytes() + share);
        assert_eq!(clone.heap_bytes(), clone.storage_heap_bytes() + share);

        // Writing the value already there keeps the cache; a changed
        // cell drops it and the export follows the edited entries:
        // wide(0) now first occurs at entry 300, so it moves last.
        clone.set(0, wide(0));
        assert!(clone.canonical_global.get().is_some());
        clone.set(0, wide(1));
        assert!(clone.canonical_global.get().is_none());
        let palette = clone.canonical_palette_ids(&mut ids);
        assert_eq!(palette.len(), 300);
        assert_eq!(palette[0], wide(1));
        assert_eq!(palette[299], wide(0));
        assert_eq!((ids[0], ids[1], ids[300]), (0, 0, 299));
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(palette[usize::from(id)], clone.get(i), "entry {i}");
        }
        let packed = clone.pack();
        assert_eq!(packed.palette, palette);
        assert_eq!(packed.bits, 9);

        // The original still exports through its retained cache.
        assert!(container.canonical_global.get().is_some());
        assert_eq!(
            container.canonical_palette_ids(&mut ids),
            (0..300).map(wide).collect::<Vec<u32>>()
        );
        assert_eq!(ids[0], 0);

        // A list container retains no global cache.
        let list_values: Vec<u32> = (0..4096).map(|i| wide(i % 17)).collect();
        let list = PalettedContainer::from_values(Strategy::blocks(32), &list_values);
        assert!(!list.is_global());
        assert!(list.canonical_global.get().is_none());

        // A biome palette past 8 distinct values is global too.
        let biome_values: Vec<u32> = (0..64).map(|i| (i % 20) as u32).collect();
        let biomes = PalettedContainer::from_values(Strategy::biomes(7), &biome_values);
        assert!(biomes.is_global());
        assert!(biomes.canonical_global.get().is_some());
        let mut biome_ids = [0u16; 64];
        assert_eq!(
            biomes.canonical_palette_ids(&mut biome_ids),
            (0..20).collect::<Vec<u32>>()
        );
        for (i, &id) in biome_ids.iter().enumerate() {
            assert_eq!(usize::from(id), i % 20, "entry {i}");
        }
    }
}

#[cfg(test)]
mod global_build_and_resize_words_tests {
    use super::*;

    /// The 32-bit global build packs two values per word directly
    /// instead of through the general iterator form: the resident
    /// words must stay exactly the low-half-first pairing of the
    /// entries (sign-bit hashes included), for blocks and for a
    /// biome palette past its list range, while a narrower global
    /// width keeps the general form and its words. Growth out of a
    /// list palette — whose words `pack_words` allocates, with no
    /// zeroed vec made and discarded first — must keep every entry
    /// and the palette index order, into a wider list palette and
    /// into the global palette alike.
    #[test]
    fn global_build_words_and_list_growth_are_exact() {
        let wide = |index: usize| {
            0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
        };
        let paired = |values: &[u32]| -> Vec<u64> {
            values
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u64::from(pair[0]) | (u64::from(pair[1]) << 32))
                .collect()
        };

        // Blocks at the Bedrock caller's 32 bits, first occurrences
        // in a scrambled order so palette order is not index order.
        let values: Vec<u32> = (0..4096).map(|i| wide((i * 37) % 300)).collect();
        let container = PalettedContainer::from_values(Strategy::blocks(32), &values);
        assert!(container.is_global());
        assert_eq!(container.bits(), 32);
        assert_eq!(container.to_wire(), (32, Vec::new(), paired(&values).as_slice()));
        let mut unpacked = vec![0u32; 4096];
        container.unpack(&mut unpacked);
        assert_eq!(unpacked, values);

        // Biomes past 8 distinct values at 32 bits: 64 entries, the
        // same pairing over the shorter section.
        let biome_values: Vec<u32> = (0..64).map(|i| wide(i % 20)).collect();
        let biomes = PalettedContainer::from_values(Strategy::biomes(32), &biome_values);
        assert!(biomes.is_global());
        assert_eq!(biomes.bits(), 32);
        assert_eq!(
            biomes.to_wire(),
            (32, Vec::new(), paired(&biome_values).as_slice())
        );

        // A narrower global width keeps the general packing form.
        let narrow_values: Vec<u32> = (0..4096).map(|i| (i % 300) as u32).collect();
        let narrow = PalettedContainer::from_values(Strategy::blocks(16), &narrow_values);
        assert!(narrow.is_global());
        assert_eq!(narrow.bits(), 16);
        assert_eq!(
            narrow.to_wire().2,
            pack_words(16, 4096, narrow_values.iter().copied()).as_slice()
        );
        for (i, &value) in narrow_values.iter().enumerate() {
            assert_eq!(narrow.get(i), value, "entry {i}");
        }

        // Growth from a full 4-bit list palette to 5 bits: entries
        // and palette index order survive, the new value goes last.
        let palette: Vec<u32> = (0..16).map(wide).collect();
        let words = pack_words(4, 4096, (0..4096).map(|i| (i % 16) as u32));
        let mut grown =
            PalettedContainer::from_wire(Strategy::blocks(32), 4, palette, words).unwrap();
        assert_eq!(grown.set(1, wide(100)), wide(1));
        assert_eq!(grown.bits(), 5);
        let mut expected_palette: Vec<u32> = (0..16).map(wide).collect();
        expected_palette.push(wide(100));
        assert_eq!(grown.palette(), Some(expected_palette.as_slice()));
        for i in 0..4096 {
            let expected = if i == 1 { wide(100) } else { wide(i % 16) };
            assert_eq!(grown.get(i), expected, "entry {i}");
        }

        // Growth from a full 8-bit list palette into the 32-bit
        // global palette: the edited section's words are the pairing
        // of its entries.
        let full_values: Vec<u32> = (0..4096).map(|i| wide(i % 256)).collect();
        let mut global = PalettedContainer::from_values(Strategy::blocks(32), &full_values);
        assert_eq!(global.bits(), 8);
        assert_eq!(global.set(0, wide(1000)), wide(0));
        assert!(global.is_global());
        assert_eq!(global.bits(), 32);
        let mut edited = full_values.clone();
        edited[0] = wide(1000);
        assert_eq!(global.to_wire().2, paired(&edited).as_slice());
        for (i, &value) in edited.iter().enumerate() {
            assert_eq!(global.get(i), value, "entry {i}");
        }
    }
}

#[cfg(test)]
mod from_packed_global_word_tests {
    use super::*;

    /// The saved-form global load reads its indices word by word
    /// instead of locating each entry: the entries must stay exact
    /// at a width that does not divide 64, the padding fields past
    /// the entries (here all ones, naming no palette entry) must
    /// stay unread in full words and in the tail word alike, for
    /// blocks and for biomes, and the first corrupt entry in entry
    /// order must still be the error named, whichever kind it is.
    #[test]
    fn from_packed_global_reads_words_and_names_the_first_bad_entry() {
        // Blocks, 300-entry palette at 9 saved bits: 7 entries a
        // word, so every full word carries one padding bit and the
        // tail word one entry under 55 padding bits.
        let wide = |index: usize| {
            0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
        };
        let palette: Vec<u32> = (0..300).map(wide).collect();
        let mut data = pack_words(9, 4096, (0..4096).map(|i| ((i * 37) % 300) as u32));
        for word in &mut data {
            *word |= 1u64 << 63;
        }
        *data.last_mut().unwrap() |= u64::MAX << 9;
        let container =
            PalettedContainer::from_packed(Strategy::blocks(32), palette, Some(&data))
                .unwrap();
        assert!(container.is_global());
        for i in 0..4096 {
            assert_eq!(container.get(i), wide((i * 37) % 300), "entry {i}");
        }

        // Biomes past the list range, 20-entry palette at 5 saved
        // bits: 12 entries a word over 64 entries, a 4-entry tail.
        let palette: Vec<u32> = (100..120).collect();
        let mut data = pack_words(5, 64, (0..64).map(|i| (i % 20) as u32));
        for word in &mut data {
            *word |= u64::MAX << 60;
        }
        *data.last_mut().unwrap() |= u64::MAX << 20;
        let biomes =
            PalettedContainer::from_packed(Strategy::biomes(7), palette, Some(&data))
                .unwrap();
        assert!(biomes.is_global());
        for i in 0..64 {
            assert_eq!(biomes.get(i), 100 + (i % 20) as u32, "entry {i}");
        }

        // Entry order decides the error: a used value past the
        // global width at entry 0 beats a bad index at entry 1,
        // and the other way round.
        let mut palette: Vec<u32> = (0..300).collect();
        palette[5] = 1 << 15;
        let bad_value_first = pack_words(
            9,
            4096,
            (0..4096).map(|i| match i {
                0 => 5,
                1 => 400,
                _ => 0,
            }),
        );
        assert_eq!(
            PalettedContainer::from_packed(
                Strategy::blocks(15),
                palette.clone(),
                Some(&bad_value_first),
            )
            .unwrap_err(),
            PaletteError::BadValue {
                value: 1 << 15,
                bits: 15,
            }
        );
        let bad_index_first = pack_words(
            9,
            4096,
            (0..4096).map(|i| match i {
                0 => 400,
                1 => 5,
                _ => 0,
            }),
        );
        assert_eq!(
            PalettedContainer::from_packed(
                Strategy::blocks(15),
                palette,
                Some(&bad_index_first),
            )
            .unwrap_err(),
            PaletteError::BadIndex {
                index: 400,
                palette: 300,
            }
        );
    }
}

#[cfg(test)]
mod opening_run_tests {
    use super::*;

    /// `from_values` measures the opening run once and seeds
    /// `palette_ids` past it instead of re-walking the run: the run
    /// length must be exact at chunk boundaries and in the tail, a
    /// uniform section must still build the single-value container
    /// (no id vector), and a long opening run followed by a list
    /// palette, a dense-table palette or the global palette must
    /// export exactly the first-occurrence palette and ids an
    /// unseeded dedupe of the whole section gives.
    #[test]
    fn opening_run_is_exact_and_seeded_builds_match_unseeded() {
        assert_eq!(opening_run(&[7; 4096]), 4096);
        assert_eq!(opening_run(&[7, 8, 7, 7]), 1);
        for run in [7usize, 8, 9, 15, 16, 17, 4000, 4095] {
            let mut values = vec![7u32; 4096];
            values[run] = 8;
            assert_eq!(opening_run(&values), run, "run {run}");
        }
        // A tail that is not a whole chunk: 13 entries, run in the tail
        // and uniform through it.
        let mut values = vec![7u32; 13];
        values[11] = 8;
        assert_eq!(opening_run(&values), 11);
        assert_eq!(opening_run(&[7; 13]), 13);

        let wide = |index: usize| {
            0xA000_0000u32.wrapping_add((index as u32).wrapping_mul(0x0101_0101))
        };
        let reference = |values: &[u32]| {
            let mut palette: Vec<u32> = Vec::new();
            let mut ids: Vec<u16> = Vec::with_capacity(values.len());
            for &value in values {
                ids.push(match palette.iter().position(|&v| v == value) {
                    Some(id) => id as u16,
                    None => {
                        palette.push(value);
                        palette.len() as u16 - 1
                    }
                });
            }
            (palette, ids)
        };
        let check = |values: &[u32]| {
            let container = PalettedContainer::from_values(Strategy::blocks(32), values);
            let (want_palette, want_ids) = reference(values);
            let mut ids = [0u16; 4096];
            assert_eq!(container.canonical_palette_ids(&mut ids), want_palette);
            assert_eq!(ids.as_slice(), want_ids.as_slice());
            assert_eq!(container.pack().palette, want_palette);
            for (i, &value) in values.iter().enumerate() {
                assert_eq!(container.get(i), value, "entry {i}");
            }
            container
        };

        // Uniform: the single-value container, no palette built.
        let uniform = check(&vec![wide(0); 4096]);
        assert_eq!(uniform.bits(), 0);
        assert_eq!(uniform.palette_len(), 1);

        // One differing entry at the very end of a long run.
        let mut values = vec![wide(0); 4096];
        values[4095] = wide(1);
        check(&values);

        // Long run, then a wide list palette past the scan threshold
        // (the stack table path, seeded with the run's value first).
        let mut values = vec![wide(0); 4096];
        for (i, value) in values.iter_mut().enumerate().skip(4000) {
            *value = wide(1 + i % 20);
        }
        check(&values);

        // Long run, then dense values past the scan threshold (the
        // dense table path, seeded the same way).
        let mut values = vec![7u32; 4096];
        for (i, value) in values.iter_mut().enumerate().skip(3000) {
            *value = (i % 40) as u32;
        }
        check(&values);

        // Long run, then past 256 distinct wide values: the global
        // palette and its retained canonical ids.
        let mut values = vec![wide(0); 4096];
        for (i, value) in values.iter_mut().enumerate().skip(2000) {
            *value = wide(i % 300);
        }
        let global = check(&values);
        assert!(global.is_global());
        assert!(global.canonical_global.get().is_some());

        // Short run: seeding must not disturb the ordinary path.
        let values: Vec<u32> = (0..4096).map(|i| wide(i % 20)).collect();
        check(&values);
    }
}

#[cfg(test)]
mod resident_saved_form_early_exit_tests {
    use super::*;

    /// `resident_is_saved_form` stops its first-use scan once every
    /// palette entry has been first-used in index order and finds
    /// repeats through a scan/stack table instead of sorting a copy:
    /// the answers must stay exact where the scan stops early —
    /// dirty padding in a word past the stop (full-word padding and
    /// the final word's tail) still disqualifies the container, as
    /// do a duplicate past the scan threshold, an out-of-order first
    /// use and an unused entry — and a clean loaded saved form is
    /// still answered from the resident words on a budgeted save.
    #[test]
    fn resident_saved_form_early_exit_stays_exact() {
        // 17 entries at 5 bits, first used in the first 17 entries.
        let palette: Vec<u32> = (0..17).map(|i| 900 + i * 53).collect();
        let clean = pack_words(
            5,
            4096,
            (0..4096).map(|i| if i < 17 { i as u32 } else { 0 }),
        );
        let loaded = |words: Vec<u64>| {
            PalettedContainer::from_wire(Strategy::blocks(16), 5, palette.clone(), words)
                .unwrap()
        };

        let container = loaded(clean.clone());
        assert!(container.resident_is_saved_form());
        let budget = Arc::new(SavedPaletteBudget::new(1 << 20));
        container.pack_nbt(Some(&budget), |id| Tag::Int(id as i32));
        assert_eq!(budget.stats().resident, 1);
        assert_eq!(budget.stats().packs, 0);

        // Padding set only in a full word far past where the
        // first-use scan stops, and only in the final word's tail
        // (4 entries at 5 bits use its low 20 bits).
        for dirty_at in [300, clean.len() - 1] {
            let mut words = clean.clone();
            words[dirty_at] |= u64::MAX << 60;
            let container = loaded(words);
            assert!(!container.resident_is_saved_form(), "word {dirty_at}");
            let budget = Arc::new(SavedPaletteBudget::new(1 << 20));
            let saved = container.pack_nbt(Some(&budget), |id| Tag::Int(id as i32));
            assert_eq!(budget.stats().resident, 0, "word {dirty_at}");
            assert_eq!(budget.stats().packs, 1, "word {dirty_at}");
            assert_eq!(saved, container.pack_nbt(None, |id| Tag::Int(id as i32)));
        }

        // A duplicate past the 16-entry scan threshold (the stack
        // table path), first used in index order like the clean form.
        let mut duplicate: Vec<u32> = (0..20).map(|i| 700 + i * 41).collect();
        duplicate[19] = duplicate[3];
        let words = pack_words(5, 4096, (0..4096).map(|i| (i % 20) as u32));
        let container =
            PalettedContainer::from_wire(Strategy::blocks(16), 5, duplicate, words).unwrap();
        assert!(!container.resident_is_saved_form());

        // Out-of-order first use and an unused entry, small palette.
        let words = pack_words(
            4,
            4096,
            (0..4096).map(|i| match i {
                5 => 2,
                9 => 1,
                _ => 0,
            }),
        );
        let container = PalettedContainer::from_packed(
            Strategy::blocks(32),
            vec![30, 10, 20],
            Some(&words),
        )
        .unwrap();
        assert!(!container.resident_is_saved_form());
        let words = pack_words(4, 4096, (0..4096).map(|i| u32::from(i == 5)));
        let container = PalettedContainer::from_packed(
            Strategy::blocks(32),
            vec![30, 10, 20],
            Some(&words),
        )
        .unwrap();
        assert!(!container.resident_is_saved_form());
    }

    /// `padding_clean` derives the used-bit count once and, at
    /// widths dividing 64, checks only the tail and any words past
    /// the entries: those extra words are all padding, so a zero
    /// one is clean and a non-zero one is not, exactly as the
    /// per-word form answered.
    #[test]
    fn padding_clean_tail_and_extra_words_are_exact() {
        let words = pack_words(4, 4096, (0..4096).map(|i| (i % 2) as u32));
        let mut container = PalettedContainer::from_packed(
            Strategy::blocks(32),
            vec![30, 10],
            Some(&words),
        )
        .unwrap();
        assert!(container.padding_clean());
        container.words.push(0);
        assert!(container.padding_clean());
        container.words.push(1);
        assert!(!container.padding_clean());
    }
}

#[cfg(test)]
mod field_ones_tests {
    use super::*;

    /// The constants (and the fallback fold) are exactly the word the
    /// per-field fold built, at every width a field can take, and
    /// scaling them by a value that fits its field fills every field
    /// with that value — the two facts `check_indices`, `has` and
    /// `all_equal` now read off `field_ones` instead of folding.
    #[test]
    fn field_ones_matches_the_fold_at_every_width() {
        for bits in 1..=32usize {
            let per = 64 / bits;
            let fold = (0..per).fold(0u64, |a, field| a | 1 << (field * bits));
            assert_eq!(field_ones(bits), fold, "{bits} bits");
            for id in [0u64, 1, (1u64 << bits) - 1] {
                let filled = (0..per).fold(0u64, |word, slot| word | id << (slot * bits));
                assert_eq!(field_ones(bits) * id, filled, "{bits} bits, id {id}");
            }
        }
    }

    /// At the widths that do not divide 64 the padding above a word's
    /// fields is not an entry: a wire container carrying it set in
    /// every word (the tail word's unused fields included) still
    /// loads, and a stored index past the palette in the very last
    /// entry is still the one named.
    #[test]
    fn check_indices_ignores_padding_and_names_the_last_bad_entry() {
        for (strategy, bits, len) in [
            (Strategy::biomes(7), 3u8, 5usize),
            (Strategy::blocks(16), 5, 17),
            (Strategy::blocks(16), 6, 33),
            (Strategy::blocks(16), 7, 65),
        ] {
            let entries = strategy.entries();
            let per = 64 / usize::from(bits);
            let padding = !((1u64 << (per * usize::from(bits))) - 1);
            assert_ne!(padding, 0, "{bits} bits divides 64");
            let palette: Vec<u32> = (0..len as u32).collect();
            let mut words = vec![padding; storage_len(bits, entries)];
            // The tail word's unused fields are padding too.
            let tail_used = ((entries - 1) % per + 1) * usize::from(bits);
            if tail_used < 64 {
                *words.last_mut().expect("storage words") |= !((1u64 << tail_used) - 1);
            }
            PalettedContainer::from_wire(strategy, bits, palette.clone(), words.clone())
                .unwrap_or_else(|e| panic!("{bits} bits, dirty padding rejected: {e:?}"));
            let mut bad = words;
            let last = entries - 1;
            bad[last / per] |= (len as u64) << ((last % per) * usize::from(bits));
            assert_eq!(
                PalettedContainer::from_wire(strategy, bits, palette, bad).unwrap_err(),
                PaletteError::BadIndex {
                    index: len as u32,
                    palette: len,
                },
                "{bits} bits"
            );
        }
    }
}

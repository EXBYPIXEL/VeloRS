//! A level's name as a player holds it (`ServerPlayer.level().dimension()`), interned: equal names
//! share one small id and one copy of the text, so comparing two names compares two integers and
//! reading a name touches memory every holder shares.
//!
//! Unlike [`crate::LevelKey`] a name is kept exactly as written (no namespace is added, nothing is
//! validated): it stands in for a `String` field without changing what any reader sees.
//!
//! Bedrock harmonization: the wire/server dimension is a bare `i32` (0 overworld, 1 nether,
//! 2 end — `DIM_*` in the server), not a Java `ResourceKey<Level>` string. `bedrock_id`
//! / `from_bedrock_id` are that bridge; a custom name has no Bedrock id (`None`),
//! never a silent overworld fallback. `LevelName::index` is a process-local intern id only:
//! it is not the Bedrock id for custom names, and must not be persisted or sent on the wire.
//!
//! Interning leaks one copy of each distinct text for the life of the process (as Horizon's
//! interned keys do), so only intern bounded, trusted names (dimension ids from config/data),
//! never unbounded client-supplied text.
//!
//! Bedrock status (honest demotion, not a live claim): the live surface in the Bedrock
//! server (`src/`) is `from_bedrock_id` + the `OVERWORLD` constant + `as_str`
//! (`NETHER`/`END` have no external caller and are private; see below).
//! In `src/entities.rs` the holder below resolves it once at construction,
//! folding an unknown id to `OVERWORLD` explicitly via `unwrap_or`, and its
//! two reads (the allay noteblock `GlobalPos` and `MobLevel::dimension`)
//! name a mob's dimension for Horizon mob input. One further direct site
//! there feeds the passive input's `dimension_name` under the same fold, but
//! that field is never read (below), so it is not counted as a live feed.
//! Six more production feeds reach it through
//! `horizon-world`'s `chunk_shaper` bridge: three `src/dimensions.rs` entries
//! (nether/end structure overlay and generated chunk, whose bridge entry
//! refuses overworld/unknown ids instead of folding them onto the End, plus
//! the flat/void fallback asking under its own dimension's name) and three
//! overworld entries (`src/worldgen.rs` twice, `src/structures.rs` once). Those sites replaced the
//! hand-rolled dimension-id → name matches / name literals that used to duplicate
//! this table there. Of these feeds, the allay noteblock `GlobalPos.dimension`
//! and `MobLevel::dimension` are compared against each other in the allay deposit
//! check, so the name this module produces decides whether a liked note block
//! still counts. The chunk-shaper name is the level key that lookup is made
//! under, but vanilla's hook answers `None` today; only a mod shaper registered
//! for that level would make it change chunk output. The passive-species
//! `dimension_name` feed is written but never read by the `src/mob_passive.rs`
//! tick, so it has no output effect and is not counted here. Vendored
//! `horizon-gameplay` `Dim::from_name` also reads `vanilla_index`/`as_str`, but
//! its only caller anywhere is its own test;
//! nothing in `src/` calls it. The interning body (`new`, the `From`/serde/ordering
//! impls) and the rest of the bridge (`VANILLA`, `is_vanilla`, `bedrock_id`,
//! `level_key`) have no production caller in `src/`; they mirror [`crate::dimension::Dimension`]'s
//! bridge, pinned at compile time against its `*_BEDROCK_ID` constants (below) so the
//! numeric table has one owner,
//! and are exercised only by the tests below — do not read their presence as liveness.
//!
//! The holder seam now exists in production: `BedrockHorizonLevel`
//! (`src/entities.rs`) holds a `level_name: LevelName` field, resolved
//! once from the Bedrock dimension id at construction (unknown ids
//! fold to `OVERWORLD` explicitly there) and read by
//! `MobLevel::dimension` and the allay noteblock `GlobalPos`, instead
//! of each site re-deriving the name. The honest remaining limit: it
//! is still only the three vanilla names — Bedrock 1.21.50 here has
//! no custom-dimension or multi-world registry (datapack/mod
//! dimension registration) producing a custom name for the holder to
//! carry, so the interning body (`new` and friends) still has no
//! production caller and must not be read as live. The two look-alike seams are not it, and wiring either would fabricate
//! liveness: config/persistence `level_name: String` is the world-folder name /
//! `level.dat` `LevelName` path component, not a dimension name, and nothing compares
//! it by identity; command/plugin dimension text (`parse_bedrock_dimension` in
//! `src/horizon_adapter.rs`) is unbounded client-supplied input, which interning must
//! never leak (see above) and which already resolves through `Dimension`/`LevelKey`
//! without holding a name. The interning body remains vendored, kept
//! compiled and tested, until a custom-name source lands.
//! The vanilla spellings themselves are [`crate::LevelKey`]'s constants
//! (held, not restated) and the numeric ids are [`crate::dimension::Dimension`]'s;
//! this module owns only the intern ids and the name-as-value surface.
//! `vanilla`/`bedrock_id_for_name` are the non-interning reverse lookup for
//! unbounded text. The former duplicate id/name tables outside this file
//! are gone: `horizon-world` datafix `progress` and `horizon-gameplay`
//! `tick_profile` delegate to [`crate::dimension::Dimension`] (the numeric table's
//! owner, whose spellings are [`crate::LevelKey`]'s, as here), and
//! `horizon-gameplay` `dim::Dim::from_name` reads this module's
//! `vanilla_index`/`as_str` instead of restating the names. The
//! production name holder is `BedrockHorizonLevel::level_name`
//! (above); what remains missing is only a custom-name source.
//!
//! Visibility demotion (grep of `src/` + `crates/`, compile-enforced):
//! the only surfaces with an external production caller are `OVERWORLD`,
//! `from_bedrock_id`, `as_str` (plus `Copy`/`PartialEq`, which
//! `horizon-world`'s chunk-shaper filter uses), so only those stay `pub`
//! on production grounds. `NETHER`/`END`/`VANILLA`, `vanilla`,
//! `bedrock_id_for_name`, `index`, `is_vanilla`, `bedrock_id` and
//! `level_key` have no caller outside this file (its own tests
//! included), so they are private to this module (its tests, a child
//! module, still reach them). The vendored trait surface with
//! no external caller at all (`Deref`/`AsRef`, `Default`, the `From`
//! impls, text `PartialEq`, `Hash`, `Ord`, `Debug`/`Display`, serde) is
//! `#[cfg(test)]`-only, exercised by the tests below. `new` and
//! `vanilla_index` likewise have no production caller: they are read
//! only by `horizon-gameplay`'s `#[cfg(test)]` `Dim::from_name`
//! (`crates/horizon-gameplay/src/dim.rs`) and its test, so they are
//! `pub` only under `test`/`test-support` and private in
//! production, with `horizon-core/test-support` enabled in
//! `horizon-gameplay`'s dev-dependencies for that test build. `Eq`
//! likewise has no production caller (production compares with `!=`
//! only), so it is `#[cfg(test)]`-only; `Clone` stays because the
//! production-used `Copy` requires it.

#[cfg(test)]
use std::fmt;
use std::sync::{LazyLock, RwLock};

/// The interned names, keyed by their one stored copy of the text:
/// the map key is that copy and the value its id, so a lookup answers
/// with the stored text from the same bucket it probed. (A parallel
/// `Vec<&str>` indexed by id used to restate every key — a second
/// allocation and 16 bytes per name, plus a dependent load into it
/// on every lookup — for nothing the key does not already say; the
/// next id is simply the map's length, as every intern inserts
/// exactly one entry and nothing is ever removed.)
/// `ids` uses the crate's fast hasher, not std's SipHash: only bounded,
/// trusted names are ever interned (see the module header), so the
/// HashDoS resistance SipHash pays for on every lookup buys nothing here.
struct Table {
    ids: crate::fast_hash::FxHashMap<&'static str, u32>,
}

static TABLE: LazyLock<RwLock<Table>> = LazyLock::new(|| {
    // Seed from the constants below: their spellings are this
    // module's one vanilla-name table, not a second list restated
    // here, and the stored key and its id cannot drift apart.
    let mut ids = crate::fast_hash::FxHashMap::with_capacity_and_hasher(
        LevelName::VANILLA.len(),
        std::hash::BuildHasherDefault::default(),
    );
    for name in LevelName::VANILLA {
        ids.insert(name.as_str(), name.index());
    }
    RwLock::new(Table { ids })
});

/// The two custom names this thread interned most recently, so
/// re-interning either of those texts — the stored text itself
/// (the `new(name.as_str())` / key-id repeat) or an equal text in
/// another allocation (a fresh owned/borrowed delivery of the
/// same dimension name) — answers
/// from one thread-local load and an exact-text check instead of a
/// read lock, a hash, and a probe. Two entries, not one: holders in
/// two custom dimensions alternate names, and a one-entry cache
/// misses on every alternation, paying the lock/hash/probe each
/// time. The identity check runs first, so the stored-text repeat
/// still answers without touching the bytes; any other text pays
/// one length check per entry, plus a byte comparison only at a
/// cached length, before resolving through the table as before.
/// Sound only because interned text is leaked/`'static` and
/// immutable and entries are never removed or ids reused — a
/// text exactly equal to the cached stored text
/// is the name the table holds for it, and the cached name can
/// never go stale. A hit on the second entry promotes it to
/// first (see `intern`), so the entry a third name evicts is
/// the least recently used of the two, not the one just hit.
/// Vanilla names are answered before the cache
/// is consulted, so their path gains no thread-local access; a
/// `Cell` of a `Copy` name needs no destructor or lazy
/// initialization.
thread_local! {
    static LAST_INTERNED: std::cell::Cell<[Option<LevelName>; 2]> =
        const { std::cell::Cell::new([None, None]) };
}

/// Text handed to the interner, in the ownership it arrived with, so
/// the first sight of a text leaks that text itself where it can: a
/// borrowed text must be copied once, but a `'static` text and an
/// owned buffer are held as-is instead of copied into a second
/// leaked allocation. The `Static`/`Owned` entries are test-only
/// (see `intern_static`/`intern_owned`), so in production those
/// variants are never constructed.
#[cfg_attr(not(test), allow(dead_code))]
enum InternText<'a> {
    Borrowed(&'a str),
    Static(&'static str),
    Owned(String),
}

impl InternText<'_> {
    fn as_str(&self) -> &str {
        match self {
            Self::Borrowed(text) => *text,
            Self::Static(text) => *text,
            Self::Owned(text) => text,
        }
    }

    /// The text made ready to leak, without leaking it yet: a
    /// borrowed text's one owned copy and an owned text's buffer
    /// (shrunk to fit, which may reallocate and copy) are prepared
    /// here, before `intern` takes the write lock, so that
    /// allocation work never blocks readers behind the exclusive
    /// lock. A racing intern that wins meanwhile leaves this
    /// prepared copy to be dropped and freed, never leaked beside
    /// the stored entry.
    fn prepare(self) -> PreparedText {
        match self {
            Self::Borrowed(text) => PreparedText::Boxed(Box::from(text)),
            Self::Static(text) => PreparedText::Static(text),
            Self::Owned(text) => PreparedText::Boxed(text.into_boxed_str()),
        }
    }
}

/// Text prepared by [`InternText::prepare`], leaked only once
/// `intern` holds the write lock, has confirmed the text is still
/// absent, and has reserved the entry it will occupy.
enum PreparedText {
    Static(&'static str),
    Boxed(Box<str>),
}

impl PreparedText {
    fn as_str(&self) -> &str {
        match self {
            Self::Static(text) => text,
            Self::Boxed(text) => text,
        }
    }

    /// The text as the table holds it for the process life.
    fn into_static(self) -> &'static str {
        match self {
            Self::Static(text) => text,
            Self::Boxed(text) => Box::leak(text),
        }
    }
}

/// A level name, cheap to copy and compare: two names are equal exactly when their texts are.
/// (The vendored `Deref<Target = str>` / text-comparison surface is `#[cfg(test)]`-only;
/// production reads go through `as_str` — see the module header.)
#[derive(Clone, Copy)]
pub struct LevelName {
    id: u32,
    name: &'static str,
}

// The vanilla intern ids ARE the Bedrock ids (0/1/2), and `VANILLA`'s
// order is `Dimension::VANILLA`'s — `vanilla_index`/`is_vanilla` and
// the position/id bridge in `from_bedrock_id`/`bedrock_id` rest on that, so pin
// it at compile time against `Dimension`'s constants (the numeric
// table's one owner) instead of only in the bridge test below.
/// Const text equality for the pin below (`str`'s `PartialEq` is not
/// callable in a `const` block on this toolchain).
const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const _: () = {
    // Spelling alignment, not just ids: `from_bedrock_id` answers by
    // position in `VANILLA` and `bedrock_id` by the id itself, and the
    // name answered is one whose text production compares against
    // `Dimension`/`LevelKey` spellings, so each position must spell
    // the same level in all three tables.
    assert!(same_text(
        LevelName::VANILLA[0].name,
        crate::dimension::Dimension::VANILLA[0].id()
    ));
    assert!(same_text(
        LevelName::VANILLA[1].name,
        crate::dimension::Dimension::VANILLA[1].id()
    ));
    assert!(same_text(
        LevelName::VANILLA[2].name,
        crate::dimension::Dimension::VANILLA[2].id()
    ));
    assert!(same_text(
        LevelName::VANILLA[0].name,
        crate::LevelKey::BUILTINS[0].id()
    ));
    assert!(same_text(
        LevelName::VANILLA[1].name,
        crate::LevelKey::BUILTINS[1].id()
    ));
    assert!(same_text(
        LevelName::VANILLA[2].name,
        crate::LevelKey::BUILTINS[2].id()
    ));
    assert!(LevelName::OVERWORLD.id as i32
        == crate::dimension::Dimension::OVERWORLD_BEDROCK_ID);
    assert!(LevelName::NETHER.id as i32
        == crate::dimension::Dimension::NETHER_BEDROCK_ID);
    assert!(LevelName::END.id as i32
        == crate::dimension::Dimension::END_BEDROCK_ID);
    assert!(matches!(
        crate::dimension::Dimension::VANILLA[0].bedrock_id(),
        Some(crate::dimension::Dimension::OVERWORLD_BEDROCK_ID)
    ));
    assert!(matches!(
        crate::dimension::Dimension::VANILLA[1].bedrock_id(),
        Some(crate::dimension::Dimension::NETHER_BEDROCK_ID)
    ));
    assert!(matches!(
        crate::dimension::Dimension::VANILLA[2].bedrock_id(),
        Some(crate::dimension::Dimension::END_BEDROCK_ID)
    ));
};

impl LevelName {
    // The spellings are `LevelKey`'s constants, not a second copy of
    // the vanilla name table restated here: one owner for the text,
    // this module owns only the intern ids (0/1/2, Bedrock order).
    /// `minecraft:overworld`.
    pub const OVERWORLD: Self = Self {
        id: 0,
        name: crate::LevelKey::OVERWORLD.id(),
    };
    /// `minecraft:the_nether`.
    const NETHER: Self = Self {
        id: 1,
        name: crate::LevelKey::NETHER.id(),
    };
    /// `minecraft:the_end`.
    const END: Self = Self {
        id: 2,
        name: crate::LevelKey::END.id(),
    };

    /// The name `name`, interned the first time it is met. The three vanilla names take no lock.
    /// Interning leaks one copy of each distinct text for the process
    /// life, so call this only with bounded, trusted names (dimension
    /// ids from config/data), never unbounded client-supplied text;
    /// for that, resolve through `Dimension`/`LevelKey` without
    /// holding a name (see the module header).
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(name: &str) -> Self {
        Self::new_impl(name)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)]
    fn new(name: &str) -> Self {
        Self::new_impl(name)
    }
    fn new_impl(name: &str) -> Self {
        Self::intern(InternText::Borrowed(name))
    }

    /// Intern text that is already `'static` (a [`crate::LevelKey`]'s id):
    /// the table holds that very text instead of leaking a second copy
    /// of a string another intern table already owns for the process.
    #[cfg(test)]
    fn intern_static(name: &'static str) -> Self {
        Self::intern(InternText::Static(name))
    }

    /// Intern text the caller already owns (`From<String>`/`Cow::Owned`,
    /// serde's owned deliveries): the table leaks that very buffer
    /// instead of copying it into a second leaked allocation and
    /// dropping the first — the same held-not-copied rule
    /// `intern_static` applies to `'static` text. A vanilla or
    /// already-interned text still answers with the stored copy and
    /// the owned buffer is dropped, never leaked beside it.
    #[cfg(test)]
    fn intern_owned(name: String) -> Self {
        Self::intern(InternText::Owned(name))
    }

    /// The already-interned name for `name`, if the table holds it:
    /// the one lookup both lock phases of `intern` share.
    fn lookup(table: &Table, name: &str) -> Option<Self> {
        // The stored key, not the caller's text: every holder of a
        // name shares the one copy the table leaked for it.
        table
            .ids
            .get_key_value(name)
            .map(|(&stored, &id)| Self { id, name: stored })
    }

    /// This thread's two most recently interned custom names, most
    /// recent first (see `LAST_INTERNED`): the exact-text check in
    /// `intern` decides whether either answers the current text.
    fn last_interned() -> [Option<Self>; 2] {
        LAST_INTERNED.with(|last| last.get())
    }

    /// Remember `name` as this thread's most recently interned
    /// custom name, demoting the previous one to second place (a
    /// repeat of the name already first keeps the second entry
    /// instead of duplicating itself into both slots), and answer
    /// with it: every table-resolved return in `intern` goes
    /// through here so the cache cannot hold a name the table did
    /// not just confirm, as does a hit on the cache's second
    /// entry (a name the table confirmed when it was cached), so
    /// that hit promotes it instead of leaving it next to evict.
    fn remember(name: Self) -> Self {
        LAST_INTERNED.with(|last| {
            let [first, second] = last.get();
            let demoted = if first == Some(name) { second } else { first };
            last.set([Some(name), demoted]);
        });
        name
    }

    /// The one interning body every entry shares, so the lock protocol
    /// and the id assignment cannot drift between them: the first sight
    /// of a text leaks exactly the text it was handed — a borrowed
    /// text's one owned copy, a `'static` text as-is, an owned text's
    /// own buffer — prepared before the write lock (see
    /// [`InternText::prepare`]), so a racing winner leaves the
    /// loser's prepared copy dropped, not leaked. Either way a text
    /// already in the table answers with the stored copy, whichever
    /// entry interned it first.
    fn intern(text: InternText<'_>) -> Self {
        let input = text.as_str();
        if let Some(vanilla) = Self::vanilla(input) {
            return vanilla;
        }
        // One of the last two custom texts this thread interned,
        // re-interned: identity (pointer and length) with a cached
        // name's text, or exact text equality from another
        // allocation,
        // is the same name the table holds, so neither the read
        // lock nor the hash/probe below is needed — and an owned
        // delivery of it is dropped here, never leaked beside
        // the stored copy. Any other text — a slice of the
        // stored text, a same-length near miss — misses here
        // (one length check per entry, plus a byte comparison only
        // at a cached length) and resolves through the table.
        for (slot, cached) in Self::last_interned().iter().copied().enumerate() {
            let Some(cached) = cached else { continue };
            if std::ptr::eq(cached.name, input) || cached.name == input {
                // A second-entry hit is the most recent use, so
                // promote it: left in second place, the next
                // distinct name's `remember` would evict this
                // just-hit name and keep the stale first entry,
                // and re-interning this text would pay the read
                // lock, hash, and probe the cache exists to skip
                // (A, B, A, C, A). A first-entry hit writes
                // nothing, so the single-name repeat is unchanged.
                if slot == 1 {
                    return Self::remember(cached);
                }
                return cached;
            }
        }
        let read = TABLE.read().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = Self::lookup(&read, input) {
            drop(read);
            return Self::remember(found);
        }
        let seen_len = read.ids.len();
        drop(read);
        // Prepare (allocate/copy/shrink) before the write lock, so
        // that work never blocks readers behind the exclusive lock;
        // if a racing intern inserted this text meanwhile, the
        // lookup below answers with the stored copy and this
        // prepared copy is dropped, never leaked beside it.
        let prepared = text.prepare();
        let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
        // Skip the second lookup (a second hash and probe of the
        // same text) when the entry count is unchanged since the
        // read phase proved this text absent: entries are never
        // removed or replaced and every insert under this write
        // lock adds exactly one new entry, so an unchanged count
        // proves no racing intern inserted anything meanwhile.
        // A changed count falls back to the lookup, which is what
        // folds a racing first sight of this same text onto the
        // one stored entry instead of minting a second id for it.
        if table.ids.len() != seen_len {
            if let Some(found) = Self::lookup(&table, prepared.as_str()) {
                drop(table);
                return Self::remember(found);
            }
        }
        // The next id is the entry count: ids are handed out in
        // insert order from the seeded vanilla three and entries are
        // never removed, so the count is always one past the last id.
        let id = u32::try_from(table.ids.len()).expect("fewer than 2^32 level names");
        // Reserve before mutating: with capacity reserved, the
        // insert below is infallible, so no failure can leave a
        // leaked text with no id mapping for the next intern of it
        // to duplicate under a second id, breaking Eq-by-id. (A
        // failure before the leak drops the prepared copy instead.)
        table.ids.reserve(1);
        let text: &'static str = prepared.into_static();
        table.ids.insert(text, id);
        drop(table);
        Self::remember(Self { id, name: text })
    }

    /// Vanilla's name for exact text `name`, without interning: the safe
    /// lookup for unbounded/client-supplied text (a miss leaks nothing and
    /// takes no lock). Bare `overworld`/`nether`/`end` are Bedrock command
    /// aliases, not level names, so they miss here; alias parsing stays with
    /// `Dimension::from_bedrock_name`.
    fn vanilla(name: &str) -> Option<Self> {
        // Dispatch on length first: the three vanilla spellings have
        // distinct lengths (pinned below), so at most one text
        // comparison runs — and none for a custom name whose length
        // matches no vanilla name — instead of walking `VANILLA`
        // copying each entry and comparing against all three. The
        // exact-text guard stays: a same-length near miss must miss,
        // never alias the vanilla name of that length.
        const OVERWORLD_LEN: usize = LevelName::OVERWORLD.name.len();
        const NETHER_LEN: usize = LevelName::NETHER.name.len();
        const END_LEN: usize = LevelName::END.name.len();
        const _: () = assert!(
            OVERWORLD_LEN != NETHER_LEN && OVERWORLD_LEN != END_LEN && NETHER_LEN != END_LEN,
            "vanilla level-name lengths must stay distinct for the length dispatch"
        );
        match name.len() {
            OVERWORLD_LEN if name == Self::OVERWORLD.name => Some(Self::OVERWORLD),
            NETHER_LEN if name == Self::NETHER.name => Some(Self::NETHER),
            END_LEN if name == Self::END.name => Some(Self::END),
            _ => None,
        }
    }

    /// Bedrock id for exact vanilla level-name text, without interning
    /// `name` (see `Self::vanilla`); custom/alias text is `None`.
    #[cfg_attr(not(test), allow(dead_code))]
    fn bedrock_id_for_name(name: &str) -> Option<i32> {
        Self::vanilla(name).and_then(Self::bedrock_id)
    }

    /// The name's id: the same for every copy of the same text in this process, and 0, 1 and 2
    /// for the overworld, the nether and the end.
    fn index(self) -> u32 {
        self.id
    }

    /// Vanilla's three names, in Bedrock id order.
    const VANILLA: [Self; 3] = [Self::OVERWORLD, Self::NETHER, Self::END];

    /// 0, 1 or 2 for vanilla's overworld, nether and end (where the
    /// intern id is the Bedrock id, pinned above); `None` for any
    /// other name, whose intern id is process-local only.
    #[cfg(any(test, feature = "test-support"))]
    pub const fn vanilla_index(self) -> Option<u8> {
        self.vanilla_index_impl()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)]
    const fn vanilla_index(self) -> Option<u8> {
        self.vanilla_index_impl()
    }
    const fn vanilla_index_impl(self) -> Option<u8> {
        if self.is_vanilla() {
            Some(self.id as u8)
        } else {
            None
        }
    }

    /// Whether this is one of vanilla's three names: the one
    /// vanilla-membership predicate `vanilla_index`/`bedrock_id`
    /// share, so the bound cannot drift between them.
    const fn is_vanilla(self) -> bool {
        (self.id as usize) < Self::VANILLA.len()
    }

    /// The Bedrock dimension id: 0 overworld, 1 nether, 2 end; `None` for a custom name,
    /// which Bedrock has no numeric id for (callers decide the fallback, none is hidden here).
    #[cfg_attr(not(test), allow(dead_code))]
    const fn bedrock_id(self) -> Option<i32> {
        // The intern id itself, no second table lookup: the const
        // assertion above pins each vanilla id to `Dimension`'s
        // bedrock id (the numeric table's one owner), so a drift
        // there fails compilation instead of silently answering a
        // stale id here. A custom name's process-local id is never
        // a Bedrock id.
        if self.is_vanilla() {
            Some(self.id as i32)
        } else {
            None
        }
    }

    /// The vanilla name for a Bedrock dimension id (0/1/2); `None` for any other id,
    /// never a silent overworld fold. Answered by position in `VANILLA` — one
    /// unsigned bound check instead of a branch per dimension — which the const
    /// assertion above pins to [`crate::dimension::Dimension`]'s id constants,
    /// the single owner of the numeric table; a negative id casts to a huge
    /// `usize` and misses the bound, never wrapping onto a vanilla name.
    // `#[inline]` for the same cross-crate reason as `as_str`: a
    // production read from other crates (`src/`, `horizon-world`).
    #[inline]
    pub const fn from_bedrock_id(id: i32) -> Option<Self> {
        if (id as usize) < Self::VANILLA.len() {
            Some(Self::VANILLA[id as usize])
        } else {
            None
        }
    }

    /// This name as a validated [`crate::LevelKey`]. Lossy in one direction only: `LevelKey`
    /// adds a missing `minecraft:` namespace, so `"overworld"` keys as `minecraft:overworld`
    /// while this name stays `"overworld"`; an invalid id is an error, never a fallback.
    #[cfg_attr(not(test), allow(dead_code))]
    fn level_key(self) -> Result<crate::LevelKey, String> {
        crate::LevelKey::parse(self.name)
    }

    /// The name's text, shared by every copy of the name.
    // `#[inline]`: a production read from other crates (`src/`,
    // `horizon-world`); without it this one-field accessor stays a
    // cross-crate call, as non-generic `pub` bodies are not
    // exported for inlining by default.
    #[inline]
    pub fn as_str(&self) -> &'static str {
        self.name
    }

    /// Whether the text is `other`: at once when `other` is this name's own interned text.
    #[cfg(test)]
    fn is(&self, other: &str) -> bool {
        std::ptr::eq(self.name, other) || self.name == other
    }
}

#[cfg(test)]
impl std::ops::Deref for LevelName {
    type Target = str;
    fn deref(&self) -> &str {
        self.name
    }
}

#[cfg(test)]
impl AsRef<str> for LevelName {
    fn as_ref(&self) -> &str {
        self.name
    }
}

/// `String::default()`: the empty name. Cached after first use, so it takes no lock
/// (the empty name's intern id depends on interning order and cannot be a `const`).
#[cfg(test)]
impl Default for LevelName {
    fn default() -> Self {
        static EMPTY: std::sync::OnceLock<LevelName> = std::sync::OnceLock::new();
        *EMPTY.get_or_init(|| Self::new(""))
    }
}

#[cfg(test)]
impl From<crate::LevelKey> for LevelName {
    fn from(key: crate::LevelKey) -> Self {
        // The key's text is already interned `'static`; hold it
        // directly rather than leaking a duplicate copy (see
        // `intern_static`).
        Self::intern_static(key.id())
    }
}
#[cfg(test)]
impl From<crate::dimension::Dimension> for LevelName {
    fn from(dimension: crate::dimension::Dimension) -> Self {
        Self::from(dimension.key())
    }
}
#[cfg(test)]
impl From<LevelName> for &'static str {
    fn from(name: LevelName) -> Self {
        name.name
    }
}

/// The vendored text conversions, generated from one body so they
/// cannot drift: every borrowed text form interns through `new`, and
/// a name (or a reference to one) converts back to its owned text.
/// The owned forms below intern through `intern_owned` instead, so
/// a buffer the caller already paid for is the one the table leaks,
/// not a second copy of it.
#[cfg(test)]
macro_rules! level_name_from_text {
    ($($ty:ty),+ $(,)?) => {$(
        impl From<$ty> for LevelName {
            fn from(name: $ty) -> Self {
                Self::new(&name)
            }
        }
    )+};
}
#[cfg(test)]
level_name_from_text!(&str, &mut str, &String);

#[cfg(test)]
impl From<String> for LevelName {
    fn from(name: String) -> Self {
        Self::intern_owned(name)
    }
}

#[cfg(test)]
impl From<std::borrow::Cow<'_, str>> for LevelName {
    fn from(name: std::borrow::Cow<'_, str>) -> Self {
        match name {
            std::borrow::Cow::Borrowed(name) => Self::new(name),
            std::borrow::Cow::Owned(name) => Self::intern_owned(name),
        }
    }
}

#[cfg(test)]
impl From<&LevelName> for LevelName {
    fn from(name: &LevelName) -> Self {
        *name
    }
}

#[cfg(test)]
macro_rules! level_name_to_string {
    ($($ty:ty),+ $(,)?) => {$(
        impl From<$ty> for String {
            fn from(name: $ty) -> Self {
                name.as_str().to_owned()
            }
        }
    )+};
}
#[cfg(test)]
level_name_to_string!(LevelName, &LevelName);

impl PartialEq for LevelName {
    // `#[inline]` for the same cross-crate reason as `as_str`:
    // production compares names (`!= OVERWORLD`) from other
    // crates, and the body is a single integer compare.
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// No production caller needs `Eq` (production compares with `!=`
/// only); the vendored test surface below (`Hash`/`Ord`/sets) does.
#[cfg(test)]
impl Eq for LevelName {}

/// The vendored text comparisons, both directions from one body.
#[cfg(test)]
macro_rules! level_name_text_eq {
    ($($ty:ty),+ $(,)?) => {$(
        impl PartialEq<$ty> for LevelName {
            fn eq(&self, other: &$ty) -> bool {
                self.is(other)
            }
        }
        impl PartialEq<LevelName> for $ty {
            fn eq(&self, other: &LevelName) -> bool {
                other.is(self)
            }
        }
    )+};
}
#[cfg(test)]
level_name_text_eq!(str, &str, String, &String);

/// By id: equal names hash alike, as [`Eq`] needs. (No `Borrow<str>`, so no map mixes it with `str`'s hash.)
#[cfg(test)]
impl std::hash::Hash for LevelName {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// By text, as `String` orders.
#[cfg(test)]
impl PartialOrd for LevelName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
#[cfg(test)]
impl Ord for LevelName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        if self.id == other.id {
            std::cmp::Ordering::Equal
        } else {
            self.name.cmp(other.name)
        }
    }
}

/// As `String` prints.
#[cfg(test)]
impl fmt::Debug for LevelName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.name, f)
    }
}
#[cfg(test)]
impl fmt::Display for LevelName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.name, f)
    }
}

/// As a string, as `String` serializes.
#[cfg(test)]
impl serde::Serialize for LevelName {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name)
    }
}
#[cfg(test)]
impl<'de> serde::Deserialize<'de> for LevelName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = LevelName;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a level name string")
            }
            // Borrowed text interns without first allocating an owned `String`
            // (the vanilla three then take no lock and allocate nothing).
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<LevelName, E> {
                Ok(LevelName::new(v))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<LevelName, E> {
                // Owned delivery: intern the buffer itself, not a
                // second copy of it (see `intern_owned`).
                Ok(LevelName::intern_owned(v))
            }
            // Formats that deliver strings as bytes (as `String`'s own
            // visitor accepts) must not fail here: valid UTF-8 interns
            // exactly as the same text, invalid UTF-8 is an error,
            // never a lossy name no writer wrote.
            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<LevelName, E> {
                match std::str::from_utf8(v) {
                    Ok(s) => Ok(LevelName::new(s)),
                    Err(_) => Err(E::invalid_value(serde::de::Unexpected::Bytes(v), &self)),
                }
            }
            // The owned twin `String`'s visitor also accepts: a format
            // holding its bytes in a `Vec` delivers those, not a slice,
            // and must intern/refuse exactly as the borrowed form does.
            fn visit_byte_buf<E: serde::de::Error>(self, v: Vec<u8>) -> Result<LevelName, E> {
                match String::from_utf8(v) {
                    Ok(s) => Ok(LevelName::intern_owned(s)),
                    Err(e) => Err(E::invalid_value(
                        serde::de::Unexpected::Bytes(&e.into_bytes()),
                        &self,
                    )),
                }
            }
        }
        // `deserialize_string`, as `String` itself asks: this name is
        // owned (interned), not borrowed, so the hint must not demand
        // lent text a format may be unable to lend (a binary format
        // reading from an owned buffer serves `deserialize_string`
        // from a temporary where `deserialize_str` would refuse);
        // formats that can lend still reach `visit_str` above.
        deserializer.deserialize_string(Visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_names_share_an_id_and_differ_otherwise() {
        let names = [
            "minecraft:overworld",
            "minecraft:the_nether",
            "minecraft:the_end",
            "test:pocket",
            "test:pocket2",
            "",
            "overworld",
            "minecraft:overworld ",
        ];
        for a in names {
            for b in names {
                let (x, y) = (LevelName::new(a), LevelName::from(b.to_owned()));
                assert_eq!(x == y, a == b, "{a:?} {b:?}");
                assert_eq!(x.index() == y.index(), a == b, "{a:?} {b:?}");
                assert_eq!(x.cmp(&y), a.cmp(b), "{a:?} {b:?}");
                assert_eq!(x == b, a == b);
                assert_eq!(b == x, a == b);
                let (owned_right, owned_left) = (b.to_owned(), b.to_owned());
                assert_eq!(x == owned_right, a == b);
                assert_eq!(owned_left == x, a == b);
            }
            let x = LevelName::new(a);
            assert_eq!(x.as_str(), a);
            assert_eq!(&*x, a);
            assert_eq!(x.to_string(), a);
            assert_eq!(format!("{x:?}"), format!("{:?}", a.to_owned()));
            assert_eq!(String::from(x), a);
        }
    }

    #[test]
    fn vanilla_names_have_fixed_ids() {
        assert_eq!(LevelName::new("minecraft:overworld"), LevelName::OVERWORLD);
        assert_eq!(LevelName::new("minecraft:the_nether"), LevelName::NETHER);
        assert_eq!(LevelName::new("minecraft:the_end"), LevelName::END);
        assert_eq!(LevelName::OVERWORLD.index(), 0);
        assert_eq!(LevelName::NETHER.index(), 1);
        assert_eq!(LevelName::END.index(), 2);
        assert_eq!(LevelName::END.vanilla_index(), Some(2));
        assert_eq!(LevelName::new("test:x").vanilla_index(), None);
        assert_eq!(LevelName::OVERWORLD.as_str(), "minecraft:overworld");
        // Vanilla text comes from the constants, not a restated spelling
        // table: interning one hands back the constant's own text.
        for vanilla in LevelName::VANILLA {
            assert!(std::ptr::eq(
                LevelName::new(vanilla.as_str()).as_str(),
                vanilla.as_str()
            ));
        }
        assert_eq!(LevelName::default(), "");
        // Vanilla spellings are `LevelKey`'s own text, not a restated
        // copy, and a custom key's already-interned text is held as-is
        // (no second leaked copy of the same string).
        for (name, key) in LevelName::VANILLA.into_iter().zip(crate::LevelKey::BUILTINS) {
            assert!(std::ptr::eq(name.as_str(), key.id()));
        }
        let key = crate::LevelKey::parse("test:held-not-copied").unwrap();
        assert!(std::ptr::eq(LevelName::from(key).as_str(), key.id()));
    }

    /// The two interning entries converge on one table entry whichever
    /// meets a text first — text-first then key, and key-first then
    /// text — so Eq-by-id and the shared-text identity hold across
    /// `new` and `From<LevelKey>` alike. A built-in key spelled through
    /// `Dimension::Custom` likewise folds to the vanilla constant, not
    /// to a custom name that merely spells the same level.
    #[test]
    fn both_interning_entries_share_one_entry() {
        let text_first = LevelName::new("test:text-first");
        let key_after = LevelName::from(crate::LevelKey::parse("test:text-first").unwrap());
        assert_eq!(text_first, key_after);
        assert_eq!(text_first.index(), key_after.index());
        assert!(std::ptr::eq(text_first.as_str(), key_after.as_str()));

        let key = crate::LevelKey::parse("test:key-first").unwrap();
        let key_first = LevelName::from(key);
        let text_after = LevelName::new("test:key-first");
        assert_eq!(key_first, text_after);
        assert!(std::ptr::eq(key_first.as_str(), key.id()));
        assert!(std::ptr::eq(text_after.as_str(), key.id()));

        let custom_spelling =
            LevelName::from(crate::dimension::Dimension::Custom(crate::LevelKey::NETHER));
        assert_eq!(custom_spelling, LevelName::NETHER);
        assert_eq!(custom_spelling.bedrock_id(), Some(1));
    }

    /// Owned text is held, not copied: the first sight of a text
    /// through `From<String>`/`Cow::Owned` leaks that very buffer
    /// (the held-not-copied rule `From<LevelKey>` already had), while
    /// a vanilla or already-interned text answers with the stored
    /// copy and the owned buffer is dropped beside it, never leaked
    /// as a second entry. Serde's owned delivery converges on the
    /// same entry as the borrowed text.
    #[test]
    fn owned_text_is_held_not_copied() {
        let owned = "test:owned-held-not-copied".to_owned();
        assert_eq!(owned.capacity(), owned.len());
        let buffer = owned.as_ptr();
        let name = LevelName::from(owned);
        assert_eq!(name.as_str(), "test:owned-held-not-copied");
        assert!(std::ptr::eq(name.as_str().as_ptr(), buffer));
        assert_eq!(name, LevelName::new("test:owned-held-not-copied"));

        // Already interned: the stored copy answers, not this buffer
        // (which cannot share the leaked buffer's address while that
        // buffer is alive, so the two pointers must differ).
        let again = "test:owned-held-not-copied".to_owned();
        let again_buffer = again.as_ptr();
        assert!(!std::ptr::eq(again_buffer, buffer));
        let renamed = LevelName::from(again);
        assert_eq!(renamed.index(), name.index());
        assert!(std::ptr::eq(renamed.as_str().as_ptr(), buffer));

        let cow_owned = "test:cow-owned-held".to_owned();
        assert_eq!(cow_owned.capacity(), cow_owned.len());
        let cow_buffer = cow_owned.as_ptr();
        let cow_name = LevelName::from(std::borrow::Cow::Owned(cow_owned));
        assert!(std::ptr::eq(cow_name.as_str().as_ptr(), cow_buffer));
        assert_eq!(cow_name, LevelName::new("test:cow-owned-held"));

        // Vanilla owned text folds to the constant's own text.
        let vanilla = LevelName::from("minecraft:the_end".to_owned());
        assert_eq!(vanilla, LevelName::END);
        assert!(std::ptr::eq(vanilla.as_str(), LevelName::END.as_str()));

        use serde::Deserialize as _;
        let delivered = LevelName::deserialize(
            serde::de::value::StringDeserializer::<serde::de::value::Error>::new(
                "test:serde-owned-delivered".to_owned(),
            ),
        )
        .unwrap();
        assert_eq!(delivered, LevelName::new("test:serde-owned-delivered"));
        assert_eq!(
            delivered.index(),
            LevelName::new("test:serde-owned-delivered").index()
        );
    }

    /// Every way a holder writes a name (assignment from text, `clone_from`, `mem::replace`, a copy
    /// of another holder's) leaves id and text in step: the id is the one the text interns to.
    #[test]
    fn every_write_keeps_id_and_text_in_step() {
        fn consistent(name: LevelName) {
            assert_eq!(LevelName::new(name.as_str()).index(), name.index());
        }
        let mut held = LevelName::from("minecraft:overworld");
        consistent(held);
        held = "test:a".into();
        consistent(held);
        assert_eq!(held, "test:a");
        held = String::from("test:b").into();
        consistent(held);
        held.clone_from(&LevelName::new("minecraft:the_end"));
        consistent(held);
        assert_eq!(held, LevelName::END);
        let old = std::mem::replace(&mut held, LevelName::from(&String::from("test:c")));
        consistent(old);
        consistent(held);
        assert_eq!(
            (old.as_str(), held.as_str()),
            ("minecraft:the_end", "test:c")
        );
        let other = LevelName::new("test:d");
        held = other;
        consistent(held);
        assert_eq!(held, other);
        let json = serde_json::to_string(&held).unwrap();
        assert_eq!(json, "\"test:d\"");
        let back: LevelName = serde_json::from_str(&json).unwrap();
        assert_eq!(back, held);
        consistent(back);
    }

    /// `Hash`/`Ord` agree with `Eq` (equal text, one set entry; ordering is
    /// text ordering, not intern-id ordering), and serde round-trips through
    /// an owned `Value` as well as borrowed text.
    #[test]
    fn hash_and_order_agree_with_equality() {
        use std::collections::HashSet;
        let set: HashSet<LevelName> = [
            LevelName::END,
            LevelName::new("minecraft:the_end"),
            LevelName::new("test:a"),
            LevelName::from("test:a".to_owned()),
            LevelName::OVERWORLD,
        ]
        .into_iter()
        .collect();
        assert_eq!(set.len(), 3);
        // Intern ids would order END (2) before any custom name; text
        // ordering puts "minecraft:the_end" after "minecraft:overworld"
        // and before "test:a".
        let mut names = vec![LevelName::new("test:a"), LevelName::END, LevelName::OVERWORLD];
        names.sort();
        assert_eq!(
            names.iter().map(|n| n.as_str()).collect::<Vec<_>>(),
            ["minecraft:overworld", "minecraft:the_end", "test:a"]
        );
        let value = serde_json::to_value(LevelName::NETHER).unwrap();
        assert_eq!(value, serde_json::json!("minecraft:the_nether"));
        let back: LevelName = serde_json::from_value(value).unwrap();
        assert_eq!(back, LevelName::NETHER);
    }

    /// A format that delivers its string as bytes deserializes a name
    /// exactly as `String` does from the same bytes — vanilla and
    /// custom alike, sharing the interned entry — while invalid
    /// UTF-8 is refused instead of lossily renamed.
    #[test]
    fn byte_delivered_strings_deserialize_as_string_does() {
        use serde::Deserialize as _;
        fn from_bytes(bytes: &[u8]) -> Result<LevelName, serde::de::value::Error> {
            LevelName::deserialize(serde::de::value::BytesDeserializer::new(bytes))
        }
        assert_eq!(from_bytes(b"minecraft:the_end").unwrap(), LevelName::END);
        let custom = from_bytes(b"test:byte-delivered").unwrap();
        assert_eq!(custom, LevelName::new("test:byte-delivered"));
        assert_eq!(custom.index(), LevelName::new("test:byte-delivered").index());
        assert!(from_bytes(b"test:\xff").is_err());
        // The owned-byte-buffer delivery `String`'s visitor accepts
        // (`visit_byte_buf`) must agree, vanilla/custom/invalid alike.
        struct ByteBufOnly(Option<Vec<u8>>);
        impl<'de> serde::Deserializer<'de> for ByteBufOnly {
            type Error = serde::de::value::Error;
            fn deserialize_any<V: serde::de::Visitor<'de>>(
                mut self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_byte_buf(self.0.take().unwrap())
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char
                str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct enum
                identifier ignored_any
            }
        }
        for bytes in [b"minecraft:the_end".as_slice(), b"test:byte-buf-delivered".as_slice()] {
            assert_eq!(
                String::deserialize(ByteBufOnly(Some(bytes.to_vec()))).unwrap(),
                std::str::from_utf8(bytes).unwrap()
            );
            let name = LevelName::deserialize(ByteBufOnly(Some(bytes.to_vec()))).unwrap();
            assert_eq!(name, LevelName::new(std::str::from_utf8(bytes).unwrap()));
            assert_eq!(name.index(), LevelName::new(name.as_str()).index());
        }
        assert!(String::deserialize(ByteBufOnly(Some(b"test:\xff".to_vec()))).is_err());
        assert!(LevelName::deserialize(ByteBufOnly(Some(b"test:\xff".to_vec()))).is_err());
    }

    /// A format that cannot lend borrowed text (it serves an owned
    /// `String` or refuses, as a binary format reading an owned
    /// buffer does) still deserializes a name exactly as it
    /// deserializes a `String`: the owned hint, not a borrowed one.
    #[test]
    fn owned_only_format_deserializes_as_string_does() {
        use serde::de::Visitor as _;
        use serde::Deserialize as _;
        struct OwnedOnly(Option<String>);
        impl<'de> serde::Deserializer<'de> for OwnedOnly {
            type Error = serde::de::value::Error;
            fn deserialize_any<V: serde::de::Visitor<'de>>(
                self,
                _visitor: V,
            ) -> Result<V::Value, Self::Error> {
                Err(serde::de::Error::custom("owned strings only"))
            }
            fn deserialize_str<V: serde::de::Visitor<'de>>(
                self,
                _visitor: V,
            ) -> Result<V::Value, Self::Error> {
                Err(serde::de::Error::custom("cannot lend borrowed text"))
            }
            fn deserialize_string<V: serde::de::Visitor<'de>>(
                mut self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_string(self.0.take().unwrap())
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char
                bytes byte_buf option unit unit_struct newtype_struct seq
                tuple tuple_struct map struct enum identifier ignored_any
            }
        }
        for text in ["minecraft:the_nether", "test:owned-only", ""] {
            assert_eq!(
                String::deserialize(OwnedOnly(Some(text.to_owned()))).unwrap(),
                text
            );
            let name = LevelName::deserialize(OwnedOnly(Some(text.to_owned()))).unwrap();
            assert_eq!(name, LevelName::new(text));
            assert_eq!(name.as_str(), text);
        }
    }

    /// The Bedrock-id bridge round-trips vanilla's three, refuses every other
    /// id/name instead of folding to the overworld, and agrees with
    /// `Dimension`'s bridge (the numeric table's single owner) both ways.
    #[test]
    fn bedrock_bridge_round_trips_and_refuses_the_rest() {
        // Const-context: the bridge is callable where `DIM_*` constants are.
        const FROM_ID: Option<LevelName> = LevelName::from_bedrock_id(2);
        assert_eq!(FROM_ID, Some(LevelName::END));
        for (index, name) in LevelName::VANILLA.iter().enumerate() {
            assert!(name.is_vanilla());
            assert_eq!(name.vanilla_index(), Some(index as u8));
            assert_eq!(name.bedrock_id(), Some(index as i32));
            assert_eq!(LevelName::from_bedrock_id(index as i32), Some(*name));
            assert_eq!(LevelName::new(name.as_str()), *name);
        }
        for id in [-1, 3, i32::MIN, i32::MAX] {
            assert_eq!(LevelName::from_bedrock_id(id), None, "{id}");
        }
        for custom in [LevelName::new("test:pocket"), LevelName::default()] {
            assert!(!custom.is_vanilla());
            assert_eq!(custom.vanilla_index(), None);
            assert_eq!(custom.bedrock_id(), None);
        }
        for dimension in crate::dimension::Dimension::VANILLA {
            let name = LevelName::from(dimension);
            assert_eq!(name.bedrock_id(), dimension.bedrock_id());
            assert_eq!(
                LevelName::from_bedrock_id(dimension.bedrock_id().unwrap()),
                Some(name)
            );
            assert_eq!(name.level_key().unwrap(), dimension.key());
        }
        // `level_key` adds a missing namespace; the name itself stays bare,
        // and an invalid id is an error, never a fallback key.
        assert_eq!(
            LevelName::new("overworld").level_key().unwrap(),
            crate::LevelKey::OVERWORLD
        );
        assert_eq!(LevelName::new("overworld").as_str(), "overworld");
        assert_eq!(
            LevelName::new("test:pocket").level_key().unwrap().id(),
            "test:pocket"
        );
        assert!(LevelName::new("..:sky").level_key().is_err());
    }

    #[test]
    fn vanilla_lookup_does_not_intern_or_alias() {
        for vanilla in LevelName::VANILLA {
            assert_eq!(LevelName::vanilla(vanilla.as_str()), Some(vanilla));
            assert_eq!(
                LevelName::bedrock_id_for_name(vanilla.as_str()),
                vanilla.bedrock_id()
            );
        }
        for miss in [
            "overworld",
            "nether",
            "end",
            "mod:sky",
            "",
            "minecraft:overworld ",
        ] {
            assert_eq!(LevelName::vanilla(miss), None, "{miss:?}");
            assert_eq!(LevelName::bedrock_id_for_name(miss), None, "{miss:?}");
        }
    }

    /// Regression: `vanilla` dispatches on text length (the three
    /// vanilla lengths are distinct), so a same-length near miss —
    /// one character off a vanilla spelling — must still miss in
    /// the lookup, take no Bedrock id, and intern as a custom name,
    /// never alias the vanilla name sharing its length; the exact
    /// spellings still hit their own constant.
    #[test]
    fn vanilla_length_dispatch_never_aliases_same_length_near_misses() {
        for (vanilla, near_miss) in [
            (LevelName::OVERWORLD, "minecraft:overworlX"),
            (LevelName::NETHER, "minecraft:the_netheX"),
            (LevelName::END, "minecraft:the_enX"),
        ] {
            assert_eq!(near_miss.len(), vanilla.as_str().len(), "{near_miss:?}");
            assert_ne!(near_miss, vanilla.as_str());
            assert_eq!(LevelName::vanilla(near_miss), None, "{near_miss:?}");
            assert_eq!(
                LevelName::bedrock_id_for_name(near_miss),
                None,
                "{near_miss:?}"
            );
            let interned = LevelName::new(near_miss);
            assert_ne!(interned, vanilla, "{near_miss:?}");
            assert_eq!(interned.vanilla_index(), None, "{near_miss:?}");
            assert_eq!(interned.bedrock_id(), None, "{near_miss:?}");
            assert_eq!(interned.as_str(), near_miss);
            // The exact spelling of that length still hits its own
            // constant, with the constant's own text.
            let hit = LevelName::vanilla(vanilla.as_str()).unwrap();
            assert_eq!(hit, vanilla);
            assert!(std::ptr::eq(hit.as_str(), vanilla.as_str()));
        }
    }

    /// Regression: the Bedrock bridge answers by `VANILLA` position /
    /// intern id directly (one unsigned bound check, no second
    /// `Dimension` table lookup), which is sound only while position
    /// and id stay pinned to `Dimension`'s bedrock ids — the const
    /// assertion above enforces that at compile time, and this pins
    /// the observable side: every id in a window around the vanilla
    /// three, and the `i32` extremes, resolve exactly as
    /// `Dimension`'s bridge does (a negative id casts to a huge
    /// `usize` and must miss, never wrap onto a vanilla name), and
    /// a custom name's process-local id never leaks out as, or
    /// resolves back from, a Bedrock id.
    #[test]
    fn bedrock_bridge_by_position_agrees_with_dimension_for_every_nearby_id() {
        const FROM_ZERO: Option<LevelName> = LevelName::from_bedrock_id(0);
        assert_eq!(FROM_ZERO, Some(LevelName::OVERWORLD));
        for id in (-8..=8).chain([i32::MIN, i32::MAX]) {
            let mut expected = None;
            for dimension in crate::dimension::Dimension::VANILLA {
                if dimension.bedrock_id() == Some(id) {
                    expected = Some(LevelName::from(dimension));
                }
            }
            assert_eq!(LevelName::from_bedrock_id(id), expected, "{id}");
            if let Some(name) = LevelName::from_bedrock_id(id) {
                assert_eq!(name.index() as i32, id, "{id}");
                assert_eq!(name.bedrock_id(), Some(id), "{id}");
            }
        }
        let custom = LevelName::new("test:bridge-by-position");
        assert!(custom.index() as usize >= LevelName::VANILLA.len());
        assert_eq!(custom.bedrock_id(), None);
        assert_eq!(LevelName::from_bedrock_id(custom.index() as i32), None);
    }

    /// Regression: `from_bedrock_id` is the single unsigned bound
    /// check its doc states — no separate `id >= 0` branch — so a
    /// negative id must miss by casting to a huge `usize`, in const
    /// context as at runtime, never wrap onto a vanilla name (the
    /// ids just below zero are the ones a wrapping cast would land
    /// nearest the vanilla three); the vanilla ids themselves still
    /// answer their own constant.
    #[test]
    fn from_bedrock_id_single_unsigned_check_refuses_negatives() {
        const NEGATIVE: Option<LevelName> = LevelName::from_bedrock_id(-1);
        assert_eq!(NEGATIVE, None);
        for id in [-3, -2, -1, i32::MIN, i32::MIN + 1] {
            assert_eq!(LevelName::from_bedrock_id(id), None, "{id}");
        }
        for (id, expected) in [
            (0, LevelName::OVERWORLD),
            (1, LevelName::NETHER),
            (2, LevelName::END),
        ] {
            assert_eq!(LevelName::from_bedrock_id(id), Some(expected), "{id}");
        }
    }

    /// The exact production contract `src/` relies on: the three
    /// `src/entities.rs` sites fold an unknown Bedrock id to
    /// `OVERWORLD` explicitly and read `as_str`, and
    /// `horizon-world`'s chunk-shaper bridge filters the overworld
    /// out by equality — so the fold's text, the nether/end texts,
    /// and overworld inequality are pinned as production sees them,
    /// not only through the demoted bridge helpers.
    #[test]
    fn production_surface_names_each_bedrock_dimension() {
        let name_of = |id: i32| {
            LevelName::from_bedrock_id(id)
                .unwrap_or(LevelName::OVERWORLD)
                .as_str()
        };
        assert_eq!(name_of(0), "minecraft:overworld");
        assert_eq!(name_of(1), "minecraft:the_nether");
        assert_eq!(name_of(2), "minecraft:the_end");
        // The fold is the caller's explicit choice: unknown ids
        // themselves still resolve to no name at all.
        for id in [-1, 3, i32::MAX] {
            assert_eq!(name_of(id), "minecraft:overworld");
            assert_eq!(LevelName::from_bedrock_id(id), None);
        }
        // The chunk-shaper nether/end filter (`!= OVERWORLD`) keeps
        // exactly ids 1 and 2.
        for id in [-1, 0, 1, 2, 3] {
            let kept = LevelName::from_bedrock_id(id)
                .filter(|name| *name != LevelName::OVERWORLD);
            assert_eq!(kept.is_some(), matches!(id, 1 | 2), "{id}");
        }
        // A custom interned name never aliases a vanilla one, so it
        // can never pass that filter as a vanilla dimension or fold
        // onto a Bedrock id.
        let custom = LevelName::new("test:production-contract");
        assert!(LevelName::VANILLA.iter().all(|v| *v != custom));
        assert_eq!(custom.vanilla_index(), None);
        assert_eq!(custom.bedrock_id(), None);
    }

    /// Text equality is by text, not by address: a prefix/suffix slice
    /// of a name's own interned text shares its allocation (the `is`
    /// pointer fast path) but is a different text, so it must not
    /// compare equal in either direction or either operand form.
    #[test]
    fn text_equality_is_by_text_not_by_address() {
        let name = LevelName::new("test:address-not-text");
        let text = name.as_str();
        for slice in [&text[..4], &text[5..], &text[..0]] {
            assert_ne!(name, slice);
            assert_ne!(slice, name);
            assert_ne!(name, *slice);
            assert_ne!(*slice, name);
            assert_ne!(name, slice.to_owned());
            assert_ne!(slice.to_owned(), name);
        }
        // The whole interned text itself, and an equal text elsewhere,
        // do match.
        assert_eq!(name, text);
        assert_eq!(name, "test:address-not-text");
    }

    /// Regression: the intern table must keep the crate's fast hasher.
    /// Only bounded, trusted names are interned, so std SipHash's
    /// HashDoS resistance was pure per-lookup cost on every intern.
    /// The type pin fails to compile if `ids` drifts back to a
    /// default-hasher `HashMap`; the lookups below pin that the
    /// fast-hasher table still resolves every name to its one id.
    #[test]
    fn intern_table_uses_fast_hasher_for_trusted_names() {
        fn assert_fx(map: &crate::fast_hash::FxHashMap<&'static str, u32>) {
            assert!(map.len() >= LevelName::VANILLA.len());
        }
        {
            let table = TABLE.read().unwrap_or_else(|e| e.into_inner());
            assert_fx(&table.ids);
            for vanilla in LevelName::VANILLA {
                assert_eq!(table.ids.get(vanilla.as_str()), Some(&vanilla.index()));
            }
        }
        // A spread of trusted dimension-like names each intern to a
        // distinct id and resolve back through the same table entry.
        let mut seen = std::collections::HashSet::new();
        for i in 0..64 {
            let text = format!("test:fast-hash-{i}");
            let name = LevelName::new(&text);
            assert!(seen.insert(name.index()), "{text}");
            assert_eq!(LevelName::new(&text), name);
            let table = TABLE.read().unwrap_or_else(|e| e.into_inner());
            assert_eq!(table.ids.get(text.as_str()), Some(&name.index()));
            // The stored key is the name's own text, not a second
            // copy kept beside the map.
            let (stored, _) = table.ids.get_key_value(text.as_str()).unwrap();
            assert!(std::ptr::eq(*stored, name.as_str()));
        }
    }

    /// Regression: the table stores each text once, as the map key.
    /// A lookup must answer with that stored copy — never the
    /// caller's equal-but-distinct text — and ids stay dense insert
    /// order (the next id is the entry count), so removing the old
    /// parallel `Vec<&str>` changed no id and no shared-text
    /// identity. Vanilla keys are the constants' own text.
    #[test]
    fn table_stores_each_text_once_as_the_map_key() {
        {
            let table = TABLE.read().unwrap_or_else(|e| e.into_inner());
            for vanilla in LevelName::VANILLA {
                let (stored, id) = table.ids.get_key_value(vanilla.as_str()).unwrap();
                assert!(std::ptr::eq(*stored, vanilla.as_str()));
                assert_eq!(*id, vanilla.index());
            }
        }
        // First sight through an owned buffer: that buffer is the
        // stored key. A later borrowed sighting from a different
        // allocation answers with the stored copy and the same id,
        // and the entry count stays one past every handed-out id.
        let owned = "test:stored-once-as-key".to_owned();
        let buffer = owned.as_ptr();
        let first = LevelName::from(owned);
        let elsewhere = "test:stored-once-as-key".to_owned();
        assert!(!std::ptr::eq(elsewhere.as_ptr(), buffer));
        let second = LevelName::new(&elsewhere);
        assert_eq!(second.index(), first.index());
        assert!(std::ptr::eq(second.as_str().as_ptr(), buffer));
        let table = TABLE.read().unwrap_or_else(|e| e.into_inner());
        let (stored, id) = table.ids.get_key_value("test:stored-once-as-key").unwrap();
        assert!(std::ptr::eq(stored.as_ptr(), buffer));
        assert_eq!(*id, first.index());
        assert!((first.index() as usize) < table.ids.len());
    }

    /// Regression: `intern` skips its write-phase lookup when the
    /// entry count is unchanged since the read phase proved the
    /// text absent. Racing first sights of one fresh text, while
    /// other threads keep inserting distinct fresh texts (so the
    /// count does change between phases), must still fold onto
    /// one entry — one id, the one stored text — never mint a
    /// second id for the same text; the distinct texts each keep
    /// their own id, none of them the shared text's.
    #[test]
    fn racing_first_sights_fold_onto_one_entry_despite_other_inserts() {
        let shared: Vec<LevelName> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    LevelName::new("test:len-check-race-shared")
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        // Distinct inserts racing the shared text's first sight:
        // spawn both waves before joining either, so inserts land
        // between other threads' read and write phases.
        let shared_wave: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    LevelName::new("test:len-check-race-shared-wave")
                })
            })
            .collect();
        let distinct_wave: Vec<_> = (0..8)
            .map(|t| {
                std::thread::spawn(move || {
                    (0..32)
                        .map(|i| {
                            LevelName::new(&format!(
                                "test:len-check-race-{t}-{i}"
                            ))
                            .index()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let shared_wave: Vec<LevelName> = shared_wave
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        let distinct: Vec<u32> = distinct_wave
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect();

        for holders in [&shared, &shared_wave] {
            let first = holders[0];
            for holder in holders {
                assert_eq!(holder.index(), first.index());
                assert!(std::ptr::eq(holder.as_str(), first.as_str()));
            }
            assert_eq!(LevelName::new(first.as_str()).index(), first.index());
            assert!(distinct.iter().all(|id| *id != first.index()));
        }
        let mut seen = std::collections::HashSet::new();
        assert!(distinct.iter().all(|id| seen.insert(*id)));
        assert_eq!(seen.len(), 8 * 32);
    }

    /// Regression: first-sight text is prepared (a borrowed text
    /// copied, an owned buffer shrunk to fit) before the write
    /// lock, so allocation never blocks readers behind it, and a
    /// racing winner leaves each loser's prepared copy dropped —
    /// never leaked as a second entry. Simultaneous owned first
    /// sights of one fresh text therefore still fold onto the one
    /// stored entry (one id, the one stored text), and an owned
    /// buffer with spare capacity interns its exact text.
    #[test]
    fn racing_owned_first_sights_fold_onto_one_entry() {
        let mut roomy = String::with_capacity(64);
        roomy.push_str("test:prepared-roomy");
        assert!(roomy.capacity() > roomy.len());
        let roomy_name = LevelName::from(roomy);
        assert_eq!(roomy_name.as_str(), "test:prepared-roomy");
        assert_eq!(roomy_name, LevelName::new("test:prepared-roomy"));
        assert_eq!(
            roomy_name.index(),
            LevelName::new("test:prepared-roomy").index()
        );

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let holders: Vec<LevelName> = (0..8)
            .map(|_| {
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    LevelName::from("test:prepared-race-owned".to_owned())
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        let first = holders[0];
        for holder in &holders {
            assert_eq!(holder.index(), first.index());
            assert!(std::ptr::eq(holder.as_str(), first.as_str()));
        }
        assert_eq!(first, LevelName::new("test:prepared-race-owned"));
        let table = TABLE.read().unwrap_or_else(|e| e.into_inner());
        let (stored, id) = table
            .ids
            .get_key_value("test:prepared-race-owned")
            .unwrap();
        assert!(std::ptr::eq(*stored, first.as_str()));
        assert_eq!(*id, first.index());
    }

    /// Regression: `intern` answers a repeat of either of the last
    /// two interned custom names from the per-thread
    /// `LAST_INTERNED` cache (no
    /// read lock, hash, or probe), keyed by exact text: the
    /// stored text itself by identity, and an equal text in
    /// another allocation (borrowed or owned) by byte equality.
    /// That keying must never alias: a shorter slice of the
    /// stored text at the same address, a same-length near miss,
    /// an interleaved custom or vanilla name (which bypasses the
    /// cache), and the empty name all resolve exactly as the
    /// table alone would, and another thread's own cache still
    /// folds onto the one stored entry.
    #[test]
    fn last_interned_cache_hits_on_exact_text_and_never_aliases() {
        let first = LevelName::new("test:last-interned-cache");
        // The stored text itself, repeated on this thread: the
        // cache hit answers the same id and the same stored copy.
        let repeated = LevelName::new(first.as_str());
        assert_eq!(repeated.index(), first.index());
        assert!(std::ptr::eq(repeated.as_str(), first.as_str()));

        // Same address, shorter length: identity includes the
        // length, so this is a different name, never a cache hit
        // on `first`; its own stored text then repeats as itself,
        // and the full text still resolves to `first` afterwards.
        let prefix_text = &first.as_str()[..first.as_str().len() - 1];
        let prefix = LevelName::new(prefix_text);
        assert_ne!(prefix, first);
        assert_eq!(prefix.as_str(), prefix_text);
        assert_eq!(LevelName::new(prefix.as_str()).index(), prefix.index());
        let again = LevelName::new(first.as_str());
        assert_eq!(again.index(), first.index());
        assert!(std::ptr::eq(again.as_str(), first.as_str()));

        // An equal text in another allocation hits the cache by
        // exact text and answers with the stored copy, not the
        // caller's buffer; an owned delivery of it likewise
        // answers with the stored copy (its buffer dropped, never
        // leaked beside the stored entry).
        let elsewhere = "test:last-interned-cache".to_owned();
        assert!(!std::ptr::eq(
            elsewhere.as_ptr(),
            first.as_str().as_ptr()
        ));
        let from_elsewhere = LevelName::new(&elsewhere);
        assert_eq!(from_elsewhere.index(), first.index());
        assert!(std::ptr::eq(from_elsewhere.as_str(), first.as_str()));
        let owned_elsewhere = LevelName::from("test:last-interned-cache".to_owned());
        assert_eq!(owned_elsewhere.index(), first.index());
        assert!(std::ptr::eq(owned_elsewhere.as_str(), first.as_str()));

        // Same length, one byte off: the byte comparison must
        // miss, never alias the cached name of that length; the
        // near miss interns as itself and the exact text still
        // resolves to `first` afterwards.
        let near_miss = LevelName::new("test:last-interned-cachX");
        assert_eq!(near_miss.as_str().len(), first.as_str().len());
        assert_ne!(near_miss, first);
        assert_eq!(near_miss.as_str(), "test:last-interned-cachX");
        let exact_again = LevelName::new("test:last-interned-cache");
        assert_eq!(exact_again.index(), first.index());
        assert!(std::ptr::eq(exact_again.as_str(), first.as_str()));

        // Interleaving another custom name demotes `first` to the
        // cache's second entry and a vanilla name bypasses the
        // cache; neither aliases `first`, and alternating the two
        // custom names (the two-custom-dimension holder pattern a
        // one-entry cache missed on every switch) still resolves
        // each to its own stored entry, from the stored text and
        // from an equal text in another allocation alike.
        let other = LevelName::new("test:last-interned-other");
        assert_ne!(other, first);
        assert_eq!(LevelName::new("minecraft:the_end"), LevelName::END);
        for _ in 0..3 {
            let after = LevelName::new(first.as_str());
            assert_eq!(after.index(), first.index());
            assert!(std::ptr::eq(after.as_str(), first.as_str()));
            let other_again = LevelName::new("test:last-interned-other");
            assert_eq!(other_again.index(), other.index());
            assert!(std::ptr::eq(other_again.as_str(), other.as_str()));
        }
        // A third custom name evicts the oldest entry; the evicted
        // name still resolves through the table to its one entry.
        let third = LevelName::new("test:last-interned-third");
        assert_ne!(third, first);
        assert_ne!(third, other);
        assert_eq!(LevelName::new(first.as_str()).index(), first.index());
        assert_eq!(LevelName::new(other.as_str()).index(), other.index());
        assert_eq!(LevelName::new(third.as_str()).index(), third.index());

        // An owned first sight is remembered by its stored buffer's
        // identity, and the empty name repeats as itself.
        let owned = LevelName::from("test:last-interned-owned".to_owned());
        let owned_repeat = LevelName::new(owned.as_str());
        assert_eq!(owned_repeat.index(), owned.index());
        assert!(std::ptr::eq(owned_repeat.as_str(), owned.as_str()));
        assert_eq!(LevelName::new(""), LevelName::default());
        assert_eq!(
            LevelName::new(LevelName::default().as_str()),
            LevelName::default()
        );

        // Another thread starts with an empty cache of its own: it
        // folds onto the one stored entry from its own allocation,
        // and its stored-text repeat agrees with this thread's.
        let (index, stored, repeat_index) = std::thread::spawn(|| {
            let name = LevelName::new("test:last-interned-cache");
            let repeat = LevelName::new(name.as_str());
            (
                name.index(),
                name.as_str().as_ptr() as usize,
                repeat.index(),
            )
        })
        .join()
        .unwrap();
        assert_eq!(index, first.index());
        assert_eq!(stored, first.as_str().as_ptr() as usize);
        assert_eq!(repeat_index, first.index());
    }

    /// Regression: a hit on the cache's second entry promotes it
    /// to first, so a third distinct name evicts the least
    /// recently used entry, not the one just hit. Without the
    /// promotion, A, B, A left A in second place and C evicted
    /// it while keeping stale B, so the next A paid the table
    /// lock/hash/probe again. Promotion changes no identity:
    /// every name keeps its one id and stored text, an evicted
    /// name still resolves through the table to that entry, and
    /// a first-entry hit leaves the order untouched.
    #[test]
    fn second_entry_cache_hit_promotes_before_eviction() {
        let a = LevelName::new("test:cache-lru-a");
        let b = LevelName::new("test:cache-lru-b");
        assert_eq!(LevelName::last_interned(), [Some(b), Some(a)]);

        // Hit A in second place (its stored text): it becomes
        // most recent, B demoted — same id, same stored copy.
        let a_hit = LevelName::new(a.as_str());
        assert_eq!(a_hit.index(), a.index());
        assert!(std::ptr::eq(a_hit.as_str(), a.as_str()));
        assert_eq!(LevelName::last_interned(), [Some(a), Some(b)]);

        // C evicts B (least recently used), never just-hit A.
        let c = LevelName::new("test:cache-lru-c");
        assert_eq!(LevelName::last_interned(), [Some(c), Some(a)]);

        // A is still cached: an equal text from elsewhere hits
        // it in second place and promotes it again.
        let a_again = LevelName::new("test:cache-lru-a");
        assert_eq!(a_again.index(), a.index());
        assert!(std::ptr::eq(a_again.as_str(), a.as_str()));
        assert_eq!(LevelName::last_interned(), [Some(a), Some(c)]);

        // Evicted B resolves through the table to its one entry
        // and is remembered most recent; a repeat hit on it in
        // first place writes no new order.
        let b_again = LevelName::new(b.as_str());
        assert_eq!(b_again.index(), b.index());
        assert!(std::ptr::eq(b_again.as_str(), b.as_str()));
        assert_eq!(LevelName::last_interned(), [Some(b), Some(a)]);
        assert_eq!(LevelName::new(b.as_str()).index(), b.index());
        assert_eq!(LevelName::last_interned(), [Some(b), Some(a)]);
    }

    #[test]
    fn names_interned_on_many_threads_agree() {
        let ids: Vec<Vec<u32>> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    (0..64)
                        .map(|i| LevelName::new(&format!("race:{i}")).index())
                        .collect()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        for other in &ids[1..] {
            assert_eq!(other, &ids[0]);
        }
    }
}

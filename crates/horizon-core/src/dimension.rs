//! A level's dimension: Horizon's `ResourceKey<Level>` identity
//! ([`LevelKey`]) with vanilla's three levels as named variants and any
//! data-pack/mod level as [`Dimension::Custom`], harmonized to Bedrock's
//! numeric dimension ids (0 overworld, 1 nether, 2 end; a custom level
//! has no Bedrock id).
//!
//! Identity is the level key, not the variant: `Custom(LevelKey::OVERWORLD)`
//! names the same level as [`Dimension::Overworld`], so equality
//! compares keys, and every key-based answer (`bedrock_id`,
//! `bedrock_name`, `Debug`) folds a custom spelling of a built-in level
//! back to that level. A caller matching on the variant of a value that
//! may have been built as `Custom` directly must match on
//! [`Dimension::canonical`] first: matching the raw variant treats
//! `Custom(LevelKey::NETHER)` as an unknown custom level while it
//! equals [`Dimension::Nether`] (the `horizon-gameplay` `Dim::from_level`
//! trap), so equal values would answer differently.
//!
//! Bedrock status: live, single owner. Production callers:
//! `src/horizon_adapter.rs::parse_bedrock_dimension` (via
//! `from_bedrock_id`/`from_bedrock_name`/`of_level`/`bedrock_id`)
//! resolves `/execute in`, `/dimension` and selector dimension text in
//! `src/commands.rs` to the Bedrock id that drives `ChangeDimension`;
//! `src/entities.rs`/`src/dimensions.rs` derive their `DIM_*` constants
//! from the `*_BEDROCK_ID` constants here; `src/block_tick.rs`,
//! `horizon-gameplay`'s `dim::Dim` and this crate's
//! `level_name::LevelName` delegate
//! their id/name tables here; `src/commands.rs`'s advertised
//! `Dimension` command enum is [`Dimension::BEDROCK_ENUM_VALUES`]
//! itself, not a restated spelling list. The last two restated
//! tables now delegate here too: `horizon-world`'s
//! `datafix::progress::bedrock_dimension_name`/`bedrock_dimension_id`
//! (strict 0/1/2 ↔ full level id, matched against [`Dimension::VANILLA`]
//! so no command alias widens it) and `horizon-gameplay`'s
//! `tick_profile::bedrock_dimension_name` (overworld fold kept at
//! that caller). The output spellings are owned here too:
//! `src/horizon_adapter.rs`'s `bedrock_dimension_name_or_overworld`
//! / `bedrock_dimension_name_end_or_overworld` (the commands and
//! server lanes) delegate to [`Dimension::bedrock_name_or_overworld`]
//! / [`Dimension::bedrock_server_name_or_overworld`] instead of
//! restating the `overworld` fallback and the server lane's `end`
//! spelling as literals; those adapter helpers resolve the id
//! through [`Dimension::from_bedrock_id_or_overworld`], so the
//! unknown-id fold itself is not restated there either. No local
//! numeric/name duplicate remains at those sites. Two caller
//! sites outside this file still restate that fold instead of
//! calling [`Dimension::from_bedrock_id_or_overworld`]:
//! `src/block_tick.rs`'s `dimension()` bridge and
//! `horizon-gameplay`'s `tick_profile::bedrock_dimension_name`
//! both write `from_bedrock_id(..).unwrap_or(Overworld)`; their
//! id/name tables delegate here, but the fold duplicate is the
//! integrator-owned callers' to delete, not fixable from here.
//!
//! Visibility demotion (grep of `src/` + `crates/`, compile-enforced):
//! every inherent surface above has an external non-test caller, so
//! none can be demoted from this file alone without breaking that
//! caller's production build. Most are reached from `src/` production
//! (`of_level`/`bedrock_id`/`from_bedrock_name` via
//! `parse_bedrock_dimension`, `canonical` via `horizon-gameplay`
//! `Dim::from_level` under `Dim::from_bedrock_id`, `id` via
//! `tick_profile::bedrock_dimension_name` under `end_mob_id`, the
//! constants/enum/name lanes directly). Three stay `pub` honestly
//! without a direct `src/` production chain: `key`
//! (`horizon-world`'s level-trait default `level_key`, called by
//! that crate's fire/portal/tick code, plus this crate's
//! `level_name` `From<Dimension>` — the internal read alone
//! would not block `pub(crate)`, the external one does; nothing
//! in `src/` calls `key` itself), `VANILLA`
//! (externally only `horizon-world`
//! `datafix::progress::bedrock_dimension_id`, whose only caller is
//! its own test; internally also this crate's `level_name`
//! production const pin (`VANILLA[i].id()`/`bedrock_id()`) and its
//! demoted `LevelName::bedrock_id` — the internal reads alone
//! would not block `pub(crate)`, the external one does),
//! and `bedrock_name` (only the `src/horizon_adapter.rs`
//! `bedrock_dimension_name` wrapper, whose only callers are its
//! tests; internally it still feeds the live `BEDROCK_ENUM_VALUES`
//! and `bedrock_name_or_overworld`). Those three can demote to
//! `pub(crate)` once those compiled callers are gated or removed.
//! The vendored trait surface with no production caller at all
//! (`PartialEq`/`Eq`/`Hash`/`Ord`/`PartialOrd`, `Debug` — external use is `assert_eq!` in
//! `src/horizon_adapter.rs` and `horizon-world` tests, both of
//! which dev-enable `horizon-core/test-support`) is
//! `test`/`test-support`-gated below, compile-enforced.
//! `Clone`/`Copy` stay: production passes dimensions by value.

use crate::LevelKey;
#[cfg(any(test, feature = "test-support"))]
use std::fmt;

#[derive(Clone, Copy)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
    /// A level past vanilla's three, from a data pack or a mod. Holding a
    /// built-in key here still names that built-in level (see module docs);
    /// prefer [`Dimension::of_level`] to build one.
    Custom(LevelKey),
}

// Test-only surface (see module header): production compares level
// keys / Bedrock ids, never dimension values.
#[cfg(any(test, feature = "test-support"))]
impl PartialEq for Dimension {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

// `Eq`/`Hash` follow the same key identity as `PartialEq` above:
// without them a test-support consumer keying a map/set by
// `Dimension` would have to key by variant discriminant instead,
// holding `Custom(LevelKey::NETHER)` and `Nether` — equal values —
// as two different dimensions. Gated with `PartialEq` (see module
// header): no production caller compares or hashes a dimension.
#[cfg(any(test, feature = "test-support"))]
impl Eq for Dimension {}

#[cfg(any(test, feature = "test-support"))]
impl std::hash::Hash for Dimension {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

// `Ord`/`PartialOrd` follow the same key identity as `Eq` above:
// without them an ordered set/map keyed by `Dimension` could not
// dedupe `Custom(LevelKey::NETHER)` against `Nether` the way the
// hash collections do (equal values must compare `Equal`). Vanilla
// sorts in Bedrock id order (the [`Dimension::VANILLA`] order, as
// `horizon-gameplay`'s `Dim` orders its vanilla three); a true
// custom level sorts after vanilla, by Horizon's identifier order
// (`ResourceKey.compareTo`: path first, then namespace — the order
// `LevelKey`'s and `Dim`'s own `Ord` use), not by full-id string
// order, which sorted the same two custom levels the opposite way
// from those types (`example:sky` before `minecraft:nether` here,
// after it there). So an alias-keyed custom level
// (`minecraft:nether`) is its own entry after the Nether, never
// `Equal` to it. Gated with `PartialEq` (see module header): no
// production caller orders a dimension.
#[cfg(any(test, feature = "test-support"))]
impl Ord for Dimension {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        // Canonicalize each side once and match on the folded
        // values: a folded `Custom` is exactly a true custom
        // level (`bedrock_id` `None`), and its key is in hand
        // for the identifier compare below. Routing through
        // `bedrock_id` instead canonicalized both sides, threw
        // the keys away, and then re-matched the variant in
        // `id()`/`key()` to get them back for a custom-custom
        // compare; the named-named arm likewise re-entered
        // `canonical` inside `bedrock_id` only to answer the
        // rank this match already knows.
        let (a_key, b_key) = match (self.canonical(), other.canonical()) {
            (Self::Custom(a_key), Self::Custom(b_key)) => (a_key, b_key),
            (Self::Custom(_), _) => return Ordering::Greater,
            (_, Self::Custom(_)) => return Ordering::Less,
            (a, b) => {
                let rank = |dimension: Self| match dimension {
                    Self::Overworld => Self::OVERWORLD_BEDROCK_ID,
                    Self::Nether => Self::NETHER_BEDROCK_ID,
                    Self::End => Self::END_BEDROCK_ID,
                    // Unreachable: the arms above took every
                    // folded `Custom`; past the End keeps the
                    // order total if that ever changes.
                    Self::Custom(_) => Self::END_BEDROCK_ID + 1,
                };
                return rank(a).cmp(&rank(b));
            }
        };
        // Both true custom levels: Horizon's path-then-namespace
        // order (`Identifier`'s `Ord`, as `Dim`'s `Ord` uses), taken
        // from a plain split at the `:` — never `parse` or
        // `borrowed_parse_parts`: a `LevelKey` id was already
        // validated and canonicalized when the key was built
        // (`parse` interns only the full `namespace:path` form,
        // the constants are spelled that way, and the field is
        // private, so exactly one `:` with a non-empty namespace
        // and path is an invariant), so re-validating here
        // rescanned every byte of both ids on every comparison
        // before the path compare could exit at its first
        // differing byte, where Horizon's `compareTo` compares
        // the stored namespace/path fields directly. The split
        // cannot fail for a key id; the full-id fallback only
        // keeps the order total (and `Equal` exactly when the
        // ids, hence the keys, are equal).
        match (a_key.id().split_once(':'), b_key.id().split_once(':')) {
            (Some((a_namespace, a_path)), Some((b_namespace, b_path))) => {
                a_path.cmp(b_path).then_with(|| a_namespace.cmp(b_namespace))
            }
            _ => a_key.id().cmp(b_key.id()),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl PartialOrd for Dimension {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Dimension {
    /// Vanilla's three dimensions, in Bedrock id order.
    pub const VANILLA: [Self; 3] = [Self::Overworld, Self::Nether, Self::End];

    /// Bedrock dimension ids: the single owner every Bedrock-shaped
    /// `DIM_*` constant in the server derives from, so the numeric
    /// table cannot drift between modules.
    pub const OVERWORLD_BEDROCK_ID: i32 = 0;
    pub const NETHER_BEDROCK_ID: i32 = 1;
    pub const END_BEDROCK_ID: i32 = 2;

    /// The two Bedrock spellings no level key names, each owned
    /// once: `nether` is both the Nether's [`Dimension::bedrock_name`]
    /// output and its input alias in [`Dimension::from_bedrock_name`],
    /// and `end` is both the server lane's output spelling
    /// ([`Dimension::bedrock_server_name_or_overworld`]) and its
    /// input alias. Restating either as a second literal at the
    /// alias site would let output and accepted input drift apart.
    const NETHER_BEDROCK_NAME: &'static str = "nether";
    const END_BEDROCK_SERVER_NAME: &'static str = "end";

    /// The Overworld's and the End's Bedrock names are their level
    /// paths, derived from the keys once at compile time instead
    /// of restated literals that could drift from `LevelKey`'s
    /// spellings. [`Dimension::bedrock_name`] used to re-derive
    /// them on every call through [`LevelKey::path`]'s byte scan
    /// for the `:`, although its canonical match already knows
    /// which level it holds. The Nether's level path (`the_nether`,
    /// not its Bedrock name `nether` above) is derived the same
    /// way for [`Dimension::from_bedrock_name`]'s remainder match,
    /// so no canonical path spelling is restated as a literal.
    const OVERWORLD_BEDROCK_NAME: &'static str = LevelKey::OVERWORLD.path();
    const NETHER_LEVEL_PATH: &'static str = LevelKey::NETHER.path();
    const END_BEDROCK_NAME: &'static str = LevelKey::END.path();

    /// The longest spelling [`Dimension::from_bedrock_name`] can
    /// accept, derived from the spellings themselves: every
    /// accepted name is a built-in level's full id, bare path or
    /// empty-namespace path ([`LevelKey::builtin`]'s forms) or one
    /// of the two short aliases above under the same three
    /// namespace spellings, and the full `minecraft:` form is the
    /// longest of the three for every path, so the bound is the
    /// longest full id / prefixed alias. Derived, not a literal,
    /// so a respelled key or alias moves the bound with it; a new
    /// accepted spelling form in `builtin` or here must extend
    /// this derivation in the same change, or the length reject
    /// in `from_bedrock_name` would refuse it.
    const MAX_BEDROCK_NAME_LEN: usize = {
        let candidates = [
            LevelKey::OVERWORLD.id().len(),
            LevelKey::NETHER.id().len(),
            LevelKey::END.id().len(),
            crate::identifier::Identifier::DEFAULT_NAMESPACE.len()
                + 1
                + Self::NETHER_BEDROCK_NAME.len(),
            crate::identifier::Identifier::DEFAULT_NAMESPACE.len()
                + 1
                + Self::END_BEDROCK_SERVER_NAME.len(),
        ];
        let mut longest = 0;
        let mut i = 0;
        while i < candidates.len() {
            if candidates[i] > longest {
                longest = candidates[i];
            }
            i += 1;
        }
        longest
    };

    /// The level key of this dimension.
    #[must_use]
    pub const fn key(self) -> LevelKey {
        match self {
            Self::Overworld => LevelKey::OVERWORLD,
            Self::Nether => LevelKey::NETHER,
            Self::End => LevelKey::END,
            Self::Custom(key) => key,
        }
    }

    /// Whether `key` names the same level as the built-in `builtin`,
    /// compared chunk-wise: matching on the `&str` inside [`LevelKey`]
    /// is not const-stable (`str`/slice equality cannot run at compile
    /// time), and the accessors below are `const` so caller const
    /// tables derive from this owner instead of restating the
    /// spellings. The byte-at-a-time loop this replaces compiled to
    /// one compare-and-branch per byte of the built-in id (17–20 of
    /// them on the equal path every `Custom` spelling of a built-in
    /// and every `of_level(builtin)` takes); comparing sixteen
    /// bytes per `u128` through `split_first_chunk` — no indexing,
    /// so no bounds checks keep the loads from folding into single
    /// chunk compares against the known built-in — answers the
    /// same equality in the chunks plus one overlapping
    /// last-word compare for a sub-chunk tail that fits a word
    /// (the last-chunk compare below covers a longer tail), and
    /// a mismatch inside a chunk exits after that chunk instead
    /// of after each equal byte before it. Every built-in id is
    /// 17–20 bytes, so the equal path is the first sixteen-byte
    /// chunk compare plus one four-byte compare of the last
    /// four bytes, which hold the 1–4-byte tail whole (any
    /// earlier bytes in that word the chunk already compared)
    /// — not a second sixteen-byte chunk compare rechecking
    /// twelve already-equal bytes — where eight-byte `u64`
    /// chunks needed three, and a mismatch anywhere in the
    /// first sixteen bytes — the shared `minecraft:` prefix and
    /// the path's first bytes — exits after the first compare
    /// instead of the second eight-byte one. An id shorter than
    /// one chunk (no built-in is; this is only ever called with
    /// a built-in) has no last chunk to overlap and falls back
    /// to the same scheme at eight bytes, then a `split_first`
    /// byte walk under eight bytes, still without indexing.
    /// Length still rejects first, so a chunk is only ever read
    /// inside both ids.
    const fn key_is(key: LevelKey, builtin: LevelKey) -> bool {
        let a = key.id().as_bytes();
        let b = builtin.id().as_bytes();
        if a.len() != b.len() {
            return false;
        }
        let mut a_rest = a;
        let mut b_rest = b;
        while let (Some((a_chunk, a_next)), Some((b_chunk, b_next))) =
            (a_rest.split_first_chunk::<16>(), b_rest.split_first_chunk::<16>())
        {
            if u128::from_le_bytes(*a_chunk) != u128::from_le_bytes(*b_chunk) {
                return false;
            }
            a_rest = a_next;
            b_rest = b_next;
        }
        if a_rest.is_empty() {
            return true;
        }
        // A tail of at most four bytes — every built-in's,
        // their ids being 17–20 bytes — is decided by the last
        // four bytes alone: they contain the tail whole, and
        // any earlier bytes in that word the chunk loop above
        // already compared, so one `u32` compare answers what
        // the overlapping last-chunk compare below answered
        // with a second sixteen-byte compare. An id shorter
        // than one word has no last word and falls through.
        if a_rest.len() <= 4 {
            if let (Some((_, a_last)), Some((_, b_last))) =
                (a.split_last_chunk::<4>(), b.split_last_chunk::<4>())
            {
                return u32::from_le_bytes(*a_last) == u32::from_le_bytes(*b_last);
            }
        }
        // Longer sub-chunk tail: the last sixteen bytes of each
        // id contain it whole, so one overlapping chunk compare
        // decides it.
        if let (Some((_, a_last)), Some((_, b_last))) =
            (a.split_last_chunk::<16>(), b.split_last_chunk::<16>())
        {
            return u128::from_le_bytes(*a_last) == u128::from_le_bytes(*b_last);
        }
        // Shorter than one chunk, so the loop above consumed
        // nothing and `a_rest`/`b_rest` still hold both ids
        // whole: the same scheme at eight bytes.
        while let (Some((a_word, a_next)), Some((b_word, b_next))) =
            (a_rest.split_first_chunk::<8>(), b_rest.split_first_chunk::<8>())
        {
            if u64::from_le_bytes(*a_word) != u64::from_le_bytes(*b_word) {
                return false;
            }
            a_rest = a_next;
            b_rest = b_next;
        }
        if a_rest.is_empty() {
            return true;
        }
        if let (Some((_, a_last)), Some((_, b_last))) =
            (a.split_last_chunk::<8>(), b.split_last_chunk::<8>())
        {
            return u64::from_le_bytes(*a_last) == u64::from_le_bytes(*b_last);
        }
        // Shorter than one word: no last word exists to overlap.
        while let (Some((&a_byte, a_next)), Some((&b_byte, b_next))) =
            (a_rest.split_first(), b_rest.split_first())
        {
            if a_byte != b_byte {
                return false;
            }
            a_rest = a_next;
            b_rest = b_next;
        }
        true
    }

    /// The dimension of a level key: a built-in key is its named variant,
    /// any other key is [`Dimension::Custom`].
    #[must_use]
    pub const fn of_level(key: LevelKey) -> Self {
        // Dispatch on the id length first: the three built-in ids
        // have distinct lengths (asserted below, derived from the
        // keys, so a respelled key that collided would fail to
        // compile instead of silently misclassifying), so at most
        // one built-in can match a given key. A true custom level
        // whose id length matches no built-in — the common case
        // behind every `canonical`/`bedrock_id`/`bedrock_name`
        // call on a `Custom` value — answers `Custom` after the
        // length dispatch alone, instead of paying `key_is`'s
        // length reject once per built-in; a same-length custom
        // pays only its one candidate's chunk compare, not the
        // preceding built-ins' rejects too. Length never
        // classifies by itself: the candidate still has to pass
        // `key_is` chunk-wise, so a same-length foreign key
        // (`minecrafx:overworld`) stays `Custom`.
        const OVERWORLD_ID_LEN: usize = LevelKey::OVERWORLD.id().len();
        const NETHER_ID_LEN: usize = LevelKey::NETHER.id().len();
        const END_ID_LEN: usize = LevelKey::END.id().len();
        const _: () = assert!(
            OVERWORLD_ID_LEN != NETHER_ID_LEN
                && OVERWORLD_ID_LEN != END_ID_LEN
                && NETHER_ID_LEN != END_ID_LEN
        );
        let len = key.id().len();
        if len == OVERWORLD_ID_LEN {
            if Self::key_is(key, LevelKey::OVERWORLD) {
                Self::Overworld
            } else {
                Self::Custom(key)
            }
        } else if len == NETHER_ID_LEN {
            if Self::key_is(key, LevelKey::NETHER) {
                Self::Nether
            } else {
                Self::Custom(key)
            }
        } else if len == END_ID_LEN {
            if Self::key_is(key, LevelKey::END) {
                Self::End
            } else {
                Self::Custom(key)
            }
        } else {
            Self::Custom(key)
        }
    }

    /// This dimension with a built-in level spelled as its named variant,
    /// so variant matches see `Overworld`/`Nether`/`End` however the value
    /// was constructed. Public because the variant is public: any caller
    /// matching on it (`Dim::from_level` in horizon-gameplay,
    /// under its production `Dim::from_bedrock_id`)
    /// must fold first, or `Custom(LevelKey::NETHER)` — equal to
    /// [`Dimension::Nether`] — falls into its custom arm. `Debug` below
    /// folds through this same owner.
    #[must_use]
    pub const fn canonical(self) -> Self {
        // Only a `Custom` spelling can be non-canonical: a named
        // variant's key is its own built-in, so `of_level` would
        // answer the same variant after re-classifying that key
        // chunk-wise (the cost every `bedrock_id`/`bedrock_name`
        // call on a named variant paid). Match the variant first
        // and classify only the `Custom` key, through the same
        // `of_level` owner, so the fold has one classifier.
        match self {
            Self::Custom(key) => Self::of_level(key),
            named => named,
        }
    }

    /// The level's full `namespace:path` id.
    #[must_use]
    pub const fn id(self) -> &'static str {
        self.key().id()
    }

    /// The Bedrock dimension id: 0 overworld, 1 nether, 2 end. A custom
    /// level has no Bedrock id and is `None`, never a guessed overworld.
    #[must_use]
    pub const fn bedrock_id(self) -> Option<i32> {
        // One fold through `canonical` (the single `key_is`
        // classifier in `of_level`), not a second key chain
        // restated here: a `Custom` spelling of a built-in
        // answers that built-in's id, a true custom level `None`.
        Some(match self.canonical() {
            Self::Overworld => Self::OVERWORLD_BEDROCK_ID,
            Self::Nether => Self::NETHER_BEDROCK_ID,
            Self::End => Self::END_BEDROCK_ID,
            Self::Custom(_) => return None,
        })
    }

    /// The dimension of a Bedrock dimension id (0 overworld, 1 nether,
    /// 2 end); any other id is `None`.
    #[must_use]
    pub const fn from_bedrock_id(id: i32) -> Option<Self> {
        Some(match id {
            Self::OVERWORLD_BEDROCK_ID => Self::Overworld,
            Self::NETHER_BEDROCK_ID => Self::Nether,
            Self::END_BEDROCK_ID => Self::End,
            _ => return None,
        })
    }

    /// [`Dimension::from_bedrock_id`] with the overworld fallback
    /// the commands/server name lanes print for an unknown id:
    /// single owner, so those callers do not restate the fold
    /// (`from_bedrock_id(id).unwrap_or(Overworld)`) beside the
    /// `*_or_overworld` name fallback below — two copies of one
    /// fallback, either of which could drift from the other.
    /// Strict callers keep [`Dimension::from_bedrock_id`].
    #[must_use]
    pub const fn from_bedrock_id_or_overworld(id: i32) -> Self {
        match Self::from_bedrock_id(id) {
            Some(dimension) => dimension,
            None => Self::Overworld,
        }
    }

    /// The values Bedrock's `Dimension` command enum advertises, in
    /// wire order: exactly the three [`Dimension::bedrock_name`]s
    /// (`overworld`/`nether`/`the_end`). The full Horizon/Java level
    /// ids (`minecraft:the_nether` etc.) are NOT Bedrock enum
    /// values — advertising them offered the Bedrock client
    /// spellings vanilla Bedrock does not have, however tolerant
    /// [`Dimension::from_bedrock_name`] stays for typed text.
    /// Single owner — `src/commands.rs`'s `COMMAND_ENUMS` entry
    /// references this table instead of restating the spellings,
    /// so the advertised enum cannot drift from the name table
    /// (the test below pins every value to its dimension). The
    /// names are derived from [`Dimension::bedrock_name`] itself,
    /// not restated literals, so this table holds no second copy
    /// of the spelling to drift from its owner.
    pub const BEDROCK_ENUM_VALUES: [&'static str; 3] = [
        Self::VANILLA[0].vanilla_bedrock_name(),
        Self::VANILLA[1].vanilla_bedrock_name(),
        Self::VANILLA[2].vanilla_bedrock_name(),
    ];

    /// The Bedrock dimension name (`overworld`/`nether`/`the_end`); a
    /// custom level is `None`.
    #[must_use]
    pub const fn bedrock_name(self) -> Option<&'static str> {
        // One match on the folded level answering the owned
        // name constants above: the Overworld/End names are
        // their level paths derived at compile time, and only
        // the Nether's name (`nether`, not its path
        // `the_nether`) is a Bedrock spelling no level key names.
        Some(match self.canonical() {
            Self::Overworld => Self::OVERWORLD_BEDROCK_NAME,
            Self::Nether => Self::NETHER_BEDROCK_NAME,
            Self::End => Self::END_BEDROCK_NAME,
            Self::Custom(_) => return None,
        })
    }

    /// [`Dimension::bedrock_name`] for a dimension known vanilla
    /// (the advertised enum table and the overworld fallback
    /// below): one owner for the unwrap, so neither site restates
    /// the panic match. A custom level here is a programming
    /// error, and const evaluation fails on it instead of
    /// silently advertising/printing an empty dimension name the
    /// parser rejects.
    const fn vanilla_bedrock_name(self) -> &'static str {
        match self.bedrock_name() {
            Some(name) => name,
            None => panic!("vanilla dimension has a Bedrock name"),
        }
    }

    /// [`Dimension::bedrock_name`] with the overworld fallback the
    /// commands lane prints for a dimension with no Bedrock name
    /// (a true custom level, or an unknown id the caller folded to
    /// [`Dimension::Overworld`] first): single owner, so callers do
    /// not restate the fallback spelling as a literal that can
    /// drift from [`Dimension::bedrock_name`]. A `Custom` spelling
    /// of a built-in level answers that level's name, as everywhere
    /// else here.
    #[must_use]
    pub const fn bedrock_name_or_overworld(self) -> &'static str {
        Self::bedrock_name_or_overworld_canonical(self.canonical())
    }

    /// [`Dimension::bedrock_name_or_overworld`] for a value already
    /// folded through [`Dimension::canonical`]: the server lane
    /// below canonicalizes once to spot the End, and routing its
    /// other arms back through the public entry would classify a
    /// true custom level's key a second time (the `key_is` chain
    /// in `of_level`) only to answer the same fallback.
    const fn bedrock_name_or_overworld_canonical(canonical: Self) -> &'static str {
        // One match on the already-folded value: routing the
        // vanilla arms back through `vanilla_bedrock_name`
        // re-entered `bedrock_name`, which canonicalized a
        // second time only to answer the name this match
        // already knows.
        match canonical {
            Self::Overworld | Self::Custom(_) => Self::OVERWORLD_BEDROCK_NAME,
            Self::Nether => Self::NETHER_BEDROCK_NAME,
            Self::End => Self::END_BEDROCK_NAME,
        }
    }

    /// The server lane's Bedrock dimension name with the same
    /// overworld fallback: identical to
    /// [`Dimension::bedrock_name_or_overworld`] except the End is
    /// spelled `end`, not `the_end` — the spelling `src/server.rs`'s
    /// log/message strings have always used, owned here beside the
    /// `end` input alias [`Dimension::from_bedrock_name`] accepts,
    /// so the two cannot drift apart and no caller restates it.
    #[must_use]
    pub const fn bedrock_server_name_or_overworld(self) -> &'static str {
        match self.canonical() {
            Self::End => Self::END_BEDROCK_SERVER_NAME,
            canonical => Self::bedrock_name_or_overworld_canonical(canonical),
        }
    }

    /// The dimension a Bedrock dimension name names: the inverse of
    /// [`Dimension::bedrock_name`], plus the two spellings Bedrock
    /// commands also use (`the_nether`, `end`), each bare, with a
    /// `minecraft:` prefix, or with the empty namespace (`:the_nether`)
    /// Horizon's `Identifier.parse` defaults to `minecraft`. Exact
    /// lower-case only; a foreign namespace (`custom:the_nether`) is
    /// `None` — the namespace is never stripped to its path, so a
    /// custom level sharing a vanilla path name is never read as that
    /// vanilla level. The canonical spellings (`overworld`,
    /// `the_nether`, `the_end`, full or empty-namespace) answer
    /// exactly as [`LevelKey::builtin`] classifies them: stripping
    /// at most one accepted namespace prefix leaves a remainder
    /// that must be a built-in level path exactly, and the paths
    /// matched below are derived from the keys, not restated
    /// literals. A new accepted spelling form in `builtin` must
    /// extend that remainder match in the same change, or this
    /// function would refuse a spelling `builtin` accepts (the
    /// equivalence is pinned against `builtin` in the tests).
    /// This function additionally owns the two Bedrock short
    /// aliases no level key names (`nether`, `end`), and callers
    /// must not restate those. Text only: a level actually
    /// keyed `minecraft:nether`/`minecraft:end` (a data pack may
    /// register one) is a true [`Dimension::Custom`] with no
    /// Bedrock id or name — the alias reading of that text here
    /// must never be folded back onto the key (see
    /// `alias_keyed_custom_level_is_not_the_vanilla_level`).
    #[must_use]
    pub fn from_bedrock_name(name: &str) -> Option<Self> {
        // Unbounded command text longer than every accepted
        // spelling names nothing: reject on length alone, before
        // the prefix strips and the remainder match below run
        // only to miss. The length is stored in the `&str`, so
        // this is one compare however long the text is; a name
        // at or under the bound pays only that compare.
        if name.len() > Self::MAX_BEDROCK_NAME_LEN {
            return None;
        }
        // Strip at most one of the two namespace spellings
        // `LevelKey::builtin` accepts — the same normalisation
        // it applies, so the remainder is exactly the string
        // `builtin` would compare against the built-in paths.
        // Dispatch on the first byte first: only a name starting
        // with the default namespace's first byte can carry that
        // prefix, and only a name starting with `:` can carry
        // the empty namespace, so a bare spelling (every
        // advertised enum value) pays neither `strip_prefix`
        // attempt — each used to run only to miss — and a
        // `:`-spelling pays no namespace attempt. The namespace
        // spelling and its first byte are `Identifier`'s single
        // owner (`DEFAULT_NAMESPACE`), not a `minecraft:`/`m`
        // literal restated here, so a respelled namespace moves
        // the dispatch with it; the const asserts pin the two
        // facts the dispatch relies on (a non-empty namespace
        // not starting with the separator, so the two prefix
        // branches cannot both apply to one name). Stripping
        // the namespace must still be followed by the `:`
        // separator, so `minecraftx:nether` and a bare
        // `minecraft` strip neither prefix and are matched
        // whole below, where they match nothing. A name that
        // stripped neither prefix is likewise matched whole:
        // no accepted remainder contains a `:`, so a foreign
        // namespace (`custom:nether`) cannot match — no scan
        // of this unbounded command text for a separator is
        // needed to reject it.
        const NAMESPACE: &str = crate::identifier::Identifier::DEFAULT_NAMESPACE;
        const _: () = assert!(!NAMESPACE.is_empty());
        const _: () = assert!(NAMESPACE.as_bytes()[0] != b':');
        let short = match name.as_bytes().first() {
            Some(&first) if first == NAMESPACE.as_bytes()[0] => name
                .strip_prefix(NAMESPACE)
                .and_then(|rest| rest.strip_prefix(':'))
                .unwrap_or(name),
            // `:` is ASCII, so byte 1 is a char boundary.
            Some(b':') => &name[1..],
            _ => name,
        };
        // One match on the remainder's length for the canonical
        // paths and the two Bedrock short aliases together: the
        // five spellings have distinct lengths (asserted below,
        // derived from the spellings themselves, so a respelling
        // that collided with another would fail to compile
        // instead of silently shadowing its arm), so the length
        // selects at most one candidate and only that
        // candidate's bytes are compared. Matching the spellings
        // directly compared the remainder against every
        // preceding spelling in turn: `the_end`/`end` — the
        // advertised enum value and the server lane's spelling
        // — paid each earlier arm's length reject before
        // reaching their own, and a foreign name whose length
        // is no spelling's paid all five. Length never accepts
        // by itself: the selected candidate must still equal
        // the remainder exactly, so a same-length look-alike
        // (`the_enx`) names nothing. The spelling sets are
        // disjoint (the alias paths `nether`/`end` are none of
        // `overworld`/`the_nether`/`the_end`, under any of the
        // three namespace spellings), so no arm can shadow
        // another, and every arm answers its dimension
        // directly. This used to match the aliases, gate on the
        // remainder's length, then delegate the whole original
        // name to `LevelKey::builtin` and fold its key back
        // through `of_level` — re-stripping the prefix stripped
        // above, re-scanning the three levels (each re-deriving
        // its path) and re-classifying the returned key
        // chunk-wise, although the remainder in hand already
        // decides the answer. The canonical arms match the
        // level paths derived from the keys above and the alias
        // arms the output spellings
        // (`NETHER_BEDROCK_NAME`/`END_BEDROCK_SERVER_NAME`), not
        // second literals: what the server prints always
        // parses, and a respelled key moves its arm with it.
        // Matching the remainder — never re-normalising it —
        // is what keeps a doubled prefix rejected: stripping
        // one prefix from `minecraft::overworld`/`::overworld`
        // leaves `:overworld`, which is no level path, where
        // handing that remainder back to `builtin` would strip
        // the second `:` and wrongly accept it. The dispatch
        // runs on the remainder's length, not the whole name's,
        // so a prefixed spelling (`minecraft:end`) selects by
        // its path length exactly as the bare one does.
        const OVERWORLD_NAME_LEN: usize = Dimension::OVERWORLD_BEDROCK_NAME.len();
        const NETHER_PATH_LEN: usize = Dimension::NETHER_LEVEL_PATH.len();
        const NETHER_NAME_LEN: usize = Dimension::NETHER_BEDROCK_NAME.len();
        const END_NAME_LEN: usize = Dimension::END_BEDROCK_NAME.len();
        const END_SERVER_NAME_LEN: usize = Dimension::END_BEDROCK_SERVER_NAME.len();
        const _: () = assert!(
            OVERWORLD_NAME_LEN != NETHER_PATH_LEN
                && OVERWORLD_NAME_LEN != NETHER_NAME_LEN
                && OVERWORLD_NAME_LEN != END_NAME_LEN
                && OVERWORLD_NAME_LEN != END_SERVER_NAME_LEN
                && NETHER_PATH_LEN != NETHER_NAME_LEN
                && NETHER_PATH_LEN != END_NAME_LEN
                && NETHER_PATH_LEN != END_SERVER_NAME_LEN
                && NETHER_NAME_LEN != END_NAME_LEN
                && NETHER_NAME_LEN != END_SERVER_NAME_LEN
                && END_NAME_LEN != END_SERVER_NAME_LEN
        );
        Some(match short.len() {
            OVERWORLD_NAME_LEN if short == Self::OVERWORLD_BEDROCK_NAME => Self::Overworld,
            NETHER_PATH_LEN if short == Self::NETHER_LEVEL_PATH => Self::Nether,
            NETHER_NAME_LEN if short == Self::NETHER_BEDROCK_NAME => Self::Nether,
            END_NAME_LEN if short == Self::END_BEDROCK_NAME => Self::End,
            END_SERVER_NAME_LEN if short == Self::END_BEDROCK_SERVER_NAME => Self::End,
            _ => return None,
        })
    }
}

/// Debug follows the same key identity as `PartialEq`: a
/// `Custom` spelling of a built-in level debug-formats as that
/// built-in variant, never as a distinct dimension a derived
/// `Debug` would show (equal values must not debug differently).
/// A true custom level keeps `Custom(<level id>)`.
/// Test-only surface (see module header): no production caller
/// formats a dimension.
#[cfg(any(test, feature = "test-support"))]
impl fmt::Debug for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `pad`, not `write_str`, so width/alignment/fill/precision
        // in the format spec are honoured for the whole output;
        // `write_str` silently dropped them, so `{:*>12?}` printed
        // a named dimension unpadded. The `Custom` arm must pad
        // its whole `Custom(<id>)` spelling the same way: routing
        // it through `debug_tuple` passed the spec down to the
        // level id alone (`LevelKey`'s `Debug` is `pad`), so
        // `{:*>20?}` padded inside the parentheses
        // (`Custom(*********example:sky)`, 28 wide, not 20) and
        // `{:.3?}` truncated the id (`Custom(exa)`) instead of
        // the output (`Cus`) the named arms truncate. Building
        // the one-line spelling to pad it whole allocates, but
        // this impl is test/`test-support`-gated (see module
        // header), so production pays nothing. With a width
        // or precision `debug_tuple` would pass those down to
        // the level id alone, so `{:*>#30?}` padded inside
        // the pretty form's parentheses
        // (`Custom(\n    *****example:sky,\n)`) and `{:#.3?}`
        // truncated the id (`exa`) instead of the whole output
        // (`Cus`) the named arms truncate. But building the
        // spelling is only needed when the spec actually
        // pads or truncates it: a width at or under the
        // rendered length and a precision at or over it leave
        // the output unchanged, yet the built-string path
        // allocated for them anyway (`{:15?}`/ `{:.19?}` on
        // `Custom(example:sky)`, 19 rendered chars, allocated
        // the intermediate string only for `pad` to print it
        // whole). Those specs — and no spec at all — write
        // the spelling's pieces directly, without that
        // allocation and without `debug_tuple`, whose field
        // spec would pad a width between the id's length and
        // the rendered length inside the parentheses. Only a
        // width past the rendered length or a precision
        // under it builds the spelling and pads it whole.
        // The rendered length counts chars, as `pad` does,
        // not bytes.
        match self.canonical() {
            Self::Overworld => f.pad("Overworld"),
            Self::Nether => f.pad("Nether"),
            Self::End => f.pad("End"),
            Self::Custom(key) => {
                let pad_is_noop = match (f.width(), f.precision()) {
                    (None, None) => true,
                    (width, precision) => {
                        let rendered = key.id().chars().count()
                            + if f.alternate() {
                                "Custom(\n    ".len() + ",\n)".len()
                            } else {
                                "Custom(".len() + ")".len()
                            };
                        width.map_or(true, |width| width <= rendered)
                            && precision.map_or(true, |precision| precision >= rendered)
                    }
                };
                if pad_is_noop {
                    if f.alternate() {
                        f.write_str("Custom(\n    ")?;
                        f.write_str(key.id())?;
                        f.write_str(",\n)")
                    } else {
                        f.write_str("Custom(")?;
                        f.write_str(key.id())?;
                        f.write_str(")")
                    }
                } else if f.alternate() {
                    f.pad(&format!("Custom(\n    {},\n)", key.id()))
                } else {
                    f.pad(&format!("Custom({})", key.id()))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_spelling_of_builtin_is_the_same_dimension() {
        // Identity is the level key, not the variant: every key-based
        // answer (equality, Bedrock id/name) must agree however
        // the value was constructed, and `canonical` must fold the
        // spelling back to the named variant for variant matches.
        for (key, named, bedrock_id, bedrock_name) in [
            (LevelKey::OVERWORLD, Dimension::Overworld, 0, "overworld"),
            (LevelKey::NETHER, Dimension::Nether, 1, "nether"),
            (LevelKey::END, Dimension::End, 2, "the_end"),
        ] {
            let custom = Dimension::Custom(key);
            assert_eq!(custom, named);
            // Debug is key-identity too: equal dimensions must not
            // debug-format as different dimensions.
            assert_eq!(format!("{custom:?}"), format!("{named:?}"));
            // And the format spec is honoured for the whole
            // output (the true-custom arm is pinned in
            // `custom_level_has_no_bedrock_id_or_name`):
            // width/alignment/fill pad the variant name instead of
            // being silently dropped.
            assert_eq!(format!("{custom:*>12?}"), format!("{named:*>12?}"));
            assert!(format!("{named:*>12?}").ends_with(&format!("{named:?}")));
            assert_eq!(format!("{named:*>12?}").len(), 12);
            assert_eq!(custom.canonical(), named);
            assert_eq!(
                std::mem::discriminant(&custom.canonical()),
                std::mem::discriminant(&named)
            );
            assert_eq!(custom.canonical().key(), key);
            // A named variant is already canonical: the fold
            // answers it unchanged, key and discriminant alike.
            assert_eq!(named.canonical(), named);
            assert_eq!(
                std::mem::discriminant(&named.canonical()),
                std::mem::discriminant(&named)
            );
            assert_eq!(named.canonical().key(), key);
            assert_eq!(Dimension::of_level(key).key(), key);
            assert_eq!(custom.bedrock_id(), Some(bedrock_id));
            assert_eq!(custom.bedrock_name(), Some(bedrock_name));
            assert_eq!(custom.id(), key.id());
            assert_eq!(custom.key(), key);
            assert_eq!(Dimension::of_level(key), named);
        }
        assert!(matches!(
            Dimension::Custom(LevelKey::NETHER).canonical(),
            Dimension::Nether
        ));
        // Exact padded spellings, so the assertions above cannot
        // pass on two equally unpadded outputs.
        assert_eq!(format!("{:*>12?}", Dimension::Nether), "******Nether");
        assert_eq!(format!("{:<12?}|", Dimension::End), "End         |");
        assert_eq!(format!("{:.3?}", Dimension::Nether), "Net");
    }

    #[test]
    fn eq_and_hash_follow_the_level_key_not_the_variant() {
        // A set keyed by `Dimension` must hold one entry per level:
        // a `Custom` spelling of a built-in is that built-in, so it
        // hashes and compares as it, while a true custom level is
        // its own entry beside vanilla's three.
        let mut seen = std::collections::HashSet::new();
        for dimension in Dimension::VANILLA {
            assert!(seen.insert(dimension));
        }
        for key in [LevelKey::OVERWORLD, LevelKey::NETHER, LevelKey::END] {
            assert!(!seen.insert(Dimension::Custom(key)), "{key:?}");
        }
        let sky = Dimension::of_level(LevelKey::parse("example:sky").expect("valid level id"));
        assert!(seen.insert(sky));
        assert_eq!(seen.len(), 4);
        assert!(seen.contains(&Dimension::Custom(LevelKey::END)));
    }

    #[test]
    fn ord_follows_the_level_key_not_the_variant() {
        use std::cmp::Ordering;
        // An ordered set dedupes by the same key identity as the
        // hash set above: a `Custom` spelling of a built-in is that
        // built-in, so it compares `Equal` to the named variant and
        // inserts nothing beside it.
        let mut seen = std::collections::BTreeSet::new();
        for dimension in Dimension::VANILLA {
            assert!(seen.insert(dimension));
        }
        for key in [LevelKey::OVERWORLD, LevelKey::NETHER, LevelKey::END] {
            assert!(!seen.insert(Dimension::Custom(key)), "{key:?}");
            assert_eq!(
                Dimension::Custom(key).cmp(&Dimension::of_level(key)),
                Ordering::Equal,
                "{key:?}"
            );
        }
        assert_eq!(seen.len(), 3);
        // Vanilla sorts in Bedrock id order, however inserted.
        let sorted: Vec<Dimension> = [Dimension::End, Dimension::Overworld, Dimension::Nether]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(sorted, Dimension::VANILLA);
        // A true custom level sorts after vanilla, by Horizon's
        // identifier order (path first, then namespace — as
        // `LevelKey`/`Dim` order), not full-id string order; an
        // alias-keyed custom level (`minecraft:nether`) is its own
        // entry after the Nether, never `Equal` to it.
        let sky = Dimension::of_level(LevelKey::parse("example:sky").expect("valid level id"));
        let alias = Dimension::of_level(
            LevelKey::parse("minecraft:nether").expect("valid level id"),
        );
        assert_eq!(sky.cmp(&Dimension::End), Ordering::Greater);
        assert_eq!(alias.cmp(&Dimension::Nether), Ordering::Greater);
        // The compare canonicalizes each side once and matches
        // on the folded values, so a `Custom` spelling of a
        // built-in must sort as that built-in against a true
        // custom level too — before it, never after it as a
        // raw-variant match would put it — and the named ranks
        // order both ways, not only in `VANILLA` order.
        assert_eq!(
            Dimension::Custom(LevelKey::NETHER).cmp(&sky),
            Ordering::Less
        );
        assert_eq!(
            sky.cmp(&Dimension::Custom(LevelKey::OVERWORLD)),
            Ordering::Greater
        );
        assert_eq!(
            Dimension::Custom(LevelKey::END).cmp(&alias),
            Ordering::Less
        );
        assert_eq!(
            Dimension::Nether.cmp(&Dimension::Overworld),
            Ordering::Greater
        );
        assert_eq!(Dimension::End.cmp(&Dimension::Nether), Ordering::Greater);
        assert_eq!(Dimension::Overworld.cmp(&Dimension::End), Ordering::Less);
        assert_eq!(sky.cmp(&sky), Ordering::Equal);
        // Path `nether` before path `sky`, although the full ids
        // string-sort the other way (`example:` < `minecraft:`).
        assert_eq!(alias.cmp(&sky), Ordering::Less);
        assert_eq!(sky.cmp(&alias), Ordering::Greater);
        // The discriminating pair: path-first puts `b:a` before
        // `a:z`; namespace-first (full-id) order reverses them.
        let b_a = Dimension::of_level(LevelKey::parse("b:a").expect("valid level id"));
        let a_z = Dimension::of_level(LevelKey::parse("a:z").expect("valid level id"));
        assert_eq!(b_a.cmp(&a_z), Ordering::Less);
        // Same path: namespace breaks the tie.
        let a_a = Dimension::of_level(LevelKey::parse("a:a").expect("valid level id"));
        assert_eq!(a_a.cmp(&b_a), Ordering::Less);
        // Nested paths compare as whole paths, namespace second:
        // `a/b` sorts after its prefix `a` and before `b`, whatever
        // the namespaces say — the plain-split order must match
        // `Identifier`'s `Ord` on the same ids exactly.
        let nested = Dimension::of_level(LevelKey::parse("z:a/b").expect("valid level id"));
        let prefix = Dimension::of_level(LevelKey::parse("a:a").expect("valid level id"));
        let b_path = Dimension::of_level(LevelKey::parse("a:b").expect("valid level id"));
        assert_eq!(nested.cmp(&prefix), Ordering::Greater);
        assert_eq!(nested.cmp(&b_path), Ordering::Less);
        // Long custom ids order the same way: the path decides
        // however long the shared prefix is, the namespace breaks
        // a same-path tie, and path still beats namespace when
        // the two orders disagree — the plain `:` split above
        // must answer exactly `Identifier`'s order (checked in
        // the loop below), with no re-validation of either id.
        let long_a = Dimension::of_level(
            LevelKey::parse(&format!("example:{}a", "x".repeat(512)))
                .expect("valid level id"),
        );
        let long_b = Dimension::of_level(
            LevelKey::parse(&format!("example:{}b", "x".repeat(512)))
                .expect("valid level id"),
        );
        let long_other_ns = Dimension::of_level(
            LevelKey::parse(&format!("other:{}a", "x".repeat(512)))
                .expect("valid level id"),
        );
        let ns_first_path_last = Dimension::of_level(
            LevelKey::parse(&format!("aaa:{}b", "x".repeat(512)))
                .expect("valid level id"),
        );
        let ns_last_path_first = Dimension::of_level(
            LevelKey::parse(&format!("zzz:{}a", "x".repeat(512)))
                .expect("valid level id"),
        );
        assert_eq!(long_a.cmp(&long_b), Ordering::Less);
        assert_eq!(long_b.cmp(&long_a), Ordering::Greater);
        assert_eq!(long_a.cmp(&long_other_ns), Ordering::Less);
        assert_eq!(long_other_ns.cmp(&long_a), Ordering::Greater);
        assert_eq!(ns_last_path_first.cmp(&ns_first_path_last), Ordering::Less);
        for (left, right) in [
            (nested, prefix),
            (nested, b_path),
            (alias, sky),
            (b_a, a_z),
            (long_a, long_b),
            (long_a, long_other_ns),
            (ns_last_path_first, ns_first_path_last),
        ] {
            let left_id =
                crate::identifier::Identifier::parse(left.id()).expect("valid level id");
            let right_id =
                crate::identifier::Identifier::parse(right.id()).expect("valid level id");
            assert_eq!(left.cmp(&right), left_id.cmp(&right_id));
        }
        assert!(seen.insert(sky));
        assert!(seen.insert(alias));
        assert_eq!(seen.len(), 5);
        // `PartialOrd` agrees with `Ord`/`Eq` on equal spellings.
        assert!(Dimension::Custom(LevelKey::END) <= Dimension::End);
        assert!(Dimension::Custom(LevelKey::END) >= Dimension::End);
    }

    #[test]
    fn vanilla_table_is_in_bedrock_id_order_and_round_trips() {
        let ids: Vec<i32> = Dimension::VANILLA
            .iter()
            .map(|dimension| dimension.bedrock_id().expect("vanilla id"))
            .collect();
        assert_eq!(ids, [0, 1, 2]);
        assert_eq!(Dimension::OVERWORLD_BEDROCK_ID, 0);
        assert_eq!(Dimension::NETHER_BEDROCK_ID, 1);
        assert_eq!(Dimension::END_BEDROCK_ID, 2);
        for dimension in Dimension::VANILLA {
            let id = dimension.bedrock_id().expect("vanilla id");
            assert_eq!(Dimension::from_bedrock_id(id), Some(dimension));
        }
        // Strict: no guessed overworld for an unknown id.
        assert_eq!(Dimension::from_bedrock_id(-1), None);
        assert_eq!(Dimension::from_bedrock_id(3), None);
        // The name lanes' fold is this owner, not a caller copy:
        // known ids answer themselves, unknown ids the overworld
        // whose name `bedrock_name_or_overworld` then prints.
        for dimension in Dimension::VANILLA {
            let id = dimension.bedrock_id().expect("vanilla id");
            assert_eq!(Dimension::from_bedrock_id_or_overworld(id), dimension);
        }
        for unknown in [-1, 3, i32::MIN, i32::MAX] {
            assert_eq!(
                Dimension::from_bedrock_id_or_overworld(unknown),
                Dimension::Overworld
            );
            assert_eq!(
                Dimension::from_bedrock_id_or_overworld(unknown)
                    .bedrock_name_or_overworld(),
                "overworld"
            );
        }
        const UNKNOWN_FOLDS: Dimension = Dimension::from_bedrock_id_or_overworld(99);
        assert!(matches!(UNKNOWN_FOLDS, Dimension::Overworld));
    }

    #[test]
    fn bedrock_name_inverts_with_command_aliases_only() {
        // Canonical names round-trip, bare and `minecraft:`-prefixed,
        // and the two command aliases name their levels the same way.
        for dimension in Dimension::VANILLA {
            let name = dimension.bedrock_name().expect("vanilla name");
            assert_eq!(Dimension::from_bedrock_name(name), Some(dimension));
            assert_eq!(
                Dimension::from_bedrock_name(&format!("minecraft:{name}")),
                Some(dimension)
            );
        }
        for (alias, dimension) in [
            ("the_nether", Dimension::Nether),
            ("minecraft:the_nether", Dimension::Nether),
            ("nether", Dimension::Nether),
            ("minecraft:nether", Dimension::Nether),
            ("end", Dimension::End),
            ("minecraft:end", Dimension::End),
            // Empty namespace defaults to `minecraft`, exactly as
            // `LevelKey::builtin`/`parse` read it.
            (":overworld", Dimension::Overworld),
            (":nether", Dimension::Nether),
            (":the_nether", Dimension::Nether),
            (":the_end", Dimension::End),
            (":end", Dimension::End),
        ] {
            assert_eq!(Dimension::from_bedrock_name(alias), Some(dimension));
        }
        // Strict: a foreign namespace is never stripped to its path,
        // and case/empty/unknown spellings name nothing.
        for rejected in [
            "custom:the_nether",
            "custom:end",
            // A namespace merely starting with the default
            // namespace's spelling is foreign, not `minecraft:` —
            // the prefix strip must be followed by the separator.
            "minecraftx:nether",
            "minecraftx:end",
            "minecraft",
            "minecraft::nether",
            "nether:extra",
            "::overworld",
            ":",
            "minecraft:",
            "minecraft:minecraft:overworld",
            "Overworld",
            "NETHER",
            // No trimming: command text is split before it gets
            // here, so padded spellings name nothing.
            " nether",
            "nether ",
            "minecraft: nether",
            "\tthe_end",
            "",
            "sky",
            "minecraft:sky",
        ] {
            assert_eq!(Dimension::from_bedrock_name(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn from_bedrock_name_rejects_long_foreign_text() {
        // Command text is unbounded: a long name that strips
        // neither accepted namespace prefix must still name
        // nothing — a foreign namespace is never stripped to its
        // path however long it is, and a long bare word is not an
        // alias. (The classifier must not need to scan such text
        // for a `:` to reject it: neither alias contains one, so
        // the whole-name alias match already refuses it.)
        let long = "x".repeat(4096);
        for rejected in [
            format!("{long}:nether"),
            format!("{long}:end"),
            format!("minecraft{long}:nether"),
            format!("{long}"),
            format!(":{long}"),
            format!("minecraft:{long}"),
        ] {
            assert_eq!(Dimension::from_bedrock_name(&rejected), None);
        }
        // The aliases the long text merely resembles still parse.
        assert_eq!(Dimension::from_bedrock_name("minecraft:nether"), Some(Dimension::Nether));
        assert_eq!(Dimension::from_bedrock_name(":end"), Some(Dimension::End));
        // The length bound the reject above runs on is the
        // longest accepted spelling itself, derived from the
        // spellings: a name exactly at it still parses, and one
        // byte past it names nothing however the extra byte is
        // placed — the bound must never clip a real spelling
        // (every full/prefixed form fits under it) nor admit a
        // padded one.
        assert_eq!(
            Dimension::MAX_BEDROCK_NAME_LEN,
            "minecraft:the_nether".len()
        );
        for accepted in [
            "minecraft:overworld",
            "minecraft:the_nether",
            "minecraft:the_end",
            "minecraft:nether",
            "minecraft:end",
        ] {
            assert!(
                accepted.len() <= Dimension::MAX_BEDROCK_NAME_LEN,
                "{accepted:?}"
            );
            assert!(Dimension::from_bedrock_name(accepted).is_some(), "{accepted:?}");
        }
        assert_eq!(
            Dimension::from_bedrock_name("minecraft:the_nether"),
            Some(Dimension::Nether)
        );
        for rejected in [
            "minecraft:the_netherx",
            "minecraft:the_nether ",
            " minecraft:the_nether",
            "minecraft:the_nether:extra",
        ] {
            assert!(rejected.len() > Dimension::MAX_BEDROCK_NAME_LEN);
            assert_eq!(Dimension::from_bedrock_name(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn from_bedrock_name_first_byte_dispatch_keeps_prefix_rules() {
        // The prefix strip dispatches on the first byte (bare
        // spellings pay neither strip attempt): that shortcut is
        // sound only while each branch answers exactly what the
        // unconditional two-strip chain did, so pin every branch
        // — bare, default-namespace, empty-namespace, and the
        // look-alikes that start like a prefix but strip neither.
        // The dispatch byte is derived from the namespace owner,
        // which must stay non-empty and not start with the
        // separator, or the two prefix branches could collide.
        let namespace = crate::identifier::Identifier::DEFAULT_NAMESPACE;
        assert!(!namespace.is_empty());
        assert_ne!(namespace.as_bytes()[0], b':');
        for (path, dimension) in [
            ("overworld", Dimension::Overworld),
            ("nether", Dimension::Nether),
            ("the_nether", Dimension::Nether),
            ("end", Dimension::End),
            ("the_end", Dimension::End),
        ] {
            // Bare branch: no accepted path starts with the
            // namespace byte or `:`, so these take neither strip.
            assert_ne!(path.as_bytes()[0], namespace.as_bytes()[0], "{path:?}");
            assert_eq!(Dimension::from_bedrock_name(path), Some(dimension), "{path:?}");
            // Namespace branch and empty-namespace branch.
            let prefixed = format!("{namespace}:{path}");
            assert_eq!(
                Dimension::from_bedrock_name(&prefixed),
                Some(dimension),
                "{prefixed:?}"
            );
            let empty_namespace = format!(":{path}");
            assert_eq!(
                Dimension::from_bedrock_name(&empty_namespace),
                Some(dimension),
                "{empty_namespace:?}"
            );
        }
        for rejected in [
            // Starts with the namespace byte but is not the
            // namespace prefix: matched whole, names nothing.
            "m",
            "minecraf:overworld",
            "minecraftx:nether",
            "minecraft",
            "minecraft:",
            "minecraft::overworld",
            "minecraft:sky",
            "moverworld",
            // Empty-namespace branch strips exactly one `:`.
            ":",
            "::overworld",
            ":sky",
            ":nether:extra",
            // Neither branch: foreign namespace / empty text.
            "custom:nether",
            "",
        ] {
            assert_eq!(Dimension::from_bedrock_name(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn alias_arms_shadow_no_canonical_or_foreign_name() {
        // The short aliases share one remainder match with the
        // canonical paths: that is sound only while the two
        // spelling sets stay disjoint, so pin the whole
        // prefix × path matrix — every accepted namespace
        // spelling (bare, `minecraft:`, empty) for alias and
        // canonical paths alike, and foreign look-alike
        // namespaces (`custom:`, `minecraftx:`) naming nothing,
        // alias paths included.
        for (prefix, accepted) in [
            ("", true),
            ("minecraft:", true),
            (":", true),
            ("custom:", false),
            ("minecraftx:", false),
        ] {
            for (path, dimension) in [
                ("overworld", Some(Dimension::Overworld)),
                ("nether", Some(Dimension::Nether)),
                ("the_nether", Some(Dimension::Nether)),
                ("end", Some(Dimension::End)),
                ("the_end", Some(Dimension::End)),
                ("sky", None),
            ] {
                let name = format!("{prefix}{path}");
                assert_eq!(
                    Dimension::from_bedrock_name(&name),
                    if accepted { dimension } else { None },
                    "{name:?}"
                );
            }
        }
        // An alias with trailing segments is not the alias,
        // however it is namespaced.
        for rejected in [
            "nether:extra",
            ":nether:extra",
            "minecraft:nether:extra",
            "end:end",
            ":end:extra",
            "minecraft:end:end",
        ] {
            assert_eq!(Dimension::from_bedrock_name(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn from_bedrock_name_remainder_match_agrees_with_builtin() {
        // The canonical arms match the stripped remainder
        // against the level paths derived from the keys,
        // instead of delegating the whole name to
        // `LevelKey::builtin` and folding its key back through
        // `of_level`: that shortcut is sound only while it
        // answers exactly what `builtin` classifies, so pin
        // the equivalence over the whole prefix x path matrix
        // — accepted, foreign and doubled prefixes alike.
        // (The alias paths are excluded here: `builtin`
        // rightly names nothing for `nether`/`end`, which this
        // function additionally accepts; they are pinned by
        // the matrix above.)
        assert_eq!(Dimension::NETHER_LEVEL_PATH, LevelKey::NETHER.path());
        assert_eq!(Dimension::NETHER_LEVEL_PATH, "the_nether");
        assert_ne!(
            Dimension::NETHER_LEVEL_PATH,
            Dimension::NETHER_BEDROCK_NAME
        );
        for prefix in [
            "",
            "minecraft:",
            ":",
            "custom:",
            "minecraftx:",
            "minecraft::",
            "::",
            ":minecraft:",
            "minecraft:minecraft:",
        ] {
            for path in [
                "overworld",
                "the_nether",
                "the_end",
                "sky",
                "",
                "overworldx",
                "the_endx",
            ] {
                let name = format!("{prefix}{path}");
                assert_eq!(
                    Dimension::from_bedrock_name(&name),
                    LevelKey::builtin(&name).map(Dimension::of_level),
                    "{name:?}"
                );
            }
        }
        // A doubled prefix is never re-normalised: stripping
        // one prefix leaves a remainder still holding a `:`
        // (`:overworld`), which is no level path — handing
        // that remainder back to `builtin` would strip the
        // second `:` and wrongly accept these.
        for rejected in [
            "minecraft::overworld",
            "::overworld",
            "minecraft::the_nether",
            "::the_nether",
            "minecraft::the_end",
            "::the_end",
            ":minecraft:overworld",
            // Whole length coincides with a canonical path
            // length (7, 9 or 10); the remainder match still
            // rejects the foreign namespace / wrong path.
            "netherx",
            "overworldx",
            "x:the_end",
            "xy:the_end",
            "custom:end",
            "sky",
            ":sky",
            "minecraft:sky",
        ] {
            assert_eq!(Dimension::from_bedrock_name(rejected), None, "{rejected:?}");
        }
        // And a prefixed canonical spelling still parses: the
        // match runs on the remainder, not the whole name.
        for (accepted, dimension) in [
            ("minecraft:overworld", Dimension::Overworld),
            ("minecraft:the_nether", Dimension::Nether),
            ("minecraft:the_end", Dimension::End),
            (":overworld", Dimension::Overworld),
            (":the_nether", Dimension::Nether),
            (":the_end", Dimension::End),
        ] {
            assert_eq!(
                Dimension::from_bedrock_name(accepted),
                Some(dimension),
                "{accepted:?}"
            );
        }
    }

    #[test]
    fn output_name_fallbacks_are_owned_here() {
        // Commands lane: `bedrock_name` itself, overworld only for a
        // dimension with no Bedrock name. Server lane: same table,
        // End spelled `end`. A `Custom` spelling of a built-in
        // answers that built-in, never the fallback.
        for (dimension, commands, server) in [
            (Dimension::Overworld, "overworld", "overworld"),
            (Dimension::Nether, "nether", "nether"),
            (Dimension::End, "the_end", "end"),
            (Dimension::Custom(LevelKey::OVERWORLD), "overworld", "overworld"),
            (Dimension::Custom(LevelKey::NETHER), "nether", "nether"),
            (Dimension::Custom(LevelKey::END), "the_end", "end"),
        ] {
            assert_eq!(dimension.bedrock_name_or_overworld(), commands);
            assert_eq!(dimension.bedrock_server_name_or_overworld(), server);
            // Both output spellings parse back to the same dimension.
            assert_eq!(
                Dimension::from_bedrock_name(commands),
                Some(dimension.canonical())
            );
            assert_eq!(
                Dimension::from_bedrock_name(server),
                Some(dimension.canonical())
            );
        }
        let sky = Dimension::of_level(LevelKey::parse("example:sky").expect("valid level id"));
        assert_eq!(sky.bedrock_name_or_overworld(), "overworld");
        assert_eq!(sky.bedrock_server_name_or_overworld(), "overworld");
        // Const, like the rest of the name table.
        // The Overworld/End output names are the level paths,
        // derived at compile time, not restated literals.
        const OVERWORLD_NAME: &str = Dimension::OVERWORLD_BEDROCK_NAME;
        const END_NAME: &str = Dimension::END_BEDROCK_NAME;
        assert_eq!(OVERWORLD_NAME, LevelKey::OVERWORLD.path());
        assert_eq!(END_NAME, LevelKey::END.path());
        const END_SERVER: &str = Dimension::End.bedrock_server_name_or_overworld();
        const SKY_FALLBACK: &str = Dimension::Overworld.bedrock_name_or_overworld();
        assert_eq!(END_SERVER, "end");
        assert_eq!(SKY_FALLBACK, "overworld");
    }

    #[test]
    fn advertised_enum_values_are_the_accepted_spellings() {
        // The wire enum `src/commands.rs` advertises is this table:
        // exactly Bedrock's three `Dimension` values (each
        // dimension's `bedrock_name`), never the full Horizon/Java
        // level ids, and every advertised value parses back to its
        // dimension — the enum can never offer a spelling vanilla
        // Bedrock does not have or the parser rejects.
        assert_eq!(
            Dimension::BEDROCK_ENUM_VALUES,
            ["overworld", "nether", "the_end"]
        );
        for (index, dimension) in Dimension::VANILLA.into_iter().enumerate() {
            assert_eq!(
                Dimension::BEDROCK_ENUM_VALUES[index],
                dimension.bedrock_name().expect("vanilla name")
            );
            assert!(
                !Dimension::BEDROCK_ENUM_VALUES.contains(&dimension.id()),
                "full level id advertised to Bedrock: {}",
                dimension.id()
            );
            assert_eq!(
                Dimension::from_bedrock_name(Dimension::BEDROCK_ENUM_VALUES[index]),
                Some(dimension)
            );
        }
    }

    #[test]
    fn custom_level_has_no_bedrock_id_or_name() {
        let key = LevelKey::parse("example:sky").expect("valid level id");
        let dimension = Dimension::of_level(key);
        assert!(matches!(dimension, Dimension::Custom(_)));
        assert_eq!(dimension.key(), key);
        assert_eq!(dimension.id(), "example:sky");
        assert_eq!(dimension.bedrock_id(), None);
        assert_eq!(dimension.bedrock_name(), None);
        assert_ne!(dimension, Dimension::Overworld);
        assert!(matches!(dimension.canonical(), Dimension::Custom(_)));
        assert_eq!(format!("{dimension:?}"), "Custom(example:sky)");
        // Fill/alignment with no width pads nothing, on the
        // no-width/no-precision `debug_tuple` path as on the
        // built-and-padded path below.
        assert_eq!(format!("{dimension:*>?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:<?}"), "Custom(example:sky)");
        assert_eq!(
            format!("{dimension:*>#?}"),
            "Custom(\n    example:sky,\n)"
        );
        // The format spec applies to the whole `Custom(<id>)`
        // output, as it does to a named variant — not to the id
        // inside the parentheses: width/fill pad around it,
        // precision truncates it, and alternate keeps the pretty
        // tuple form.
        assert_eq!(format!("{dimension:*>20?}"), "*Custom(example:sky)");
        assert_eq!(format!("{dimension:<20?}|"), "Custom(example:sky) |");
        assert_eq!(format!("{dimension:^21?}"), " Custom(example:sky) ");
        assert_eq!(format!("{dimension:.3?}"), "Cus");
        assert_eq!(format!("{dimension:*>12.3?}"), "*********Cus");
        assert_eq!(format!("{dimension:#?}"), "Custom(\n    example:sky,\n)");
        // Alternate with a width/precision pads/truncates the
        // whole pretty output, as the named arms do — the spec
        // must not reach the level id inside the parentheses.
        assert_eq!(
            format!("{dimension:*>#30?}"),
            "****Custom(\n    example:sky,\n)"
        );
        assert_eq!(format!("{dimension:#.3?}"), "Cus");
        assert_eq!(format!("{dimension:*>#12.3?}"), "*********Cus");
        // A spec that neither pads nor truncates the rendered
        // spelling (19 chars plain, 26 pretty) prints it
        // whole, unpadded — including a width between the
        // id's length (11) and the rendered length, which
        // must not pad inside the parentheses, and the exact
        // boundary width/precision. One step past the
        // boundary the spec bites again: precision 18/25
        // truncates the closing parenthesis.
        assert_eq!(format!("{dimension:15?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:*>15?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:<15?}|"), "Custom(example:sky)|");
        assert_eq!(format!("{dimension:19?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:.19?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:.100?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:15.19?}"), "Custom(example:sky)");
        assert_eq!(format!("{dimension:.18?}"), "Custom(example:sky");
        assert_eq!(
            format!("{dimension:#15?}"),
            "Custom(\n    example:sky,\n)"
        );
        assert_eq!(
            format!("{dimension:#.26?}"),
            "Custom(\n    example:sky,\n)"
        );
        assert_eq!(
            format!("{dimension:#15.26?}"),
            "Custom(\n    example:sky,\n)"
        );
        assert_eq!(format!("{dimension:#.25?}"), "Custom(\n    example:sky,\n");
        assert_eq!(format!("{:*>#12?}", Dimension::Nether), "******Nether");
        assert_eq!(format!("{:#.3?}", Dimension::Nether), "Net");
    }

    #[test]
    fn alias_keyed_custom_level_is_not_the_vanilla_level() {
        // The Bedrock short aliases are text spellings, not level
        // keys: a data pack can register a level actually keyed
        // `minecraft:nether`/`minecraft:end`, and that level is a
        // true custom — no Bedrock id, no Bedrock name, never
        // canonicalized into the vanilla level whose alias its
        // key spells. Only `from_bedrock_name` reads that text as
        // the alias (callers with a registry, e.g. horizon-gameplay
        // `Dim`, check registration first). Folding the key here
        // would silently teleport such a level's output onto the
        // vanilla Nether/End.
        for (id, vanilla) in [
            ("minecraft:nether", Dimension::Nether),
            ("minecraft:end", Dimension::End),
        ] {
            let key = LevelKey::parse(id).expect("valid level id");
            let dimension = Dimension::of_level(key);
            assert!(matches!(dimension, Dimension::Custom(_)), "{id}");
            assert!(matches!(dimension.canonical(), Dimension::Custom(_)), "{id}");
            assert_ne!(dimension, vanilla, "{id}");
            assert_eq!(dimension.id(), id);
            assert_eq!(dimension.bedrock_id(), None, "{id}");
            assert_eq!(dimension.bedrock_name(), None, "{id}");
            // The fallback lanes answer the overworld for it, as
            // for any true custom level — never the alias's level.
            assert_eq!(dimension.bedrock_name_or_overworld(), "overworld", "{id}");
            assert_eq!(
                dimension.bedrock_server_name_or_overworld(),
                "overworld",
                "{id}"
            );
            // The same text still parses as the Bedrock alias.
            assert_eq!(Dimension::from_bedrock_name(id), Some(vanilla), "{id}");
        }
    }

    #[test]
    fn of_level_length_dispatch_never_classifies_by_length_alone() {
        // `of_level` dispatches on the id length (the built-in
        // ids' lengths are distinct, so at most one candidate can
        // match) and word-compares only that candidate: length
        // alone must never classify. A custom key sharing a
        // built-in's exact length — same namespace with a
        // different path, or the built-in's own path under a
        // foreign namespace of the same length — stays a true
        // `Custom` with no Bedrock id/name, while each built-in
        // key still folds to its named variant.
        let builtin_lens = [
            LevelKey::OVERWORLD.id().len(),
            LevelKey::NETHER.id().len(),
            LevelKey::END.id().len(),
        ];
        assert_ne!(builtin_lens[0], builtin_lens[1]);
        assert_ne!(builtin_lens[0], builtin_lens[2]);
        assert_ne!(builtin_lens[1], builtin_lens[2]);
        for (id, builtin) in [
            // Same length and namespace as the Overworld id,
            // different path; then its path, foreign namespace.
            ("minecraft:sky_world", LevelKey::OVERWORLD),
            ("minecrafx:overworld", LevelKey::OVERWORLD),
            ("minecraft:sky_worlds", LevelKey::NETHER),
            ("minecrafx:the_nether", LevelKey::NETHER),
            ("minecraft:sky_wor", LevelKey::END),
            ("minecrafx:the_end", LevelKey::END),
        ] {
            assert_eq!(id.len(), builtin.id().len(), "{id}");
            assert_ne!(id, builtin.id(), "{id}");
            let key = LevelKey::parse(id).expect("valid level id");
            let dimension = Dimension::of_level(key);
            assert!(matches!(dimension, Dimension::Custom(_)), "{id}");
            assert!(matches!(dimension.canonical(), Dimension::Custom(_)), "{id}");
            assert_eq!(dimension.id(), id);
            assert_eq!(dimension.bedrock_id(), None, "{id}");
            assert_eq!(dimension.bedrock_name(), None, "{id}");
        }
        // A length matching no built-in is `Custom` outright,
        // and the built-ins themselves still fold by length
        // dispatch to their one candidate.
        let sky = Dimension::of_level(LevelKey::parse("example:sky").expect("valid level id"));
        assert!(matches!(sky, Dimension::Custom(_)));
        for (key, named) in [
            (LevelKey::OVERWORLD, Dimension::Overworld),
            (LevelKey::NETHER, Dimension::Nether),
            (LevelKey::END, Dimension::End),
        ] {
            assert_eq!(Dimension::of_level(key), named);
            assert_eq!(
                std::mem::discriminant(&Dimension::of_level(key)),
                std::mem::discriminant(&named)
            );
        }
    }

    #[test]
    fn key_is_word_chunks_reject_a_mismatch_in_every_word_and_tail() {
        // `key_is` compares sixteen bytes per chunk plus one
        // overlapping last-word compare covering the sub-chunk
        // tail, instead of byte-at-a-time: a same-length key that
        // differs from its one length-matched built-in in the
        // first chunk (its first bytes, or its last byte at
        // index 15), only in the tail (its first byte at index
        // 16, a middle byte, or its last byte), must still stay
        // a true `Custom` — a chunk compare that skipped part
        // of the chunk, or a last-word compare that skipped
        // part of the tail it overlaps, would fold one of these
        // onto the vanilla level. The exact
        // built-ins still fold, in const context too (the chunk
        // compare runs at compile time, where slice equality
        // cannot).
        for (id, builtin) in [
            // Nether id (20 bytes): the first chunk's first
            // byte, bytes inside it, its last byte (index 15),
            // then the tail's first (16), middle and last
            // bytes.
            ("xinecraft:the_nether", LevelKey::NETHER),
            ("minecraxt:the_nether", LevelKey::NETHER),
            ("minecrafx:the_nether", LevelKey::NETHER),
            ("minecraft:the_xether", LevelKey::NETHER),
            ("minecraft:the_nxther", LevelKey::NETHER),
            ("minecraft:the_nexher", LevelKey::NETHER),
            ("minecraft:the_netxer", LevelKey::NETHER),
            ("minecraft:the_nethex", LevelKey::NETHER),
            // Overworld id (19 bytes) and End id (17 bytes):
            // the first chunk's last byte (index 15), then
            // mismatches only inside their shorter tails.
            ("minecraft:overwxrld", LevelKey::OVERWORLD),
            ("minecraft:overwoxld", LevelKey::OVERWORLD),
            ("minecraft:overworxd", LevelKey::OVERWORLD),
            ("minecraft:overworlx", LevelKey::OVERWORLD),
            ("minecraft:the_xnd", LevelKey::END),
            ("minecraft:the_exd", LevelKey::END),
            ("minecraft:the_enx", LevelKey::END),
        ] {
            assert_eq!(id.len(), builtin.id().len(), "{id}");
            assert_ne!(id, builtin.id(), "{id}");
            let key = LevelKey::parse(id).expect("valid level id");
            let dimension = Dimension::of_level(key);
            assert!(matches!(dimension, Dimension::Custom(_)), "{id}");
            assert!(matches!(dimension.canonical(), Dimension::Custom(_)), "{id}");
            assert_eq!(dimension.id(), id);
            assert_eq!(dimension.bedrock_id(), None, "{id}");
            assert_eq!(dimension.bedrock_name(), None, "{id}");
        }
        // A shared prefix never classifies either: one byte past
        // the Nether id, and the Nether id one byte short (which
        // length-matches the Overworld candidate instead).
        for id in ["minecraft:the_netherx", "minecraft:the_nethe"] {
            let dimension =
                Dimension::of_level(LevelKey::parse(id).expect("valid level id"));
            assert!(matches!(dimension, Dimension::Custom(_)), "{id}");
            assert_eq!(dimension.bedrock_id(), None, "{id}");
        }
        const OF_OVERWORLD: Dimension = Dimension::of_level(LevelKey::OVERWORLD);
        const OF_NETHER: Dimension = Dimension::of_level(LevelKey::NETHER);
        const OF_END: Dimension = Dimension::of_level(LevelKey::END);
        assert!(matches!(OF_OVERWORLD, Dimension::Overworld));
        assert!(matches!(OF_NETHER, Dimension::Nether));
        assert!(matches!(OF_END, Dimension::End));
        // The tail past the first chunk is decided by the last
        // four bytes alone (the `u32` compare in `key_is`): that
        // is sound only while every built-in's tail fits that
        // word — 17–20-byte ids, 1–4-byte tails — and while the
        // word still contains the tail whole, so pin each tail
        // length beside a last-byte mismatch (inside the word,
        // past the chunk) staying `Custom` and the exact
        // built-in folding. A respelled built-in whose tail
        // outgrew the word would take the last-chunk compare
        // instead, and this pin would fail first.
        for (key, named, last_byte_mismatch) in [
            (LevelKey::OVERWORLD, Dimension::Overworld, "minecraft:overworlx"),
            (LevelKey::NETHER, Dimension::Nether, "minecraft:the_nethex"),
            (LevelKey::END, Dimension::End, "minecraft:the_enx"),
        ] {
            let tail_len = key.id().len() - 16;
            assert!((1..=4).contains(&tail_len), "{}", key.id());
            assert_eq!(last_byte_mismatch.len(), key.id().len());
            assert_eq!(
                &last_byte_mismatch[..key.id().len() - 1],
                &key.id()[..key.id().len() - 1]
            );
            let dimension = Dimension::of_level(
                LevelKey::parse(last_byte_mismatch).expect("valid level id"),
            );
            assert!(matches!(dimension, Dimension::Custom(_)), "{last_byte_mismatch}");
            assert_eq!(dimension.bedrock_id(), None, "{last_byte_mismatch}");
            assert_eq!(Dimension::of_level(key), named);
        }
    }

    #[test]
    fn const_accessors_answer_the_level_id() {
        // The const accessors serve const contexts (the server's
        // `DIM_*` tables derive from the id constants above).
        const FROM_ID: Option<Dimension> = Dimension::from_bedrock_id(1);
        const NETHER_KEY: LevelKey = Dimension::Nether.key();
        // `of_level`/`bedrock_id`/`bedrock_name` are const too, so a
        // caller's const table derives from this owner instead of
        // restating the id/name spellings (as `BEDROCK_ENUM_VALUES`
        // above derives its bare names).
        const OF_END: Dimension = Dimension::of_level(LevelKey::END);
        const END_ID: Option<i32> = Dimension::Custom(LevelKey::END).bedrock_id();
        const NETHER_NAME: Option<&str> = Dimension::Nether.bedrock_name();
        // Derived from the level path in const context, not literals.
        const OVERWORLD_NAME: Option<&str> = Dimension::Overworld.bedrock_name();
        const END_NAME: Option<&str> = Dimension::Custom(LevelKey::END).bedrock_name();
        const END_FULL_ID: &str = Dimension::End.id();
        const CANONICAL_NETHER: Dimension =
            Dimension::Custom(LevelKey::NETHER).canonical();
        assert_eq!(FROM_ID, Some(Dimension::Nether));
        assert_eq!(NETHER_KEY, LevelKey::NETHER);
        assert!(matches!(OF_END, Dimension::End));
        assert_eq!(END_ID, Some(2));
        assert_eq!(NETHER_NAME, Some("nether"));
        assert_eq!(OVERWORLD_NAME, Some("overworld"));
        assert_eq!(END_NAME, Some("the_end"));
        assert_eq!(END_FULL_ID, "minecraft:the_end");
        assert!(matches!(CANONICAL_NETHER, Dimension::Nether));
        assert!(Dimension::Overworld.bedrock_id().is_some());
        // The level id answers however the value was spelled.
        assert_eq!(Dimension::Overworld.id(), "minecraft:overworld");
        assert_eq!(
            Dimension::Custom(LevelKey::NETHER).id(),
            "minecraft:the_nether"
        );
        let sky = Dimension::of_level(LevelKey::parse("example:sky").expect("valid level id"));
        assert_eq!(sky.id(), "example:sky");
    }

    #[test]
    fn from_bedrock_name_length_dispatch_never_accepts_by_length_alone() {
        // The remainder match dispatches on length (the five
        // spellings' lengths are distinct, asserted at compile
        // time in `from_bedrock_name` and pinned here): that is
        // sound only while length merely selects the one
        // candidate whose bytes must still match exactly, and
        // while the dispatch runs on the stripped remainder,
        // not the whole name — a prefixed spelling selects by
        // its path length, so `minecraft:end` parses although
        // the whole name is no spelling's length.
        let lens = [
            Dimension::OVERWORLD_BEDROCK_NAME.len(),
            Dimension::NETHER_LEVEL_PATH.len(),
            Dimension::NETHER_BEDROCK_NAME.len(),
            Dimension::END_BEDROCK_NAME.len(),
            Dimension::END_BEDROCK_SERVER_NAME.len(),
        ];
        for (index, len) in lens.iter().enumerate() {
            for other in &lens[index + 1..] {
                assert_ne!(len, other);
            }
        }
        for (path, dimension) in [
            ("overworld", Dimension::Overworld),
            ("the_nether", Dimension::Nether),
            ("nether", Dimension::Nether),
            ("the_end", Dimension::End),
            ("end", Dimension::End),
        ] {
            assert!(lens.contains(&path.len()), "{path:?}");
            assert_eq!(Dimension::from_bedrock_name(path), Some(dimension), "{path:?}");
            let prefixed = format!("minecraft:{path}");
            assert!(!lens.contains(&prefixed.len()), "{prefixed:?}");
            assert_eq!(
                Dimension::from_bedrock_name(&prefixed),
                Some(dimension),
                "{prefixed:?}"
            );
            let empty_namespace = format!(":{path}");
            assert_eq!(
                Dimension::from_bedrock_name(&empty_namespace),
                Some(dimension),
                "{empty_namespace:?}"
            );
        }
        // A same-length look-alike selects a candidate by
        // length and is then rejected by its bytes, bare and
        // under either accepted prefix.
        for rejected in ["overworlx", "the_nethex", "nethex", "the_enx", "enx"] {
            assert!(lens.contains(&rejected.len()), "{rejected:?}");
            assert_eq!(Dimension::from_bedrock_name(rejected), None, "{rejected:?}");
            for prefixed in [format!("minecraft:{rejected}"), format!(":{rejected}")] {
                assert_eq!(
                    Dimension::from_bedrock_name(&prefixed),
                    None,
                    "{prefixed:?}"
                );
            }
        }
    }
}

//! The open world's dimensions: vanilla's three and those a data pack or a mod adds.
//!
//! Bedrock wiring (live, not a PASS claim): production callers in
//! `src/plugins.rs` resolve Bedrock dimension ids to vocab keys
//! through [`Dim::from_bedrock_id`] + [`Dim::key`] for plugin event
//! payloads (`dimension_key`, `global_pos`), and
//! `src/dimensions.rs` resolves dimension facts through
//! [`Dim::from_bedrock_id`] / [`Dim::id`] / [`Dim::bedrock_id`]
//! (reached in production from `dimension_facts`). [`Dim::level`]
//! and [`Dim::from_id`] are reached only through the `pub` wrappers
//! `horizon_dimension_from_key` / `bedrock_id_from_global_pos` in
//! `src/plugins.rs`, whose only callers today are that file's tests
//! — they stay `pub` because those wrappers (another crate, not
//! editable from here) name them, not because a production payload
//! path uses them yet. The local duplicate id<->key/level matches
//! those callers carried are deleted (test literals aside); this
//! module is the single owner of that mapping (the numeric Bedrock
//! table itself stays in `horizon_core::dimension::Dimension`,
//! delegated to, not copied).
//! Extra (data-pack/mod) dimensions: Bedrock 1.21.50 here still ticks
//! only vanilla's three bare `i32` ids, and the registry mutators
//! below are `#[cfg(test)]`, so a production build cannot register
//! an extra at all yet (`EXTRA_DIMS` is always empty there, which
//! `EXTRA_COUNT` mirrors so `extra` answers that empty case
//! without canonicalising the id or taking the registry lock; the
//! exact blocker is a production registration source plus lifting
//! that gate); that remains the honest limit, and extras
//! have no Bedrock id (`bedrock_id() == None`, never a guessed
//! overworld). Compile-enforced: the only `pub` surface is what
//! the callers above name (`from_bedrock_id`/`id`/`key`/
//! `bedrock_id` in production, `from_id`/`level` via the
//! test-called wrappers, plus the enum itself — variants are
//! inherently as visible as a `pub` enum; `Overworld`/`Extra` are
//! constructed by those callers and `Nether`/`End` reach them only
//! inside a returned `Dim` — and `Copy`, which
//! `src/dimensions.rs` relies on by reusing a `Dim` value after a
//! by-value call; `Clone` is only `Copy`'s required supertrait,
//! with no production `.clone()` caller); registry
//! mutators/list, sea-level,
//! shape and name/exists helpers are private `#[cfg(test)]`,
//! snapshot/hold helpers are private `#[cfg(test)]` (not `pub`),
//! the `PartialEq`/`Eq`/`Hash`/`Debug`/`Ord`/`PartialOrd` impls
//! are `#[cfg(test)]` (grep of `src/` + `crates/` shows no
//! production caller comparing, hashing, ordering or formatting a
//! `Dim`), and internal-only helpers are private.

/// The open world's dimensions past vanilla's three. One per process, as a window
/// and its server thread name the same dimensions.
static EXTRA_DIMS: std::sync::RwLock<Vec<mod_api::DimensionKey>> =
    std::sync::RwLock::new(Vec::new());

/// How many extras [`EXTRA_DIMS`] holds, mirrored so a reader can
/// answer the empty registry — always the case in production,
/// where the mutators are `#[cfg(test)]` — without canonicalising
/// the id (an allocation for a bare spelling, a scan of however
/// long the lookup text is) or taking the registry read lock (so
/// an alias reader no longer waits on a held writer when nothing
/// registered could shadow the alias). Every mutation goes
/// through `Dim::mutate_extras`, which publishes the new count
/// before dropping the write lock: a reader that sees a non-zero
/// count takes the read lock and scans the table itself (the
/// table stays authoritative if it has since emptied), and a
/// reader that sees zero while the first extra is being added
/// linearises before that registration, which has not returned.
static EXTRA_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

// This thread's last two `Dim::canonical_key` answers, held key to
// canonical key: a bare/empty-namespace `Extra` key (`sky`, `:sky`,
// a shadowing `nether`) otherwise rebuilds its canonical string
// and re-takes the intern table's read lock and hash on every
// `key`/`id`/`bedrock_id`/`level` call, although the answer for a
// held key never changes. Two entries, as in `LevelKey`'s parse
// cache, so an alternating pair still hits; no growth and no leak
// beyond the interned ids themselves. Consulted only from
// `Dim::key`'s canonicalise tail — after the vanilla/alias
// classification and, for an alias, after the registry shadow
// check — so a cached alias-shadow canonical is read only while
// that shadow is still registered, and removing the shadow
// returns the vanilla level before the cache is reached.
thread_local! {
    static LAST_CANONICAL: std::cell::Cell<
        [Option<(mod_api::DimensionKey, mod_api::DimensionKey)>; 2],
    > = const { std::cell::Cell::new([None, None]) };
}

/// The extra dimensions as they were at `Dim::snapshot_extras`, for a test to put back.
/// Opaque, so a crate can't put a key there that a [`Dim`] variant already names.
#[cfg(test)]
struct ExtraDimsSnapshot(Vec<mod_api::DimensionKey>);

/// The table of extra dimensions held for writing, for a test that checks a reader doesn't wait on it.
#[cfg(test)]
struct ExtraDimsHeld(
    #[allow(dead_code)] std::sync::RwLockWriteGuard<'static, Vec<mod_api::DimensionKey>>,
);

#[derive(Clone, Copy)]
pub enum Dim {
    Overworld,
    Nether,
    End,
    /// A dimension past vanilla's three, from a data pack or a mod.
    Extra(mod_api::DimensionKey),
}
/// Equality and hashing are by [`Dim::key`], not by variant: `Extra` is
/// public, so it can hold a vanilla key directly, and that names the
/// vanilla level (as [`Dim::id`]/[`Dim::level`]/[`Dim::bedrock_id`]/
/// `Dim::shape` already say). Derived impls would call
/// `Extra(DimensionKey::NETHER)` a different dimension from `Nether`
/// and hash it elsewhere, so a set/map keyed by `Dim` would hold the
/// same level twice. `DimensionKey` itself compares and hashes by its
/// id, so true extras still differ exactly when their ids do.
#[cfg(test)]
impl PartialEq for Dim {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
#[cfg(test)]
impl Eq for Dim {}
#[cfg(test)]
impl std::hash::Hash for Dim {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}
/// Debug names the canonical dimension, matching equality: an
/// `Extra` holding a vanilla (or bare-spelled vanilla) key is that
/// vanilla dimension, not a second spelling of it. A true extra
/// keeps its canonical key.
#[cfg(test)]
impl std::fmt::Debug for Dim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `pad`, not `write_str`, so width/alignment/fill/precision
        // in the format spec are honoured for the whole output:
        // `write_str` silently dropped them (`{:*>12?}` printed
        // `Nether` unpadded), and routing a true extra through
        // `debug_tuple` passed the spec down to the key alone, so
        // `{:*>40?}` padded inside the parentheses and `{:.3?}`
        // truncated the key instead of the `Extra(…)` spelling.
        // Building the one-line spelling to pad it whole allocates,
        // but this impl is `#[cfg(test)]`, so production pays
        // nothing. Alternate (`{:#?}`) keeps `debug_tuple`'s pretty
        // form, as a derived tuple variant prints it — but only
        // with no width/precision in the spec, for the same reason:
        // with one, the pretty spelling is built and padded whole.
        let key = self.key();
        if key == mod_api::DimensionKey::OVERWORLD {
            f.pad("Overworld")
        } else if key == mod_api::DimensionKey::NETHER {
            f.pad("Nether")
        } else if key == mod_api::DimensionKey::END {
            f.pad("End")
        } else if f.alternate() && f.width().is_none() && f.precision().is_none() {
            f.debug_tuple("Extra").field(&key).finish()
        } else if f.alternate() {
            // The key's pretty form, re-indented one level, is
            // exactly what `debug_tuple` above prints nested.
            let pretty = format!("{key:#?}").replace('\n', "\n    ");
            f.pad(&format!("Extra(\n    {pretty},\n)"))
        } else {
            f.pad(&format!("Extra({key:?})"))
        }
    }
}
/// Total order consistent with the key-based equality above, so a
/// `BTreeSet`/`BTreeMap` keyed by `Dim` dedupes an `Extra` vanilla
/// key against its variant exactly as the hash collections do:
/// vanilla's three first in Bedrock id order — the order
/// `Dim::all` ticks them — then valid extras by identifier
/// order (Horizon's `ResourceKey.compareTo`: path first, then
/// namespace; parsed without interning a level key), then an
/// invalid directly-constructed extra key by its id. The invalid
/// rank keeps such a key distinct from the Overworld its
/// [`Dim::level`] folds to, as equality already does.
#[cfg(test)]
impl Ord for Dim {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self.bedrock_id(), other.bedrock_id()) {
            (Some(a), Some(b)) => return a.cmp(&b),
            (Some(_), None) => return Ordering::Less,
            (None, Some(_)) => return Ordering::Greater,
            (None, None) => {}
        }
        // `LevelKey::parse` validity without its interning: a
        // valid identifier whose path names a level (non-empty).
        let valid = |dim: Self| {
            horizon_core::identifier::Identifier::parse(dim.id())
                .ok()
                .filter(|id| !id.path().is_empty())
        };
        match (valid(*self), valid(*other)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => self.id().cmp(other.id()),
        }
    }
}
#[cfg(test)]
impl PartialOrd for Dim {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Dim {
    /// The level as block behaviour and the mods name it. An
    /// `Extra` key whose id `LevelKey::parse` refuses (only
    /// constructible directly, never via registration, which
    /// validates) has no `Custom` level to name, so it folds to
    /// the Overworld here and in `Self::shape`; it still has
    /// no Bedrock id ([`Self::bedrock_id`] is `None`) and does
    /// not `Self::exists`, so no wire output guesses it.
    #[must_use]
    pub fn level(self) -> horizon_core::dimension::Dimension {
        match self {
            Self::Overworld => horizon_core::dimension::Dimension::Overworld,
            Self::Nether => horizon_core::dimension::Dimension::Nether,
            Self::End => horizon_core::dimension::Dimension::End,
            Self::Extra(_) => {
                // `key()` has already canonicalised and classified
                // the held key (vanilla spellings and an
                // unshadowed Bedrock alias answer the vanilla key
                // constant; a registered alias shadow, a true
                // extra and an invalid key keep their own key), so
                // a vanilla constant names its level directly.
                // Re-parsing its canonical id through
                // `LevelKey::parse` paid an intern-table lookup
                // (and `of_level`'s re-fold) on every `level()`
                // call for a dimension already known vanilla.
                // Only a non-vanilla key still parses: a shadow /
                // true extra becomes its `Custom` level, and an
                // invalid key still folds to the Overworld here.
                let key = self.key();
                if key == mod_api::DimensionKey::OVERWORLD {
                    horizon_core::dimension::Dimension::Overworld
                } else if key == mod_api::DimensionKey::NETHER {
                    horizon_core::dimension::Dimension::Nether
                } else if key == mod_api::DimensionKey::END {
                    horizon_core::dimension::Dimension::End
                } else {
                    horizon_core::dimension::Dimension::of_level(
                        horizon_core::LevelKey::parse(key.id())
                            .unwrap_or(horizon_core::LevelKey::OVERWORLD),
                    )
                }
            }
        }
    }
    #[must_use]
    pub fn id(self) -> &'static str {
        // One owner: `key()` already answers the canonical key for
        // every variant — vanilla's three constants (whose ids the
        // tests pin to the core `Dimension` spellings) and an
        // `Extra` key canonicalized from a bare/empty-namespace
        // spelling (`the_nether`, `sky`), preserving an invalid
        // key's identity instead of the Overworld `level()` folds
        // it to. A second vanilla match here only restated that
        // table and could drift from `key()`/Eq.
        self.key().id()
    }
    #[must_use]
    pub fn from_id(id: &str) -> Self {
        Self::resolve_id(id).unwrap_or(Self::Overworld)
    }
    /// The dimension text `id` names, if this world has it: a
    /// canonical vanilla level id (bare and empty-namespace
    /// spellings included, via the core single owner
    /// [`horizon_core::LevelKey::builtin`] — no second spelling
    /// table here), a registered extra, or a Bedrock short alias
    /// (`nether`/`end`, via the core alias owner
    /// `Dimension::from_bedrock_name`). A registered extra wins
    /// over the alias it shadows: `minecraft:nether` registered
    /// as a data-pack dimension is that extra, not the Nether,
    /// while the same text unregistered is the Bedrock alias the
    /// command/plugin surface already resolves to Bedrock id 1 —
    /// never an unknown id silently falling back to the
    /// Overworld. A foreign namespace (`custom:nether`) is
    /// neither and resolves to nothing.
    fn resolve_id(id: &str) -> Option<Self> {
        if let Some(key) = horizon_core::LevelKey::builtin(id) {
            return Self::from_level(horizon_core::dimension::Dimension::of_level(key));
        }
        if let Some(extra) = Self::extra(id) {
            return Some(extra);
        }
        horizon_core::dimension::Dimension::from_bedrock_name(id).and_then(Self::from_level)
    }
    /// The canonical `namespace:path` spelling of `id` for comparison
    /// against the registry, without interning: a lookup may name
    /// unbounded text, and interning it would leak it for the process
    /// lifetime. Only a valid identifier canonicalises (a missing or
    /// empty namespace defaults to `minecraft`, via the core single
    /// owner `Identifier::borrowed_parse_parts` — no charset copy
    /// here); an invalid id keeps its own spelling and so matches
    /// nothing registered, since registration validates (see
    /// `Self::canonical_registered`). Defaulting the namespace of
    /// invalid text too merged different invalid keys an `Extra` can
    /// hold directly (`BAD!` into `minecraft:BAD!`, `::sky` into
    /// `minecraft::sky`), so Eq/Hash/Ord called them one dimension.
    /// The empty id is the one exception that still meets its
    /// trailing-separator spelling: `""` is a valid identifier with
    /// an empty path and canonicalises to `minecraft:`, which
    /// `minecraft:` itself is kept as, while a lone `:` is refused
    /// and stays distinct from both.
    fn canonical_lookup(id: &str) -> std::borrow::Cow<'_, str> {
        match horizon_core::identifier::Identifier::borrowed_parse_parts(id) {
            // Already canonical (`namespace:path` exactly as
            // written): length equality alone proves an explicit
            // namespace, as a defaulted one is shorter than
            // `minecraft:path` by the default namespace's length.
            Some((namespace, path)) if id.len() == namespace.len() + 1 + path.len() => {
                id.into()
            }
            Some((namespace, path)) => {
                // Build at exact capacity: `format!` routed this
                // through the fmt machinery (and could grow the
                // buffer past the one allocation the canonical
                // spelling needs) on every bare/empty-namespace
                // `key`/`id`/`bedrock_id` call, although both
                // parts' lengths are already known here.
                let mut canonical =
                    String::with_capacity(namespace.len() + 1 + path.len());
                canonical.push_str(namespace);
                canonical.push(':');
                canonical.push_str(path);
                canonical.into()
            }
            None => id.into(),
        }
    }
    /// The canonical key for a held `Extra` key that reached
    /// [`Self::key`]'s canonicalise tail: [`Self::canonical_lookup`]
    /// of its id, interned when that builds the canonical spelling,
    /// the held key itself when it borrows (an explicit shadow or
    /// invalid text keeping its identity). A repeat ask on this
    /// thread answers from [`LAST_CANONICAL`] instead of rebuilding
    /// the canonical string and re-taking the intern table's read
    /// lock and hash (or rescanning invalid text to borrow it
    /// again); a hit on the second entry promotes it, so a pair
    /// being asked alternately is checked most-recent first.
    /// `try_with`, not `with`: a `key` call running in another
    /// thread-local's destructor must still answer, just uncached,
    /// not panic on a destroyed cache. The canonicalisation itself
    /// runs outside the cache access, so interning never re-enters
    /// it. `held_id` is the caller's one resolution of `held.id()`:
    /// [`Self::key`] already resolved it for its gate and
    /// classifications, so resolving it again here on a cache miss
    /// only repeated that work.
    fn canonical_key(
        held: mod_api::DimensionKey,
        held_id: &'static str,
    ) -> mod_api::DimensionKey {
        if let Ok(Some(canonical)) = LAST_CANONICAL.try_with(|last| {
            let cached = last.get();
            for (index, entry) in cached.into_iter().enumerate() {
                let Some((cached_held, canonical)) = entry else {
                    continue;
                };
                if cached_held == held {
                    if index == 1 {
                        last.set([entry, cached[0]]);
                    }
                    return Some(canonical);
                }
            }
            None
        }) {
            return canonical;
        }
        let canonical = match Self::canonical_lookup(held_id) {
            std::borrow::Cow::Borrowed(_) => held,
            std::borrow::Cow::Owned(canonical) => {
                mod_api::__private::dimension_key(&canonical)
            }
        };
        let _ = LAST_CANONICAL.try_with(|last| {
            let [front, _] = last.get();
            if front.map(|(cached_held, _)| cached_held) != Some(held) {
                last.set([Some((held, canonical)), front]);
            }
        });
        canonical
    }
    /// The canonical id to register for `id`, validated and interned
    /// by the core single owner; `None` for an id `LevelKey::parse`
    /// refuses, which must never enter the registry (it would read
    /// back as a dimension whose `level()` silently folds to the
    /// Overworld while `bedrock_id()` says `None`). Registration
    /// sources are bounded (a world's or a remote server's dimension
    /// list), so interning here is the bounded case `parse` allows.
    #[cfg(test)]
    fn canonical_registered(id: &str) -> Option<&'static str> {
        horizon_core::LevelKey::parse(id).ok().map(|key| key.id())
    }
    /// [`Self::from_id`] of an interned level name (a player's `Guest::dimension`): vanilla's three by
    /// their fixed ids, without comparing text; any other name as `from_id` finds it.
    #[cfg(test)]
    fn from_name(name: horizon_core::LevelName) -> Self {
        match name.vanilla_index() {
            Some(0) => Self::Overworld,
            Some(1) => Self::Nether,
            Some(2) => Self::End,
            _ => Self::from_id(name.as_str()),
        }
    }
    /// `Level.getSeaLevel` of the level: the sea level its noise settings give a mod's level, else
    /// the built-in level's.
    #[cfg(test)]
    fn sea_level(self) -> i32 {
        // A true extra keeps its own identity: an alias-named
        // extra (`Extra` holding `minecraft:nether`) is that
        // custom level, not the Nether the same text resolves to
        // in [`Self::from_id`], so it answers its registered sea
        // level or the default — never the Nether's 32.
        if let Self::Extra(key) = self {
            // `self.id()` is canonical (see `key`): an unregistered
            // Bedrock-alias key (`minecraft:nether`) names the
            // vanilla level there, so it must not take this
            // true-extra branch and answer the default 63.
            if !Self::is_vanilla(key.id()) && !Self::is_vanilla(self.id()) {
                return match Self::extra(key.id()) {
                    Some(_) => horizon_core::LevelKey::parse(self.id())
                        .map_or(63, horizon_world::level::sea_level_of),
                    None => 63,
                };
            }
        }
        Self::sea_level_of_id(self.id())
    }
    /// [`Self::sea_level`] of the level `id` names.
    #[cfg(test)]
    fn sea_level_of_id(id: &str) -> i32 {
        // Only a dimension this world has may reach `LevelKey::parse`:
        // it interns (leaks) every distinct id for the process
        // lifetime, and a lookup may name unbounded text (see
        // [`Self::canonical_lookup`]). An unknown id has no noise
        // settings here, so it answers the default sea level without
        // interning anything. The resolved dimension's canonical
        // id is parsed, not the lookup text: the Bedrock alias
        // `nether` answers the Nether's sea level, not the custom
        // level `minecraft:nether` the raw text would intern.
        match Self::resolve_id(id) {
            Some(dim) => horizon_core::LevelKey::parse(dim.id())
                .map_or(63, horizon_world::level::sea_level_of),
            None => 63,
        }
    }
    /// The open world's dimension `id` past vanilla's three.
    fn extra(id: &str) -> Option<Self> {
        if EXTRA_COUNT.load(std::sync::atomic::Ordering::Acquire) == 0 {
            return None;
        }
        // Compare by canonical parts, not by a built canonical
        // string: `canonical_lookup` allocated `minecraft:sky`
        // for every bare/empty-namespace lookup (`sky`, `:sky`,
        // the alias shadow check in `key`) only to compare it
        // against the registry and drop it. The core owner
        // already answers the canonical `(namespace, path)`
        // borrowed, and a registered id is that pair joined by
        // its one `:` (registration validates, see
        // `canonical_registered`), so comparing parts answers
        // exactly the string comparison, with no allocation. An
        // invalid lookup has no parts, and the empty id's path
        // is empty: registration validates through
        // `LevelKey::parse`, which refuses both, so neither can
        // match a registered spelling — answer before taking
        // the registry read lock (or scanning the table)
        // instead of waiting on a held writer to learn that, as
        // the empty registry already answers above. A length
        // mismatch likewise refuses a registered spelling
        // first: equal parts join to exactly
        // `namespace.len() + 1 + path.len()`. At that length the
        // registered `:` can only sit at `namespace.len()`, so
        // that one byte — checked before either part — refuses
        // a same-length spelling whose namespace is longer or
        // shorter, instead of `split_once(':')` scanning the
        // registered namespace for its colon and the part
        // comparison then scanning that namespace again.
        let (namespace, path) =
            horizon_core::identifier::Identifier::borrowed_parse_parts(id)
                .filter(|(_, path)| !path.is_empty())?;
        let extra = EXTRA_DIMS.read().unwrap_or_else(|e| e.into_inner());
        let key = extra.iter().find(|key| {
            let Some(registered) = mod_api::__private::dimension_id(**key) else {
                return false;
            };
            // The length equality is checked first and `path`
            // is non-empty above, so `namespace.len()` is in
            // bounds for the colon byte when it is read.
            let registered = registered.as_bytes();
            registered.len() == namespace.len() + 1 + path.len()
                && registered[namespace.len()] == b':'
                && &registered[..namespace.len()] == namespace.as_bytes()
                && &registered[namespace.len() + 1..] == path.as_bytes()
        })?;
        Some(Self::Extra(*key))
    }
    /// The one mutation path for the extra registry: mutate the
    /// table under its write lock, then publish the mirrored
    /// count (see [`EXTRA_COUNT`]) before the lock drops, so the
    /// count can never lag a completed registration. A new
    /// mutator that writes `EXTRA_DIMS` directly would leave the
    /// count at zero and `Self::extra` answering `None` for a
    /// registered extra.
    #[cfg(test)]
    fn mutate_extras<R>(
        mutate: impl FnOnce(&mut Vec<mod_api::DimensionKey>) -> R,
    ) -> R {
        let mut extra = EXTRA_DIMS.write().unwrap_or_else(|e| e.into_inner());
        let result = mutate(&mut extra);
        EXTRA_COUNT.store(extra.len(), std::sync::atomic::Ordering::Release);
        result
    }
    /// Whether `id` is a canonical vanilla level id (bare and
    /// empty-namespace spellings included), delegated to the core
    /// single owner so no spelling table is restated here. The
    /// Bedrock short aliases are not vanilla level ids:
    /// `minecraft:nether` may still register as an extra.
    fn is_vanilla(id: &str) -> bool {
        horizon_core::LevelKey::builtin(id).is_some()
    }
    /// Whether the open world has the dimension `id` — a vanilla
    /// level, a registered extra, or a Bedrock short alias naming
    /// a vanilla level ([`Self::resolve_id`]).
    #[cfg(test)]
    fn exists(id: &str) -> bool {
        Self::resolve_id(id).is_some()
    }
    /// The open world's dimensions, in the order its server ticks them.
    #[cfg(test)]
    fn all() -> Vec<Self> {
        let extra = EXTRA_DIMS.read().unwrap_or_else(|e| e.into_inner());
        [Self::Overworld, Self::Nether, Self::End]
            .into_iter()
            .chain(extra.iter().copied().map(Self::Extra))
            .collect()
    }
    /// The dimensions past vanilla's three of the world being opened. A vanilla id is skipped:
    /// it already has its own variant, and listing it here would make [`Self::all`] name its level twice.
    #[cfg(test)]
    fn set_extra<'a>(ids: impl Iterator<Item = &'a str>) {
        // Dedupe as well as skip vanilla: a repeated id would make
        // [`Self::all`] name its level twice, same as a vanilla id would.
        let mut extra: Vec<mod_api::DimensionKey> = Vec::new();
        // Canonicalize before the vanilla skip and the dedupe: a bare
        // `the_nether` is the Nether (registering it would name that
        // level twice in `all`), `sky` and `minecraft:sky` are one
        // dimension, and an invalid id registers nothing.
        for id in ids
            .filter_map(Self::canonical_registered)
            .filter(|id| !Self::is_vanilla(id))
        {
            let key = mod_api::__private::dimension_key(id);
            if !extra.contains(&key) {
                extra.push(key);
            }
        }
        Self::mutate_extras(|registry| *registry = extra);
    }
    /// Adds the dimension `id` a remote server sent, which no local world told of, so that
    /// [`Self::from_id`] finds it.
    #[cfg(test)]
    fn add_extra(id: &str) {
        let Some(id) = Self::canonical_registered(id) else {
            return;
        };
        if Self::is_vanilla(id) {
            return;
        }
        // Check-and-push under one write lock: separate read/write
        // locks let two callers both pass the check and duplicate `id`.
        Self::mutate_extras(|extra| {
            if !extra
                .iter()
                .any(|key| mod_api::__private::dimension_id(*key) == Some(id))
            {
                extra.push(mod_api::__private::dimension_key(id));
            }
        });
    }
    /// The Bedrock dimension id (0 overworld, 1 nether, 2 end) the wire
    /// and `src/`'s `DIM_*` constants use, from the core single owner
    /// (`horizon_core::dimension::Dimension::bedrock_id`) so no numeric
    /// table is duplicated here. A true extra dimension has no Bedrock
    /// id: `None`, never a guessed overworld. `Extra` is a public
    /// variant, so it can hold a vanilla key directly; that names the
    /// vanilla level (as [`Self::id`]/[`Self::level`] already say) and
    /// canonicalizes to its Bedrock id instead of contradicting them.
    #[must_use]
    pub fn bedrock_id(self) -> Option<i32> {
        match self {
            // Canonical key, not the raw key, read once: an
            // unregistered Bedrock-alias key canonicalizes to the
            // vanilla level in `key()` and has its Bedrock id,
            // while a registered alias-named extra, a true extra
            // and an invalid key keep `None` — none of their
            // canonical keys is a vanilla constant. `key()` has
            // already done the vanilla/alias classification, so
            // reclassifying its canonical id through
            // `LevelKey::builtin` + `Dimension::of_level` (and
            // `bedrock_id`'s own canonical fold of that result)
            // only repeated that work: a prefix strip and level
            // scan, then two key-identity chains. Length-first
            // equality against the three vanilla key constants
            // answers the same question — a canonical key equals
            // a constant exactly when its id is that built-in's,
            // which is the only spelling `builtin` could still
            // accept after canonicalisation — and the numeric id
            // still comes from the core single owner.
            Self::Extra(_) => {
                let key = self.key();
                if key == mod_api::DimensionKey::OVERWORLD {
                    horizon_core::dimension::Dimension::Overworld.bedrock_id()
                } else if key == mod_api::DimensionKey::NETHER {
                    horizon_core::dimension::Dimension::Nether.bedrock_id()
                } else if key == mod_api::DimensionKey::END {
                    horizon_core::dimension::Dimension::End.bedrock_id()
                } else {
                    None
                }
            }
            _ => self.level().bedrock_id(),
        }
    }
    /// The dimension of a Bedrock dimension id (0/1/2); any other id is
    /// `None`, never a guessed overworld.
    #[must_use]
    pub fn from_bedrock_id(id: i32) -> Option<Self> {
        // Match the core answer's variant directly instead of
        // routing it through `Self::from_level`, whose
        // `canonical()` re-fold exists for a `Custom` holding a
        // built-in key: a Bedrock id names a vanilla level or
        // nothing, so that fold only re-matched a variant
        // already known vanilla on this production path. A
        // `Custom` answer still delegates to `from_level`
        // unchanged, so no input answers differently if the
        // core owner ever returns one here.
        match horizon_core::dimension::Dimension::from_bedrock_id(id)? {
            horizon_core::dimension::Dimension::Overworld => Some(Self::Overworld),
            horizon_core::dimension::Dimension::Nether => Some(Self::Nether),
            horizon_core::dimension::Dimension::End => Some(Self::End),
            custom @ horizon_core::dimension::Dimension::Custom(_) => {
                Self::from_level(custom)
            }
        }
    }
    /// The dimension as mods' level handles name it. Canonical: an
    /// `Extra` key interned from a bare/empty-namespace spelling
    /// (`the_nether`, `:sky`) answers the same key as the canonical
    /// spelling, so Eq/Hash (by `key`) and plugin payloads built
    /// from `key().id()` never see two handles for one level. Only
    /// that spelling interns its canonical form — bounded by the
    /// already-interned key it came from, and only on this thread's
    /// first such ask (`Self::canonical_key` caches the repeat); a
    /// canonical key is returned as-is with no table lookup.
    #[must_use]
    pub fn key(self) -> mod_api::DimensionKey {
        match self {
            Self::Overworld => mod_api::DimensionKey::OVERWORLD,
            Self::Nether => mod_api::DimensionKey::NETHER,
            Self::End => mod_api::DimensionKey::END,
            Self::Extra(key) => {
                // A vanilla key constant held directly is already
                // canonical: return it without the first-byte gate,
                // the namespace split and the core vanilla/alias
                // classifications below, which would only hand the
                // same constant back. That is the canonical form of
                // a vanilla dimension key, so `key`/`id` on it (and
                // `level`/`bedrock_id`, which classify through
                // `key`) skip that work; every other key pays three
                // length-first equality checks (a same-length
                // near-miss pays one memcmp) before the unchanged
                // path below. No registry consult is skipped: a
                // vanilla constant is never a registered extra or
                // an alias shadow (registration refuses vanilla
                // ids, and production cannot register at all), so
                // its answer cannot depend on the registry.
                if key == mod_api::DimensionKey::OVERWORLD
                    || key == mod_api::DimensionKey::NETHER
                    || key == mod_api::DimensionKey::END
                {
                    return key;
                }
                // Resolve the held id once and reuse it for the
                // gate, the namespace split, both classifications,
                // the alias shadow check, the tail's colon search
                // and `canonical_key`: each of those used to call
                // `key.id()` again (four resolutions for a
                // default-namespace extra, six for a shadowed
                // alias on a cache miss), although the answer
                // cannot change within this call. The vanilla
                // constant return above still resolves nothing.
                let held_id = key.id();
                // First-byte gate for both classifications below:
                // every spelling `LevelKey::builtin` or
                // `Dimension::from_bedrock_name` accepts is a
                // vanilla path or a Bedrock alias path, bare or
                // behind the default/empty namespace, so its first
                // byte is one of the bytes derived here from those
                // owners (no spelling table restated: the default
                // namespace's first byte, the empty namespace's
                // `:`, each vanilla path's first byte past that
                // namespace in its key, and each alias path's
                // first byte from its server name). An id starting
                // with any other byte — a foreign-namespace extra
                // (`custom:sky`), a bare extra (`sky`), invalid
                // text — can classify as neither, so it skips both
                // owners' prefix strips and path scans and goes
                // straight to the explicit-namespace/canonicalise
                // tail below, which answers it exactly as before.
                // A new accepted spelling in either core owner
                // whose first byte is not derived here must extend
                // this gate in the same change, or that spelling
                // would be refused here; the regression test pins
                // the accepted first bytes against both owners.
                const CLASSIFIABLE_FIRST: [u8; 7] = [
                    horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                        .as_bytes()[0],
                    b':',
                    horizon_core::LevelKey::OVERWORLD.id().as_bytes()
                        [horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            .len()
                            + 1],
                    horizon_core::LevelKey::NETHER.id().as_bytes()
                        [horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            .len()
                            + 1],
                    horizon_core::LevelKey::END.id().as_bytes()
                        [horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            .len()
                            + 1],
                    horizon_core::dimension::Dimension::Nether
                        .bedrock_server_name_or_overworld()
                        .as_bytes()[0],
                    horizon_core::dimension::Dimension::End
                        .bedrock_server_name_or_overworld()
                        .as_bytes()[0],
                ];
                let classifiable = held_id
                    .as_bytes()
                    .first()
                    .is_some_and(|first| CLASSIFIABLE_FIRST.contains(first));
                // An explicit foreign namespace can classify as
                // neither vanilla nor a Bedrock alias — both core
                // owners accept only the default namespace, an
                // empty namespace, or a bare path (see
                // `resolve_id`) — and it is already its canonical
                // spelling when valid and keeps its own identity
                // when invalid, exactly what the explicit-namespace
                // tail below answers. Returning the held key here
                // skips both owners' prefix strips and path scans
                // (and the tail's colon search) for a foreign
                // namespace whose first byte the gate above would
                // otherwise let through (`test:the_end`,
                // `nature:nether`, `mod:sky`) — the registered
                // form of a data-pack/mod extra, on every
                // `key`/`id`/`bedrock_id` call. Only a classifiable
                // first byte pays the colon search: a
                // non-classifiable id already skips both owners
                // and reaches the same tail. A default-namespace,
                // empty-namespace or bare spelling still goes
                // through both classifications (and the alias
                // shadow check) below — but on its path alone,
                // which the split already proved: both owners
                // strip exactly that namespace prefix (or none,
                // bare) and then match the path, so handing them
                // the whole id only re-paid their prefix strips
                // (two `minecraft` memcmps for `minecraft:sky`).
                // The path is a candidate only at a length one
                // accepted path has (derived below from the same
                // owners, no spelling table restated) and with no
                // second `:` in it: at any other length, or with
                // one (`minecraft:minecraft:the_end`,
                // `:minecraft:the_end`), neither owner can match
                // the remainder it would strip to, so both calls
                // are skipped instead of run only to miss — and
                // the colon scan that proves that runs only at a
                // candidate length, never over a long path. A new
                // accepted spelling in either owner must extend
                // the length set in the same change, as with the
                // first-byte gate above. Remember what the split
                // proved for the tail: an explicit namespace
                // answers the held key, a bare spelling (no colon
                // at all) and an empty namespace whose candidate
                // path held no second colon canonicalise, and an
                // empty namespace with one keeps its identity —
                // none of them rescans for a colon the split (or
                // the candidate scan) already settled.
                const CLASSIFIABLE_PATH_LENS: [usize; 5] = [
                    horizon_core::dimension::Dimension::End
                        .bedrock_server_name_or_overworld()
                        .len(),
                    horizon_core::dimension::Dimension::Nether
                        .bedrock_server_name_or_overworld()
                        .len(),
                    horizon_core::LevelKey::END.id().len()
                        - horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            .len()
                        - 1,
                    horizon_core::LevelKey::OVERWORLD.id().len()
                        - horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            .len()
                        - 1,
                    horizon_core::LevelKey::NETHER.id().len()
                        - horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            .len()
                        - 1,
                ];
                let mut explicit_namespace = false;
                let mut identity_tail = false;
                let mut canonicalise_tail = false;
                let mut candidate: Option<&str> = None;
                if classifiable {
                    match held_id.split_once(':') {
                        Some((namespace, path)) => {
                            explicit_namespace = !namespace.is_empty();
                            if explicit_namespace
                                && namespace
                                    != horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
                            {
                                return key;
                            }
                            if CLASSIFIABLE_PATH_LENS.contains(&path.len()) {
                                if path.contains(':') {
                                    identity_tail = !explicit_namespace;
                                } else {
                                    canonicalise_tail = !explicit_namespace;
                                    candidate = Some(path);
                                }
                            }
                        }
                        None => {
                            canonicalise_tail = true;
                            if CLASSIFIABLE_PATH_LENS.contains(&held_id.len()) {
                                candidate = Some(held_id);
                            }
                        }
                    }
                }
                // Vanilla classification (bare/empty-namespace
                // spellings included) delegates to the core single
                // owner, on the candidate path above; no vanilla
                // spelling table is restated here.
                if let Some(candidate) = candidate {
                    if let Some(level) = horizon_core::LevelKey::builtin(candidate) {
                        return if level == horizon_core::LevelKey::OVERWORLD {
                            mod_api::DimensionKey::OVERWORLD
                        } else if level == horizon_core::LevelKey::NETHER {
                            mod_api::DimensionKey::NETHER
                        } else {
                            mod_api::DimensionKey::END
                        };
                    }
                }
                // A Bedrock short alias (`nether`/`minecraft:nether`/
                // `:end`) held directly as an `Extra` key names the
                // vanilla level exactly as `from_id` resolves that
                // text — unless a registered extra shadows the
                // alias, which is then that custom level. Without
                // this, the production key surface disagreed with
                // the text surface: `Extra(minecraft:nether)` had
                // no Bedrock id and an overworld-folding `level()`
                // while `from_id("minecraft:nether")` is the
                // Nether (id 1). Alias classification delegates to
                // the core owner; vanilla spellings returned above,
                // so a remaining hit is an alias, and a foreign
                // namespace (`custom:nether`) matches nothing.
                // Alias check first: a true extra never takes the
                // registry lock on this production path. The
                // candidate path decides the alias exactly as the
                // raw spelling did — `from_bedrock_name` strips
                // the namespace prefix the split already removed
                // and matches that path — so checking it lets the
                // explicit-namespace form below skip
                // canonicalisation entirely. The shadow check
                // likewise takes the raw spelling: `extra` answers
                // the empty registry from the mirrored count and
                // otherwise compares canonical parts, so a bare
                // alias (`nether`, `:end`) no longer builds its
                // canonical string (`minecraft:nether`) on every
                // `key`/`id`/`bedrock_id` call only to learn that
                // nothing shadows it — always the case in
                // production. That string is built only when a
                // shadow is actually registered, where the return
                // below needs it to name that extra canonically —
                // and only on this thread's first such ask, as
                // `canonical_key` caches it past the shadow check
                // above, so the cached shadow can never outlive
                // the registration that justified it.
                return match candidate
                    .and_then(horizon_core::dimension::Dimension::from_bedrock_name)
                {
                    Some(level) => {
                        if Self::extra(held_id).is_none() {
                            return match level {
                                horizon_core::dimension::Dimension::Overworld => {
                                    mod_api::DimensionKey::OVERWORLD
                                }
                                horizon_core::dimension::Dimension::Nether => {
                                    mod_api::DimensionKey::NETHER
                                }
                                horizon_core::dimension::Dimension::End => {
                                    mod_api::DimensionKey::END
                                }
                                // `from_bedrock_name` answers only
                                // vanilla levels; a custom level keeps
                                // the held key rather than guessing.
                                horizon_core::dimension::Dimension::Custom(_) => key,
                            };
                        }
                        Self::canonical_key(key, held_id)
                    }
                    // An explicit namespace (a `:` past the first
                    // byte) is already its canonical spelling, or
                    // invalid text that keeps its own identity:
                    // either way `canonical_lookup` answers the id
                    // itself, after validating every byte of it.
                    // That is the registered/canonical extra form,
                    // so return the held key after the first-colon
                    // search (which stops at the separator) instead
                    // of rescanning the whole path's charset on
                    // every `key`/`id`/`bedrock_id` call. When the
                    // classifiable split above already proved the
                    // explicit namespace, an identity empty
                    // namespace, or a canonicalising bare/empty
                    // spelling, reuse that proof instead of
                    // scanning again for a colon; the byte search
                    // below remains only for a non-classifiable id
                    // and for an empty namespace past candidate
                    // length, where a second colon is what makes
                    // the text keep its own identity.
                    None if explicit_namespace || identity_tail => key,
                    None if canonicalise_tail => {
                        Self::canonical_key(key, held_id)
                    }
                    None if held_id
                        .as_bytes()
                        .get(1..)
                        .is_some_and(|rest| rest.contains(&b':')) =>
                    {
                        key
                    }
                    None => Self::canonical_key(key, held_id),
                }
            }
        }
    }
    /// The level's shape in a world of vanilla's dimension types. Keyed
    /// off the canonical level, so an `Extra` holding a vanilla key
    /// gets that level's shape; a true extra falls back to overworld
    /// shape, the only vanilla-type default available here.
    #[cfg(test)]
    fn shape(self) -> horizon_client::save::LevelShape {
        use horizon_client::save::LevelShape;
        use horizon_core::dimension::Dimension as LevelDimension;
        match self.level() {
            LevelDimension::Nether => LevelShape::NETHER,
            LevelDimension::End => LevelShape::END,
            LevelDimension::Overworld | LevelDimension::Custom(_) => LevelShape::OVERWORLD,
        }
    }
    /// The level the world has for `level`; None for a `Custom` level it lacks.
    fn from_level(level: horizon_core::dimension::Dimension) -> Option<Self> {
        use horizon_core::dimension::Dimension as LevelDimension;
        // Fold through the core single owner first: `Custom` is
        // public, so it can hold a built-in key, and matching the
        // raw variant would send that built-in down the registry
        // path below. A true custom level resolves in the one
        // registry lookup `extra` makes — the old
        // `exists(..).then(|| from_id(..))` pair re-looked it up,
        // so a level removed between the two answered
        // `Some(Overworld)` (from_id's fallback) for a custom
        // level this world lacks, instead of `None`.
        Some(match level.canonical() {
            LevelDimension::Overworld => Self::Overworld,
            LevelDimension::Nether => Self::Nether,
            LevelDimension::End => Self::End,
            LevelDimension::Custom(key) => Self::extra(key.id())?,
        })
    }
    /// Drops the dimension `id` that [`Self::add_extra`] added: its level is closed, or a remote
    /// server's level that its client left.
    #[cfg(test)]
    fn remove_extra(id: &str) {
        let canonical = Self::canonical_lookup(id);
        Self::mutate_extras(|extra| {
            extra.retain(|key| {
                mod_api::__private::dimension_id(*key) != Some(canonical.as_ref())
            });
        });
    }
    /// For tests: the extra dimensions now, to put back with [`Self::restore_extras`].
    #[cfg(test)]
    fn snapshot_extras() -> ExtraDimsSnapshot {
        ExtraDimsSnapshot(EXTRA_DIMS.read().unwrap_or_else(|e| e.into_inner()).clone())
    }
    /// For tests: puts back the extra dimensions [`Self::snapshot_extras`] saw.
    #[cfg(test)]
    fn restore_extras(snapshot: ExtraDimsSnapshot) {
        Self::mutate_extras(|extra| *extra = snapshot.0);
    }
    /// For tests: holds the table of extra dimensions for writing until the result drops.
    #[cfg(test)]
    fn hold_extras() -> ExtraDimsHeld {
        ExtraDimsHeld(EXTRA_DIMS.write().unwrap_or_else(|e| e.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::Dim;

    /// The extra registry is process-global, so the tests that
    /// mutate it serialise on this lock: their empty-registry and
    /// alias-shadow phases are only deterministic while no other
    /// mutating test is mid-phase. The remaining tests assert
    /// nothing registry-dependent (or block on the registry lock
    /// and read the restored table), so they need no lock.
    static REGISTRY_MUTATION_LOCK: std::sync::Mutex<()> =
        std::sync::Mutex::new(());

    #[test]
    fn a_level_name_resolves_as_its_text_does() {
        for id in [
            "minecraft:overworld",
            "minecraft:the_nether",
            "minecraft:the_end",
            "test:unknown",
            "",
        ] {
            let name = horizon_core::LevelName::new(id);
            assert_eq!(Dim::from_name(name), Dim::from_id(id), "{id:?}");
        }
    }

    #[test]
    fn bare_and_invalid_ids_register_canonically_or_not_at_all() {
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        // A bare vanilla spelling is that vanilla level, never an
        // extra naming it twice; `sky`/`minecraft:sky` are one extra;
        // invalid ids register nothing.
        Dim::set_extra(
            ["the_nether", "sky", "minecraft:sky", "..:bad", ""].into_iter(),
        );
        let all = Dim::all();
        assert_eq!(all.len(), 4, "{all:?}");
        assert_eq!(all[3].id(), "minecraft:sky");
        assert_eq!(Dim::from_id("the_nether"), Dim::Nether);
        assert_eq!(Dim::from_id("sky"), Dim::from_id("minecraft:sky"));
        assert!(Dim::exists("sky") && Dim::exists(":the_end"));
        assert!(!Dim::exists("..:bad"));
        Dim::add_extra("the_end");
        assert_eq!(Dim::all().len(), 4);
        Dim::remove_extra("sky");
        assert_eq!(Dim::all().len(), 3);
        // Bedrock short aliases name the vanilla levels on the
        // text surface (the plugin `GlobalPos` inverse reads
        // `minecraft:nether`/`minecraft:end` back through
        // `from_id`), with their Bedrock ids and sea levels —
        // not an unknown id folding to the Overworld. A foreign
        // namespace sharing the alias path names nothing.
        for (alias, dim, bedrock_id, sea_level) in [
            ("nether", Dim::Nether, 1, 32),
            ("minecraft:nether", Dim::Nether, 1, 32),
            (":nether", Dim::Nether, 1, 32),
            ("end", Dim::End, 2, 0),
            ("minecraft:end", Dim::End, 2, 0),
            (":end", Dim::End, 2, 0),
        ] {
            assert_eq!(Dim::from_id(alias), dim, "{alias:?}");
            assert_eq!(Dim::from_id(alias).bedrock_id(), Some(bedrock_id));
            assert!(Dim::exists(alias), "{alias:?}");
            assert_eq!(Dim::sea_level_of_id(alias), sea_level, "{alias:?}");
            assert!(!Dim::is_vanilla(alias), "{alias:?}");
        }
        assert!(!Dim::exists("custom:nether"));
        assert_eq!(Dim::from_id("custom:nether"), Dim::Overworld);
        // The same alias held directly as an `Extra` key (the
        // `bedrock_id_from_dimension_key` /
        // `horizon_dimension_from_key` wrappers in src/plugins.rs,
        // today called only from that file's tests)
        // canonicalizes to the vanilla level while unregistered,
        // agreeing with `from_id` above instead of answering no
        // Bedrock id / an overworld-folding level.
        for (alias_key, dim, bedrock_id, sea_level) in [
            ("overworld", Dim::Overworld, 0, 63),
            ("nether", Dim::Nether, 1, 32),
            ("minecraft:nether", Dim::Nether, 1, 32),
            ("end", Dim::End, 2, 0),
            (":end", Dim::End, 2, 0),
        ] {
            let held = Dim::Extra(mod_api::__private::dimension_key(alias_key));
            assert_eq!(held, dim, "{alias_key:?}");
            assert_eq!(held.id(), dim.id(), "{alias_key:?}");
            assert_eq!(held.key(), dim.key(), "{alias_key:?}");
            assert_eq!(held.bedrock_id(), Some(bedrock_id), "{alias_key:?}");
            assert_eq!(held.level(), dim.level(), "{alias_key:?}");
            assert_eq!(held.sea_level(), sea_level, "{alias_key:?}");
        }
        // A registered extra shadows the alias it is named by:
        // `minecraft:nether` as a data-pack dimension is that
        // extra (no Bedrock id, default sea level), and an
        // `Extra` value holding the alias key keeps that custom
        // identity even where the text surface resolves the alias.
        Dim::set_extra(["minecraft:nether"].into_iter());
        let shadow = Dim::from_id("nether");
        assert_ne!(shadow, Dim::Nether);
        assert_eq!(shadow.id(), "minecraft:nether");
        assert_eq!(shadow.bedrock_id(), None);
        assert_eq!(shadow.sea_level(), 63);
        assert_eq!(Dim::sea_level_of_id("nether"), 63);
        let held_shadow =
            Dim::Extra(mod_api::__private::dimension_key("minecraft:nether"));
        assert_ne!(held_shadow, Dim::Nether);
        assert_eq!(held_shadow.id(), "minecraft:nether");
        assert_eq!(held_shadow.bedrock_id(), None);
        assert_eq!(held_shadow.sea_level(), 63);
        Dim::restore_extras(snapshot);
    }

    #[test]
    fn extra_holding_a_vanilla_key_canonicalizes() {
        // `Extra` is public: a vanilla key in it names the vanilla
        // level everywhere, not a Bedrock-less extra with overworld shape.
        let dim = Dim::Extra(mod_api::DimensionKey::NETHER);
        assert_eq!(dim.id(), "minecraft:the_nether");
        // Eq/Hash are by key, so the same level is one dimension in a
        // set whichever variant names it; a true extra stays distinct.
        assert_eq!(dim, Dim::Nether);
        assert_eq!(Dim::Extra(mod_api::DimensionKey::OVERWORLD), Dim::Overworld);
        assert_eq!(Dim::Extra(mod_api::DimensionKey::END), Dim::End);
        assert_ne!(dim, Dim::Overworld);
        let set: std::collections::HashSet<Dim> =
            [dim, Dim::Nether, Dim::Overworld].into_iter().collect();
        assert_eq!(set.len(), 2, "{set:?}");
        assert!(set.contains(&Dim::Extra(mod_api::DimensionKey::NETHER)));
        assert_eq!(dim.bedrock_id(), Some(1));
        assert_eq!(Dim::from_bedrock_id(1), Some(Dim::Nether));
        let (shape, nether) = (dim.shape(), Dim::Nether.shape());
        assert_eq!(
            (shape.min_y, shape.height, shape.has_ceiling),
            (nether.min_y, nether.height, nether.has_ceiling)
        );
        // A key interned from a bare/empty-namespace spelling is the
        // same dimension as its canonical spelling everywhere:
        // Eq/Hash, `id`, `key`, and the Bedrock id.
        let bare = Dim::Extra(mod_api::__private::dimension_key("the_nether"));
        assert_eq!(bare, Dim::Nether);
        assert_eq!(bare.id(), "minecraft:the_nether");
        assert_eq!(bare.key(), mod_api::DimensionKey::NETHER);
        assert_eq!(bare.bedrock_id(), Some(1));
        let bare_extra = Dim::Extra(mod_api::__private::dimension_key(":sky"));
        let canonical_extra =
            Dim::Extra(mod_api::__private::dimension_key("minecraft:sky"));
        assert_eq!(bare_extra, canonical_extra);
        assert_eq!(bare_extra.id(), "minecraft:sky");
        assert_eq!(bare_extra.key(), canonical_extra.key());
        assert_eq!(bare_extra.bedrock_id(), None);
        let set: std::collections::HashSet<Dim> =
            [bare, Dim::Nether, bare_extra, canonical_extra]
                .into_iter()
                .collect();
        assert_eq!(set.len(), 2, "{set:?}");
        // Debug and Ord follow the same canonical identity: the
        // bare vanilla key names and sorts as the Nether, and a
        // BTreeSet dedupes it against the variant while keeping
        // vanilla in Bedrock tick order before any extra.
        assert_eq!(format!("{bare:?}"), "Nether");
        assert_eq!(bare.cmp(&Dim::Nether), std::cmp::Ordering::Equal);
        let ordered: std::collections::BTreeSet<Dim> =
            [canonical_extra, Dim::End, bare, Dim::Overworld, bare_extra]
                .into_iter()
                .collect();
        assert_eq!(
            ordered.into_iter().collect::<Vec<_>>(),
            vec![Dim::Overworld, Dim::Nether, Dim::End, canonical_extra]
        );
    }

    #[test]
    fn bedrock_bridge_round_trips_and_never_guesses() {
        // The seam production callers use (see module docs:
        // `src/plugins.rs`, `src/dimensions.rs`): vanilla's three
        // round-trip through their Bedrock ids, anything else is
        // `None`, never a guessed overworld.
        for (dim, id) in [(Dim::Overworld, 0), (Dim::Nether, 1), (Dim::End, 2)] {
            assert_eq!(dim.bedrock_id(), Some(id));
            assert_eq!(Dim::from_bedrock_id(id), Some(dim));
            assert_eq!(Dim::from_level(dim.level()), Some(dim));
        }
        assert_eq!(Dim::from_bedrock_id(-1), None);
        assert_eq!(Dim::from_bedrock_id(3), None);
        // A custom level the open world does not have has no `Dim`.
        let absent = horizon_core::dimension::Dimension::of_level(
            horizon_core::LevelKey::parse("test:absent_dim").expect("valid level id"),
        );
        assert_eq!(Dim::from_level(absent), None);
        // `Custom` is public and can hold a built-in key directly:
        // that names the built-in level, resolved without the
        // extra registry (which never lists vanilla's three).
        use horizon_core::dimension::Dimension as LevelDimension;
        for (key, dim) in [
            (horizon_core::LevelKey::OVERWORLD, Dim::Overworld),
            (horizon_core::LevelKey::NETHER, Dim::Nether),
            (horizon_core::LevelKey::END, Dim::End),
        ] {
            assert_eq!(Dim::from_level(LevelDimension::Custom(key)), Some(dim));
        }
    }

    #[test]
    fn extra_holding_an_invalid_key_has_no_bedrock_id() {
        // Registration refuses invalid ids, but `Extra` is public:
        // such a key must not guess a Bedrock id or claim to exist,
        // even though `level()`/`shape()` fold to the Overworld.
        let dim = Dim::Extra(mod_api::__private::dimension_key("..:bad"));
        assert_eq!(dim.bedrock_id(), None);
        assert!(!Dim::exists("..:bad"));
        assert_eq!(dim.sea_level(), 63);
        assert_ne!(dim, Dim::Overworld);
        // Nor does it name or sort as the Overworld `level()` folds
        // to: identity (Eq/Debug/Ord) keeps it a distinct extra.
        assert_ne!(format!("{dim:?}"), "Overworld");
        assert!(dim > Dim::End);
    }

    #[test]
    fn extra_bedrock_id_follows_the_canonical_id() {
        // `bedrock_id` on an `Extra` classifies the one canonical
        // id `id()` answers: every vanilla spelling held directly
        // (full, bare, empty-namespace) has that level's Bedrock
        // id, and a true extra, a foreign namespace sharing a
        // vanilla path, an empty path and an invalid key have
        // none — never the Overworld `level()` folds the last
        // two to. Alias spellings (`minecraft:nether`) are left
        // to the registry-mutating test above: their answer
        // depends on whether a registered extra shadows them,
        // which this test must not race.
        for (key, bedrock_id) in [
            ("minecraft:overworld", Some(0)),
            ("overworld", Some(0)),
            (":overworld", Some(0)),
            ("minecraft:the_nether", Some(1)),
            ("the_nether", Some(1)),
            (":the_nether", Some(1)),
            ("minecraft:the_end", Some(2)),
            ("the_end", Some(2)),
            (":the_end", Some(2)),
            ("minecraft:sky", None),
            ("custom:the_nether", None),
            ("custom:nether", None),
            ("", None),
            ("minecraft:", None),
            ("..:bad", None),
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(key));
            assert_eq!(dim.bedrock_id(), bedrock_id, "{key:?}");
        }
    }

    #[test]
    fn extra_bedrock_id_is_exact_key_equality_not_length() {
        // `bedrock_id` on an `Extra` compares the canonical key
        // against the vanilla key constants instead of
        // reclassifying the canonical id: the constants
        // themselves answer their variant's Bedrock id, and a
        // near-miss id of exactly a vanilla id's length — the
        // case a length-only shortcut would wrongly accept —
        // is a true extra with no Bedrock id. No alias spelling
        // here, so nothing registry-dependent races the
        // mutating tests.
        for (key, dim) in [
            (mod_api::DimensionKey::OVERWORLD, Dim::Overworld),
            (mod_api::DimensionKey::NETHER, Dim::Nether),
            (mod_api::DimensionKey::END, Dim::End),
        ] {
            assert_eq!(Dim::Extra(key).bedrock_id(), dim.bedrock_id());
        }
        for (near_miss, dim) in [
            ("minecraft:overworle", Dim::Overworld),
            ("minecraft:the_nethee", Dim::Nether),
            ("minecraft:the_enx", Dim::End),
            ("overworle", Dim::Overworld),
        ] {
            let extra = Dim::Extra(mod_api::__private::dimension_key(near_miss));
            assert_eq!(extra.id().len(), dim.id().len(), "{near_miss:?}");
            assert_ne!(extra.id(), dim.id(), "{near_miss:?}");
            assert_eq!(extra.bedrock_id(), None, "{near_miss:?}");
        }
    }

    #[test]
    fn extra_level_answers_vanilla_constants_without_reparsing() {
        // `level()` on an `Extra` answers a canonical vanilla key
        // (constant, full, bare or empty-namespace spelling) as
        // that vanilla level directly, instead of re-parsing the
        // canonical id `key()` already classified. The shortcut
        // must not swallow a non-vanilla key: a true extra and a
        // foreign namespace sharing a vanilla path keep their
        // `Custom` level, and an invalid/empty key still folds
        // to the Overworld. No alias spelling here, so nothing
        // registry-dependent races the mutating tests (a
        // registered alias shadow's custom identity is pinned
        // there; its key is no vanilla constant, so it still
        // takes the parse branch above).
        for (key, dim) in [
            ("minecraft:overworld", Dim::Overworld),
            ("overworld", Dim::Overworld),
            (":overworld", Dim::Overworld),
            ("minecraft:the_nether", Dim::Nether),
            ("the_nether", Dim::Nether),
            (":the_nether", Dim::Nether),
            ("minecraft:the_end", Dim::End),
            ("the_end", Dim::End),
            (":the_end", Dim::End),
        ] {
            let extra = Dim::Extra(mod_api::__private::dimension_key(key));
            assert_eq!(extra.level(), dim.level(), "{key:?}");
            assert_eq!(extra.level().id(), dim.id(), "{key:?}");
        }
        for key in [
            mod_api::DimensionKey::OVERWORLD,
            mod_api::DimensionKey::NETHER,
            mod_api::DimensionKey::END,
        ] {
            assert_eq!(
                Dim::Extra(key).level().id(),
                Dim::Extra(key).id(),
                "{key:?}"
            );
        }
        for (key, level_id) in [
            ("minecraft:sky", "minecraft:sky"),
            ("sky", "minecraft:sky"),
            ("custom:the_nether", "custom:the_nether"),
            ("..:bad", "minecraft:overworld"),
            ("", "minecraft:overworld"),
        ] {
            let extra = Dim::Extra(mod_api::__private::dimension_key(key));
            assert_eq!(extra.level().id(), level_id, "{key:?}");
        }
    }

    #[test]
    fn id_and_key_delegate_vanilla_spellings_to_core() {
        // The production `id`/`key` surface answers the core
        // owner's vanilla spellings (no second table in this
        // file), while an invalid `Extra` keeps its own identity
        // in both even though `level()` folds it to the Overworld.
        for dim in [Dim::Overworld, Dim::Nether, Dim::End] {
            assert_eq!(dim.id(), dim.level().id());
            assert_eq!(dim.key().id(), dim.id());
        }
        let bare_end = Dim::Extra(mod_api::__private::dimension_key("the_end"));
        assert_eq!(bare_end.id(), Dim::End.id());
        assert_eq!(bare_end.key(), mod_api::DimensionKey::END);
        let invalid = Dim::Extra(mod_api::__private::dimension_key("..:bad"));
        assert_eq!(invalid.id(), "..:bad");
        assert_eq!(invalid.key().id(), "..:bad");
        assert_eq!(invalid.bedrock_id(), None);
    }

    #[test]
    fn lone_colon_key_is_not_the_empty_id() {
        // `Identifier` refuses a lone `:` (a trailing separator is
        // no split) while `""` canonicalises to `minecraft:`, so
        // the two invalid keys are different dimensions: neither
        // exists or has a Bedrock id, and Eq/Hash/Ord keep the
        // lone colon apart from the empty id it used to merge into.
        let lone = Dim::Extra(mod_api::__private::dimension_key(":"));
        let empty = Dim::Extra(mod_api::__private::dimension_key(""));
        let trailing = Dim::Extra(mod_api::__private::dimension_key("minecraft:"));
        assert_eq!(lone.id(), ":");
        assert_eq!(lone.key().id(), ":");
        assert_eq!(empty.id(), "minecraft:");
        assert_eq!(empty, trailing);
        assert_ne!(lone, empty);
        assert_ne!(lone, trailing);
        assert_eq!(lone.bedrock_id(), None);
        assert!(!Dim::exists(":"));
        let set: std::collections::BTreeSet<Dim> =
            [lone, empty, trailing].into_iter().collect();
        assert_eq!(set.len(), 2, "{set:?}");
    }

    #[test]
    fn invalid_bare_and_empty_namespace_keys_do_not_merge() {
        // Only a valid identifier defaults its namespace: invalid
        // text an `Extra` holds directly keeps its own identity, so
        // a bare/empty-namespace invalid key is a different
        // dimension from the `minecraft:`-prefixed invalid key it
        // used to canonicalise into (Eq/Hash/Ord all by `key`).
        // Neither spelling exists or has a Bedrock id.
        let mut invalid = Vec::new();
        for (bare, prefixed) in [
            ("BAD!", "minecraft:BAD!"),
            ("::sky", "minecraft::sky"),
            (":a:b", "minecraft:a:b"),
        ] {
            let bare = Dim::Extra(mod_api::__private::dimension_key(bare));
            let prefixed = Dim::Extra(mod_api::__private::dimension_key(prefixed));
            assert_ne!(bare, prefixed);
            assert_eq!(bare.key().id(), bare.id());
            assert_eq!(prefixed.key().id(), prefixed.id());
            assert_ne!(bare.id(), prefixed.id());
            assert_eq!(bare.bedrock_id(), None);
            assert_eq!(prefixed.bedrock_id(), None);
            assert!(!Dim::exists(bare.id()), "{bare:?}");
            assert!(!Dim::exists(prefixed.id()), "{prefixed:?}");
            invalid.extend([bare, prefixed]);
        }
        let set: std::collections::BTreeSet<Dim> = invalid.into_iter().collect();
        assert_eq!(set.len(), 6, "{set:?}");
        // A valid bare/empty-namespace spelling still canonicalises
        // to the one dimension its explicit spelling names.
        let sky = Dim::Extra(mod_api::__private::dimension_key("minecraft:sky"));
        assert_eq!(Dim::Extra(mod_api::__private::dimension_key("sky")), sky);
        assert_eq!(Dim::Extra(mod_api::__private::dimension_key(":sky")), sky);
    }

    #[test]
    fn debug_pads_the_whole_canonical_spelling() {
        // Width/fill/precision apply to the whole Debug output, as
        // `horizon_core::dimension::Dimension`'s Debug already
        // honours: `write_str` dropped them for a named dimension,
        // and `debug_tuple` passed them down to the key alone, so
        // a true extra padded/truncated inside its parentheses.
        // Exact spellings, so two equally unpadded outputs cannot
        // pass by agreeing with each other.
        assert_eq!(format!("{:*>12?}", Dim::Nether), "******Nether");
        assert_eq!(format!("{:*>12.3?}", Dim::Nether), "*********Net");
        // An `Extra` holding a bare vanilla key is the Nether, so
        // it pads exactly as the variant does (equal values must
        // not debug differently under any spec).
        let bare = Dim::Extra(mod_api::__private::dimension_key("the_nether"));
        assert_eq!(format!("{bare:*>12?}"), "******Nether");
        assert_eq!(format!("{bare:*>#12?}"), "******Nether");
        let sky = Dim::Extra(mod_api::__private::dimension_key("minecraft:sky"));
        assert_eq!(format!("{sky:?}"), "Extra(DimensionKey(\"minecraft:sky\"))");
        assert_eq!(
            format!("{sky:*>40?}"),
            "****Extra(DimensionKey(\"minecraft:sky\"))"
        );
        assert_eq!(format!("{sky:*>12.3?}"), "*********Ext");
        // Alternate keeps the derived pretty form; with a width or
        // precision that whole pretty spelling pads/truncates,
        // instead of the key inside it.
        let pretty = "Extra(\n    DimensionKey(\n        \"minecraft:sky\",\n    ),\n)";
        assert_eq!(format!("{sky:#?}"), pretty);
        assert_eq!(format!("{sky:*>#62?}"), format!("****{pretty}"));
        assert_eq!(format!("{sky:*>#12.3?}"), "*********Ext");
    }

    #[test]
    fn sea_level_of_an_unknown_id_is_the_default() {
        // Vanilla levels answer their own sea level; an id this world
        // does not have answers the default (and interns nothing).
        assert_eq!(Dim::sea_level_of_id("minecraft:overworld"), Dim::Overworld.sea_level());
        assert_eq!(Dim::sea_level_of_id("test:no_such_dim"), 63);
        assert_eq!(Dim::sea_level_of_id("..:bad"), 63);
    }

    #[test]
    fn vanilla_and_true_extra_readers_do_not_wait_on_the_registry_writer() {
        // `key()` promises a vanilla dimension, a vanilla key held
        // as `Extra`, and a true extra never take the registry
        // lock, so the production `key`/`id`/`bedrock_id`/`level`
        // surface answers while a writer holds the table. (An
        // alias key and the registry lookups are excluded on
        // purpose: they must consult the table to know whether a
        // registered extra shadows the alias.) The reader runs on
        // its own thread with a timeout so a regression that
        // starts taking the lock fails this test instead of
        // hanging the whole test binary on the held writer.
        let sky = Dim::Extra(mod_api::__private::dimension_key(":sky"));
        let invalid = Dim::Extra(mod_api::__private::dimension_key("..:bad"));
        let held = Dim::hold_extras();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let read = |dim: Dim| {
                (
                    dim.key().id(),
                    dim.id(),
                    dim.bedrock_id(),
                    dim.level().id(),
                )
            };
            let _ = tx.send((
                read(Dim::Nether),
                read(Dim::Extra(mod_api::DimensionKey::END)),
                read(sky),
                read(invalid),
            ));
        });
        let read = rx.recv_timeout(std::time::Duration::from_secs(10));
        drop(held);
        reader.join().expect("reader thread panicked");
        let (nether, end, sky, invalid) =
            read.expect("vanilla/true-extra readers waited on the registry writer");
        assert_eq!(
            nether,
            (
                "minecraft:the_nether",
                "minecraft:the_nether",
                Some(1),
                "minecraft:the_nether"
            )
        );
        assert_eq!(
            end,
            (
                "minecraft:the_end",
                "minecraft:the_end",
                Some(2),
                "minecraft:the_end"
            )
        );
        assert_eq!(
            sky,
            ("minecraft:sky", "minecraft:sky", None, "minecraft:sky")
        );
        assert_eq!(
            invalid,
            ("..:bad", "..:bad", None, "minecraft:overworld")
        );
    }

    #[test]
    fn alias_readers_do_not_wait_on_the_writer_when_no_extras_registered() {
        // `extra` used to canonicalise the id and take the
        // registry read lock even when the registry was empty —
        // always, in production — so an alias key (which must
        // consult the registry for a shadowing extra) waited on
        // a held writer although nothing registered could shadow
        // it, and a bare/long lookup paid an allocation/scan to
        // learn the table was empty. The mirrored count answers
        // the empty case lock-free; every mutator must publish
        // it, or a registered shadow would read back as the
        // vanilla alias (or a removed shadow keep shadowing).
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        // A registered shadow is still consulted, through each
        // mutator that can install or drop one.
        Dim::set_extra(["minecraft:nether"].into_iter());
        assert_eq!(Dim::from_id("nether").id(), "minecraft:nether");
        assert_eq!(Dim::from_id("nether").bedrock_id(), None);
        let shadow = Dim::snapshot_extras();
        Dim::set_extra(std::iter::empty::<&str>());
        assert_eq!(Dim::from_id("nether"), Dim::Nether);
        Dim::restore_extras(shadow);
        assert_eq!(Dim::from_id("nether").id(), "minecraft:nether");
        Dim::remove_extra("minecraft:nether");
        assert_eq!(Dim::from_id("nether"), Dim::Nether);
        Dim::add_extra("minecraft:end");
        assert_eq!(Dim::from_id("end").id(), "minecraft:end");
        assert_eq!(Dim::from_id("end").bedrock_id(), None);
        Dim::set_extra(std::iter::empty::<&str>());
        assert_eq!(Dim::from_id("end"), Dim::End);
        // Empty registry, writer held: the alias surface answers
        // the vanilla levels without waiting on the writer. The
        // reader runs on its own thread with a timeout so a
        // regression to taking the lock fails this test instead
        // of hanging the whole test binary on the held writer.
        let held = Dim::hold_extras();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let read = |key: &str| {
                let dim = Dim::Extra(mod_api::__private::dimension_key(key));
                (dim.key().id(), dim.bedrock_id(), dim.level().id())
            };
            let _ = tx.send((
                read("minecraft:nether"),
                read("minecraft:end"),
                Dim::from_id("nether").id(),
                Dim::from_id("end").bedrock_id(),
            ));
        });
        let read = rx.recv_timeout(std::time::Duration::from_secs(10));
        drop(held);
        reader.join().expect("reader thread panicked");
        Dim::restore_extras(snapshot);
        let (nether, end, from_nether, from_end) =
            read.expect("alias readers waited on the registry writer");
        assert_eq!(
            nether,
            ("minecraft:the_nether", Some(1), "minecraft:the_nether")
        );
        assert_eq!(end, ("minecraft:the_end", Some(2), "minecraft:the_end"));
        assert_eq!(from_nether, "minecraft:the_nether");
        assert_eq!(from_end, Some(2));
    }

    #[test]
    fn bare_and_empty_namespace_lookups_match_registered_extras_by_parts() {
        // `extra` compares canonical parts instead of building
        // the canonical string, and `key`'s alias shadow check
        // takes the raw spelling: the bare/empty-namespace forms
        // must still find the registered canonical extra, a bare
        // alias key held directly must still be the shadowing
        // extra (not the vanilla level), and foreign/invalid
        // spellings must still match nothing. The allocation
        // itself is not asserted; these pin the semantics the
        // allocation-free comparison must preserve.
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        Dim::set_extra(["minecraft:sky", "minecraft:nether"].into_iter());
        for lookup in ["sky", ":sky", "minecraft:sky"] {
            assert_eq!(Dim::from_id(lookup).id(), "minecraft:sky", "{lookup:?}");
            assert!(Dim::exists(lookup), "{lookup:?}");
        }
        for held_key in ["nether", ":nether", "minecraft:nether"] {
            let held = Dim::Extra(mod_api::__private::dimension_key(held_key));
            assert_ne!(held, Dim::Nether, "{held_key:?}");
            assert_eq!(held.id(), "minecraft:nether", "{held_key:?}");
            assert_eq!(held.key().id(), "minecraft:nether", "{held_key:?}");
            assert_eq!(held.bedrock_id(), None, "{held_key:?}");
            assert_eq!(held.sea_level(), 63, "{held_key:?}");
        }
        assert!(!Dim::exists("custom:sky"));
        assert!(!Dim::exists("sky:"));
        assert!(!Dim::exists("..:sky"));
        // Removing the shadow by its bare spelling restores the
        // vanilla alias for a held bare key.
        Dim::remove_extra("nether");
        let held = Dim::Extra(mod_api::__private::dimension_key("nether"));
        assert_eq!(held, Dim::Nether);
        assert_eq!(held.bedrock_id(), Some(1));
        Dim::restore_extras(snapshot);
    }

    #[test]
    fn extra_lookup_refuses_a_same_length_spelling_with_a_shifted_colon() {
        // `extra` refuses a registered spelling on its colon
        // byte at `namespace.len()` instead of splitting it at
        // its colon: a same-total-length lookup whose colon
        // sits one byte earlier or later must match nothing,
        // a same-length lookup with the colon in place but a
        // different namespace or path must match nothing, and
        // the registered spellings themselves — bare and
        // empty-namespace forms included — must still resolve,
        // each to its own extra when both shifted spellings
        // are registered together.
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        Dim::set_extra(["ab:cdef", "minecraft:sky"].into_iter());
        assert_eq!(Dim::from_id("ab:cdef").id(), "ab:cdef");
        assert_eq!(Dim::from_id("ab:cdef").bedrock_id(), None);
        for shifted in ["abc:def", "a:bcdef", "minecraf:tsky", "minecraftx:ky"] {
            assert!(!Dim::exists(shifted), "{shifted:?}");
        }
        for near_miss in ["minecrafx:sky", "minecraft:skx"] {
            assert!(!Dim::exists(near_miss), "{near_miss:?}");
        }
        for lookup in ["sky", ":sky", "minecraft:sky"] {
            assert_eq!(Dim::from_id(lookup).id(), "minecraft:sky", "{lookup:?}");
        }
        Dim::set_extra(
            ["ab:cdef", "abc:def", "minecraft:sky", "minecraf:tsky"].into_iter(),
        );
        assert_eq!(Dim::all().len(), 7);
        for registered in ["ab:cdef", "abc:def", "minecraft:sky", "minecraf:tsky"] {
            assert_eq!(Dim::from_id(registered).id(), registered, "{registered:?}");
            assert!(Dim::exists(registered), "{registered:?}");
        }
        Dim::restore_extras(snapshot);
    }

    #[test]
    fn explicit_namespace_extra_key_keeps_its_identity() {
        // `key()` returns an explicit-namespace `Extra` key as
        // held, without canonicalising it: that form is already
        // canonical when valid and keeps its own identity when
        // invalid, so the shortcut must answer exactly what the
        // full canonicalisation did — a long registered-form id,
        // invalid namespaces/paths, a trailing separator and a
        // doubled separator all stay themselves (never merging
        // into the valid dimension they resemble), while bare,
        // empty-namespace and empty spellings still canonicalise.
        // No alias spelling here, so nothing registry-dependent
        // races the mutating tests.
        for id in [
            "custom:a_very_long_dimension_path_that_keeps_going",
            "minecraft:sky",
            "BAD!:sky",
            "a/b:sky",
            "sky:",
            "minecraft::sky",
            // A multi-byte first character: the first-colon
            // search is over bytes, so this must neither panic
            // on a non-boundary slice nor canonicalise.
            "é:sky",
            "é",
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(id));
            assert_eq!(dim.key().id(), id, "{id:?}");
            assert_eq!(dim.id(), id, "{id:?}");
            assert_eq!(dim.bedrock_id(), None, "{id:?}");
        }
        let sky = Dim::Extra(mod_api::__private::dimension_key("minecraft:sky"));
        assert_ne!(
            Dim::Extra(mod_api::__private::dimension_key("minecraft::sky")),
            sky
        );
        assert_eq!(Dim::Extra(mod_api::__private::dimension_key("sky")), sky);
        assert_eq!(Dim::Extra(mod_api::__private::dimension_key(":sky")), sky);
        assert_eq!(
            Dim::Extra(mod_api::__private::dimension_key("")).id(),
            "minecraft:"
        );
    }

    #[test]
    fn canonical_lookup_borrows_canonical_and_builds_bare_exactly() {
        // The owned canonical spelling is built at exact
        // capacity without `format!`: bare, empty-namespace and
        // empty ids own exactly `namespace:path`, while an
        // already-canonical explicit spelling and invalid text
        // (which keeps its own identity) borrow the lookup
        // itself and allocate nothing.
        use std::borrow::Cow;
        for (id, canonical) in [
            ("sky", "minecraft:sky"),
            (":sky", "minecraft:sky"),
            ("nether", "minecraft:nether"),
            ("the_nether", "minecraft:the_nether"),
            ("a_very_long_dimension_path", "minecraft:a_very_long_dimension_path"),
            ("", "minecraft:"),
        ] {
            match Dim::canonical_lookup(id) {
                Cow::Owned(built) => assert_eq!(built, canonical, "{id:?}"),
                Cow::Borrowed(_) => {
                    panic!("{id:?} should build its canonical spelling")
                }
            }
        }
        for id in [
            "minecraft:sky",
            "custom:sky",
            "sky:",
            "BAD!",
            "minecraft:BAD!",
            ":",
            "::sky",
        ] {
            match Dim::canonical_lookup(id) {
                Cow::Borrowed(borrowed) => assert_eq!(borrowed, id, "{id:?}"),
                Cow::Owned(_) => panic!("{id:?} should borrow itself"),
            }
        }
    }

    #[test]
    fn key_first_byte_gate_keeps_every_spelling_classification() {
        // `key` skips the core vanilla/alias classifications
        // when the held id's first byte is outside the set
        // derived from those owners: such an id (foreign
        // namespace, bare extra, invalid or empty text) must
        // still answer exactly what the full classification
        // did — explicit/invalid forms keep their identity,
        // bare forms canonicalise, none gains a Bedrock id —
        // while a classifiable first byte must not let a
        // foreign namespace named like a vanilla/alias path,
        // or a true `minecraft:` extra, classify as vanilla,
        // and the vanilla spellings themselves still do. No
        // bare alias spelling here: its answer depends on a
        // registered shadow, pinned by the registry-mutating
        // test above.
        for (held, canonical) in [
            ("custom:sky", "custom:sky"),
            ("custom:the_nether", "custom:the_nether"),
            ("custom:nether", "custom:nether"),
            ("datapack:sky_island", "datapack:sky_island"),
            ("a:b", "a:b"),
            ("BAD!:sky", "BAD!:sky"),
            ("sky", "minecraft:sky"),
            ("hell", "minecraft:hell"),
            ("x", "minecraft:x"),
            ("", "minecraft:"),
            ("é:sky", "é:sky"),
            ("minecraft:sky", "minecraft:sky"),
            ("nether:sky", "nether:sky"),
            ("end:sky", "end:sky"),
            ("overworld:sky", "overworld:sky"),
            ("the_nether:sky", "the_nether:sky"),
            (":sky", "minecraft:sky"),
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(held));
            assert_eq!(dim.key().id(), canonical, "{held:?}");
            assert_eq!(dim.id(), canonical, "{held:?}");
            assert_eq!(dim.bedrock_id(), None, "{held:?}");
        }
        for (held, dim, bedrock_id) in [
            ("overworld", Dim::Overworld, 0),
            ("the_nether", Dim::Nether, 1),
            ("the_end", Dim::End, 2),
            ("minecraft:overworld", Dim::Overworld, 0),
            ("minecraft:the_nether", Dim::Nether, 1),
            ("minecraft:the_end", Dim::End, 2),
            (":overworld", Dim::Overworld, 0),
            (":the_nether", Dim::Nether, 1),
            (":the_end", Dim::End, 2),
        ] {
            let extra = Dim::Extra(mod_api::__private::dimension_key(held));
            assert_eq!(extra, dim, "{held:?}");
            assert_eq!(extra.key(), dim.key(), "{held:?}");
            assert_eq!(extra.bedrock_id(), Some(bedrock_id), "{held:?}");
        }
    }

    #[test]
    fn foreign_namespace_extra_key_skips_classification_unchanged() {
        // `key` returns an explicit foreign namespace before the
        // core vanilla/alias classifications, which accept only
        // the default namespace, an empty namespace, or a bare
        // path: a foreign namespace sharing a vanilla/alias path
        // — or merely a classifiable first byte — must keep its
        // own identity and gain no Bedrock id, valid or invalid,
        // exactly as the full classification answered. The
        // default-namespace, empty-namespace and bare spellings
        // the early return must not swallow still classify (or
        // canonicalise) below it.
        for id in [
            "test:the_end",
            "nature:nether",
            "extra:end",
            "other:overworld",
            "mod:the_nether",
            "theatre:sky",
            "never:sky",
            "mining:sky",
            "endless:sky",
            "oven:sky",
            "test:BAD!",
            "mod:a/b",
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(id));
            assert_eq!(dim.key().id(), id, "{id:?}");
            assert_eq!(dim.id(), id, "{id:?}");
            assert_eq!(dim.bedrock_id(), None, "{id:?}");
        }
        let foreign = Dim::Extra(mod_api::__private::dimension_key("test:the_end"));
        assert_eq!(foreign.level().id(), "test:the_end");
        assert_ne!(foreign, Dim::End);
        let invalid = Dim::Extra(mod_api::__private::dimension_key("test:BAD!"));
        assert_eq!(invalid.level().id(), "minecraft:overworld");
        for (held, canonical) in [
            ("minecraft:sky", "minecraft:sky"),
            (":sky", "minecraft:sky"),
            ("sky", "minecraft:sky"),
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(held));
            assert_eq!(dim.key().id(), canonical, "{held:?}");
            assert_eq!(dim.bedrock_id(), None, "{held:?}");
        }
        // Vanilla and alias spellings still classify, and a
        // registered foreign extra still resolves while a
        // registered alias shadow still wins over the alias:
        // the early return consults neither registry nor alias.
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        Dim::set_extra(std::iter::empty::<&str>());
        for (held, dim, bedrock_id) in [
            ("minecraft:the_nether", Dim::Nether, 1),
            (":the_end", Dim::End, 2),
            ("overworld", Dim::Overworld, 0),
            ("nether", Dim::Nether, 1),
            ("minecraft:nether", Dim::Nether, 1),
            (":end", Dim::End, 2),
        ] {
            let extra = Dim::Extra(mod_api::__private::dimension_key(held));
            assert_eq!(extra, dim, "{held:?}");
            assert_eq!(extra.key(), dim.key(), "{held:?}");
            assert_eq!(extra.bedrock_id(), Some(bedrock_id), "{held:?}");
        }
        Dim::set_extra(["mod:sky", "minecraft:nether"].into_iter());
        assert_eq!(Dim::from_id("mod:sky").id(), "mod:sky");
        let held_foreign = Dim::Extra(mod_api::__private::dimension_key("mod:sky"));
        assert_eq!(held_foreign.id(), "mod:sky");
        assert_eq!(held_foreign.bedrock_id(), None);
        let shadow = Dim::Extra(mod_api::__private::dimension_key("minecraft:nether"));
        assert_ne!(shadow, Dim::Nether);
        assert_eq!(shadow.id(), "minecraft:nether");
        assert_eq!(shadow.bedrock_id(), None);
        Dim::restore_extras(snapshot);
    }

    #[test]
    fn explicit_default_namespace_extra_reuses_the_namespace_proof() {
        // `key` remembers the explicit namespace its classifiable
        // colon search proved, so a default-namespace extra that
        // is neither vanilla nor an alias returns the held key
        // without rescanning its path for a colon. That reuse
        // must answer exactly what the rescan did: a long valid
        // path, an empty path and invalid explicit forms keep
        // their identity and gain no Bedrock id, while an empty
        // namespace still needs its second colon to keep its
        // identity and bare/empty-namespace spellings still
        // canonicalise to the explicit form. No alias spelling
        // here, so nothing registry-dependent races the
        // mutating tests.
        for id in [
            "minecraft:a_very_long_dimension_path_that_keeps_going",
            "minecraft:sky",
            "minecraft:",
            "minecraft::sky",
            "minecraft:BAD!",
            ":a:b",
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(id));
            assert_eq!(dim.key().id(), id, "{id:?}");
            assert_eq!(dim.id(), id, "{id:?}");
            assert_eq!(dim.bedrock_id(), None, "{id:?}");
        }
        let sky = Dim::Extra(mod_api::__private::dimension_key("minecraft:sky"));
        assert_eq!(sky.level().id(), "minecraft:sky");
        assert_eq!(Dim::Extra(mod_api::__private::dimension_key("sky")), sky);
        assert_eq!(Dim::Extra(mod_api::__private::dimension_key(":sky")), sky);
        assert_ne!(
            Dim::Extra(mod_api::__private::dimension_key("minecraft::sky")),
            sky
        );
    }

    #[test]
    fn vanilla_constant_extra_key_returns_the_constant_unchanged() {
        // `key` returns a vanilla key constant held as `Extra`
        // before the gate/classification path: it must answer
        // that same constant, with its variant's id, level and
        // Bedrock id, while a same-length near-miss and a true
        // extra still take the full path below and keep their
        // own identity with no Bedrock id. No alias spelling
        // here: its answer depends on a registered shadow,
        // pinned by the registry-mutating test above.
        for (key, dim, bedrock_id) in [
            (mod_api::DimensionKey::OVERWORLD, Dim::Overworld, 0),
            (mod_api::DimensionKey::NETHER, Dim::Nether, 1),
            (mod_api::DimensionKey::END, Dim::End, 2),
        ] {
            let held = Dim::Extra(key);
            assert_eq!(held.key(), key);
            assert_eq!(held.key(), dim.key());
            assert_eq!(held.id(), dim.id());
            assert_eq!(held.level(), dim.level());
            assert_eq!(held.bedrock_id(), Some(bedrock_id));
            assert_eq!(held, dim);
        }
        for near_miss in [
            "minecraft:overworle",
            "minecraft:the_nethee",
            "minecraft:the_enx",
        ] {
            let held = Dim::Extra(mod_api::__private::dimension_key(near_miss));
            assert_eq!(held.key().id(), near_miss, "{near_miss:?}");
            assert_eq!(held.id(), near_miss, "{near_miss:?}");
            assert_eq!(held.bedrock_id(), None, "{near_miss:?}");
        }
        let sky = Dim::Extra(mod_api::__private::dimension_key("minecraft:sky"));
        assert_eq!(sky.key().id(), "minecraft:sky");
        assert_eq!(sky.bedrock_id(), None);
    }

    #[test]
    fn repeated_canonical_key_asks_answer_the_same_dimension() {
        // `key`'s canonicalise tail caches this thread's last two
        // held-to-canonical answers, so a repeat bare/empty-
        // namespace ask skips rebuilding the canonical string and
        // re-taking the intern table's lock and hash. The cache
        // must answer exactly what the uncached tail did, on the
        // first ask and every repeat: an alternating pair of bare
        // extras, an invalid bare key keeping its identity, the
        // empty id, and — the stale-entry hazard — an alias key
        // whose shadowing extra is registered, removed and
        // registered again on this same thread: the cached shadow
        // canonical must not resurrect after removal (the vanilla
        // level answers before the cache is reached), nor the
        // vanilla level stick once the shadow returns. The whole
        // sequence runs twice, so the second pass is served from
        // entries the first pass stored.
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        let held = |key: &str| Dim::Extra(mod_api::__private::dimension_key(key));
        for _ in 0..2 {
            Dim::set_extra(std::iter::empty::<&str>());
            assert_eq!(held("nether"), Dim::Nether);
            assert_eq!(held("nether").bedrock_id(), Some(1));
            Dim::set_extra(["minecraft:nether"].into_iter());
            for alias in ["nether", ":nether", "minecraft:nether"] {
                assert_ne!(held(alias), Dim::Nether, "{alias:?}");
                assert_eq!(held(alias).id(), "minecraft:nether", "{alias:?}");
                assert_eq!(held(alias).key().id(), "minecraft:nether");
                assert_eq!(held(alias).bedrock_id(), None, "{alias:?}");
                assert_eq!(held(alias).level().id(), "minecraft:nether");
            }
            Dim::remove_extra("nether");
            assert_eq!(held("nether"), Dim::Nether);
            assert_eq!(held(":nether").id(), "minecraft:the_nether");
            assert_eq!(held("nether").bedrock_id(), Some(1));
            // An alternating pair of bare extras, asked past the
            // two cache entries' worth of repeats, plus the
            // spellings that canonicalise to themselves or to the
            // empty path.
            for _ in 0..3 {
                assert_eq!(held("sky").id(), "minecraft:sky");
                assert_eq!(held("moon").id(), "minecraft:moon");
                assert_eq!(held("sky").bedrock_id(), None);
                assert_eq!(held("moon").level().id(), "minecraft:moon");
            }
            assert_eq!(held(":sky").key(), held("sky").key());
            assert_eq!(held("BAD!").id(), "BAD!");
            assert_eq!(held("BAD!").key().id(), "BAD!");
            assert_eq!(held("BAD!").bedrock_id(), None);
            assert_eq!(held("").id(), "minecraft:");
            assert_eq!(held("").key().id(), "minecraft:");
        }
        Dim::restore_extras(snapshot);
    }

    #[test]
    fn invalid_and_empty_lookups_do_not_wait_on_the_registry_writer() {
        // `extra` used to take the registry read lock and scan
        // the table even for a lookup registration could never
        // have accepted — invalid text (`..:bad`, `BAD!`, a
        // trailing separator) or the empty id, whose empty path
        // `LevelKey::parse` refuses — so with any extra
        // registered, `exists`/`from_id` on such text waited on
        // a held writer only to match nothing. Those lookups now
        // answer before the lock; a valid lookup still consults
        // the table (excluded from the held phase on purpose).
        // The reader runs on its own thread with a timeout so a
        // regression to taking the lock fails this test instead
        // of hanging the whole test binary on the held writer.
        let _registry_guard = REGISTRY_MUTATION_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let snapshot = Dim::snapshot_extras();
        Dim::set_extra(["minecraft:sky"].into_iter());
        let held = Dim::hold_extras();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let _ = tx.send((
                Dim::exists("..:bad"),
                Dim::exists("BAD!"),
                Dim::exists("sky:"),
                Dim::exists(":"),
                Dim::exists("minecraft:"),
                Dim::exists(""),
                Dim::from_id("..:bad").id(),
                Dim::sea_level_of_id("..:bad"),
            ));
        });
        let read = rx.recv_timeout(std::time::Duration::from_secs(10));
        drop(held);
        reader.join().expect("reader thread panicked");
        let read =
            read.expect("invalid/empty lookups waited on the registry writer");
        assert_eq!(
            read,
            (false, false, false, false, false, false, "minecraft:overworld", 63)
        );
        // The registered extra still resolves, by every spelling,
        // and the refused lookups still match nothing.
        for lookup in ["sky", ":sky", "minecraft:sky"] {
            assert_eq!(Dim::from_id(lookup).id(), "minecraft:sky", "{lookup:?}");
        }
        assert!(!Dim::exists("..:bad") && !Dim::exists(""));
        Dim::restore_extras(snapshot);
    }

    #[test]
    fn held_id_reuse_keeps_every_key_branch_answer() {
        // `key` resolves the held id once and reuses that one
        // spelling for its gate, namespace split, both
        // classifications, the tail's colon search and
        // `canonical_key`, instead of calling `key.id()` at each
        // step: every branch that reuse feeds must answer exactly
        // what the repeated resolutions did, on the first ask and
        // on a repeat (the canonicalise tail's cache hit). No
        // alias spelling here, so nothing registry-dependent
        // races the mutating tests.
        for (held, canonical, bedrock_id, level_id) in [
            // Vanilla constant equality, before any resolution.
            (
                "minecraft:the_nether",
                "minecraft:the_nether",
                Some(1),
                "minecraft:the_nether",
            ),
            // Bare vanilla spelling through the gate + builtin.
            (
                "the_nether",
                "minecraft:the_nether",
                Some(1),
                "minecraft:the_nether",
            ),
            // Foreign namespace with a classifiable first byte.
            ("test:the_end", "test:the_end", None, "test:the_end"),
            // Default-namespace extra through both classifications.
            ("minecraft:sky", "minecraft:sky", None, "minecraft:sky"),
            // Bare/empty-namespace extras through canonicalise.
            ("sky", "minecraft:sky", None, "minecraft:sky"),
            (":sky", "minecraft:sky", None, "minecraft:sky"),
            // Invalid explicit form keeping its identity.
            (
                "minecraft::sky",
                "minecraft::sky",
                None,
                "minecraft:overworld",
            ),
            // Non-classifiable multi-byte form, tail colon search.
            ("é:sky", "é:sky", None, "minecraft:overworld"),
            // Invalid bare text and the empty/lone-colon spellings.
            ("BAD!", "BAD!", None, "minecraft:overworld"),
            ("", "minecraft:", None, "minecraft:overworld"),
            (":", ":", None, "minecraft:overworld"),
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(held));
            for _ in 0..2 {
                assert_eq!(dim.key().id(), canonical, "{held:?}");
                assert_eq!(dim.id(), canonical, "{held:?}");
                assert_eq!(dim.bedrock_id(), bedrock_id, "{held:?}");
                assert_eq!(dim.level().id(), level_id, "{held:?}");
            }
        }
    }

    #[test]
    fn candidate_path_classification_keeps_every_spelling_answer() {
        // `key` classifies a default-namespace, empty-namespace
        // or bare `Extra` on its split path alone, and only at
        // an accepted path's length with no second colon in it:
        // a doubled prefix must not classify through the path
        // it embeds, a path past candidate length (or a
        // same-length near-miss) must not classify by length,
        // and the tail the split proved — identity for an
        // explicit/doubled form, canonicalisation for a bare
        // or empty-namespace form — must answer exactly what
        // the whole-id classifications and colon rescan did.
        // No bare alias spelling here, so nothing
        // registry-dependent races the mutating tests.
        for (held, canonical, level_id) in [
            // Doubled prefixes embedding a vanilla path.
            (
                "minecraft:minecraft:the_end",
                "minecraft:minecraft:the_end",
                "minecraft:overworld",
            ),
            (
                ":minecraft:the_end",
                ":minecraft:the_end",
                "minecraft:overworld",
            ),
            ("minecraft::the_end", "minecraft::the_end", "minecraft:overworld"),
            (":the_end:x", ":the_end:x", "minecraft:overworld"),
            // Candidate-length near-misses and true extras.
            ("minecraft:the_enx", "minecraft:the_enx", "minecraft:the_enx"),
            ("minecraft:sky", "minecraft:sky", "minecraft:sky"),
            (":sky", "minecraft:sky", "minecraft:sky"),
            // Past candidate length: no classification, and the
            // split's tail proof still decides identity vs
            // canonicalisation.
            ("minecraft:moon", "minecraft:moon", "minecraft:moon"),
            ("moon", "minecraft:moon", "minecraft:moon"),
            (":moon", "minecraft:moon", "minecraft:moon"),
            ("endx", "minecraft:endx", "minecraft:endx"),
            (
                ":a_very_long_dimension_path",
                "minecraft:a_very_long_dimension_path",
                "minecraft:a_very_long_dimension_path",
            ),
            (
                ":a_very_long_dimension_path:x",
                ":a_very_long_dimension_path:x",
                "minecraft:overworld",
            ),
        ] {
            let dim = Dim::Extra(mod_api::__private::dimension_key(held));
            for _ in 0..2 {
                assert_eq!(dim.key().id(), canonical, "{held:?}");
                assert_eq!(dim.id(), canonical, "{held:?}");
                assert_eq!(dim.bedrock_id(), None, "{held:?}");
                assert_eq!(dim.level().id(), level_id, "{held:?}");
            }
            assert_ne!(dim, Dim::End, "{held:?}");
        }
        // The text surface agrees: a doubled prefix names no
        // dimension this world has, never the End it embeds.
        assert!(!Dim::exists("minecraft:minecraft:the_end"));
        assert!(!Dim::exists(":minecraft:the_end"));
        assert_eq!(Dim::from_id("minecraft:minecraft:the_end"), Dim::Overworld);
        // Vanilla spellings at candidate length still classify
        // through the path, in every namespace form.
        for (held, dim) in [
            ("minecraft:the_end", Dim::End),
            (":the_end", Dim::End),
            ("the_end", Dim::End),
            ("minecraft:overworld", Dim::Overworld),
            (":overworld", Dim::Overworld),
        ] {
            let extra = Dim::Extra(mod_api::__private::dimension_key(held));
            assert_eq!(extra, dim, "{held:?}");
            assert_eq!(extra.key(), dim.key(), "{held:?}");
            assert_eq!(extra.bedrock_id(), dim.bedrock_id(), "{held:?}");
        }
    }
}

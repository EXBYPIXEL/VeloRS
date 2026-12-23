//! A level's key (`ResourceKey<Level>`): the three built-in levels are constants, any other id is interned.
//!
//! Bedrock status: live. `builtin` is the first classifier
//! `src/horizon_adapter.rs::parse_bedrock_dimension` resolves
//! command/plugin dimension text through (its `src/commands.rs`
//! callers turn `minecraft:the_nether` into Bedrock id 1, a custom
//! level into `None`; only the Bedrock short aliases `nether`/`end`,
//! which name no level key, fall through to `Dimension`), and
//! `horizon-gameplay`'s `dim::Dim::resolve_id`/`is_vanilla` classify
//! through it too (`Dim::from_id`/`bedrock_id`, reached from
//! `src/plugins.rs`), so the built-in table below is that output,
//! not a second copy of it. `parse` is live through `Dim::level`'s
//! `Extra` arm (`src/plugins.rs` builds `Dim::Extra(key)` for
//! plugin dimension keys), and the constants/`id` through
//! `dimension::Dimension::key`/`of_level` and
//! `level_name::LevelName`'s vanilla table (`from_bedrock_id`,
//! read in `src/entities.rs`). `Dim`'s extra-registration and
//! sea-level helpers also call `parse`, but they are `#[cfg(test)]`
//! in `dim.rs` and are not counted as production here.
//! `BUILTINS` is crate-internal production (`pub(crate)`, no
//! caller outside this crate in `src/`/`crates/`): `builtin`'s
//! length dispatch derives its lengths from the same constants
//! the table lists, and `level_name`'s production
//! compile-time spelling assertions index it (its tests zip it
//! too). `namespace` has no caller outside this file at all
//! (the test-only `Ord` and this file's tests are its only
//! readers), so it stays private, compile-enforced. `path` is
//! `pub(crate) const`: its readers today are still only in
//! this file (`builtin`, the test-only `Ord`, the tests), but
//! `dimension::Dimension::bedrock_name` must stay `const` for
//! caller const tables and currently restates this split as
//! its own `level_path` for exactly that reason — the const
//! accessor here is what lets that duplicate be deleted by
//! its owner; until then the duplicate remains, outside this
//! file, and is not counted as served by `path` yet.
//! The vendored `ResourceKey` ordering/formatting surface with no
//! production caller anywhere in `src/`/`crates/` (`Ord`/
//! `PartialOrd`/`Display`, and `namespace`, whose only production
//! reader was `Ord`) is `#[cfg(test)]`-only, compile-enforced and
//! exercised by the tests below. `Debug` is gated on exactly
//! `Dimension`'s `Debug` gate (`cfg(test)`/`test-support`), whose
//! `Custom` arm is its only reader: no production caller in
//! `src/`/`crates/` formats a key (cross-crate tests only `expect`
//! on `parse`, which needs the error's `Debug`, not the key's), so
//! the ungated impl was dead surface in a plain production build. The former test-only
//! helpers with no production caller (`is_builtin`/
//! `builtin_or_overworld` and the unused `String` conversions) are
//! deleted, not kept as dead API: production folds unknown
//! dimensions at the `Dimension`/`Dim` layer, which owns the
//! Bedrock-id fallback.

use crate::fast_hash::FxHashSet;
use crate::identifier::Identifier;
use std::cell::Cell;
#[cfg(test)]
use std::cmp::Ordering;
#[cfg(any(test, feature = "test-support"))]
use std::fmt;
use std::sync::{LazyLock, RwLock};

/// Every distinct custom id ever parsed, leaked for the process lifetime: a
/// level key is a `'static` copyable handle, so interning is the price. That
/// bounds [`LevelKey::parse`] to ids from a bounded source (a data pack, a
/// registry, a saved world); text a caller merely wants classified against
/// the built-ins goes through [`LevelKey::builtin`], which interns nothing.
/// Vanilla interns `ResourceKey`s in a concurrent map, so a repeat parse of
/// an already-interned custom level (the `Dim::level`/`sea_level` path)
/// takes only a read lock; the write lock is for first sight of an id.
/// The set hashes with the crate's `FxHashSet`, not the default SipHash:
/// every repeat parse pays one hash of the full id, and the bounded-source
/// contract above is exactly what makes SipHash's DoS resistance dead
/// weight here — unbounded text never reaches this table (it goes through
/// [`LevelKey::builtin`]), so no attacker-chosen ids can be fed to the
/// weaker hasher.
static INTERNED: LazyLock<RwLock<FxHashSet<&'static str>>> = LazyLock::new(RwLock::default);

// The last two custom levels this thread parsed, most recent first,
// by their interned full ids: a repeat parse of either exact id —
// the `Dim::level` path re-parsing the canonical id it already
// holds, on the thread that just parsed it — answers from here
// instead of taking `INTERNED`'s read lock (an atomic RMW other
// threads contend on) and Fx-hashing the whole id to re-find the
// one entry. Two entries, not one: alternating between two custom
// levels (the pair a tick loop over two plugin dimensions
// re-parses) hit neither entry of a one-entry cache, so every
// repeat paid that lock and hash — and, for a bare spelling, the
// validation scan and stack-built full id below as well. The
// bare/empty-namespace spellings of a cached `minecraft:` level hit
// the same entry (see `last_parsed_hit`): the cached id was
// validated when it was interned, so a hit needs no re-validation,
// while a different level or invalid near-miss text misses and
// takes the unchanged path below (and a miss that interns evicts
// the least recent entry, so a third level stays correct, just
// uncached until it is parsed again). Built-ins are never cached:
// `builtin` answers them before this is consulted, cheaper than
// the thread-local access. Two entries per thread, no growth and
// no leak beyond the interned ids themselves.
thread_local! {
    static LAST_PARSED: Cell<[Option<&'static str>; 2]> = const { Cell::new([None, None]) };
}

/// An interned hit (or first sight) on its way out of
/// [`LevelKey::parse`]: remember it as this thread's most recent
/// parse (see `LAST_PARSED`, demoting the previous most recent to
/// the second entry) and hand back its key. `try_with`, not
/// `with`: a parse running in another thread-local's destructor
/// must still answer, just uncached, not panic on a destroyed
/// cache.
fn interned_hit(known: &'static str) -> LevelKey {
    let _ = LAST_PARSED.try_with(|last| {
        let [front, _] = last.get();
        if front != Some(known) {
            last.set([Some(known), front]);
        }
    });
    LevelKey(known)
}

/// This thread's cached custom level `id` names, if either entry
/// of `LAST_PARSED` is it: the exact full id, or — for a cached
/// default-namespace level — its bare/empty-namespace spelling
/// (`sky`/`:sky` for `minecraft:sky`, the repeat bare parse the
/// stack buffer in [`LevelKey::parse`] exists for), skipping the
/// validation scan, the stack-built full id, the read lock and
/// the hash: both spellings were validated as this id when it was
/// interned. A cached foreign namespace strips nothing, so its
/// bare path still means the distinct `minecraft:` level, and the
/// non-empty path check keeps `""`/`:` from ever hitting. The
/// exact and bare checks interleave per entry safely: a bare or
/// empty-namespace spelling is no interned full id, so it cannot
/// exact-match the other entry while bare-matching this one. A
/// hit on the second entry promotes it to most recent, so a
/// level now being re-parsed repeatedly is checked first; an
/// alternating pair hits either way. `try_with` for the same
/// destructor reason as `interned_hit`.
fn last_parsed_hit(id: &str) -> Option<LevelKey> {
    // The bare spelling with its optional empty namespace removed,
    // derived once for both entries instead of per entry: a cached
    // path holds no `:` (it was validated when interned), so this
    // one compare against it is exactly `id == path ||
    // id.strip_prefix(':') == Some(path)` — a doubled `::` leaves a
    // `:` in `bare_id` that no path equals.
    let bare_id = id.strip_prefix(':').unwrap_or(id);
    // One `try_with` for the read and the promotion below: the
    // second-entry hit is the alternating-pair hot case, and a
    // second thread-local access to store the swap back is pure
    // overhead on it.
    LAST_PARSED
        .try_with(|last| {
            let cached = last.get();
            // Identity before content, for both entries: a caller
            // handing back the interned allocation itself
            // (`key.id()`, the `Dim::level` re-parse) alternating
            // between the pair otherwise paid the front entry's
            // whole-id content compare — a long shared prefix
            // included — before the second entry's identity check
            // could answer. The length check keeps a prefix slice
            // of an interned allocation from counting as that id.
            if let Some(known) = cached[0] {
                if known.len() == id.len() && std::ptr::eq(known, id) {
                    return Some(LevelKey(known));
                }
            }
            if let Some(known) = cached[1] {
                if known.len() == id.len() && std::ptr::eq(known, id) {
                    last.set([cached[1], cached[0]]);
                    return Some(LevelKey(known));
                }
            }
            for (index, entry) in cached.into_iter().enumerate() {
                let Some(known) = entry else { continue };
                // Identity is settled above; this is the spelling
                // compare for an equal id behind another allocation.
                let exact = known.len() == id.len() && known == id;
                // An exact hit needs no bare-spelling derivation:
                // short-circuit it, so the repeat full-id parse (the
                // hot case this cache exists for) does not also strip
                // the default namespace and compare paths it cannot
                // be, the full id being longer than its own path.
                // The length gate extends that to every non-bare ask:
                // a bare spelling of a cached `minecraft:` level is
                // exactly `minecraft:` shorter than the full id, so
                // a full-id ask at the other entry (the alternating
                // pair's first check) and any longer/shorter miss
                // skip the namespace strip and path compare on
                // length alone, instead of deriving a path they
                // cannot equal. Only a same-length ask still pays
                // the strip, which is what keeps a foreign level
                // sharing the bare path from answering for it.
                let bare = !exact
                    && known
                        .len()
                        .checked_sub(Identifier::DEFAULT_NAMESPACE.len() + 1)
                        == Some(bare_id.len())
                    && known
                        .strip_prefix(Identifier::DEFAULT_NAMESPACE)
                        .and_then(|rest| rest.strip_prefix(':'))
                        .is_some_and(|path| !path.is_empty() && bare_id == path);
                if exact || bare {
                    if index == 1 {
                        last.set([entry, cached[0]]);
                    }
                    return Some(LevelKey(known));
                }
            }
            None
        })
        .ok()
        .flatten()
}

/// A level's full `namespace:path` id, cheap to copy and hash.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LevelKey(&'static str);

/// Equality is by id, with an identity fast path: a repeat parse of a
/// custom level returns the one interned allocation (see `INTERNED`),
/// so a registry-map hit (`HashMap<LevelKey, _>` in horizon-world's
/// dimension-type/sea-level tables) usually compares a key against
/// itself and need not `memcmp` the whole id — a long custom id
/// included — to learn that. The pointer check is only a shortcut,
/// never the definition: an equal spelling behind a different
/// allocation (a built-in constant inlined in another crate, whose
/// literal need not merge with this crate's) still compares equal by
/// content, which is also what keeps it consistent with the derived
/// content `Hash`. The length check first keeps a same-address
/// prefix from ever counting as the same id.

impl LevelKey {
    pub const OVERWORLD: Self = Self("minecraft:overworld");
    pub const NETHER: Self = Self("minecraft:the_nether");
    pub const END: Self = Self("minecraft:the_end");

    /// Vanilla's three levels, in Bedrock dimension-id order (0, 1, 2): the
    /// one table of the constants [`Self::builtin`] dispatches over
    /// (by their derived path lengths), so no site re-lists their
    /// spellings.
    pub(crate) const BUILTINS: [Self; 3] = [Self::OVERWORLD, Self::NETHER, Self::END];

    /// The built-in level `id` names, if any — full (`minecraft:the_end`),
    /// bare (`the_end`) and empty-namespace (`:the_end`) spellings alike, the
    /// same normalisation [`Self::parse`] applies. Interns and allocates
    /// nothing, so it is the classifier for unbounded text (command/plugin
    /// dimension arguments, a saved id being folded): a custom or invalid id
    /// is `None`, never a leaked intern entry.
    #[must_use]
    pub fn builtin(id: &str) -> Option<Self> {
        // Unbounded text longer than every accepted spelling names
        // no built-in: reject on length alone (stored in the `&str`,
        // one compare however long the text is) instead of running
        // the three-level scan below — each level re-deriving its
        // path — only to miss. The full id is the longest of the
        // three spellings for every level, so the bound is the
        // longest full id, derived from the table itself: a
        // respelled key moves the bound with it, and a new accepted
        // spelling form must extend this derivation in the same
        // change or the reject would refuse it.
        const MAX_BUILTIN_ID_LEN: usize = {
            let mut longest = 0;
            let mut i = 0;
            while i < LevelKey::BUILTINS.len() {
                let len = LevelKey::BUILTINS[i].id().len();
                if len > longest {
                    longest = len;
                }
                i += 1;
            }
            longest
        };
        if id.len() > MAX_BUILTIN_ID_LEN {
            return None;
        }
        // One table, three spellings per level: full id, bare path,
        // empty-namespace path. Normalise the spelling once instead
        // of testing all three forms against every level (each
        // re-deriving its path and re-stripping `:`): strip at most
        // one prefix — the empty namespace, or the default namespace
        // and its `:` — then the remainder must be a built-in path
        // exactly. A foreign namespace sharing a vanilla path
        // (`custom:the_nether`, `minecraftx:the_nether`) strips
        // neither prefix and matches no path, and a doubled prefix
        // (`:minecraft:the_nether`, `minecraft::the_nether`) leaves
        // a remainder still holding a `:`, which no path equals.
        let path = match id.strip_prefix(':') {
            Some(path) => path,
            None => id
                .strip_prefix(Identifier::DEFAULT_NAMESPACE)
                .and_then(|rest| rest.strip_prefix(':'))
                .unwrap_or(id),
        };
        // Dispatch on the path length instead of scanning the table:
        // the three built-in paths have distinct lengths, so at most
        // one level can match and a miss — every custom or invalid
        // id at most `MAX_BUILTIN_ID_LEN` long, which `parse` then
        // sends on to the cache/intern table — is refused on the
        // length alone rather than after three path compares (each
        // re-deriving its path). The lengths are derived from the
        // constants themselves, and the const assertion keeps the
        // dispatch sound: respelling a level onto another's path
        // length fails the build here instead of silently shadowing
        // it, forcing the dispatch to be revisited in that change.
        const OVERWORLD_PATH_LEN: usize = LevelKey::OVERWORLD.path().len();
        const NETHER_PATH_LEN: usize = LevelKey::NETHER.path().len();
        const END_PATH_LEN: usize = LevelKey::END.path().len();
        const _: () = assert!(
            OVERWORLD_PATH_LEN != NETHER_PATH_LEN
                && OVERWORLD_PATH_LEN != END_PATH_LEN
                && NETHER_PATH_LEN != END_PATH_LEN,
            "built-in path lengths must stay distinct for the length dispatch"
        );
        let key = match path.len() {
            OVERWORLD_PATH_LEN => Self::OVERWORLD,
            NETHER_PATH_LEN => Self::NETHER,
            END_PATH_LEN => Self::END,
            _ => return None,
        };
        (key.path() == path).then_some(key)
    }

    /// Validates as `Identifier.parse` does; a missing namespace is `minecraft`.
    /// The path must name a level, so it may not be empty: `Identifier`
    /// allows an empty path, which let `""` intern as the level
    /// `minecraft:` while the same id spelled `minecraft:` was refused.
    /// A custom id is interned for the process lifetime (see `INTERNED`), so
    /// call this only on ids from a bounded source.
    pub fn parse(id: &str) -> Result<Self, String> {
        // The three built-in levels are what nearly every ask names, and they are already
        // `'static`: answer before validating, formatting and interning a copy.
        if let Some(builtin) = Self::builtin(id) {
            return Ok(builtin);
        }
        // This thread's last two custom parses (see `LAST_PARSED`):
        // the repeat-parse hot case below would otherwise pay the
        // intern table's read lock and a hash of the whole id to
        // return this same key.
        if let Some(cached) = last_parsed_hit(id) {
            return Ok(cached);
        }
        // An explicitly-namespaced id is already its full id, so a repeat
        // parse of one (the `Dim::level` path, which re-parses the
        // canonical id it already holds) can answer from the intern
        // table before validating: an exact hit was validated when it
        // was interned, so re-running the borrowed split's byte scan
        // over it only re-proves that. A miss — first sight, or an
        // invalid explicit id on the cold error path — falls through
        // to validation below and then straight to the write lock's
        // re-check, so it pays this read lookup instead of the one
        // after validation, not both. A bare/empty-namespace spelling
        // gets the same shortcut when its full id fits the stack
        // buffer below: building `minecraft:{path}` there and looking
        // it up first spares a cache-missed repeat bare parse (a fresh
        // thread, or a third level alternating past the two-entry
        // cache) the validation scan the explicit spelling already
        // skips, and an exact hit is likewise one that was validated
        // when interned, so an invalid near-miss can only miss and
        // fall through to the same refusal below. An over-long bare
        // spelling keeps the validate-first order, so invalid long
        // text allocates no owned full id before being refused; its
        // repeat lookup stays after validation, as before.
        const STACK_FULL_ID_LEN: usize = 128;
        let (explicit, bare_path) = match id.split_once(':') {
            Some(("", path)) => (false, Some(path)),
            Some(_) => (true, None),
            None => (false, Some(id)),
        };
        let mut looked_up = explicit;
        if explicit {
            // Copy the interned handle out and drop the read guard
            // before `interned_hit` touches this thread's cache:
            // the guard temporary in an `if let` scrutinee would
            // otherwise live across that thread-local access,
            // holding a contended lock for work that needs no table.
            let known = INTERNED
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(id)
                .copied();
            if let Some(known) = known {
                return Ok(interned_hit(known));
            }
        } else if let Some(bare_path) = bare_path.filter(|path| !path.is_empty()) {
            let namespace = Identifier::DEFAULT_NAMESPACE;
            let full_len = namespace.len() + 1 + bare_path.len();
            if full_len <= STACK_FULL_ID_LEN {
                looked_up = true;
                let mut stack = [0u8; STACK_FULL_ID_LEN];
                stack[..namespace.len()].copy_from_slice(namespace.as_bytes());
                stack[namespace.len()] = b':';
                stack[namespace.len() + 1..full_len].copy_from_slice(bare_path.as_bytes());
                // Namespace, `:` and path are each valid UTF-8, so is their join.
                let full = std::str::from_utf8(&stack[..full_len])
                    .expect("joined identifier parts are UTF-8");
                // As above: release the read guard before the
                // thread-local cache update in `interned_hit`.
                let known = INTERNED
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(full)
                    .copied();
                if let Some(known) = known {
                    return Ok(interned_hit(known));
                }
            }
        }
        // `Identifier` owns the charset rules (including `isValidNamespace`
        // refusing `..`); a second local copy of them is how this file came
        // to accept `..:sky` while every other identifier refused it. Its
        // borrowed split validates without building an owned `Identifier`
        // (an `Arc` plus a boxed canonical string) that this function would
        // only read the namespace/path back out of and drop.
        let Some((namespace, path)) = Identifier::borrowed_parse_parts(id) else {
            // Cold path: name the part that is actually bad. Asking
            // `Identifier::parse` cannot do that — vanilla `bySeparator`
            // semantics make its refusal always the path error (an
            // invalid namespace means no split, so the whole text is
            // the fallback path and its `:` fails), which misreported
            // `Foo:bar`/`..:sky` as a bad path. The namespace segment
            // before the first `:` is checked with `Identifier`'s own
            // validator (no second charset copy here); a bare id, an
            // empty namespace (`:Foo`, `::the_end`) and a valid
            // namespace with a bad/empty path (`a:b c`, `minecraft:`)
            // are all path errors.
            let part = match id.split_once(':') {
                Some((namespace, _))
                    if !namespace.is_empty() && !Identifier::is_valid_namespace(namespace) =>
                {
                    "namespace"
                }
                _ => "path",
            };
            return Err(format!("invalid {part} in level id {id:?}"));
        };
        if path.is_empty() {
            return Err(format!("invalid path in level id {id:?}"));
        }
        // An id that already names its namespace is the full id: only one that borrows `minecraft`
        // needs to be built. The borrowed split already scanned the id, so
        // explicitness is a length check, not a second `split_once` scan:
        // an explicit id is exactly `namespace` + `:` + `path`, while a
        // bare/empty-namespace id is shorter than that sum by the borrowed
        // `minecraft`. Building the borrowed form in a stack buffer keeps
        // a first sight of a bare custom level (a stack-fitting repeat
        // already answered above) from allocating an owned `String` on
        // top of the copy it leaks anyway; only an over-long id
        // allocates here.
        let full_len = namespace.len() + 1 + path.len();
        let mut stack = [0u8; STACK_FULL_ID_LEN];
        let owned;
        let full: &str = if full_len == id.len() {
            id
        } else if full_len <= stack.len() {
            stack[..namespace.len()].copy_from_slice(namespace.as_bytes());
            stack[namespace.len()] = b':';
            stack[namespace.len() + 1..full_len].copy_from_slice(path.as_bytes());
            // Namespace, `:` and path are each valid UTF-8, so is their join.
            std::str::from_utf8(&stack[..full_len]).expect("joined identifier parts are UTF-8")
        } else {
            // One exact allocation, not `format!`'s fmt machinery
            // growing the string piece by piece (namespace, `:`,
            // path — a reallocation as it outgrows each piece):
            // this owned full id is built on every cache-missed
            // repeat parse of an over-long bare level just to look
            // it up and drop it, and its exact length is already
            // known above.
            let mut built = String::with_capacity(full_len);
            built.push_str(namespace);
            built.push(':');
            built.push_str(path);
            owned = built;
            &owned
        };
        // Repeat parses are the hot case and only read the table; first
        // sight of an id takes the write lock and re-checks, so two
        // threads racing the same new level still get one interned key.
        // An explicit id and a stack-fitting bare/empty-namespace
        // spelling already missed this lookup above (before
        // validation), so only an over-long bare spelling — whose
        // full id was just built — looks up here.
        if !looked_up {
            // As above: release the read guard before the
            // thread-local cache update in `interned_hit`.
            let known = INTERNED
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(full)
                .copied();
            if let Some(known) = known {
                return Ok(interned_hit(known));
            }
        }
        // The write guard likewise ends with this block, before
        // `interned_hit`: first sight and the racing re-check hit
        // both hand back the one interned handle, but neither
        // needs the exclusive lock held across the cache update
        // other threads' parses are waiting behind.
        let known: &'static str = {
            let mut interned = INTERNED.write().unwrap_or_else(|e| e.into_inner());
            if let Some(known) = interned.get(full).copied() {
                known
            } else {
                let leaked: &'static str = Box::leak(full.to_owned().into_boxed_str());
                interned.insert(leaked);
                leaked
            }
        };
        Ok(interned_hit(known))
    }

    #[must_use]
    pub const fn id(self) -> &'static str {
        self.0
    }

    /// The id's namespace (`minecraft` for the built-ins). Every key
    /// `parse`/the constants build is fully namespaced, so the
    /// fallback is unreachable in practice; it keeps the split
    /// total, as `Identifier`'s default-namespace rule would.
    /// Test-only and private: its only readers are the vendored
    /// `Ord` below and this file's tests, both test-only; no
    /// caller outside this file (see module header).
    #[cfg(test)]
    #[must_use]
    fn namespace(self) -> &'static str {
        self.parts().0
    }

    /// The id's path (`the_nether` for the Nether): the spelling
    /// [`Self::builtin`] also accepts bare. `pub(crate) const`
    /// so `dimension`'s const `bedrock_name` table can take the
    /// path from this owner instead of restating the split (see
    /// module header); no caller outside this file uses it yet.
    #[must_use]
    pub(crate) const fn path(self) -> &'static str {
        self.parts().1
    }

    /// The one `namespace:path` split both accessors share; a
    /// colon-less id (unreachable from `parse`/the constants)
    /// takes the default namespace, as `Identifier` would.
    /// Byte-wise and `const` (a `str` pattern split is not
    /// const-stable), so [`Self::path`] can serve const tables:
    /// `:` is one byte, so both cuts land on char boundaries.
    const fn parts(self) -> (&'static str, &'static str) {
        let bytes = self.0.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b':' {
                let (namespace, rest) = self.0.split_at(i);
                return (namespace, rest.split_at(1).1);
            }
            i += 1;
        }
        ("minecraft", self.0)
    }
}

/// Vanilla `ResourceKey.compareTo` (test-only, see module header):
/// every level key shares the one
/// registry (`minecraft:dimension`), so the comparison falls through to
/// `Identifier.compareTo` — path first, then namespace, as
/// [`Identifier`]'s own `Ord` here. That is not the full id's string
/// order: `b:a` sorts before `a:z`, and the built-ins sort
/// overworld < the_end < the_nether, not in dimension-id order.
#[cfg(test)]
impl Ord for LevelKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.path()
            .cmp(other.path())
            .then_with(|| self.namespace().cmp(other.namespace()))
    }
}

#[cfg(test)]
impl PartialOrd for LevelKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Test-only, on `Dimension`'s `Debug` gate (see module header):
/// the canonical id, as vanilla `ResourceKey.toString` prints it.
#[cfg(any(test, feature = "test-support"))]
impl fmt::Debug for LevelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `pad`, not `write_str`, so width/alignment/fill/precision in
        // the format spec are honoured as they are for `str` (the same
        // defect `Identifier`'s formatting already fixed); `Display`
        // delegates here and inherits the same behaviour.
        f.pad(self.0)
    }
}

#[cfg(test)]
impl fmt::Display for LevelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // One formatting body: `Display` is the same canonical id
        // `Debug` prints above, not a second copy of it.
        fmt::Debug::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_namespace_is_minecraft() {
        assert_eq!(LevelKey::parse("the_nether"), Ok(LevelKey::NETHER));
        // The empty-namespace spelling the adapter's dimension-text
        // parser reaches `builtin` for (`:the_nether` has no Bedrock
        // name-table entry) folds to the same built-in.
        assert_eq!(LevelKey::parse(":the_nether"), Ok(LevelKey::NETHER));
        assert_eq!(
            LevelKey::parse("minecraft:overworld"),
            Ok(LevelKey::OVERWORLD)
        );
        // A custom level spelled three ways is one interned key, so
        // registry lookups keyed by any spelling hit the same entry.
        let bare = LevelKey::parse("sky").unwrap();
        let empty_namespace = LevelKey::parse(":sky").unwrap();
        let full = LevelKey::parse("minecraft:sky").unwrap();
        assert_eq!(bare.id(), "minecraft:sky");
        assert!(std::ptr::eq(bare.id(), empty_namespace.id()));
        assert!(std::ptr::eq(bare.id(), full.id()));
    }

    #[test]
    fn invalid_ids_are_rejected() {
        // The error names the bad part, even though the borrowed split
        // that rejected the id does not say which and
        // `Identifier::parse`'s refusal is always the path error.
        assert_eq!(
            LevelKey::parse("Foo:bar"),
            Err("invalid namespace in level id \"Foo:bar\"".to_owned())
        );
        assert_eq!(
            LevelKey::parse("a:b c"),
            Err("invalid path in level id \"a:b c\"".to_owned())
        );
        // A slash / lone `..` in the namespace segment is a namespace
        // error, named as such — not the path error vanilla
        // `Identifier::parse`'s no-split fallback always yields.
        assert_eq!(
            LevelKey::parse("a/b:c"),
            Err("invalid namespace in level id \"a/b:c\"".to_owned())
        );
        // `Identifier`'s lone-`..` namespace refusal applies here too:
        // this file must not grow a second, laxer charset copy.
        assert_eq!(
            LevelKey::parse("..:sky"),
            Err("invalid namespace in level id \"..:sky\"".to_owned())
        );
        // A bare id and an empty namespace have no namespace segment
        // to blame: their bad text is the path.
        assert_eq!(
            LevelKey::parse("Foo"),
            Err("invalid path in level id \"Foo\"".to_owned())
        );
        assert_eq!(
            LevelKey::parse(":Foo"),
            Err("invalid path in level id \":Foo\"".to_owned())
        );
        // An empty path names no level, however it is spelled: `""`
        // must not intern `minecraft:` while `minecraft:` is refused.
        assert!(LevelKey::parse("").is_err());
        assert!(LevelKey::parse("minecraft:").is_err());
        assert!(LevelKey::parse(":").is_err());
    }

    #[test]
    fn custom_ids_are_interned_and_split() {
        let (a, b) = (
            LevelKey::parse("example:sky/high").unwrap(),
            LevelKey::parse("example:sky/high").unwrap(),
        );
        assert_eq!(a, b);
        assert!(std::ptr::eq(a.id(), b.id()));
        assert_eq!((a.namespace(), a.path()), ("example", "sky/high"));
        assert_eq!(a.to_string(), "example:sky/high");
    }

    #[test]
    fn repeat_explicit_parse_answers_from_the_intern_table() {
        // A repeat explicit parse hits the intern table before
        // validation (an exact hit was validated when interned), so
        // pin that the shortcut is exact-match only: the same id
        // returns the one interned key, while a near-miss that was
        // never interned still goes through validation and is
        // refused with the part actually bad, and a different valid
        // id is a different key, not the cached-looking hit.
        let first = LevelKey::parse("example:repeat_explicit").unwrap();
        let repeat = LevelKey::parse("example:repeat_explicit").unwrap();
        assert!(std::ptr::eq(first.id(), repeat.id()));
        assert_eq!(
            LevelKey::parse("Example:repeat_explicit"),
            Err("invalid namespace in level id \"Example:repeat_explicit\"".to_owned())
        );
        assert_eq!(
            LevelKey::parse("example:repeat_explicit "),
            Err("invalid path in level id \"example:repeat_explicit \"".to_owned())
        );
        assert_eq!(
            LevelKey::parse("example:repeat_explicit:extra"),
            Err("invalid path in level id \"example:repeat_explicit:extra\"".to_owned())
        );
        let other = LevelKey::parse("example:repeat_explicit_other").unwrap();
        assert_ne!(first, other);
        // The bare spelling of a `minecraft:` level interned through
        // its full id still resolves to that same key (it takes the
        // post-validation lookup the explicit spelling skips).
        let full = LevelKey::parse("minecraft:repeat_bare").unwrap();
        assert!(std::ptr::eq(
            full.id(),
            LevelKey::parse("repeat_bare").unwrap().id()
        ));
        assert!(std::ptr::eq(
            full.id(),
            LevelKey::parse(":repeat_bare").unwrap().id()
        ));
    }

    #[test]
    fn concurrent_first_parses_intern_one_key() {
        // Threads racing the first parse of one custom level must all get
        // the single interned entry, not one leaked copy each: the write
        // lock re-checks the table the read lock missed.
        let barrier = std::sync::Barrier::new(8);
        let keys: Vec<LevelKey> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        LevelKey::parse("example:concurrent_sky").unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert!(keys.iter().all(|key| std::ptr::eq(key.id(), keys[0].id())));
    }

    #[test]
    fn intern_table_hits_on_a_fresh_thread_return_the_one_key() {
        // The intern-table branches copy the handle out and drop
        // their guard before updating the thread-local cache; pin
        // that every such branch still returns the one interned
        // allocation. A fresh thread has an empty last-parse
        // cache, so its explicit repeat, bare repeat and first
        // sight all take the table paths, not the cache.
        let explicit = LevelKey::parse("example:lock_release_explicit").unwrap();
        let bare = LevelKey::parse("minecraft:lock_release_bare").unwrap();
        let (explicit_id, bare_id, first_id) = std::thread::spawn(|| {
            (
                LevelKey::parse("example:lock_release_explicit")
                    .unwrap()
                    .id(),
                LevelKey::parse("lock_release_bare").unwrap().id(),
                LevelKey::parse("example:lock_release_first").unwrap().id(),
            )
        })
        .join()
        .unwrap();
        assert!(std::ptr::eq(explicit_id, explicit.id()));
        assert!(std::ptr::eq(bare_id, bare.id()));
        assert!(std::ptr::eq(
            first_id,
            LevelKey::parse("example:lock_release_first").unwrap().id()
        ));
    }

    #[test]
    fn repeat_bare_parse_answers_from_the_intern_table_before_validation() {
        // A cache-missed repeat bare/empty-namespace parse whose full
        // id fits the stack buffer answers from the intern table
        // before validation (an exact hit was validated when
        // interned); pin that the shortcut is exact-match only: a
        // fresh thread (empty last-parse cache) gets the one interned
        // key by either spelling, an invalid near-miss still falls
        // through to validation and is refused as a bad path, a
        // different valid bare id is a different key, and an
        // over-long bare id — which keeps the validate-first order —
        // still interns as one key across spellings.
        let full = LevelKey::parse("minecraft:prevalidation_bare").unwrap();
        let (bare_id, empty_namespace_id) = std::thread::spawn(|| {
            (
                LevelKey::parse("prevalidation_bare").unwrap().id(),
                LevelKey::parse(":prevalidation_bare").unwrap().id(),
            )
        })
        .join()
        .unwrap();
        assert!(std::ptr::eq(bare_id, full.id()));
        assert!(std::ptr::eq(empty_namespace_id, full.id()));
        assert_eq!(
            LevelKey::parse("Prevalidation_bare"),
            Err("invalid path in level id \"Prevalidation_bare\"".to_owned())
        );
        assert_eq!(
            LevelKey::parse("::prevalidation_bare"),
            Err("invalid path in level id \"::prevalidation_bare\"".to_owned())
        );
        assert_eq!(
            LevelKey::parse(":prevalidation_bare "),
            Err("invalid path in level id \":prevalidation_bare \"".to_owned())
        );
        assert!(LevelKey::parse("").is_err());
        assert!(LevelKey::parse(":").is_err());
        let other = LevelKey::parse("prevalidation_bare_other").unwrap();
        assert_ne!(full, other);
        assert_eq!(other.id(), "minecraft:prevalidation_bare_other");
        let long_path = format!("prevalidation_long_{}", "a".repeat(110));
        assert!(long_path.len() + "minecraft:".len() > 128);
        let long_bare = LevelKey::parse(&long_path).unwrap();
        assert_eq!(long_bare.id(), format!("minecraft:{long_path}"));
        assert!(std::ptr::eq(
            long_bare.id(),
            LevelKey::parse(&format!(":{long_path}")).unwrap().id()
        ));
        assert!(std::ptr::eq(
            long_bare.id(),
            LevelKey::parse(&format!("minecraft:{long_path}"))
                .unwrap()
                .id()
        ));
    }

    #[test]
    fn builtins_are_the_three_vanilla_levels() {
        // Bedrock dimension-id order (0, 1, 2), and `builtin` is
        // exactly this table: each entry round-trips by full id and
        // bare path, a custom level is in neither.
        assert_eq!(
            LevelKey::BUILTINS,
            [LevelKey::OVERWORLD, LevelKey::NETHER, LevelKey::END]
        );
        // `path` is const, so a caller const table (dimension's
        // `bedrock_name`) can derive its spellings from here.
        const NETHER_PATH: &str = LevelKey::NETHER.path();
        assert_eq!(NETHER_PATH, "the_nether");
        for key in LevelKey::BUILTINS {
            assert_eq!(LevelKey::builtin(key.id()), Some(key));
            assert_eq!(LevelKey::builtin(key.path()), Some(key));
            assert_eq!(key.namespace(), "minecraft");
        }
        assert!(!LevelKey::BUILTINS
            .contains(&LevelKey::parse("example:sky").unwrap()));
    }

    #[test]
    fn ordering_is_by_path_then_namespace() {
        // `Identifier.compareTo`, not full-id string order: path decides
        // first, so `b:a` precedes `a:z` even though `"a:z" < "b:a"`.
        let a_z = LevelKey::parse("a:z").unwrap();
        let b_a = LevelKey::parse("b:a").unwrap();
        assert!(b_a < a_z);
        // Same path: namespace breaks the tie.
        assert!(LevelKey::parse("a:same").unwrap() < LevelKey::parse("b:same").unwrap());
        // Equal keys compare equal, however spelled.
        assert_eq!(
            LevelKey::parse("the_end").unwrap().cmp(&LevelKey::END),
            Ordering::Equal
        );
        // The built-ins sort by path, not dimension id (0, 1, 2).
        let mut builtins = [LevelKey::NETHER, LevelKey::END, LevelKey::OVERWORLD];
        builtins.sort();
        assert_eq!(
            builtins,
            [LevelKey::OVERWORLD, LevelKey::END, LevelKey::NETHER]
        );
    }

    #[test]
    fn bedrock_aliases_are_not_level_keys() {
        // `nether`/`end` are Bedrock command aliases owned by
        // `Dimension::from_bedrock_name`, not level paths: parsing
        // them names the distinct custom levels `minecraft:nether`/
        // `minecraft:end` (which a data pack may register), never
        // the built-in Nether/End, and `builtin` refuses them so
        // the alias layer — not this table — resolves the text.
        for (alias, builtin) in [("nether", LevelKey::NETHER), ("end", LevelKey::END)] {
            assert_eq!(LevelKey::builtin(alias), None, "{alias:?}");
            assert_eq!(LevelKey::builtin(&format!("minecraft:{alias}")), None);
            let custom = LevelKey::parse(alias).unwrap();
            assert_ne!(custom, builtin);
            assert_eq!(custom.id(), format!("minecraft:{alias}"));
            // Bare and full spellings are the one interned custom key.
            assert!(std::ptr::eq(
                custom.id(),
                LevelKey::parse(&format!("minecraft:{alias}")).unwrap().id()
            ));
        }
        // Malformed namespace spellings never fold to a built-in:
        // a second colon is path text `Identifier` refuses, and a
        // doubled leading colon is not the empty namespace.
        for id in ["minecraft:custom:the_nether", "::the_end", "minecraft::the_end"] {
            assert_eq!(LevelKey::builtin(id), None, "{id:?}");
            assert!(LevelKey::parse(id).is_err(), "{id:?}");
        }
        // Debug is the canonical id (the `Dimension::Custom` arm
        // prints through it), not a storage layout.
        assert_eq!(format!("{:?}", LevelKey::NETHER), "minecraft:the_nether");
    }

    #[test]
    fn builtin_classifies_unbounded_text_without_interning() {
        // The classifier command/plugin dimension text goes through:
        // every spelling `parse` folds to a built-in is named, and a
        // custom or invalid id is `None` — never an interned entry.
        for (id, key) in [
            ("overworld", LevelKey::OVERWORLD),
            (":overworld", LevelKey::OVERWORLD),
            ("minecraft:overworld", LevelKey::OVERWORLD),
            ("the_nether", LevelKey::NETHER),
            (":the_nether", LevelKey::NETHER),
            ("minecraft:the_nether", LevelKey::NETHER),
            ("the_end", LevelKey::END),
            (":the_end", LevelKey::END),
            ("minecraft:the_end", LevelKey::END),
        ] {
            assert_eq!(LevelKey::builtin(id), Some(key), "{id:?}");
        }
        for id in [
            "example:sky",
            "custom:the_nether",
            "nether",
            "end",
            "",
            "Foo:bar",
        ] {
            assert_eq!(LevelKey::builtin(id), None, "{id:?}");
        }
    }

    #[test]
    fn builtin_length_reject_keeps_the_longest_spelling() {
        // The length reject in `builtin` must refuse only text
        // longer than every accepted spelling: the longest one
        // (`minecraft:the_nether`, 20 bytes) still classifies, so
        // an off-by-one (`>=` for `>`) cannot silently drop the
        // Nether's full id, while one byte past it — a suffixed or
        // prefixed near-miss, or arbitrarily long unbounded command
        // text — is `None`.
        assert_eq!(LevelKey::NETHER.id().len(), 20);
        assert_eq!(
            LevelKey::builtin(LevelKey::NETHER.id()),
            Some(LevelKey::NETHER)
        );
        for id in [
            "minecraft:the_netherx",
            "xminecraft:the_nether",
            "minecraft:the_nether ",
        ] {
            assert_eq!(id.len(), 21, "{id:?}");
            assert_eq!(LevelKey::builtin(id), None, "{id:?}");
        }
        assert_eq!(LevelKey::builtin(&"x".repeat(4096)), None);
    }

    #[test]
    fn builtin_normalisation_strips_at_most_one_prefix() {
        // `builtin` strips one prefix (empty or default namespace)
        // and then demands an exact built-in path: a doubled prefix
        // must not fold by stripping twice, and a namespace merely
        // starting with the default one is foreign, not vanilla.
        for id in [
            ":minecraft:the_nether",
            "minecraft:minecraft:the_nether",
            "minecraft::the_nether",
            "::the_nether",
            "custom:the_nether",
            "minecraftx:the_nether",
            "minecraft",
            "minecraft:",
            ":",
        ] {
            assert_eq!(LevelKey::builtin(id), None, "{id:?}");
        }
        // The single-prefix spellings still classify (the full table
        // is pinned by `builtin_classifies_unbounded_text_without_interning`).
        assert_eq!(
            LevelKey::builtin("minecraft:the_nether"),
            Some(LevelKey::NETHER)
        );
        assert_eq!(LevelKey::builtin(":the_nether"), Some(LevelKey::NETHER));
    }

    #[test]
    fn builtin_length_dispatch_still_demands_the_exact_path() {
        // Regression for dispatching `builtin` on the normalised
        // path's length: the dispatch only picks the one level that
        // could match, it must not accept on length alone — a
        // same-length near-miss of each built-in path is `None` in
        // every spelling, a path of no built-in length is `None`,
        // and each exact path still classifies in every spelling.
        for (near_miss, key) in [
            ("overworlx", LevelKey::OVERWORLD),
            ("the_nethex", LevelKey::NETHER),
            ("the_enx", LevelKey::END),
        ] {
            assert_eq!(near_miss.len(), key.path().len(), "{near_miss:?}");
            for id in [
                near_miss.to_owned(),
                format!(":{near_miss}"),
                format!("minecraft:{near_miss}"),
            ] {
                assert_eq!(LevelKey::builtin(&id), None, "{id:?}");
            }
            for id in [
                key.path().to_owned(),
                format!(":{}", key.path()),
                key.id().to_owned(),
            ] {
                assert_eq!(LevelKey::builtin(&id), Some(key), "{id:?}");
            }
        }
        // Lengths no built-in path has (shorter than the End's,
        // between the three, and past the Nether's within the
        // overall length bound) name no built-in, however spelled.
        for id in ["a", "the_en", "overworldx", "minecraft:sky", ":sky_world"] {
            assert_eq!(LevelKey::builtin(id), None, "{id:?}");
        }
    }

    #[test]
    fn last_parse_cache_bare_length_gate_serves_only_the_bare_spelling() {
        // Regression for the bare-spelling length gate in
        // `last_parsed_hit`: a bare ask is exactly `minecraft:`
        // shorter than the cached full id, so the gate must still
        // serve the bare and empty-namespace spellings of the
        // cached level, while a one-byte-longer or one-byte-shorter
        // bare ask is a different level (never the cached one), a
        // full-id ask at the other entry still hits exactly, and a
        // foreign level sharing the path — the same-length ask the
        // gate lets through to the namespace strip — does not
        // answer for the bare spelling.
        let full = LevelKey::parse("minecraft:bare_gate_sky").unwrap();
        let other = LevelKey::parse("example:bare_gate_other").unwrap();
        assert!(std::ptr::eq(
            LevelKey::parse("bare_gate_sky").unwrap().id(),
            full.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse(":bare_gate_sky").unwrap().id(),
            full.id()
        ));
        // Full-id asks alternating past the other entry: exact hits,
        // not bare derivations.
        assert!(std::ptr::eq(
            LevelKey::parse("example:bare_gate_other").unwrap().id(),
            other.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse("minecraft:bare_gate_sky").unwrap().id(),
            full.id()
        ));
        let longer = LevelKey::parse("bare_gate_skyx").unwrap();
        assert_ne!(longer, full);
        assert_eq!(longer.id(), "minecraft:bare_gate_skyx");
        let shorter = LevelKey::parse("bare_gate_sk").unwrap();
        assert_ne!(shorter, full);
        assert_eq!(shorter.id(), "minecraft:bare_gate_sk");
        // The cached level is still served bare after those misses
        // evicted/reordered the entries, and a doubled empty
        // namespace is still refused, not folded by the gate.
        assert!(std::ptr::eq(
            LevelKey::parse("bare_gate_sky").unwrap().id(),
            full.id()
        ));
        assert!(LevelKey::parse("::bare_gate_sky").is_err());
        let foreign = LevelKey::parse("example:bare_gate_sky").unwrap();
        assert_ne!(foreign, full);
        assert!(std::ptr::eq(
            LevelKey::parse("bare_gate_sky").unwrap().id(),
            full.id()
        ));
    }

    #[test]
    fn equality_is_by_id_not_pointer_identity() {
        // The identity fast path in `PartialEq` is a shortcut, not
        // the definition: an equal id behind a different allocation
        // (a built-in literal inlined in another crate need not
        // merge with this one) is the same key, hash included, so
        // registry-map lookups by either spelling hit one entry.
        use std::collections::HashSet;
        use std::hash::{Hash, Hasher};
        fn hash_of(key: LevelKey) -> u64 {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut hasher);
            hasher.finish()
        }
        let foreign: &'static str =
            Box::leak("example:ptr_identity_sky".to_owned().into_boxed_str());
        let foreign_key = LevelKey(foreign);
        let interned = LevelKey::parse("example:ptr_identity_sky").unwrap();
        assert!(!std::ptr::eq(foreign_key.id(), interned.id()));
        assert_eq!(foreign_key, interned);
        assert_eq!(hash_of(foreign_key), hash_of(interned));
        assert!(HashSet::from([interned]).contains(&foreign_key));
        let nether_copy: &'static str =
            Box::leak("minecraft:the_nether".to_owned().into_boxed_str());
        assert_eq!(LevelKey(nether_copy), LevelKey::NETHER);
        // Same length differing in the last byte, and a strict
        // prefix, are different keys however they are allocated.
        assert_ne!(
            interned,
            LevelKey::parse("example:ptr_identity_skx").unwrap()
        );
        assert_ne!(interned, LevelKey::parse("example:ptr_identity_sk").unwrap());
    }

    #[test]
    fn display_and_debug_honour_formatter_width_and_precision() {
        // `Display`/`Debug` honour the format spec's width, alignment,
        // fill and precision, as `str` formatting does: a bare
        // `write_str` ignored all of them, so `{:>23}` on the Nether
        // key (20 chars) came out unpadded.
        let key = LevelKey::NETHER;
        assert_eq!(format!("{key:>23}"), "   minecraft:the_nether");
        assert_eq!(format!("{key:<23}|"), "minecraft:the_nether   |");
        assert_eq!(format!("{key:*>23}"), "***minecraft:the_nether");
        assert_eq!(format!("{key:.9}"), "minecraft");
        assert_eq!(format!("{key:>23?}"), "   minecraft:the_nether");
        assert_eq!(format!("{key:.9?}"), "minecraft");
    }

    #[test]
    fn repeat_bare_parses_at_stack_buffer_boundary_intern_one_key() {
        // A bare/empty-namespace repeat parse builds `minecraft:{path}`
        // in a 128-byte stack buffer for the intern lookup instead of
        // allocating: pin both sides of that boundary (full id exactly
        // 128 bytes, then 129, which takes the owned path) so an
        // off-by-one there cannot split one level into two keys or
        // truncate its id, and a longer owned-path id (210 bytes)
        // so the owned construction — one exact-capacity allocation
        // now, not `format!` growing piece by piece — is pinned
        // well past the boundary too, not just at it. `minecraft:`
        // is 10 bytes, so the paths are 118, 119 and 200 bytes.
        for path_len in [118, 119, 200] {
            let path = format!("sky{}", "a".repeat(path_len - 3));
            assert_eq!(path.len(), path_len);
            let bare = LevelKey::parse(&path).unwrap();
            let empty_namespace = LevelKey::parse(&format!(":{path}")).unwrap();
            let full = LevelKey::parse(&format!("minecraft:{path}")).unwrap();
            assert_eq!(bare.id(), format!("minecraft:{path}"));
            assert_eq!(bare.id().len(), path_len + 10);
            assert!(std::ptr::eq(bare.id(), empty_namespace.id()));
            assert!(std::ptr::eq(bare.id(), full.id()));
        }
    }

    #[test]
    fn last_parse_cache_serves_the_same_level_only() {
        // The thread-local last-parse cache answers a repeat parse
        // of the same level without the intern table; pin that it
        // serves nothing else: alternating levels each return
        // their own one interned key (a stale entry must not leak
        // across), a bare spelling folds to the same key, an
        // invalid near-miss of the cached id is still refused, and
        // a built-in parsed in between is the built-in, not the
        // cached custom level.
        let a = LevelKey::parse("example:last_parse_a").unwrap();
        let b = LevelKey::parse("example:last_parse_b").unwrap();
        for _ in 0..3 {
            assert!(std::ptr::eq(
                LevelKey::parse("example:last_parse_a").unwrap().id(),
                a.id()
            ));
            assert!(std::ptr::eq(
                LevelKey::parse("example:last_parse_b").unwrap().id(),
                b.id()
            ));
        }
        // The interned allocation handed back (`key.id()`): the
        // identity hit, same key.
        assert!(std::ptr::eq(LevelKey::parse(a.id()).unwrap().id(), a.id()));
        let bare = LevelKey::parse("last_parse_bare").unwrap();
        assert!(std::ptr::eq(
            LevelKey::parse(":last_parse_bare").unwrap().id(),
            bare.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse("minecraft:last_parse_bare").unwrap().id(),
            bare.id()
        ));
        assert_eq!(
            LevelKey::parse("Example:last_parse_a"),
            Err("invalid namespace in level id \"Example:last_parse_a\"".to_owned())
        );
        assert_eq!(LevelKey::parse("the_nether"), Ok(LevelKey::NETHER));
        assert!(std::ptr::eq(
            LevelKey::parse("example:last_parse_a").unwrap().id(),
            a.id()
        ));
    }

    #[test]
    fn last_parse_cache_bare_spellings_hit_only_the_minecraft_level() {
        // Regression for serving bare/empty-namespace spellings from
        // the last-parse cache: they name the cached level only when
        // its namespace is the default one. A cached foreign level's
        // bare path is the distinct `minecraft:` level, an invalid
        // near-miss is still refused, and a built-in spelling is
        // never shadowed by a cached custom `minecraft:nether`.
        let full = LevelKey::parse("minecraft:last_parse_bare_cache").unwrap();
        assert!(std::ptr::eq(
            LevelKey::parse("last_parse_bare_cache").unwrap().id(),
            full.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse(":last_parse_bare_cache").unwrap().id(),
            full.id()
        ));
        assert_eq!(
            LevelKey::parse("Last_parse_bare_cache"),
            Err("invalid path in level id \"Last_parse_bare_cache\"".to_owned())
        );
        assert!(LevelKey::parse("").is_err());
        assert!(LevelKey::parse(":").is_err());
        // The same bare path while a foreign level is cached must
        // not answer with that level: it is `minecraft:`'s level.
        let foreign = LevelKey::parse("example:last_parse_bare_cache").unwrap();
        let bare = LevelKey::parse("last_parse_bare_cache").unwrap();
        assert_ne!(bare, foreign);
        assert!(std::ptr::eq(bare.id(), full.id()));
        assert!(std::ptr::eq(
            LevelKey::parse(":last_parse_bare_cache").unwrap().id(),
            full.id()
        ));
        // `nether` bare is the cached custom level; the built-in
        // spellings still answer before the cache is consulted.
        let custom_nether = LevelKey::parse("minecraft:nether").unwrap();
        assert!(std::ptr::eq(
            LevelKey::parse("nether").unwrap().id(),
            custom_nether.id()
        ));
        assert_eq!(LevelKey::parse("the_nether"), Ok(LevelKey::NETHER));
        assert_eq!(LevelKey::parse(":the_nether"), Ok(LevelKey::NETHER));
    }

    #[test]
    fn last_parse_cache_serves_an_alternating_pair() {
        // Regression for the two-entry last-parse cache: alternating
        // between two custom levels must keep returning each level's
        // own one interned key — exact spellings, the bare and
        // empty-namespace spellings of the `minecraft:` one, and the
        // interned allocation handed back — never the other entry's
        // key. A third level evicts the least recent entry without
        // going stale (the evicted level still parses to itself),
        // an invalid near-miss of a cached id is still refused, and
        // a foreign level sharing the bare path does not shadow the
        // `minecraft:` level the bare spelling names.
        let a = LevelKey::parse("example:alternating_pair_a").unwrap();
        let b = LevelKey::parse("minecraft:alternating_pair_b").unwrap();
        for _ in 0..3 {
            assert!(std::ptr::eq(
                LevelKey::parse("example:alternating_pair_a").unwrap().id(),
                a.id()
            ));
            assert!(std::ptr::eq(
                LevelKey::parse("alternating_pair_b").unwrap().id(),
                b.id()
            ));
            assert!(std::ptr::eq(
                LevelKey::parse(":alternating_pair_b").unwrap().id(),
                b.id()
            ));
            assert!(std::ptr::eq(LevelKey::parse(b.id()).unwrap().id(), b.id()));
        }
        let c = LevelKey::parse("example:alternating_pair_c").unwrap();
        for (id, key) in [
            ("example:alternating_pair_a", a),
            ("alternating_pair_b", b),
            ("example:alternating_pair_c", c),
        ] {
            assert!(std::ptr::eq(LevelKey::parse(id).unwrap().id(), key.id()));
        }
        assert_eq!(
            LevelKey::parse("Example:alternating_pair_a"),
            Err("invalid namespace in level id \"Example:alternating_pair_a\"".to_owned())
        );
        assert_eq!(LevelKey::parse("the_end"), Ok(LevelKey::END));
        let foreign_b = LevelKey::parse("example:alternating_pair_b").unwrap();
        assert_ne!(foreign_b, b);
        assert!(std::ptr::eq(
            LevelKey::parse("alternating_pair_b").unwrap().id(),
            b.id()
        ));
        // With the foreign level most recent and the `minecraft:`
        // level second, the bare spelling still names the second
        // entry, not the foreign front entry sharing its path.
        assert!(std::ptr::eq(
            LevelKey::parse("example:alternating_pair_b").unwrap().id(),
            foreign_b.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse("alternating_pair_b").unwrap().id(),
            b.id()
        ));
    }

    #[test]
    fn last_parse_cache_identity_hits_alternate_and_reject_prefix_slices() {
        // Regression for checking both entries' identity before any
        // content compare: handing back each interned allocation
        // (`key.id()`) in alternation returns that entry's own key
        // every time, and a prefix slice of an interned allocation
        // — same pointer, shorter length — is the bare level it
        // spells, never the cached level it was sliced from.
        let a = LevelKey::parse("example:identity_pair_a").unwrap();
        let b = LevelKey::parse("example:identity_pair_b").unwrap();
        for _ in 0..3 {
            assert!(std::ptr::eq(LevelKey::parse(a.id()).unwrap().id(), a.id()));
            assert!(std::ptr::eq(LevelKey::parse(b.id()).unwrap().id(), b.id()));
        }
        let prefix = LevelKey::parse(&a.id()[..7]).unwrap();
        assert_ne!(prefix, a);
        assert_eq!(prefix.id(), "minecraft:example");
        assert!(std::ptr::eq(LevelKey::parse(a.id()).unwrap().id(), a.id()));
    }

    #[test]
    fn last_parse_cache_exact_and_bare_hits_interleave_per_entry() {
        // Regression for the exact-hit short-circuit in
        // `last_parsed_hit` (an exact hit no longer derives the
        // bare spelling) and its single thread-local access: exact,
        // bare and empty-namespace hits on either entry — each
        // promoting the second entry — must keep returning that
        // entry's own one interned key, and an exact hit on a
        // foreign level sharing a cached `minecraft:` level's path
        // must not make the bare spelling name the foreign level.
        let a = LevelKey::parse("minecraft:exact_shortcut_a").unwrap();
        let b = LevelKey::parse("minecraft:exact_shortcut_b").unwrap();
        // Exact hit on the second entry, then bare and
        // empty-namespace hits alternating between the pair.
        assert!(std::ptr::eq(
            LevelKey::parse("minecraft:exact_shortcut_a").unwrap().id(),
            a.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse("exact_shortcut_b").unwrap().id(),
            b.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse(":exact_shortcut_a").unwrap().id(),
            a.id()
        ));
        assert!(std::ptr::eq(LevelKey::parse(b.id()).unwrap().id(), b.id()));
        // The foreign level with `a`'s path: its exact spelling is
        // itself, the bare spelling stays `minecraft:`'s level,
        // whichever of the two was parsed most recently.
        let foreign = LevelKey::parse("example:exact_shortcut_a").unwrap();
        assert_ne!(foreign, a);
        assert!(std::ptr::eq(
            LevelKey::parse("exact_shortcut_a").unwrap().id(),
            a.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse("example:exact_shortcut_a").unwrap().id(),
            foreign.id()
        ));
        assert!(std::ptr::eq(
            LevelKey::parse("exact_shortcut_a").unwrap().id(),
            a.id()
        ));
        // Near-misses of a cached id are still refused, not served
        // by either the exact or the bare check.
        assert_eq!(
            LevelKey::parse("minecraft:exact_shortcut_a "),
            Err("invalid path in level id \"minecraft:exact_shortcut_a \"".to_owned())
        );
        assert_eq!(
            LevelKey::parse("Exact_shortcut_a"),
            Err("invalid path in level id \"Exact_shortcut_a\"".to_owned())
        );
    }
}

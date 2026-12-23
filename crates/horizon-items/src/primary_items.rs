//! The mods' `isPrimaryItemFor` answers (`ItemPart::is_primary_item_for`), held by the
//! enchantment registry snapshot they were resolved for and read by enchantment selection
//! ([`Enchantments::available_results`](crate::enchant::Enchantments::available_results)).
//!
//! Selection runs inside the loot, trade and spawn-gear rolls, which hold the level's random,
//! so it can't ask a part there. The logical server asks each item's parts once per
//! registered enchantment when its parts install (world open and `/reload`) and stores the
//! answers that differ from vanilla's on the [`Enchantments`](crate::enchant::Enchantments)
//! its stations, items and loot share, as `MobData` holds the resolved `isPathfindable`
//! answers. Each snapshot keeps its own answers; the server retires them when its world
//! closes. Selection reads them with one check when there are none.
//!
//! Bedrock status: the read side is live in production selection.
//! `Enchantments::bedrock_available_results` (`enchant.rs`) consults
//! [`PrimaryAnswerTable::answer`] for every non-book candidate before
//! falling back to the seeded `primary_items` set, and the server
//! reaches it through `src/gameplay.rs` `available_enchants` and
//! `select_table_enchants` -> `bedrock_select`; the Java-shaped
//! `available_results` loot path reads it the same way. The former
//! local candidate/selection duplicate in `src/gameplay.rs` is
//! deleted: its `enchant_primary` only derives the registry's seeded
//! Bedrock `primary_items` data at build time, it does not select.
//! No Bedrock producer installs differing answers yet (velors has no
//! mod parts answering `isPrimaryItemFor`, and the accessor is
//! crate-internal), so in production the table stays empty.
//! The module is declared `pub(crate)` in `lib.rs` and every item
//! in it is `pub(crate)` or narrower: no caller outside this crate
//! reads or installs answers. `install`/`clear` (and their
//! `spelling_rank` helper) have no production caller
//! yet -- only this crate's tests -- so they are `#[cfg(test)]`,
//! compile-enforced out of production, as retained parity for the
//! future parts/plugin producer, not as live wiring; that producer
//! must re-promote them in the same change that wires it.
//! Selection is exactly the seeded Bedrock primary sets -- Horizon's
//! own no-parts state, not a fake install. A future parts/plugin
//! producer inside this crate only has to re-promote and call
//! `install` here for selection output to change, as the
//! Bedrock-path test below pins.
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

/// Per item id, the enchantments whose `isPrimaryItem` answer a part changed, and the answer.
pub(crate) type PrimaryAnswers = HashMap<Arc<str>, HashMap<Arc<str>, bool>>;

/// One registry snapshot's resolved answers: written when the server installs its parts,
/// read by every selection over that snapshot.
#[derive(Default)]
pub(crate) struct PrimaryAnswerTable {
    answers: RwLock<PrimaryAnswers>,
    /// Whether `answers` holds any answer: selection's one check when none does.
    any: AtomicBool,
}

impl Clone for PrimaryAnswerTable {
    fn clone(&self) -> Self {
        let answers = self.read().clone();
        // Derive `any` from the cloned answers, not a separate load of
        // `self.any`: an install/clear landing between the snapshot above
        // and such a load would leave the clone's flag contradicting its
        // answers (non-empty answers with `any == false` make `answer`
        // always return `None`; empty answers with `any == true` break
        // `is_empty`). The snapshot is the one consistent source. Count
        // reachable pairs, not item rows: a row whose enchantment map is
        // empty stores no answer, so deriving from the outer map alone
        // left such a clone reporting non-empty while every `answer`
        // returned `None` -- the flag contradicting the answers again.
        // A pair stored under an empty or non-canonical key is just as
        // unreachable: `answer` canonicalises both lookup ids and the
        // curse fallback forms are canonical, so it can never be read
        // back, yet counting its row left a clone of a hand-built or
        // pre-canonicalisation state non-empty forever, probed by
        // every selection roll while serving nothing. A key
        // `canonical_id` borrows is already canonical (and non-empty),
        // which is exactly the spelling a lookup can match.
        let any = AtomicBool::new(answers.iter().any(|(item, by_enchantment)| {
            matches!(canonical_id(item), Cow::Borrowed(_))
                && by_enchantment
                    .keys()
                    .any(|enchantment| matches!(canonical_id(enchantment), Cow::Borrowed(_)))
        }));
        Self {
            answers: RwLock::new(answers),
            any,
        }
    }
}

/// Canonicalise through the crate's single id owner
/// ([`crate::recipe_sources::qualified`]): bare ids gain the
/// `minecraft` namespace, surrounding whitespace/ASCII case and an
/// empty namespace normalise, and structurally invalid ids (empty,
/// empty path, a second colon, whitespace inside a part) become the
/// empty string. Bedrock callers commonly carry short names
/// (`iron_sword`, `sharpness`) while selection looks up qualified ids
/// (`minecraft:iron_sword`, `minecraft:sharpness`), so both sides of
/// this table must canonicalise the same way instead of silently
/// never matching; keeping a second, weaker canonicaliser here let
/// `" Iron_Sword "`, `":iron_sword"` and invalid ids install as
/// unreachable answers that still made the table non-empty.
fn canonical_id(id: &str) -> Cow<'_, str> {
    // Selection's hot path already passes canonical qualified ids;
    // borrow those instead of allocating per candidate. Anything
    // else goes through the owner above, so this fast path only
    // recognises spellings `qualified` would return unchanged.
    // The overwhelmingly common registry namespace is recognised
    // by its fixed prefix first: `minecraft` is a valid namespace
    // by construction, so those ids skip both the `split_once`
    // scan for the colon and the per-byte namespace charset scan,
    // leaving only the path validation (which still refuses an
    // empty path, a second colon, whitespace and case variants,
    // exactly as the general path below does). Every other
    // spelling -- custom namespaces, case/whitespace variants,
    // bare ids -- falls through to the general check unchanged.
    if let Some(path) = id.strip_prefix("minecraft:") {
        // An invalid path here cannot pass the general check
        // either (it requires the same non-empty, valid path),
        // so go straight to the owner instead of rescanning.
        return if !path.is_empty()
            && horizon_core::identifier::Identifier::is_valid_path(path)
        {
            Cow::Borrowed(id)
        } else {
            Cow::Owned(crate::recipe_sources::qualified(id))
        };
    }
    let already_canonical = id.split_once(':').is_some_and(|(namespace, path)| {
        !namespace.is_empty()
            && !path.is_empty()
            // No separate second-colon scan of `path`: `:` is
            // outside the path charset, so `is_valid_path` below
            // already refuses `minecraft:iron_sword:extra`, and
            // rescanning the whole path for it on every candidate
            // of a selection roll was a third pass over the id
            // that could never change the answer.
            // Delegate the charset to Horizon's identifier owner: a
            // whitespace/case-only check let `mine$craft:entry`,
            // `minecraft:entry!` and `..:entry` borrow as "canonical"
            // even though `qualified` refuses them, so they installed
            // as unreachable answers that kept the table non-empty.
            && horizon_core::identifier::Identifier::is_valid_namespace(namespace)
            && horizon_core::identifier::Identifier::is_valid_path(path)
    });
    if already_canonical {
        Cow::Borrowed(id)
    } else {
        Cow::Owned(crate::recipe_sources::qualified(id))
    }
}

/// The curse alias forms a lookup may fall back to, in
/// `Enchantments::get`'s precedence order, when no answer is
/// stored under the exact id selection asked for: the registry
/// id is `minecraft:curse_of_binding` /
/// `minecraft:curse_of_vanishing`, but a Bedrock producer answers
/// for `binding` / `vanishing` (Java datapack spelling
/// `binding_curse` / `vanishing_curse`), and without the fallback
/// such an answer installed under an id selection never looks up
/// and silently never applied. The forms are a fallback only,
/// never a storage collapse: collapsing every form onto
/// `curse_of_*` at install (the former `canonical_enchantment_id`)
/// conflated a datapack's own distinct `minecraft:binding` entry
/// -- which `Enchantments::get` resolves exact-entry-first,
/// precisely so it is never shadowed by the alias -- with the
/// curse entry, so whichever answer won the install merge was
/// served for both registry entries and the other was lost.
/// Only the vanilla namespace aliases; `test:binding` is its
/// own enchantment and has no fallback forms.
///
/// The two fallback forms for `canonical`, exact form already
/// excluded, in precedence order. Returning the full three-form
/// list and filtering the exact form out at lookup (the former
/// shape) paid three string compares against the canonical id on
/// every curse candidate whose item row existed, only to discard
/// a form the exact probe had just missed; the match already
/// knows which spelling was asked for, so each arm names its two
/// fallbacks directly. Overall precedence is unchanged:
/// `curse_of_*` before `*_curse` before the bare form, with the
/// exact id always probed before either fallback.
fn curse_fallback_forms(canonical: &str) -> Option<&'static [&'static str; 2]> {
    match canonical {
        "minecraft:curse_of_binding" => {
            Some(&["minecraft:binding_curse", "minecraft:binding"])
        }
        "minecraft:binding_curse" => {
            Some(&["minecraft:curse_of_binding", "minecraft:binding"])
        }
        "minecraft:binding" => Some(&[
            "minecraft:curse_of_binding",
            "minecraft:binding_curse",
        ]),
        "minecraft:curse_of_vanishing" => {
            Some(&["minecraft:vanishing_curse", "minecraft:vanishing"])
        }
        "minecraft:vanishing_curse" => {
            Some(&["minecraft:curse_of_vanishing", "minecraft:vanishing"])
        }
        "minecraft:vanishing" => Some(&[
            "minecraft:curse_of_vanishing",
            "minecraft:vanishing_curse",
        ]),
        _ => None,
    }
}

/// Precedence between spellings of one canonical id, lowest first:
/// an explicitly namespaced spelling beats a
/// bare/empty-namespace one, and the exact canonical spelling beats
/// a case/whitespace variant of the same rank. The original
/// spelling is the final tie-breaker so conflicting variants
/// resolve deterministically instead of by hash iteration order.
/// Curse alias forms (`binding` against `curse_of_binding`) never
/// rank against each other here: they are separate stored ids,
/// and [`PrimaryAnswerTable::answer`] resolves them exact-first
/// with the alias forms as fallback (see [`curse_fallback_forms`]).
#[cfg(test)] // only `install` (test-only) ranks spellings
fn spelling_rank<'a>(id: &'a str, canonical: &str) -> (bool, bool, &'a str) {
    let explicit_namespace = id
        .split_once(':')
        .is_some_and(|(namespace, _)| !namespace.trim().is_empty());
    (explicit_namespace, id == canonical, id)
}

impl PrimaryAnswerTable {
    fn read(&self) -> std::sync::RwLockReadGuard<'_, PrimaryAnswers> {
        self.answers.read().unwrap_or_else(PoisonError::into_inner)
    }
    /// Replace the stored answers with `answers`: only those that differ from vanilla's. An
    /// empty table retires them. Item/enchantment ids are stored
    /// canonicalised (see [`canonical_id`]); invalid ids are dropped,
    /// so a table of only invalid answers is empty, not a permanent
    /// non-empty table selection must probe on every roll.
    #[cfg(test)] // no production producer yet; tests only
    pub(crate) fn install(&self, answers: PrimaryAnswers) {
        // Merge per (item, enchantment) pair, not per item:
        // differently spelled entries for the same item both
        // contribute, and each pair's winning spelling is decided
        // by both spellings together (see `spelling_rank`). A
        // curse alias form is stored under its own canonical id
        // (`minecraft:binding` stays `minecraft:binding`), not
        // collapsed onto `curse_of_*`: an alias may name a
        // distinct registry entry, and collapsing made the two
        // entries' answers overwrite each other here, with the
        // survivor then served for both at lookup, contradicting
        // `Enchantments::get`'s exact-entry-first curse
        // resolution. `answer` applies the alias forms as a
        // fallback only when the exact id has no answer. Both
        // original spellings are only the final tie-breakers,
        // after every meaningful component of both ranks:
        // comparing the whole item rank (spelling included)
        // before the enchantment rank let a bare enchantment
        // answer under `minecraft:IRON_SWORD` override the exact
        // `minecraft:sharpness` answer under
        // `MINECRAFT:iron_sword`, purely because the item variant
        // sorts later lexicographically. The meaningful
        // components are likewise counted across both spellings
        // together, exact spellings first, then explicit
        // namespaces: comparing the item components before the
        // enchantment ones let a case-variant item spelling
        // (`MINECRAFT:iron_sword`, explicit but not exact) with a
        // bare enchantment override the exact registry
        // enchantment spelling (`minecraft:sharpness`) arriving
        // under a bare item id, even though only the latter pair
        // carries an exact spelling at all and a bare id is
        // unambiguously the `minecraft:` one.
        // The canonical ids ride as `Arc<str>` -- the stored key
        // type -- built once per item row and once per pair, not
        // as a fresh `String` per pair that the merge then copied
        // into a second allocation per key (`Arc::from(String)`)
        // and dropped: an item answering for many enchantments
        // paid two allocations per pair for its own id alone,
        // every one but the first discarded by `entry`. Cloning
        // the row's `Arc` into each pair is a refcount bump, and
        // the merge moves those `Arc`s into the map as its keys,
        // so no key is allocated twice. An already-canonical id
        // (`canonical_id` borrowed it, so it equals the input
        // spelling exactly) reuses the input's own `Arc` the same
        // way instead of allocating a copy of a string the caller
        // already owned and this install then dropped: only a
        // spelling `qualified` actually rewrote pays for a new
        // key. Both containers are sized up front from the input
        // instead of growing (and rehashing) through it.
        let mut pairs: Vec<((u8, u8, &str, &str), Arc<str>, Arc<str>, bool)> =
            Vec::with_capacity(
                answers
                    .values()
                    .map(|by_enchantment| by_enchantment.len())
                    .sum(),
            );
        for (item, by_enchantment) in &answers {
            let canonical_item = canonical_id(item);
            if canonical_item.is_empty() {
                continue;
            }
            let item_rank = spelling_rank(item, &canonical_item);
            // Built lazily on the row's first surviving pair: a
            // row whose enchantments are all invalid stores
            // nothing and must not pay for a key it never uses.
            let mut canonical_item_key: Option<Arc<str>> = None;
            for (enchantment, primary) in by_enchantment {
                let canonical_enchantment = canonical_id(enchantment);
                if canonical_enchantment.is_empty() {
                    continue;
                }
                let enchantment_rank = spelling_rank(enchantment, &canonical_enchantment);
                pairs.push((
                    (
                        u8::from(item_rank.1) + u8::from(enchantment_rank.1),
                        u8::from(item_rank.0) + u8::from(enchantment_rank.0),
                        item_rank.2,
                        enchantment_rank.2,
                    ),
                    canonical_item_key
                        .get_or_insert_with(|| match &canonical_item {
                            Cow::Borrowed(_) => item.clone(),
                            Cow::Owned(canonical) => Arc::from(canonical.as_str()),
                        })
                        .clone(),
                    match &canonical_enchantment {
                        Cow::Borrowed(_) => enchantment.clone(),
                        Cow::Owned(canonical) => Arc::from(canonical.as_str()),
                    },
                    *primary,
                ));
            }
        }
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        let mut answers = PrimaryAnswers::with_capacity(answers.len());
        for (_, item, enchantment, primary) in pairs {
            // A row is created only by inserting a pair into it,
            // so no empty row can exist here to prune afterwards.
            *answers
                .entry(item)
                .or_default()
                .entry(enchantment)
                .or_insert(primary) = primary;
        }
        // The map was sized from the input row count, but invalid
        // rows store nothing and spelling variants merge into one
        // row, so its capacity can dwarf the answers actually
        // stored (a thousand invalid rows beside one valid answer
        // left capacity in the thousands over a single entry).
        // `answer`'s small-table scan walks the map's buckets, so
        // that bloat was paid by every selection candidate, and a
        // clone copied it onward. Shrinking once here, at install
        // time, keeps the stored capacity describing the stored
        // answers; `answer` still guards its scan by capacity for
        // a table that arrives bloated any other way.
        answers.shrink_to_fit();
        let any = !answers.is_empty();
        let mut stored = self.answers.write().unwrap_or_else(PoisonError::into_inner);
        *stored = answers;
        // Publish `any` while still holding the write lock: storing
        // it after dropping the guard let two concurrent installs
        // reorder their flag stores against their answer swaps, so
        // the flag could end up contradicting the stored answers
        // (non-empty answers with `any == false`, which `answer`
        // then never reads, or empty answers with `any == true`).
        // Serialised with the swap, the flag always describes the
        // answers a reader that observes it will find.
        self.any.store(any, Ordering::Release);
    }
    /// Retire every stored answer: selection is vanilla's again.
    #[cfg(test)] // no production producer yet; tests only
    pub(crate) fn clear(&self) {
        self.install(PrimaryAnswers::new());
    }
    /// Whether any answer is stored. Private: production reads go
    /// through [`Self::answer`] (its one empty check), and the only
    /// other callers are this module's tests -- no crate caller
    /// probes the table directly, so it is not `pub(crate)`.
    fn is_empty(&self) -> bool {
        // Relaxed, not Acquire: this load runs once per selection
        // candidate, empty table or not, and on aarch64 (the phone)
        // an Acquire load is `ldarb` where a Relaxed one is plain
        // `ldrb`. The flag is only the fast-path hint; the map
        // under the lock is the truth, so no ordering rides on it.
        // A reader that sees `true` takes the read lock, which
        // synchronises with the installing writer's unlock, so the
        // answers it finds are visible without the flag ordering
        // anything; a stale `true` over a since-cleared map just
        // probes the empty map and answers `None`. A reader that
        // sees `false` answers `None`, linearisable before a
        // concurrent install, and atomic coherence means a read
        // that happens after an install completed (same thread, a
        // join, the lock) cannot see the pre-install `false`.
        !self.any.load(Ordering::Relaxed)
    }
    /// The part's answer for `item` and `enchantment`, when it differs from vanilla's.
    /// Selection passes the registry entry's own id, so an answer
    /// stored under that exact id wins; the curse alias forms
    /// ([`curse_fallback_forms`]) are consulted only when the exact
    /// id has none, mirroring `Enchantments::get`'s
    /// exact-entry-first resolution -- a distinct
    /// `minecraft:binding` entry reads its own answer, not the
    /// curse entry's, and vice versa.
    pub(crate) fn answer(&self, item: &str, enchantment: &str) -> Option<bool> {
        if self.is_empty() {
            return None;
        }
        // Canonicalise the item before taking the read lock: a
        // bare/variant spelling allocates through `qualified`,
        // and doing that (plus the charset scans) under the lock
        // stretched every candidate's critical section and
        // stalled a concurrent install's writer behind work that
        // needs no shared state. The enchantment still
        // canonicalises only after the item row hits, so the
        // common item-miss candidate pays for one id, not two.
        let canonical_item = canonical_id(item);
        // The empty canonical id is the invalid-id sentinel, not a
        // key: `install` drops it, but a table carrying an empty
        // item row or enchantment key anyway (a clone of a
        // hand-built or pre-drop state) must not let an invalid
        // lookup match it -- `qualified`'s contract is that an
        // invalid id matches no table. Returning here also keeps
        // such a lookup off the read lock and both hashes.
        if canonical_item.is_empty() {
            return None;
        }
        let answers = self.read();
        // Only answers differing from vanilla's are stored, so
        // both levels of this table are expected to hold a
        // handful of entries, and selection probes them once per
        // candidate: for a handful of keys a linear scan of
        // length-gated string compares beats hashing the id
        // (SipHash over the whole spelling) and probing the map,
        // on the item miss that most candidates are as much as
        // on a hit. Past the threshold the hash probe wins and
        // is kept. Keys are unique in each map, so the scan
        // finds exactly the entry the probe would. The scan is
        // bounded by capacity as well as length: iterating a
        // `HashMap` walks its buckets, not its entries, so a
        // handful of answers in a map whose capacity bloated
        // far past them (sized from a mostly-invalid install
        // before `install` shrank it, or cloned from such a
        // state) made every candidate walk hundreds of empty
        // buckets -- slower than the hash probe the scan exists
        // to beat. A normally grown map of at most eight
        // entries has capacity well under the bound, so only a
        // bloated map takes the probe.
        let by_enchantment = if answers.len() <= 8 && answers.capacity() <= 32 {
            answers
                .iter()
                .find(|(stored_item, _)| &***stored_item == canonical_item.as_ref())
                .map(|(_, row)| row)?
        } else {
            answers.get(canonical_item.as_ref())?
        };
        let canonical_enchantment = canonical_id(enchantment);
        if canonical_enchantment.is_empty() {
            return None;
        }
        // A curse candidate over a small row resolves in one
        // scan, not three: probing the exact form and then each
        // fallback restarted the row iteration per form, so the
        // common case once a producer has installed answers for
        // other enchantments on that item -- row exists, no
        // curse form stored -- walked the whole row three times
        // to answer `None`. Collecting all three forms in the
        // single pass and applying precedence afterwards
        // (`exact`, then the fallbacks in order) answers exactly
        // as the three probes did, whatever order the map
        // iterates in: keys are unique, so each form is found
        // at most once, and an exact answer still wins over
        // both aliases -- so finding the exact form returns at
        // once instead of scanning the rest of the row for
        // fallbacks it would outrank anyway; only a scan with
        // no exact form walks the whole row. Large rows keep
        // the hash probes below, exact first with the
        // fallbacks only on a miss: resolving the curse forms
        // before that probe (the former shape) paid the match
        // on every large-row exact hit, where no fallback can
        // be consulted, so only the small-row scan -- which
        // needs the forms up front to stay a single pass --
        // resolves them before looking. The row scan carries
        // the same capacity bound as the item scan above: a
        // short row in a bloated map walks empty buckets, not
        // answers, so it hash-probes instead.
        if by_enchantment.len() <= 8 && by_enchantment.capacity() <= 32 {
            if let Some(fallbacks) = curse_fallback_forms(&canonical_enchantment) {
                let (mut first, mut second) = (None, None);
                for (stored_enchantment, primary) in by_enchantment {
                    let stored = &**stored_enchantment;
                    if stored == canonical_enchantment.as_ref() {
                        return Some(*primary);
                    } else if stored == fallbacks[0] {
                        first = Some(*primary);
                    } else if stored == fallbacks[1] {
                        second = Some(*primary);
                    }
                }
                return first.or(second);
            }
            return by_enchantment
                .iter()
                .find(|(stored_enchantment, _)| {
                    &***stored_enchantment == canonical_enchantment.as_ref()
                })
                .map(|(_, primary)| *primary);
        }
        if let Some(primary) = by_enchantment.get(canonical_enchantment.as_ref()) {
            return Some(*primary);
        }
        curse_fallback_forms(&canonical_enchantment)?
            .iter()
            .find_map(|form| by_enchantment.get(*form).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchant::tests::{sample, sample_items};

    fn answers(sharpness: &Arc<str>, item: &str, primary: bool) -> PrimaryAnswers {
        HashMap::from([(item.into(), HashMap::from([(sharpness.clone(), primary)]))])
    }

    #[test]
    fn selection_reads_the_snapshots_own_answers() {
        const PROBE: &str = "test:primary_probe";
        const SWORD: &str = "minecraft:iron_sword";
        let (e, items) = (sample(), sample_items());
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let at_30 = |e: &crate::enchant::Enchantments, item: &str| {
            e.available_results(&items, 30, item, std::slice::from_ref(&sharpness))
        };
        let level_3 = [(sharpness.clone(), 3)];
        // Vanilla: the probe item isn't primary for sharpness; an iron sword gets level 3,
        // the highest whose window (23 to 43) holds 30.
        assert!(at_30(&e, PROBE).is_empty());
        assert_eq!(at_30(&e, SWORD), level_3);
        e.primary_answers()
            .install(answers(&sharpness, PROBE, true));
        assert_eq!(at_30(&e, PROBE), level_3);
        assert_eq!(at_30(&e, SWORD), level_3);
        // A reload installs the new answers in place of the old.
        e.primary_answers()
            .install(answers(&sharpness, SWORD, false));
        assert!(at_30(&e, SWORD).is_empty());
        assert!(at_30(&e, PROBE).is_empty());
        // Retired: vanilla again.
        e.primary_answers().clear();
        assert_eq!(at_30(&e, SWORD), level_3);
        assert!(e.primary_answers().is_empty());
    }

    #[test]
    fn bedrock_selection_reads_the_snapshots_primary_answers() {
        // The production Bedrock path (`src/gameplay.rs`
        // `available_enchants` / `select_table_enchants` ->
        // `bedrock_available_results` / `bedrock_select`), not only
        // the Java-shaped `available_results` above: an installed
        // answer changes the candidate output, and retiring it
        // restores the seeded primary sets.
        let (e, items) = (sample(), sample_items());
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let at_50 = |item: &str| e.bedrock_available_results(&items, item, 50, &[], false);
        // Empty table (production today): seeded primary sets decide.
        assert!(e.primary_answers().is_empty());
        assert_eq!(
            at_50("minecraft:iron_sword"),
            [
                (sharpness.clone(), 5),
                (Arc::from("minecraft:smite"), 5),
                (Arc::from("minecraft:unbreaking"), 3),
            ]
        );
        assert!(at_50("test:primary_probe").is_empty());
        // Bare Bedrock spellings install; qualified selection reads.
        e.primary_answers().install(HashMap::from([
            (
                Arc::from("iron_sword"),
                HashMap::from([(Arc::from("sharpness"), false)]),
            ),
            (
                Arc::from("test:primary_probe"),
                HashMap::from([(Arc::from("sharpness"), true)]),
            ),
        ]));
        assert_eq!(
            at_50("minecraft:iron_sword"),
            [
                (Arc::from("minecraft:smite"), 5),
                (Arc::from("minecraft:unbreaking"), 3),
            ]
        );
        assert_eq!(at_50("test:primary_probe"), [(sharpness.clone(), 5)]);
        // A book is primary to everything supported: answers do not
        // gate it, installed or not.
        e.primary_answers()
            .install(answers(&sharpness, "minecraft:book", false));
        assert!(at_50("minecraft:book").contains(&(sharpness.clone(), 5)));
        // Retired: seeded Bedrock primary sets again.
        e.primary_answers().clear();
        assert_eq!(at_50("minecraft:iron_sword")[0], (sharpness, 5));
        assert!(at_50("test:primary_probe").is_empty());
    }

    #[test]
    fn two_snapshots_keep_their_own_answers() {
        let items = sample_items();
        let (a, b) = (sample(), sample());
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let at_30 = |e: &crate::enchant::Enchantments| {
            e.available_results(
                &items,
                30,
                "minecraft:iron_sword",
                std::slice::from_ref(&sharpness),
            )
        };
        a.primary_answers()
            .install(answers(&sharpness, "minecraft:iron_sword", false));
        // b never resolved: vanilla. Installing into b leaves a's answer alone.
        assert!(at_30(&a).is_empty());
        assert_eq!(at_30(&b), [(sharpness.clone(), 3)]);
        b.primary_answers().install(PrimaryAnswers::new());
        assert!(at_30(&a).is_empty());
        // A clone carries the answers it was copied with, and is its own table after.
        let copy = a.clone();
        a.primary_answers().clear();
        assert!(at_30(&copy).is_empty());
        assert_eq!(at_30(&a), [(sharpness.clone(), 3)]);
    }

    #[test]
    fn clone_flag_matches_cloned_answers() {
        // The state a clone racing a clear could snapshot before the fix:
        // answers present, flag already retired. The clone must derive its
        // flag from the answers it actually carries, in both directions.
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let stale = PrimaryAnswerTable {
            answers: RwLock::new(answers(&sharpness, "minecraft:iron_sword", false)),
            any: AtomicBool::new(false),
        };
        let copy = stale.clone();
        assert!(!copy.is_empty());
        assert_eq!(
            copy.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        let stale = PrimaryAnswerTable {
            answers: RwLock::new(PrimaryAnswers::new()),
            any: AtomicBool::new(true),
        };
        let copy = stale.clone();
        assert!(copy.is_empty());
        assert_eq!(
            copy.answer("minecraft:iron_sword", "minecraft:sharpness"),
            None
        );
    }

    #[test]
    fn clone_flag_counts_answers_not_item_rows() {
        // An item row with an empty enchantment map stores no
        // answer: a clone carrying only such a row is empty,
        // however the source flag read, and a clone carrying one
        // beside a real answer is non-empty and reads it.
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let stale = PrimaryAnswerTable {
            answers: RwLock::new(HashMap::from([(
                Arc::from("minecraft:iron_sword"),
                HashMap::new(),
            )])),
            any: AtomicBool::new(true),
        };
        let copy = stale.clone();
        assert!(copy.is_empty());
        assert_eq!(
            copy.answer("minecraft:iron_sword", "minecraft:sharpness"),
            None
        );
        let mut mixed = answers(&sharpness, "minecraft:iron_sword", false);
        mixed.insert(Arc::from("minecraft:iron_helmet"), HashMap::new());
        let stale = PrimaryAnswerTable {
            answers: RwLock::new(mixed),
            any: AtomicBool::new(false),
        };
        let copy = stale.clone();
        assert!(!copy.is_empty());
        assert_eq!(
            copy.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
    }

    #[test]
    fn bare_ids_match_qualified_lookups_and_vice_versa() {
        // Bedrock short names installed, Horizon qualified ids read
        // (selection passes `e.id`); and the reverse. A custom
        // namespace is never rewritten.
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([
            (
                Arc::from("iron_sword"),
                HashMap::from([(Arc::from("sharpness"), false)]),
            ),
            (
                Arc::from("test:probe"),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            ),
        ]));
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        assert_eq!(table.answer("iron_sword", "sharpness"), Some(false));
        assert_eq!(
            table.answer("test:probe", "sharpness"),
            Some(true)
        );
        assert_eq!(table.answer("minecraft:probe", "sharpness"), None);
        assert_eq!(table.answer("iron_sword", "smite"), None);
    }

    #[test]
    fn qualified_spelling_wins_over_bare_on_install() {
        // Both spellings of one (item, enchantment) pair in a single
        // install: the qualified entry is the stored answer, not
        // whichever the hash map happened to iterate last.
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([
            (
                Arc::from("iron_sword"),
                HashMap::from([
                    (Arc::from("sharpness"), true),
                    (Arc::from("smite"), true),
                ]),
            ),
            (
                Arc::from("minecraft:iron_sword"),
                HashMap::from([(Arc::from("minecraft:sharpness"), false)]),
            ),
        ]));
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        assert_eq!(table.answer("iron_sword", "minecraft:smite"), Some(true));
        // An item whose only answers were pruned away is not stored.
        table.install(HashMap::from([(Arc::from("iron_sword"), HashMap::new())]));
        assert!(table.is_empty());
        assert_eq!(table.answer("iron_sword", "sharpness"), None);
    }

    #[test]
    fn bedrock_spelling_variants_match_and_invalid_ids_are_dropped() {
        // Case/whitespace/empty-namespace spellings are the same id
        // the crate's canonicaliser produces everywhere else; the
        // exact canonical spelling wins a conflicting install.
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([
            (
                Arc::from(" Iron_Sword "),
                HashMap::from([(Arc::from(":Sharpness"), true)]),
            ),
            (
                Arc::from("minecraft:iron_sword"),
                HashMap::from([(Arc::from("minecraft:sharpness"), false)]),
            ),
        ]));
        assert_eq!(
            table.answer(" MINECRAFT:Iron_Sword ", "Sharpness"),
            Some(false)
        );
        // Structurally invalid ids can never be looked up, so they
        // must not keep the table non-empty.
        table.install(HashMap::from([
            (
                Arc::from("minecraft:iron_sword:extra"),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            ),
            (
                Arc::from("minecraft:iron_sword"),
                HashMap::from([(Arc::from("minecraft:"), true)]),
            ),
            (
                Arc::from("  "),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            ),
            // Charset-invalid qualified spellings: Horizon's
            // identifier owner refuses these, so the borrowed fast
            // path must not keep them as canonical either.
            (
                Arc::from("mine$craft:iron_sword"),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            ),
            (
                Arc::from("minecraft:iron_sword!"),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            ),
            (
                Arc::from("..:iron_sword"),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            ),
            (
                Arc::from("minecraft:iron_sword"),
                HashMap::from([(Arc::from("minecraft:sharpness!"), true)]),
            ),
        ]));
        assert!(table.is_empty());
        assert_eq!(table.answer("iron_sword", "sharpness"), None);
        assert_eq!(table.answer("minecraft:iron_sword:extra", "sharpness"), None);
        assert_eq!(table.answer("mine$craft:iron_sword", "sharpness"), None);
        // Valid punctuation/slash paths stay reachable through the
        // same fast path.
        table.install(HashMap::from([(
            Arc::from("test:tools/iron-sword.v2"),
            HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
        )]));
        assert_eq!(
            table.answer("test:tools/iron-sword.v2", "sharpness"),
            Some(true)
        );
    }

    #[test]
    fn bedrock_curse_aliases_match_the_registry_id() {
        // Selection looks up the registry id
        // (`minecraft:curse_of_binding`); a Bedrock producer
        // answering for `binding` / Java's `binding_curse` must land
        // on that same entry, and the registry spelling wins a
        // conflicting install over either alias.
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_helmet"),
            HashMap::from([
                (Arc::from("binding"), true),
                (Arc::from("minecraft:vanishing_curse"), true),
            ]),
        )]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_binding"),
            Some(true)
        );
        assert_eq!(
            table.answer("iron_helmet", "curse_of_vanishing"),
            Some(true)
        );
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_helmet"),
            HashMap::from([
                (Arc::from("minecraft:binding_curse"), true),
                (Arc::from("minecraft:curse_of_binding"), false),
            ]),
        )]));
        assert_eq!(
            table.answer("iron_helmet", "binding"),
            Some(false)
        );
        // The registry spelling beats an alias even bare against an
        // explicitly namespaced alias: explicit namespace is a
        // lower precedence component than being the canonical id.
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_helmet"),
            HashMap::from([
                (Arc::from("minecraft:binding"), true),
                (Arc::from("curse_of_binding"), false),
                (Arc::from("minecraft:vanishing_curse"), true),
                (Arc::from(":Curse_Of_Vanishing"), false),
            ]),
        )]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_binding"),
            Some(false)
        );
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_vanishing"),
            Some(false)
        );
        // A custom namespace is never aliased away.
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_helmet"),
            HashMap::from([(Arc::from("test:binding"), true)]),
        )]));
        assert_eq!(table.answer("iron_helmet", "test:binding"), Some(true));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_binding"),
            None
        );
    }

    #[test]
    fn exact_enchantment_spelling_wins_across_item_spellings() {
        // The exact registry spelling beats a Bedrock alias for the
        // same pair however the item is spelled: a bare item id is
        // unambiguously the `minecraft:` item, while `binding` may
        // name a distinct entry, so the alias answer must not win
        // just for arriving under the qualified item spelling (and
        // the reverse arrangement keeps the same winner).
        let table = PrimaryAnswerTable::default();
        for answers in [
            HashMap::from([
                (
                    Arc::from("iron_helmet"),
                    HashMap::from([(Arc::from("curse_of_binding"), false)]),
                ),
                (
                    Arc::from("minecraft:iron_helmet"),
                    HashMap::from([(Arc::from("binding"), true)]),
                ),
            ]),
            HashMap::from([
                (
                    Arc::from("minecraft:iron_helmet"),
                    HashMap::from([(Arc::from("curse_of_binding"), false)]),
                ),
                (
                    Arc::from("iron_helmet"),
                    HashMap::from([(Arc::from("binding"), true)]),
                ),
            ]),
        ] {
            table.install(answers);
            assert_eq!(
                table.answer("iron_helmet", "curse_of_binding"),
                Some(false)
            );
        }
    }

    #[test]
    fn item_variant_spelling_does_not_outrank_exact_enchantment() {
        // Both item spellings are explicit-namespace case variants
        // of the same item, so neither is more exact than the
        // other; the enchantment spellings do differ (exact
        // `minecraft:sharpness` against bare `sharpness`), and
        // that meaningful difference must decide the pair, not
        // which item variant happens to sort later as a string
        // (`minecraft:IRON_SWORD` after `MINECRAFT:iron_sword`).
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([
            (
                Arc::from("MINECRAFT:iron_sword"),
                HashMap::from([(Arc::from("minecraft:sharpness"), false)]),
            ),
            (
                Arc::from("minecraft:IRON_SWORD"),
                HashMap::from([(Arc::from("sharpness"), true)]),
            ),
        ]));
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
    }

    #[test]
    fn exact_enchantment_spelling_beats_explicit_item_variant() {
        // The meaningful rank components count across both
        // spellings together: a case-variant item spelling is
        // explicit but not exact, so pairing it with a bare
        // enchantment carries no exact spelling, and must not
        // override the exact registry enchantment spelling
        // arriving under a bare (unambiguously `minecraft:`)
        // item id -- in either arrangement of which side carries
        // the exact spelling.
        let table = PrimaryAnswerTable::default();
        for answers in [
            HashMap::from([
                (
                    Arc::from("MINECRAFT:iron_sword"),
                    HashMap::from([(Arc::from("sharpness"), true)]),
                ),
                (
                    Arc::from("iron_sword"),
                    HashMap::from([(Arc::from("minecraft:sharpness"), false)]),
                ),
            ]),
            HashMap::from([
                (
                    Arc::from("iron_sword"),
                    HashMap::from([(Arc::from("MINECRAFT:sharpness"), true)]),
                ),
                (
                    Arc::from("minecraft:iron_sword"),
                    HashMap::from([(Arc::from("sharpness"), false)]),
                ),
            ]),
        ] {
            table.install(answers);
            assert_eq!(
                table.answer("minecraft:iron_sword", "minecraft:sharpness"),
                Some(false)
            );
        }
    }

    #[test]
    fn distinct_curse_spelling_entries_keep_their_own_answers() {
        // A datapack may register `minecraft:binding` beside
        // `minecraft:curse_of_binding` (`Enchantments::get`
        // resolves the exact entry first so the alias never
        // shadows it), and selection asks this table by each
        // entry's own id. Collapsing both forms onto
        // `curse_of_binding` at install made one entry's answer
        // overwrite the other's and then served the survivor for
        // both; each exact id must read its own answer, in
        // either value arrangement, while a form with no exact
        // answer (`binding_curse` here) still falls back in
        // `get`'s precedence order, curse form before `binding`.
        let table = PrimaryAnswerTable::default();
        for (binding, curse) in [(true, false), (false, true)] {
            table.install(HashMap::from([(
                Arc::from("minecraft:iron_helmet"),
                HashMap::from([
                    (Arc::from("minecraft:binding"), binding),
                    (Arc::from("minecraft:curse_of_binding"), curse),
                ]),
            )]));
            assert_eq!(
                table.answer("iron_helmet", "minecraft:binding"),
                Some(binding)
            );
            assert_eq!(
                table.answer("iron_helmet", "minecraft:curse_of_binding"),
                Some(curse)
            );
            assert_eq!(
                table.answer("iron_helmet", "binding_curse"),
                Some(curse)
            );
        }
    }

    #[test]
    fn concurrent_installs_leave_the_flag_matching_the_answers() {
        // Installs racing each other (a reload against a world
        // close retiring the answers) must not leave `any`
        // contradicting the stored answers once they settle: a
        // non-empty table whose flag reads empty is never consulted
        // by selection, and an empty one whose flag reads non-empty
        // is probed on every roll. Whichever install lands last,
        // `is_empty` and the stored answer must agree.
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        for _ in 0..20 {
            let table = Arc::new(PrimaryAnswerTable::default());
            let barrier = Arc::new(std::sync::Barrier::new(8));
            let threads: Vec<_> = (0..8)
                .map(|thread| {
                    let (table, barrier, sharpness) =
                        (table.clone(), barrier.clone(), sharpness.clone());
                    std::thread::spawn(move || {
                        barrier.wait();
                        for round in 0..100 {
                            if (thread + round) % 2 == 0 {
                                table.install(answers(
                                    &sharpness,
                                    "minecraft:iron_sword",
                                    false,
                                ));
                            } else {
                                table.clear();
                            }
                        }
                    })
                })
                .collect();
            for thread in threads {
                thread.join().unwrap();
            }
            assert_eq!(
                table.is_empty(),
                table
                    .answer("minecraft:iron_sword", "minecraft:sharpness")
                    .is_none()
            );
        }
    }

    #[test]
    fn canonical_fast_path_matches_the_qualified_owner() {
        // The borrowed fast path must recognise exactly the
        // spellings `qualified` returns unchanged -- no more
        // (an unreachable answer stays installed) and no less
        // (selection's qualified ids allocate per candidate).
        // In particular a second colon is refused by the path
        // charset alone, with no dedicated scan: it must still
        // canonicalise to the empty, unmatchable id, on both
        // the install and the lookup side.
        assert!(matches!(
            canonical_id("minecraft:iron_sword"),
            Cow::Borrowed("minecraft:iron_sword")
        ));
        assert!(matches!(
            canonical_id("test:tools/iron-sword.v2"),
            Cow::Borrowed("test:tools/iron-sword.v2")
        ));
        for spelling in [
            "iron_sword",
            ":iron_sword",
            " Iron_Sword ",
            "minecraft : iron_sword",
        ] {
            assert_eq!(canonical_id(spelling), "minecraft:iron_sword", "{spelling}");
        }
        for invalid in [
            "minecraft:iron_sword:extra",
            "minecraft:",
            ":",
            "  ",
            "mine$craft:iron_sword",
            "minecraft:iron_sword!",
            "..:iron_sword",
        ] {
            assert_eq!(canonical_id(invalid), "", "{invalid}");
        }
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_sword:extra"),
            HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
        )]));
        assert!(table.is_empty());
        table.install(answers(
            &Arc::from("minecraft:sharpness"),
            "minecraft:iron_sword",
            false,
        ));
        assert_eq!(
            table.answer("minecraft:iron_sword:extra", "minecraft:sharpness"),
            None
        );
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness:extra"),
            None
        );
    }

    #[test]
    fn curse_fallback_precedence_survives_skipping_the_exact_form() {
        // `answer` probes the exact id first, then walks the
        // alias forms skipping that already-missed exact form
        // instead of hashing it a second time. Skipping must
        // neither drop nor reorder the remaining forms:
        // whichever spelling selection asks for, with no exact
        // answer stored the fallback precedence stays
        // `curse_of_*` before `*_curse` before the bare form,
        // and a stored exact answer still wins over both
        // aliases.
        let table = PrimaryAnswerTable::default();
        let helmet = |entries: [(&str, bool); 2]| {
            HashMap::from([(
                Arc::from("minecraft:iron_helmet"),
                entries
                    .into_iter()
                    .map(|(id, primary)| (Arc::from(id), primary))
                    .collect::<HashMap<Arc<str>, bool>>(),
            )])
        };
        // Exact `curse_of_binding` absent: `binding_curse`
        // outranks bare `binding`.
        table.install(helmet([
            ("minecraft:binding_curse", true),
            ("minecraft:binding", false),
        ]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_binding"),
            Some(true)
        );
        // Exact `binding_curse` absent: `curse_of_binding`
        // outranks bare `binding`.
        table.install(helmet([
            ("minecraft:curse_of_binding", false),
            ("minecraft:binding", true),
        ]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:binding_curse"),
            Some(false)
        );
        // Exact `binding` absent: `curse_of_binding` outranks
        // `binding_curse`; exact `binding` present: it wins.
        table.install(helmet([
            ("minecraft:curse_of_binding", false),
            ("minecraft:binding_curse", true),
        ]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:binding"),
            Some(false)
        );
        table.install(helmet([
            ("minecraft:binding", true),
            ("minecraft:curse_of_binding", false),
        ]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:binding"),
            Some(true)
        );
        // The vanishing forms walk the same way.
        table.install(helmet([
            ("minecraft:vanishing", true),
            ("minecraft:vanishing_curse", false),
        ]));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_vanishing"),
            Some(false)
        );
    }

    #[test]
    fn invalid_lookup_never_matches_an_empty_key_row() {
        // The empty canonical id is the invalid-id sentinel:
        // `install` drops it, but a table carrying an empty item
        // row or enchantment key anyway (a clone of a hand-built
        // or pre-drop state, as in the clone-flag tests above)
        // must not serve it to an invalid lookup, which
        // canonicalises to that same empty string. Before the
        // early return, `answer("", ...)` and
        // `answer(..., "minecraft:")` read these rows back as
        // real answers, contradicting `qualified`'s contract
        // that an invalid id matches no table. Valid lookups
        // beside the empty rows still read their own answers.
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let mut stored = answers(&sharpness, "minecraft:iron_sword", false);
        stored.insert(Arc::from(""), HashMap::from([(sharpness.clone(), true)]));
        stored
            .get_mut("minecraft:iron_sword")
            .unwrap()
            .insert(Arc::from(""), true);
        let table = PrimaryAnswerTable {
            answers: RwLock::new(stored),
            any: AtomicBool::new(true),
        };
        assert_eq!(table.answer("", "minecraft:sharpness"), None);
        assert_eq!(
            table.answer("minecraft:iron_sword:extra", "minecraft:sharpness"),
            None
        );
        assert_eq!(table.answer("minecraft:iron_sword", ""), None);
        assert_eq!(table.answer("minecraft:iron_sword", "minecraft:"), None);
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        // A clone carries the empty rows too; it must refuse the
        // same invalid lookups, not revive them.
        let copy = table.clone();
        assert_eq!(copy.answer("", "minecraft:sharpness"), None);
        assert_eq!(copy.answer("minecraft:iron_sword", ""), None);
    }

    #[test]
    fn install_merges_a_many_enchantment_row_under_one_item_key() {
        // The merge carries each row's canonical item key as one
        // shared `Arc` cloned into its pairs instead of a fresh
        // string per pair: every pair of the row must still land
        // under that one key, a duplicate pair arriving under the
        // exact spelling must still overwrite the bare-spelling
        // answer, and a row whose enchantments are all invalid
        // must store nothing (no empty row keeping the table
        // non-empty).
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([
            (
                Arc::from("iron_sword"),
                HashMap::from([
                    (Arc::from("sharpness"), true),
                    (Arc::from("smite"), true),
                    (Arc::from("unbreaking"), false),
                    (Arc::from("looting"), true),
                    (Arc::from("fire_aspect"), false),
                ]),
            ),
            (
                Arc::from("minecraft:iron_sword"),
                HashMap::from([
                    (Arc::from("minecraft:sharpness"), false),
                    (Arc::from("minecraft:mending"), true),
                ]),
            ),
            (
                Arc::from("minecraft:iron_helmet"),
                HashMap::from([(Arc::from("minecraft:"), true)]),
            ),
            (
                Arc::from("test:probe"),
                HashMap::from([(Arc::from("sharpness"), true)]),
            ),
        ]));
        assert!(!table.is_empty());
        for (enchantment, primary) in [
            ("minecraft:sharpness", false),
            ("minecraft:smite", true),
            ("minecraft:unbreaking", false),
            ("minecraft:looting", true),
            ("minecraft:fire_aspect", false),
            ("minecraft:mending", true),
        ] {
            assert_eq!(
                table.answer("minecraft:iron_sword", enchantment),
                Some(primary),
                "{enchantment}"
            );
        }
        assert_eq!(
            table.answer("minecraft:iron_helmet", "minecraft:sharpness"),
            None
        );
        assert_eq!(
            table.answer("test:probe", "minecraft:sharpness"),
            Some(true)
        );
        // A clone reads the merged row the same way.
        let copy = table.clone();
        assert_eq!(
            copy.answer("iron_sword", "sharpness"),
            Some(false)
        );
        assert_eq!(copy.answer("iron_sword", "mending"), Some(true));
        // Only-invalid rows retire to a genuinely empty table.
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_helmet"),
            HashMap::from([(Arc::from("minecraft:"), true)]),
        )]));
        assert!(table.is_empty());
        assert_eq!(
            table.answer("minecraft:iron_helmet", "minecraft:sharpness"),
            None
        );
    }

    #[test]
    fn install_reuses_already_canonical_input_keys() {
        // An exact canonical spelling needs no new key allocation:
        // the stored item/enchantment keys are the input's own
        // `Arc`s (pointer-equal), not copies of strings the
        // caller already owned. A spelling `qualified` rewrites
        // (bare item, bare enchantment) still lands under the
        // qualified key, necessarily a fresh allocation.
        let item: Arc<str> = Arc::from("minecraft:iron_sword");
        let enchantment: Arc<str> = Arc::from("minecraft:sharpness");
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([(
            item.clone(),
            HashMap::from([(enchantment.clone(), false)]),
        )]));
        {
            let stored = table.read();
            let (stored_item, by_enchantment) = stored.iter().next().unwrap();
            assert!(Arc::ptr_eq(stored_item, &item));
            let stored_enchantment = by_enchantment.keys().next().unwrap();
            assert!(Arc::ptr_eq(stored_enchantment, &enchantment));
        }
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        let bare_item: Arc<str> = Arc::from("iron_helmet");
        let bare_enchantment: Arc<str> = Arc::from("sharpness");
        table.install(HashMap::from([(
            bare_item.clone(),
            HashMap::from([(bare_enchantment.clone(), true)]),
        )]));
        {
            let stored = table.read();
            let (stored_item, by_enchantment) = stored.iter().next().unwrap();
            assert_eq!(&**stored_item, "minecraft:iron_helmet");
            assert!(!Arc::ptr_eq(stored_item, &bare_item));
            let stored_enchantment = by_enchantment.keys().next().unwrap();
            assert_eq!(&**stored_enchantment, "minecraft:sharpness");
            assert!(!Arc::ptr_eq(stored_enchantment, &bare_enchantment));
        }
        assert_eq!(
            table.answer("minecraft:iron_helmet", "minecraft:sharpness"),
            Some(true)
        );
    }

    #[test]
    fn minecraft_prefix_fast_path_matches_the_general_check() {
        // The fixed-prefix shortcut in `canonical_id` must
        // recognise exactly the `minecraft:` spellings the
        // general namespace+path check (and so `qualified`)
        // returns unchanged: valid paths borrow, including
        // punctuation/slash paths, while an empty path, a
        // second colon, charset-invalid or whitespace/case
        // path spellings still go through the owner and are
        // never borrowed as canonical. Custom namespaces keep
        // the general path, and an uppercase namespace is not
        // the fixed prefix.
        for spelling in [
            "minecraft:iron_sword",
            "minecraft:tools/iron-sword.v2",
            "minecraft:curse_of_binding",
        ] {
            assert!(
                matches!(canonical_id(spelling), Cow::Borrowed(found) if found == spelling),
                "{spelling}"
            );
        }
        for (spelling, canonical) in [
            ("minecraft:", ""),
            ("minecraft:iron_sword:extra", ""),
            ("minecraft:iron_sword!", ""),
            ("minecraft:iron sword", ""),
            ("minecraft:Iron_Sword", "minecraft:iron_sword"),
            ("minecraft: iron_sword", "minecraft:iron_sword"),
            ("MINECRAFT:iron_sword", "minecraft:iron_sword"),
        ] {
            assert!(
                matches!(canonical_id(spelling), Cow::Owned(found) if found == canonical),
                "{spelling}"
            );
        }
        assert!(matches!(
            canonical_id("test:probe"),
            Cow::Borrowed("test:probe")
        ));
        // End to end: a valid prefixed id installs and reads
        // back, an invalid prefixed id stores nothing.
        let table = PrimaryAnswerTable::default();
        table.install(HashMap::from([(
            Arc::from("minecraft:tools/iron-sword.v2"),
            HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
        )]));
        assert_eq!(
            table.answer("minecraft:tools/iron-sword.v2", "minecraft:sharpness"),
            Some(true)
        );
        table.install(HashMap::from([(
            Arc::from("minecraft:iron_sword!"),
            HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
        )]));
        assert!(table.is_empty());
    }

    #[test]
    fn small_table_scan_and_large_table_hash_agree() {
        // `answer` scans each map linearly while it holds at
        // most eight entries and hash-probes it above that, at
        // both the item and the enchantment level. The two
        // paths must answer identically -- exact hit, curse
        // fallback, plain miss and invalid lookup -- on both
        // sides of each boundary, including exactly eight and
        // exactly nine entries.
        let table = PrimaryAnswerTable::default();
        for item_count in [1, 8, 9, 16] {
            for row_extra in [0, 6, 7, 15] {
                // Row length is 2 + row_extra: 2, 8, 9, 17.
                let mut row = HashMap::from([
                    (Arc::from("minecraft:sharpness"), false),
                    (Arc::from("binding"), true),
                ]);
                for extra in 0..row_extra {
                    row.insert(Arc::from(format!("test:ench_{extra}")), true);
                }
                table.install(
                    (0..item_count)
                        .map(|item| (Arc::from(format!("test:item_{item}")), row.clone()))
                        .collect(),
                );
                let last_item = format!("test:item_{}", item_count - 1);
                assert_eq!(
                    table.answer("test:item_0", "minecraft:sharpness"),
                    Some(false),
                    "items={item_count} row_extra={row_extra}"
                );
                assert_eq!(
                    table.answer(&last_item, "minecraft:curse_of_binding"),
                    Some(true),
                    "items={item_count} row_extra={row_extra}"
                );
                assert_eq!(
                    table.answer("test:item_0", "minecraft:smite"),
                    None,
                    "items={item_count} row_extra={row_extra}"
                );
                assert_eq!(
                    table.answer("test:absent", "minecraft:sharpness"),
                    None,
                    "items={item_count} row_extra={row_extra}"
                );
                assert_eq!(
                    table.answer("", "minecraft:sharpness"),
                    None,
                    "items={item_count} row_extra={row_extra}"
                );
                if row_extra > 0 {
                    assert_eq!(
                        table.answer(&last_item, "test:ench_0"),
                        Some(true),
                        "items={item_count} row_extra={row_extra}"
                    );
                }
                assert_eq!(
                    table.answer(&last_item, "test:ench_999"),
                    None,
                    "items={item_count} row_extra={row_extra}"
                );
            }
        }
    }

    #[test]
    fn clone_flag_counts_only_reachable_answers() {
        // A stored pair is reachable only under canonical keys:
        // `answer` canonicalises both lookup ids (and the curse
        // fallback forms are canonical), so a pair stored under
        // an empty or non-canonical item/enchantment key can
        // never be read back. Counting such rows as answers --
        // as deriving the flag from non-empty rows alone did --
        // left a clone of a hand-built or pre-canonicalisation
        // state reporting non-empty forever, probed by every
        // selection roll while serving nothing. A reachable pair
        // beside unreachable rows still counts and reads back.
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let cases: [PrimaryAnswers; 4] = [
            // Empty item key.
            HashMap::from([(Arc::from(""), HashMap::from([(sharpness.clone(), true)]))]),
            // Empty enchantment key.
            HashMap::from([(
                Arc::from("minecraft:iron_sword"),
                HashMap::from([(Arc::from(""), true)]),
            )]),
            // Bare (non-canonical) keys on both levels.
            HashMap::from([(
                Arc::from("iron_sword"),
                HashMap::from([(Arc::from("sharpness"), true)]),
            )]),
            // Case-variant item key, canonical enchantment.
            HashMap::from([(
                Arc::from("MINECRAFT:iron_sword"),
                HashMap::from([(sharpness.clone(), true)]),
            )]),
        ];
        for stored in cases {
            let copy = PrimaryAnswerTable {
                answers: RwLock::new(stored),
                any: AtomicBool::new(true),
            }
            .clone();
            assert!(copy.is_empty());
            assert_eq!(
                copy.answer("minecraft:iron_sword", "minecraft:sharpness"),
                None
            );
        }
        let mut mixed = answers(&sharpness, "minecraft:iron_sword", false);
        mixed.insert(Arc::from(""), HashMap::from([(sharpness.clone(), true)]));
        mixed.insert(
            Arc::from("iron_helmet"),
            HashMap::from([(Arc::from("sharpness"), true)]),
        );
        let copy = PrimaryAnswerTable {
            answers: RwLock::new(mixed),
            any: AtomicBool::new(false),
        }
        .clone();
        assert!(!copy.is_empty());
        assert_eq!(
            copy.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
    }

    #[test]
    fn curse_single_scan_row_applies_precedence_with_all_forms_stored() {
        // `answer` resolves a curse candidate over a small row in
        // one scan collecting the exact form and both fallbacks,
        // then applies precedence, instead of restarting the scan
        // per form. The fallback lists themselves exclude the
        // exact form and keep `curse_of_*` before `*_curse`
        // before the bare form; a custom namespace never aliases.
        for (asked, fallbacks) in [
            (
                "minecraft:curse_of_binding",
                ["minecraft:binding_curse", "minecraft:binding"],
            ),
            (
                "minecraft:binding_curse",
                ["minecraft:curse_of_binding", "minecraft:binding"],
            ),
            (
                "minecraft:binding",
                ["minecraft:curse_of_binding", "minecraft:binding_curse"],
            ),
            (
                "minecraft:curse_of_vanishing",
                ["minecraft:vanishing_curse", "minecraft:vanishing"],
            ),
            (
                "minecraft:vanishing_curse",
                ["minecraft:curse_of_vanishing", "minecraft:vanishing"],
            ),
            (
                "minecraft:vanishing",
                ["minecraft:curse_of_vanishing", "minecraft:vanishing_curse"],
            ),
        ] {
            assert_eq!(curse_fallback_forms(asked), Some(&fallbacks), "{asked}");
        }
        assert_eq!(curse_fallback_forms("test:binding"), None);
        assert_eq!(curse_fallback_forms("minecraft:sharpness"), None);

        fn row(entries: &[(&str, bool)], fillers: usize) -> HashMap<Arc<str>, bool> {
            let mut row: HashMap<Arc<str>, bool> = entries
                .iter()
                .map(|(id, primary)| (Arc::from(*id), *primary))
                .collect();
            for extra in 0..fillers {
                row.insert(Arc::from(format!("test:ench_{extra}")), true);
            }
            row
        }
        let table = PrimaryAnswerTable::default();
        let install_row = |row: HashMap<Arc<str>, bool>| {
            table.install(HashMap::from([(
                Arc::from("minecraft:iron_helmet"),
                row,
            )]));
        };
        // All three forms stored at once, in a row of exactly
        // eight (the single scan) and nine (the hash probes):
        // whichever spelling is asked, its exact answer wins
        // over both aliases, in each value arrangement.
        for fillers in [5, 6] {
            for (curse, alias, bare) in
                [(false, true, true), (true, false, true), (true, true, false)]
            {
                install_row(row(
                    &[
                        ("minecraft:curse_of_binding", curse),
                        ("minecraft:binding_curse", alias),
                        ("minecraft:binding", bare),
                    ],
                    fillers,
                ));
                for (asked, expected) in [
                    ("minecraft:curse_of_binding", curse),
                    ("minecraft:binding_curse", alias),
                    ("minecraft:binding", bare),
                ] {
                    assert_eq!(
                        table.answer("iron_helmet", asked),
                        Some(expected),
                        "fillers={fillers} asked={asked}"
                    );
                }
            }
        }
        // No exact form stored in an eight-entry row: the first
        // fallback in precedence order answers, for each asked
        // spelling and for the vanishing forms alike; a row of
        // unrelated answers only is a plain miss.
        for (entries, asked, expected) in [
            (
                [
                    ("minecraft:binding_curse", true),
                    ("minecraft:binding", false),
                ],
                "minecraft:curse_of_binding",
                Some(true),
            ),
            (
                [
                    ("minecraft:curse_of_binding", false),
                    ("minecraft:binding", true),
                ],
                "minecraft:binding_curse",
                Some(false),
            ),
            (
                [
                    ("minecraft:curse_of_binding", false),
                    ("minecraft:binding_curse", true),
                ],
                "minecraft:binding",
                Some(false),
            ),
            (
                [
                    ("minecraft:vanishing_curse", false),
                    ("minecraft:vanishing", true),
                ],
                "minecraft:curse_of_vanishing",
                Some(false),
            ),
        ] {
            install_row(row(&entries, 6));
            assert_eq!(
                table.answer("iron_helmet", asked),
                expected,
                "asked={asked}"
            );
        }
        install_row(row(&[("minecraft:sharpness", true)], 7));
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_binding"),
            None
        );
        assert_eq!(
            table.answer("iron_helmet", "minecraft:sharpness"),
            Some(true)
        );
    }
    #[test]
    fn curse_exact_answer_wins_with_all_vanishing_forms_stored() {
        // The small-row curse scan returns the exact form as
        // soon as it finds it, without collecting the fallbacks
        // it outranks: with all three vanishing forms stored,
        // whichever spelling is asked reads its own answer, in
        // each value arrangement, in a row of exactly eight
        // (the single scan) and nine (the hash probes). The
        // binding trio is pinned the same way above; the
        // vanishing arms of the early return were not.
        let table = PrimaryAnswerTable::default();
        for fillers in [5, 6] {
            for (curse, alias, bare) in
                [(false, true, true), (true, false, true), (true, true, false)]
            {
                let mut row: HashMap<Arc<str>, bool> = [
                    ("minecraft:curse_of_vanishing", curse),
                    ("minecraft:vanishing_curse", alias),
                    ("minecraft:vanishing", bare),
                ]
                .into_iter()
                .map(|(id, primary)| (Arc::from(id), primary))
                .collect();
                for extra in 0..fillers {
                    row.insert(Arc::from(format!("test:ench_{extra}")), true);
                }
                table.install(HashMap::from([(
                    Arc::from("minecraft:iron_helmet"),
                    row,
                )]));
                for (asked, expected) in [
                    ("minecraft:curse_of_vanishing", curse),
                    ("minecraft:vanishing_curse", alias),
                    ("minecraft:vanishing", bare),
                ] {
                    assert_eq!(
                        table.answer("iron_helmet", asked),
                        Some(expected),
                        "fillers={fillers} asked={asked}"
                    );
                }
            }
        }
    }

    #[test]
    fn relaxed_flag_is_only_a_hint_the_locked_map_is_truth() {
        // `is_empty` loads `any` Relaxed (plain `ldrb` on the
        // phone, not Acquire's `ldarb`, once per selection
        // candidate): the flag may be stale, so every outcome
        // must still be decided by the map under the lock or by
        // coherence. A stale `true` over an empty map probes it
        // and answers `None`, never a phantom answer; and an
        // install or clear that completed on another thread
        // before a join is exactly what later reads observe, in
        // both directions -- the happens-before the Relaxed load
        // relies on instead of ordering the flag itself.
        let stale = PrimaryAnswerTable {
            answers: RwLock::new(PrimaryAnswers::new()),
            any: AtomicBool::new(true),
        };
        assert_eq!(
            stale.answer("minecraft:iron_sword", "minecraft:sharpness"),
            None
        );
        let sharpness: Arc<str> = "minecraft:sharpness".into();
        let table = Arc::new(PrimaryAnswerTable::default());
        let installer = table.clone();
        let sharpness_install = sharpness.clone();
        std::thread::spawn(move || {
            installer.install(answers(
                &sharpness_install,
                "minecraft:iron_sword",
                false,
            ));
        })
        .join()
        .unwrap();
        assert!(!table.is_empty());
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        let clearer = table.clone();
        std::thread::spawn(move || clearer.clear()).join().unwrap();
        assert!(table.is_empty());
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            None
        );
    }

    #[test]
    fn large_row_resolves_curse_fallbacks_only_after_an_exact_miss() {
        // Large rows (> 8) hash-probe the exact id first and
        // resolve the curse fallback forms only on a miss, so
        // an exact hit pays no fallback match. That reordering
        // must not change any answer: in a nine-entry row every
        // exact spelling still wins over its aliases, a missing
        // exact form still falls back in precedence order, and
        // a non-curse miss beside stored curse forms is still
        // `None`.
        let table = PrimaryAnswerTable::default();
        let install_row = |entries: &[(&str, bool)], fillers: usize| {
            let mut row: HashMap<Arc<str>, bool> = entries
                .iter()
                .map(|(id, primary)| (Arc::from(*id), *primary))
                .collect();
            for extra in 0..fillers {
                row.insert(Arc::from(format!("test:ench_{extra}")), true);
            }
            table.install(HashMap::from([(
                Arc::from("minecraft:iron_helmet"),
                row,
            )]));
        };
        install_row(
            &[
                ("minecraft:curse_of_vanishing", false),
                ("minecraft:vanishing_curse", true),
                ("minecraft:vanishing", true),
                ("minecraft:binding_curse", true),
                ("minecraft:binding", false),
                ("minecraft:sharpness", false),
            ],
            3,
        );
        for (asked, expected) in [
            ("minecraft:curse_of_vanishing", Some(false)),
            ("minecraft:vanishing_curse", Some(true)),
            ("minecraft:vanishing", Some(true)),
            // Exact absent: `binding_curse` outranks `binding`.
            ("minecraft:curse_of_binding", Some(true)),
            ("minecraft:binding", Some(false)),
            ("minecraft:sharpness", Some(false)),
            ("minecraft:smite", None),
        ] {
            assert_eq!(table.answer("iron_helmet", asked), expected, "{asked}");
        }
        // Exact vanishing form absent in a ten-entry row: the
        // first fallback answers, and each stored form still
        // reads its own answer when asked exactly.
        install_row(
            &[
                ("minecraft:vanishing_curse", false),
                ("minecraft:vanishing", true),
                ("minecraft:sharpness", true),
            ],
            7,
        );
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_vanishing"),
            Some(false)
        );
        assert_eq!(
            table.answer("iron_helmet", "minecraft:vanishing"),
            Some(true)
        );
        assert_eq!(
            table.answer("iron_helmet", "minecraft:curse_of_binding"),
            None
        );
    }

    #[test]
    fn bloated_capacity_neither_slows_nor_changes_small_table_answers() {
        // The small-table scan in `answer` iterates the map,
        // which walks buckets, not entries: a handful of
        // answers in a map whose capacity bloated far past
        // them made every candidate walk hundreds of empty
        // buckets, slower than the hash probe the scan exists
        // to beat. `install` sizes its map from the input row
        // count, so mostly-invalid input bloated it exactly
        // that way; it now shrinks to the answers stored, and
        // `answer` bounds both scans by capacity as well as
        // length, so a table arriving bloated any other way
        // (hand-built, or cloned from such a state) hash-probes
        // and answers identically.
        let table = PrimaryAnswerTable::default();
        let mut input: PrimaryAnswers = HashMap::from([(
            Arc::from("minecraft:iron_sword"),
            HashMap::from([(Arc::from("minecraft:sharpness"), false)]),
        )]);
        for extra in 0..200 {
            input.insert(
                Arc::from(format!("minecraft:item_{extra}!")),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            );
        }
        table.install(input);
        {
            let stored = table.read();
            assert_eq!(stored.len(), 1);
            assert!(
                stored.capacity() <= 32,
                "capacity {} over one stored answer",
                stored.capacity()
            );
        }
        assert_eq!(
            table.answer("minecraft:iron_sword", "minecraft:sharpness"),
            Some(false)
        );
        assert_eq!(
            table.answer("minecraft:iron_helmet", "minecraft:sharpness"),
            None
        );
        // Bloated at both levels, eight items in a map sized
        // for hundreds and a short row likewise: exact hit,
        // curse fallback and plain miss all read as the scan
        // would have answered them, and a clone of the bloated
        // state keeps answering the same way.
        let mut row: HashMap<Arc<str>, bool> = HashMap::with_capacity(512);
        row.insert(Arc::from("minecraft:binding"), true);
        row.insert(Arc::from("minecraft:sharpness"), false);
        assert!(row.capacity() > 32);
        let mut stored: PrimaryAnswers = HashMap::with_capacity(512);
        stored.insert(Arc::from("minecraft:iron_helmet"), row);
        for extra in 0..7 {
            stored.insert(
                Arc::from(format!("test:item_{extra}")),
                HashMap::from([(Arc::from("minecraft:sharpness"), true)]),
            );
        }
        assert_eq!(stored.len(), 8);
        assert!(stored.capacity() > 32);
        let bloated = PrimaryAnswerTable {
            answers: RwLock::new(stored),
            any: AtomicBool::new(true),
        };
        for table in [&bloated, &bloated.clone()] {
            assert!(!table.is_empty());
            assert_eq!(
                table.answer("iron_helmet", "minecraft:sharpness"),
                Some(false)
            );
            assert_eq!(
                table.answer("iron_helmet", "minecraft:curse_of_binding"),
                Some(true)
            );
            assert_eq!(table.answer("iron_helmet", "minecraft:smite"), None);
            assert_eq!(
                table.answer("test:item_6", "minecraft:sharpness"),
                Some(true)
            );
            assert_eq!(
                table.answer("test:absent", "minecraft:sharpness"),
                None
            );
            assert_eq!(table.answer("", "minecraft:sharpness"), None);
        }
    }
}

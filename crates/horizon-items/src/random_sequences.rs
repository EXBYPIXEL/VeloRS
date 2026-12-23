//! `RandomSequences`: the named random streams `/random` draws from.
//!
//! Live caller: `src/commands.rs` `cmd_random` draws/resets named
//! sequences on the server-owned copy (`src/server.rs` Game field,
//! cloned into the command snapshot, written back via
//! `Effect::RandomSequences`), so `/random value|roll <range> <seq>`
//! advances this stream and `/random reset` restarts it. Loot tables
//! with a `random_sequence` would draw through `loot_query`
//! (`roll_named` -> `get`), but no production caller passes
//! sequences yet (`Items::block_drops` is `pub(crate)` and only its
//! tests pass `Some(..)`; `interact_loot` is `#[cfg(test)]`), so the
//! loot-sequence draw is not live — wiring the server-owned copy
//! into the block-drop caller is the integrator's shared-caller
//! change, not this file's. Persisted across restarts: `src/server.rs`
//! writes [`RandomSequences::to_snapshot_text`] as
//! `random-sequences.txt` in every snapshot set (the Bedrock
//! harmonization of vanilla's `random_sequences.dat` SavedData)
//! and restores it in `run()` before the first tick.
//!
//! Public production surface is only what Bedrock callers use:
//! `next_inclusive`/`reset`/`reset_with`/`reset_all` (`/random` in
//! `src/commands.rs`) and `to_snapshot_text`/`from_snapshot_text`
//! (snapshot save/restore in `src/server.rs`). The Java SavedData /
//! region-threading body has no production caller: `get` stays
//! `pub(crate)` for `loot_query::roll_named`; `clear` and
//! `set_defaults` are private in production (internal caller:
//! `reset_all`), public only under `test`/`test-support`, and
//! `ids` is test/`test-support` only (its former production
//! callers, `clear`/`absorb`, now move the deleted keys into
//! `retired` directly); and `new_dirty`, `take_dirty_nbt`,
//! `split`/`join`/`absorb`, `lend`/`give_back`, `to_nbt`/`from_nbt`
//! have no production caller at all, so their wrappers exist only
//! under `test`/`test-support` and their `*_impl` bodies are
//! retained parity under `#[allow(dead_code)]`, compile-enforced.
use horizon_core::random::{
    InvalidBound, RandomSource, XoroshiroRandom, mix_stafford13, seed_from_hash,
};
use std::collections::{BTreeMap, BTreeSet};

const GOLDEN_RATIO: u64 = 0x9e37_79b9_7f4a_7c15;
const SILVER_RATIO: u64 = 0x6a09_e667_f3bc_c909;

#[derive(Clone, Debug, PartialEq)]
pub struct RandomSequences {
    salt: i32,
    include_world_seed: bool,
    include_sequence_id: bool,
    sequences: BTreeMap<String, XoroshiroRandom>,
    /// `SavedData.dirty`: a draw marks it (`DirtyMarkingRandomSource`), the save clears
    /// it (`SavedDataStorage.collectDirtyTagsToSave`). `clear`, `set_defaults` and
    /// `reset` mark it too: they change the saved state, so a restart (or a region
    /// landing through `absorb`, which keys off this flag) must not resurrect the
    /// pre-reset streams/defaults.
    dirty: bool,
    /// Changes not yet landed through `absorb`/`join`. Separate from
    /// `dirty`: a save (`take_dirty_nbt`) clears `dirty` but must not
    /// make a region that drew/reset look idle to `absorb`, or its
    /// draws are repeated and a clear's streams resurrect.
    unlanded: bool,
    /// The sequence `get` handed out last, as it was then: it was drawn from if it moved
    /// (a draw always moves a xoroshiro stream), the moment vanilla's wrapper marks the data.
    watched: Option<(String, XoroshiroRandom)>,
    /// Sequences out on `lend`, as they left: still the world's, so the save keeps them.
    lent: BTreeMap<String, XoroshiroRandom>,
    /// Which lent copy each `lent` record belongs to, by token (see
    /// [`LentSequence`]). Kept in step with `lent` at every mutation.
    lent_tokens: BTreeMap<String, u64>,
    /// A `clear` (e.g. `/random reset *`) happened since the last `split`:
    /// `absorb` must delete the parent's streams, not just extend them,
    /// or the cleared sequences resurrect when the region lands.
    cleared: bool,
    /// `set_defaults` ran since the last `split`, so the salt/flags are
    /// explicit defaults `absorb` must land — unlike a split region's
    /// salt, which is mixed with its region number and must not land.
    defaults_set: bool,
    /// Ids a `clear` deleted while a copy was out on `lend`: that copy
    /// is a stale fork, so its `give_back` must not resurrect the
    /// cleared stream (as `reset`'s resident replacement already
    /// prevents). A fresh `get`/`lend`/`reset` of the id supersedes it.
    retired: BTreeSet<String>,
    /// Ids drawn/changed since `split` (`None` outside a split epoch):
    /// `absorb` lands only these plus ids new to the parent, so a
    /// region's split-mixed forks of ids it never drew do not move
    /// the parent's streams when it lands for another id's draw.
    /// `None` at the level keeps the production clone (command
    /// snapshot) from duplicating every drawn id's string.
    epoch_drawn: Option<BTreeSet<String>>,
}
impl Default for RandomSequences {
    fn default() -> Self {
        Self {
            salt: 0,
            include_world_seed: true,
            include_sequence_id: true,
            sequences: BTreeMap::new(),
            dirty: false,
            unlanded: false,
            watched: None,
            lent: BTreeMap::new(),
            lent_tokens: BTreeMap::new(),
            cleared: false,
            defaults_set: false,
            retired: BTreeSet::new(),
            epoch_drawn: None,
        }
    }
}
/// A sequence out on `lend`: the stream to draw from, plus a token
/// naming this lending. `give_back` accepts the copy only while the
/// lent record still carries its token: a copy lent before a
/// clear/reset/reclaim is a stale fork, and without the token it
/// could claim the fresh lent record a later `lend` of the same id
/// created, resurrecting the cleared stream over the live one.
/// The token cannot be the state it left in: a clear/reset recreates
/// the stream deterministically, so the fresh record holds exactly
/// the state the stale copy left in and the two are indistinguishable
/// by state alone. Tokens are process-unique, so copies lent from
/// split regions never collide either.
#[derive(Clone, Debug, PartialEq)]
pub struct LentSequence {
    pub random: XoroshiroRandom,
    token: u64,
}
fn next_lend_token() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
impl std::ops::Deref for LentSequence {
    type Target = XoroshiroRandom;
    fn deref(&self) -> &Self::Target {
        &self.random
    }
}
impl std::ops::DerefMut for LentSequence {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.random
    }
}
/// `RandomSequence.createSequence`.
fn create(id: &str, world_seed: i64, salt: i32, world: bool, with_id: bool) -> XoroshiroRandom {
    let seed = (if world { world_seed } else { 0 }) ^ i64::from(salt);
    let mut lo = seed as u64 ^ SILVER_RATIO;
    let mut hi = lo.wrapping_add(GOLDEN_RATIO);
    if with_id {
        let [a, b] = seed_from_hash(id);
        lo ^= a;
        hi ^= b;
    }
    XoroshiroRandom::from_state(mix_stafford13(lo), mix_stafford13(hi))
}
impl RandomSequences {
    /// `RandomSequences.get`: the caller's draws on it mark the data dirty.
    #[cfg(any(test, feature = "test-support"))]
    pub fn get(&mut self, id: &str, world_seed: i64) -> &mut XoroshiroRandom { self.get_impl(id, world_seed) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn get(&mut self, id: &str, world_seed: i64) -> &mut XoroshiroRandom { self.get_impl(id, world_seed) }
    fn get_impl(&mut self, id: &str, world_seed: i64) -> &mut XoroshiroRandom {
        // `settle`, keeping the watched id's allocation: `get` is the
        // per-draw hot path (`/random`, loot `roll_named`), and the
        // old body allocated the id twice per draw -- once for
        // `entry(id.to_owned())`, which allocates even on a hit, and
        // once for `watched` -- on top of a second tree lookup.
        // Probing with `get_mut` first and reusing the buffer makes
        // a draw on an existing sequence allocation-free.
        let (mut watched_id, then) = match self.watched.take() {
            Some((id, then)) => (id, Some(then)),
            None => (String::new(), None),
        };
        // Repeat draw on the watched sequence (the common `/random`
        // and loot case): one tree lookup total. The general path
        // below pays two (settling the watched stream, then the
        // target's `get_mut`); here the `get_mut` result itself
        // settles whether the last draw moved the stream. A watched
        // sequence is resident: every method that removes/replaces
        // resident streams settles (taking `watched`) first.
        if watched_id == id {
            if let Some(then) = &then {
                // No `retired.remove(id)` here or on the resident
                // hit below: a resident id is never retired (every
                // path that makes an id resident/lent supersedes
                // its mark, and `clear`/`absorb`/`join` retire only
                // ids they removed, `absorb`/`join` retaining marks
                // disjoint from the maps they land), so searching
                // `retired` per draw was pure waste -- and after a
                // `/random reset *` it stays populated with every
                // cleared id not yet redrawn, so the search is a
                // real tree walk, not an empty-set check. Only the
                // miss path below can meet a retired id.
                let random = self
                    .sequences
                    .get_mut(id)
                    .expect("watched sequence is resident");
                if random != then {
                    self.dirty = true;
                    self.unlanded = true;
                    // `mark_drawn`, inlined: it takes `&mut self`,
                    // which the live sequence borrow forbids; the
                    // fields touched are disjoint from `sequences`.
                    if let Some(drawn) = &mut self.epoch_drawn {
                        if !drawn.contains(&watched_id) {
                            drawn.insert(watched_id.clone());
                        }
                    }
                }
                self.watched = Some((watched_id, random.clone()));
                return random;
            }
        }
        if let Some(then) = &then {
            // Settling only re-sets `dirty`/`unlanded` and records
            // the id in the epoch set. When both flags are already
            // set and there is no epoch record to update (the
            // production steady state after the first change:
            // nothing there clears either flag), the lookup can
            // change nothing, so the switching draw skips one of
            // its three tree walks. With an epoch record the
            // lookup still runs: `mark_drawn` may yet owe the id.
            if !(self.dirty && self.unlanded && self.epoch_drawn.is_none())
                && self
                    .sequences
                    .get(&watched_id)
                    .is_some_and(|now| now != then)
            {
                self.dirty = true;
                self.unlanded = true;
                self.mark_drawn(&watched_id);
            }
        }
        if watched_id != id {
            watched_id.clear();
            watched_id.push_str(id);
        }
        // A resident target is still allocation-free, but the
        // probe must be `contains_key` + `get_mut`, not a lone
        // `get_mut` whose `Some` arm returns while the miss arm
        // below inserts: that conditional-return-then-insert
        // shape is the borrow checker's Polonius case and does
        // not compile on stable (E0499), so the switching draw
        // pays a second tree walk instead of an allocation. The
        // repeat-draw path above keeps its single lookup. A miss
        // falls through to the lent-reclaim/create path below.
        if self.sequences.contains_key(id) {
            let random = self
                .sequences
                .get_mut(id)
                .expect("contains_key just found it");
            self.watched = Some((watched_id, random.clone()));
            return random;
        }
        // A miss is the only `get` that can meet a retired id:
        // this draw supersedes the mark (a stale lent copy of the
        // id loses from here on, as the resident stream wins).
        self.retired.remove(id);
        // A lent sequence is still this stream: reclaim it instead of
        // starting a second, divergent copy under the same id.
        let (salt, w, i) = (self.salt, self.include_world_seed, self.include_sequence_id);
        self.lent_tokens.remove(id);
        let random = self
            .lent
            .remove(id)
            .unwrap_or_else(|| create(id, world_seed, salt, w, i));
        self.watched = Some((watched_id, random.clone()));
        self.sequences.entry(id.to_owned()).or_insert(random)
    }
    /// `/random value|roll <lo>..<hi> <id>`: one inclusive draw from
    /// sequence `id`, advancing (and dirty-marking) its stream.
    pub fn next_inclusive(
        &mut self,
        id: &str,
        world_seed: i64,
        lo: i32,
        hi: i32,
    ) -> Result<i32, InvalidBound> {
        // Reject an inverted or over-wide range before `get`: a
        // failed draw must not create (and snapshot-persist) a
        // sequence nobody drew from, seeded under today's defaults.
        // Same bound as `next_int_between_inclusive`: `lo > hi`, or
        // width `hi - lo + 1` over `i32::MAX`.
        if lo > hi || i64::from(hi) - i64::from(lo) >= i64::from(i32::MAX) {
            return Err(InvalidBound);
        }
        self.get(id, world_seed).next_int_between_inclusive(lo, hi)
    }
    /// `/random reset * [salt [include_world_seed [include_sequence_id]]]`:
    /// new defaults when a salt is given, then every sequence cleared so
    /// the next draw recreates it from those defaults.
    pub fn reset_all(&mut self, salt: Option<(i32, bool, bool)>) -> usize {
        if let Some((salt, world, with_id)) = salt {
            self.set_defaults(salt, world, with_id);
        }
        self.clear()
    }
    /// Marks the data for a draw on the sequence `get` handed out last, which nothing
    /// can draw from any more once another method runs.
    fn settle(&mut self) {
        if let Some((id, then)) = self.watched.take() {
            // Same no-op skip as `get`'s inline settle: both flags
            // already set and no epoch record to update means the
            // lookup cannot change anything (`watched` is still
            // taken either way).
            if !(self.dirty && self.unlanded && self.epoch_drawn.is_none())
                && self.sequences.get(&id).is_some_and(|now| now != &then)
            {
                self.dirty = true;
                self.unlanded = true;
                self.mark_drawn(&id);
            }
        }
    }
    /// Records `id` as changed in this split epoch (no-op at the
    /// level, and allocation-free once the id is already recorded).
    fn mark_drawn(&mut self, id: &str) {
        if let Some(drawn) = &mut self.epoch_drawn {
            if !drawn.contains(id) {
                drawn.insert(id.to_owned());
            }
        }
    }
    /// New data for a world with no `random_sequences.dat`: `MinecraftServer`'s
    /// `savedDataStorage.computeIfAbsent(RandomSequences.TYPE)` builds it and
    /// `SavedDataStorage.set` marks it dirty, so the world's first save writes it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_dirty() -> Self { Self::new_dirty_impl() }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn new_dirty_impl() -> Self {
        Self {
            dirty: true,
            unlanded: true,
            ..Self::default()
        }
    }
    /// `SavedDataStorage.collectDirtyTagsToSave`: the data to write when it is dirty,
    /// which `setDirty(false)` then clears.
    #[cfg(any(test, feature = "test-support"))]
    pub fn take_dirty_nbt(&mut self) -> Option<horizon_core::nbt::Tag> { self.take_dirty_nbt_impl() }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn take_dirty_nbt_impl(&mut self) -> Option<horizon_core::nbt::Tag> {
        self.settle();
        std::mem::take(&mut self.dirty).then(|| self.to_nbt_impl())
    }
    /// `n` copies for `n` regions' ticks on threads of their own. The first is these sequences as they stand (its
    /// draws carry on in [`RandomSequences::join`]); every other region's draws are its own (each sequence and
    /// the salt mixed with the region's number), so two regions never roll the same loot in one tick.
    #[cfg(any(test, feature = "test-support"))]
    pub fn split(&self, n: usize) -> Vec<Self> { self.split_impl(n) }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn split_impl(&self, n: usize) -> Vec<Self> {
        (0..n)
            .map(|r| {
                let mut copy = self.clone();
                if r == 0 {
                    // The first region is these sequences as they
                    // stand, so it keeps the epoch record and the
                    // unlanded flag too (as it already keeps
                    // `dirty`/`cleared`/`defaults_set`): a region
                    // that drew, was saved (`dirty` cleared), then
                    // split and lands its first subregion straight
                    // through `absorb` must still land that draw,
                    // not look idle and repeat it. At the level
                    // there is no record yet, so start one: only
                    // ids drawn from here may replace the level's.
                    if copy.epoch_drawn.is_none() {
                        copy.epoch_drawn = Some(BTreeSet::new());
                    }
                } else {
                    // Every other region's epoch starts at the
                    // split: only changes it makes itself are
                    // unlanded, and only ids it draws/changes
                    // itself may replace the parent's streams on
                    // `absorb` (its copies of the rest are forks).
                    copy.unlanded = false;
                    copy.epoch_drawn = Some(BTreeSet::new());
                }
                if r > 0 {
                    // Its own flag: set when the region draws, for [`RandomSequences::absorb`].
                    copy.dirty = false;
                    copy.watched = None;
                    // The region's own epoch: only a clear/defaults it
                    // runs itself may land through `absorb`.
                    copy.cleared = false;
                    copy.defaults_set = false;
                    let k = (r as u64).wrapping_mul(GOLDEN_RATIO);
                    copy.salt ^= k as i32;
                    // Lent streams are this region's sequences too: left
                    // unmixed, reclaiming one through `get` would replay
                    // the first region's exact stream in this region.
                    for random in copy
                        .sequences
                        .values_mut()
                        .chain(copy.lent.values_mut())
                    {
                        let (lo, hi) = random.state_words();
                        *random = XoroshiroRandom::from_state(
                            mix_stafford13(lo ^ k),
                            mix_stafford13(hi.wrapping_add(k)),
                        );
                    }
                    // The region's lent records are forks of the
                    // parent's, mixed above: fresh tokens, so the
                    // copy lent from the parent cannot claim a
                    // record that lands back from this region.
                    for token in copy.lent_tokens.values_mut() {
                        *token = next_lend_token();
                    }
                }
                copy
            })
            .collect()
    }
    /// The first region's sequences from [`RandomSequences::split`] become these,
    /// lent ones included: a sequence still out on `lend` from that region is
    /// still the world's, so dropping its `lent` record here would take it out
    /// of the save (`to_nbt`) and make its undrawn `give_back` look unknown.
    #[cfg(any(test, feature = "test-support"))]
    pub fn join(&mut self, regions: Vec<Self>) { self.join_impl(regions) }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn join_impl(&mut self, mut regions: Vec<Self>) {
        if !regions.is_empty() {
            self.settle();
            let mut first = regions.swap_remove(0);
            first.settle();
            let changed = first.sequences != self.sequences
                || first.lent != self.lent
                || first.salt != self.salt
                || first.include_world_seed != self.include_world_seed
                || first.include_sequence_id != self.include_sequence_id;
            self.dirty |= first.dirty || changed;
            self.unlanded |= first.unlanded || changed;
            // A nested epoch keeps the first region's drawn ids (the
            // level stays `None`: no per-id tracking there).
            if let (Some(drawn), Some(first_drawn)) =
                (&mut self.epoch_drawn, &first.epoch_drawn)
            {
                drawn.extend(first_drawn.iter().cloned());
            }
            self.sequences = first.sequences;
            self.lent = first.lent;
            self.lent_tokens = first.lent_tokens;
            // Defaults set while the first region ticked are the level's.
            self.salt = first.salt;
            self.include_world_seed = first.include_world_seed;
            self.include_sequence_id = first.include_sequence_id;
            self.cleared = first.cleared;
            self.defaults_set = first.defaults_set;
            self.retired = first.retired;
            self.retired
                .retain(|id| !self.sequences.contains_key(id) && !self.lent.contains_key(id));
        }
    }
    /// A region from [`RandomSequences::split`] that stays out for many ticks and comes home alone: when it drew,
    /// its streams (the new ones too) become these, so the draws carry on where it left them and a later split
    /// does not repeat them. A region that did not draw leaves these as they are. With several regions on one
    /// level, the last one home wins an id they all drew from; each stream is a valid, separate one.
    #[cfg(any(test, feature = "test-support"))]
    pub fn absorb(&mut self, region: Self) { self.absorb_impl(region) }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn absorb_impl(&mut self, mut region: Self) {
        region.settle();
        // A region that only lent a stream out drew nothing, but the
        // lent stream is the world's: it must land or it leaves the
        // save and its `give_back` has no record to return to. The
        // same holds for a stream it only created (`get`/`lend` +
        // undrawn `give_back`): created under the region's mixed
        // salt, dropping it would recreate a different stream here.
        // Only an idle region needs the new-stream scans: a
        // dirty/unlanded region lands regardless, so scanning its
        // keys against both parent maps first was O(n log n) of
        // pure waste on every landing draw/reset.
        if !region.dirty && !region.unlanded {
            let new_lent = region
                .lent
                .keys()
                .any(|id| !self.lent.contains_key(id) && !self.sequences.contains_key(id));
            let new_resident = region
                .sequences
                .keys()
                .any(|id| !self.lent.contains_key(id) && !self.sequences.contains_key(id));
            if !new_lent && !new_resident {
                return;
            }
        }
        // Only ids the region drew/changed may replace streams held
        // here: its copies of the other ids are split-mixed forks,
        // so landing those would silently move the parent's streams
        // to a stream nobody drew from (and lose any draw the parent
        // made after the split). A region not from `split` has no
        // per-id record (`epoch_drawn: None`); it keeps the old
        // wholesale rule when it changed at all.
        let changed = region.dirty || region.unlanded;
        let region_drawn = region.epoch_drawn.take();
        self.settle();
        if region.cleared {
            // `/random reset *` in the region deleted every stream;
            // extending alone would resurrect the parent's copies.
            // Retire the parent's ids too, not just the region's:
            // a stream lent from the parent after the split is
            // unknown to the region's `retired`, so without this its
            // stale `give_back` would resurrect the cleared stream
            // (as a local `clear` already prevents). Ids the region
            // recreated after clearing land below and are un-retired
            // by the retain at the end.
            // Move the deleted ids into `retired` instead of
            // cloning them through `ids()`'s throwaway `Vec`:
            // both maps are being emptied anyway.
            self.retired
                .extend(std::mem::take(&mut self.sequences).into_keys());
            self.retired
                .extend(std::mem::take(&mut self.lent).into_keys());
            self.lent_tokens.clear();
            if let Some(drawn) = &mut self.epoch_drawn {
                drawn.clear();
            }
        }
        if region.defaults_set {
            self.salt = region.salt;
            self.include_world_seed = region.include_world_seed;
            self.include_sequence_id = region.include_sequence_id;
        }
        self.cleared |= region.cleared;
        self.defaults_set |= region.defaults_set;
        self.retired.extend(region.retired);
        for (id, random) in region.sequences {
            // New ids always land (see `new_resident` above; after a
            // landed clear every recreated id is new here). Existing
            // ids land only when the region drew/changed them.
            // A drawn/changed id lands regardless, so only pay
            // the two parent lookups for `is_new` when they do
            // not already decide it (the common landing draw).
            let land = match &region_drawn {
                Some(drawn) if drawn.contains(&id) => true,
                None if changed => true,
                _ => {
                    !self.sequences.contains_key(&id)
                        && !self.lent.contains_key(&id)
                }
            };
            if land {
                // A landed resident stream supersedes any lent record
                // here: keeping both would let the stale lent copy's
                // `give_back` overwrite the landed stream. Invariant:
                // an id is resident xor lent, never both.
                self.lent.remove(&id);
                self.lent_tokens.remove(&id);
                self.mark_drawn(&id);
                self.sequences.insert(id, random);
            }
        }
        // Streams the region lent out are still the world's: landing the
        // region must not drop them from the save. But a resident (or
        // already-lent) stream here wins over the region's lent record
        // for the same id, for the same stale-copy reason.
        for (id, random) in region.lent {
            // A lent record for an id the region drew before lending
            // carries the drawn state: it supersedes the parent's
            // resident copy, or that draw is lost and the copy's
            // `give_back` looks stale. An undrawn lent fork does not.
            let drawn_here = region_drawn
                .as_ref()
                .is_some_and(|drawn| drawn.contains(&id));
            if !self.lent.contains_key(&id)
                && (drawn_here || !self.sequences.contains_key(&id))
            {
                self.sequences.remove(&id);
                // The record lands with its token, so the copy lent
                // from the region is the one `give_back` accepts.
                if let Some(token) = region.lent_tokens.get(&id) {
                    self.lent_tokens.insert(id.clone(), *token);
                }
                self.mark_drawn(&id);
                self.lent.insert(id, random);
            }
        }
        self.retired
            .retain(|id| !self.sequences.contains_key(id) && !self.lent.contains_key(id));
        self.dirty = true;
        self.unlanded = true;
    }
    /// Lends sequence `id` out (created if missing); `give_back` returns it. Lending
    /// is no draw; what was drawn from it marks the data when it comes back.
    #[cfg(any(test, feature = "test-support"))]
    pub fn lend(&mut self, id: &str, world_seed: i64) -> LentSequence { self.lend_impl(id, world_seed) }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn lend_impl(&mut self, id: &str, world_seed: i64) -> LentSequence {
        self.settle();
        self.retired.remove(id);
        let (salt, w, i) = (self.salt, self.include_world_seed, self.include_sequence_id);
        // Already out on `lend`: that copy is still this stream (as in
        // `get`); re-lending it must not fork a fresh divergent stream
        // under the same id and orphan the first copy's draws.
        let random = self
            .sequences
            .remove(id)
            .or_else(|| self.lent.remove(id))
            .unwrap_or_else(|| create(id, world_seed, salt, w, i));
        let token = next_lend_token();
        self.lent.insert(id.to_owned(), random.clone());
        self.lent_tokens.insert(id.to_owned(), token);
        LentSequence { random, token }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn give_back(&mut self, id: String, lent: LentSequence) { self.give_back_impl(id, lent) }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn give_back_impl(&mut self, id: String, lent: LentSequence) {
        self.settle();
        // A lent record is present but this copy did not leave from
        // it (it was lent before a clear/reset/reclaim, and a later
        // `lend` of the id created the current record): the stale
        // fork loses and the record stays for the live copy. The
        // token decides, not the record's state: a recreated stream
        // starts in exactly the state the stale copy left in.
        if self.lent.contains_key(&id) && self.lent_tokens.get(&id) != Some(&lent.token) {
            return;
        }
        let random = lent.random;
        let record = self.lent.remove(&id);
        if record.is_some() {
            self.lent_tokens.remove(&id);
        }
        match record {
            Some(then) => {
                if then != random {
                    self.dirty = true;
                    self.unlanded = true;
                    self.mark_drawn(&id);
                }
                self.sequences.insert(id, random);
            }
            // No lent record but a live stream under this id: the
            // sequence was reclaimed by `get` or reset while lent out,
            // so this copy is a stale fork. The live stream wins;
            // inserting would resurrect the pre-reset state. With no
            // live stream either, the copy is the only one left (its
            // region was dropped by `join`), so it lands as before.
            // The retired mark stays: consuming it here would let a
            // second return of the same stale copy (it is `Clone`)
            // fall through to the landing arm below and resurrect
            // the cleared stream. Only a fresh `get`/`lend`/`reset`
            // of the id supersedes the mark.
            None if self.retired.contains(&id) => {}
            None if !self.sequences.contains_key(&id) => {
                self.dirty = true;
                self.unlanded = true;
                self.mark_drawn(&id);
                self.sequences.insert(id, random);
            }
            None => {}
        }
    }
    /// Every stream the save carries: resident ones plus lent ones
    /// (still the world's), resident winning any overlap. Both maps
    /// iterate sorted, so merge in one linear pass straight into
    /// the caller's sink instead of building a throwaway `Vec` (or
    /// `BTreeMap`, a node allocation per sequence) on every save.
    fn for_each_all_sequence<'a>(
        &'a self,
        mut f: impl FnMut(&'a str, &'a XoroshiroRandom),
    ) {
        let mut resident = self.sequences.iter();
        let mut lent = self.lent.iter();
        let mut next_resident = resident.next();
        let mut next_lent = lent.next();
        loop {
            match (next_resident, next_lent) {
                (Some((a, _)), Some((b, _))) if a > b => {
                    let (id, r) = next_lent.take().expect("peeked");
                    f(id.as_str(), r);
                    next_lent = lent.next();
                }
                (Some(_), Some((b, _))) => {
                    // Resident first or equal: it wins any overlap.
                    let (id, r) = next_resident.take().expect("peeked");
                    if id == b {
                        next_lent = lent.next();
                    }
                    f(id.as_str(), r);
                    next_resident = resident.next();
                }
                (Some(_), None) => {
                    let (id, r) = next_resident.take().expect("peeked");
                    f(id.as_str(), r);
                    next_resident = resident.next();
                }
                (None, Some(_)) => {
                    let (id, r) = next_lent.take().expect("peeked");
                    f(id.as_str(), r);
                    next_lent = lent.next();
                }
                (None, None) => break,
            }
        }
    }
    /// `RandomSequences.CODEC` (`random_sequences.dat`'s data).
    #[cfg(any(test, feature = "test-support"))]
    pub fn to_nbt(&self) -> horizon_core::nbt::Tag { self.to_nbt_impl() }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn to_nbt_impl(&self) -> horizon_core::nbt::Tag {
        use horizon_core::nbt::Tag;
        let mut sequences =
            Vec::with_capacity(self.sequences.len() + self.lent.len());
        self.for_each_all_sequence(|id, r| {
            let (lo, hi) = r.state_words();
            sequences.push((
                id,
                Tag::compound([("source", Tag::LongArray(vec![lo as i64, hi as i64]))]),
            ));
        });
        Tag::compound([
            ("salt", Tag::Int(self.salt)),
            (
                "include_world_seed",
                Tag::Byte(i8::from(self.include_world_seed)),
            ),
            (
                "include_sequence_id",
                Tag::Byte(i8::from(self.include_sequence_id)),
            ),
            ("sequences", Tag::compound(sequences)),
        ])
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_nbt(tag: &horizon_core::nbt::Tag) -> Self { Self::from_nbt_impl(tag) }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn from_nbt_impl(tag: &horizon_core::nbt::Tag) -> Self {
        use horizon_core::nbt::Tag;
        let int = |k: &str| match tag.get(k) {
            Some(Tag::Int(v)) => Some(*v),
            Some(Tag::Byte(v)) => Some(i32::from(*v)),
            _ => None,
        };
        let mut out = Self {
            salt: int("salt").unwrap_or(0),
            include_world_seed: int("include_world_seed").unwrap_or(1) != 0,
            include_sequence_id: int("include_sequence_id").unwrap_or(1) != 0,
            sequences: BTreeMap::new(),
            dirty: false,
            unlanded: false,
            watched: None,
            lent: BTreeMap::new(),
            lent_tokens: BTreeMap::new(),
            cleared: false,
            defaults_set: false,
            retired: BTreeSet::new(),
            epoch_drawn: None,
        };
        if let Some(Tag::Compound(c)) = tag.get("sequences") {
            for (id, v) in c {
                let words = match v.get("source") {
                    Some(Tag::LongArray(a)) if a.len() == 2 => Some((a[0] as u64, a[1] as u64)),
                    Some(Tag::List(l)) if l.len() == 2 => match (&l[0], &l[1]) {
                        (Tag::Long(a), Tag::Long(b)) => Some((*a as u64, *b as u64)),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some((lo, hi)) = words {
                    out.sequences
                        .insert(id.to_string_lossy(), XoroshiroRandom::from_state(lo, hi));
                }
            }
        }
        out
    }
    /// Bedrock snapshot form of the `random_sequences.dat` SavedData:
    /// header `salt include_world_seed include_sequence_id`, then one
    /// `id lo hi` line per sequence (lent ones included, as in
    /// [`Self::to_nbt`]; ids percent-escaped so any `/random` name
    /// round-trips). Written in the same snapshot set as the rest of
    /// the world, so a crash cannot mix generations.
    pub fn to_snapshot_text(&self) -> String {
        use std::fmt::Write as _;
        // One pre-sized buffer, written in place: no intermediate
        // `String` per line (or per escaped byte) and no merged
        // `Vec` of streams on the save path. Sized from the id
        // lengths (44 covers the spaces, two `i64`s and the
        // newline) instead of a flat 48 a sequence, which a
        // typical `minecraft:` id already overran -- the buffer
        // then reallocated and copied midway through every save
        // with more than a few sequences. Escaped ids may still
        // grow it; they are the rare line, not the common one.
        let mut out = String::with_capacity(
            72 + self
                .sequences
                .keys()
                .chain(self.lent.keys())
                .map(|id| id.len() + 44)
                .sum::<usize>(),
        );
        let _ = writeln!(out, "# velors random sequences (random_sequences.dat)");
        let _ = writeln!(
            out,
            "{} {} {}",
            self.salt, self.include_world_seed as u8, self.include_sequence_id as u8
        );
        self.for_each_all_sequence(|id, r| {
            let (lo, hi) = r.state_words();
            escape_id_into(&mut out, id);
            let _ = writeln!(out, " {} {}", lo as i64, hi as i64);
        });
        out
    }
    /// Inverse of [`Self::to_snapshot_text`]; `None` on any malformed
    /// line so the caller keeps fresh defaults instead of half a state.
    pub fn from_snapshot_text(text: &str) -> Option<Self> {
        // Blank lines and comments (indented ones too) may sit
        // anywhere, and a BOM from a hand edit must not sink the
        // whole restore: escaped ids never start a line with `#`
        // or whitespace, so skipping such lines loses no sequence.
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|l| {
                let l = l.trim_start();
                !l.is_empty() && !l.starts_with('#')
            });
        let mut head = lines.next()?.split_whitespace();
        let mut out = Self {
            salt: head.next()?.parse().ok()?,
            include_world_seed: match head.next()? {
                "0" => false,
                "1" => true,
                _ => return None,
            },
            include_sequence_id: match head.next()? {
                "0" => false,
                "1" => true,
                _ => return None,
            },
            ..Self::default()
        };
        if head.next().is_some() {
            return None;
        }
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let id = unescape_id(parts.next()?)?;
            let lo: i64 = parts.next()?.parse().ok()?;
            let hi: i64 = parts.next()?.parse().ok()?;
            if parts.next().is_some() {
                return None;
            }
            // `entry` reuses the owned id: one tree lookup per
            // restored sequence instead of `contains_key` + `insert`,
            // and a duplicate (even under another escaping of the
            // same id) still rejects the whole text.
            match out.sequences.entry(id) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(XoroshiroRandom::from_state(lo as u64, hi as u64));
                }
                std::collections::btree_map::Entry::Occupied(_) => return None,
            }
        }
        Some(out)
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn ids(&self) -> Vec<String> { self.ids_impl() }
    #[allow(dead_code)] // retained parity; test/test-support surface only, no production caller
    fn ids_impl(&self) -> Vec<String> {
        // Lent sequences are still the world's (they are in the save).
        // Both maps iterate sorted, so merge in one linear pass
        // (resident winning any overlap) instead of collect+sort with
        // a tree lookup per lent id.
        let mut ids = Vec::with_capacity(self.sequences.len() + self.lent.len());
        let mut resident = self.sequences.keys();
        let mut lent = self.lent.keys();
        let mut next_resident = resident.next();
        let mut next_lent = lent.next();
        loop {
            let order = match (next_resident, next_lent) {
                (Some(a), Some(b)) => Some(a.cmp(b)),
                (Some(_), None) => Some(std::cmp::Ordering::Less),
                (None, Some(_)) => Some(std::cmp::Ordering::Greater),
                (None, None) => None,
            };
            match order {
                None => break,
                Some(std::cmp::Ordering::Less) => {
                    ids.push(next_resident.take().expect("peeked").clone());
                    next_resident = resident.next();
                }
                Some(std::cmp::Ordering::Greater) => {
                    ids.push(next_lent.take().expect("peeked").clone());
                    next_lent = lent.next();
                }
                Some(std::cmp::Ordering::Equal) => {
                    ids.push(next_resident.take().expect("peeked").clone());
                    next_resident = resident.next();
                    next_lent = lent.next();
                }
            }
        }
        ids
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn clear(&mut self) -> usize { self.clear_impl() }
    #[cfg(not(any(test, feature = "test-support")))]
    fn clear(&mut self) -> usize { self.clear_impl() }
    fn clear_impl(&mut self) -> usize {
        self.settle();
        // Unique resident+lent count (an overlap counted once,
        // as `ids()` merged it) without cloning every id into a
        // throwaway `Vec`: only lent ids need the overlap check,
        // and the deleted keys then move into `retired` as the
        // maps empty, allocation-free per id.
        let n = self.sequences.len()
            + self
                .lent
                .keys()
                .filter(|id| !self.sequences.contains_key(*id))
                .count();
        self.retired
            .extend(std::mem::take(&mut self.sequences).into_keys());
        self.retired
            .extend(std::mem::take(&mut self.lent).into_keys());
        self.lent_tokens.clear();
        if let Some(drawn) = &mut self.epoch_drawn {
            drawn.clear();
        }
        self.dirty = true;
        self.unlanded = true;
        self.cleared = true;
        n
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_defaults(&mut self, salt: i32, include_world_seed: bool, include_sequence_id: bool) { self.set_defaults_impl(salt, include_world_seed, include_sequence_id) }
    #[cfg(not(any(test, feature = "test-support")))]
    fn set_defaults(&mut self, salt: i32, include_world_seed: bool, include_sequence_id: bool) { self.set_defaults_impl(salt, include_world_seed, include_sequence_id) }
    fn set_defaults_impl(&mut self, salt: i32, include_world_seed: bool, include_sequence_id: bool) {
        self.settle();
        self.salt = salt;
        self.include_world_seed = include_world_seed;
        self.include_sequence_id = include_sequence_id;
        self.dirty = true;
        self.unlanded = true;
        self.defaults_set = true;
    }
    pub fn reset(&mut self, id: &str, world_seed: i64) {
        let (salt, w, i) = (self.salt, self.include_world_seed, self.include_sequence_id);
        self.reset_to(id, create(id, world_seed, salt, w, i));
    }
    pub fn reset_with(&mut self, id: &str, world_seed: i64, salt: i32, w: bool, i: bool) {
        self.reset_to(id, create(id, world_seed, salt, w, i));
    }
    /// Shared tail of `reset`/`reset_with`: the fresh stream replaces
    /// whatever was resident or lent under `id`. A resident sequence
    /// (the common reset) is replaced in place, so no `id`
    /// allocation is thrown away on an `insert` that keeps the
    /// existing key.
    fn reset_to(&mut self, id: &str, random: XoroshiroRandom) {
        self.settle();
        self.mark_drawn(id);
        match self.sequences.get_mut(id) {
            // Resident: no `retired`/`lent`/`lent_tokens` removal
            // here -- a resident id is never retired and never
            // lent (resident xor lent; see `get`/`absorb`), so all
            // three removals were guaranteed-miss tree walks on
            // every resident reset, and `retired` stays populated
            // with every cleared id not yet redrawn after a
            // `/random reset *`, so that walk is a real one. Only
            // the absent arm below can meet a retired/lent id.
            Some(slot) => *slot = random,
            None => {
                self.retired.remove(id);
                self.lent.remove(id);
                self.lent_tokens.remove(id);
                self.sequences.insert(id.to_owned(), random);
            }
        }
        self.dirty = true;
        self.unlanded = true;
    }
}

fn escape_id_into(out: &mut String, id: &str) {
    // A loot table may name the empty sequence (`random_sequence: ""`
    // reaches `get` verbatim); written bare it would vanish into the
    // line's whitespace and the whole snapshot would fail to restore,
    // losing every sequence and the defaults. A lone `%` is otherwise
    // malformed, so it spells the empty id.
    if id.is_empty() {
        out.push('%');
        return;
    }
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'.' | b'/' | b'-');
    // Copy each safe run in one `push_str` instead of a push per
    // byte on every save: the common id (`minecraft:x`) is a
    // single run, and a long safe tail after an unsafe byte is
    // one run too, not a push per byte. Safe bytes are ASCII, so
    // a run's start and end are always char boundaries (an unsafe
    // multibyte byte is escaped bytewise, never sliced).
    let bytes = id.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let run = bytes[start..]
            .iter()
            .position(|&b| !safe(b))
            .unwrap_or(bytes.len() - start);
        if run > 0 {
            out.push_str(&id[start..start + run]);
            start += run;
            continue;
        }
        let b = bytes[start];
        out.push('%');
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
        start += 1;
    }
}
fn unescape_id(id: &str) -> Option<String> {
    if id == "%" {
        return Some(String::new());
    }
    // No escapes (the common restore): one copy instead of the
    // byte loop; the input is already UTF-8, so the loop's
    // `from_utf8` check would only re-prove it.
    if !id.contains('%') {
        return Some(id.to_owned());
    }
    let bytes = id.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = id.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            // Copy the whole run up to the next escape at once
            // instead of a push per byte.
            let run = bytes[i..]
                .iter()
                .position(|&b| b == b'%')
                .unwrap_or(bytes.len() - i);
            out.extend_from_slice(&bytes[i..i + run]);
            i += run;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::RandomSource;

    /// A resident region's draws are the level's once it lands: the next split carries on after them, and the
    /// save has them; a region that drew nothing changes nothing.
    #[test]
    fn a_landed_region_leaves_its_draws_with_the_level() {
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_int_bound(10).unwrap();
        assert!(level.take_dirty_nbt().is_some());
        let mut parts = level.split(3);
        parts.remove(0);
        let before = level.clone();
        // Region 1 draws (and makes a stream of its own); region 2 does not.
        let drawn = parts[0]
            .get("minecraft:y", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        parts[0]
            .get("minecraft:x", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        let mut resumed = parts[0].clone();
        let idle = parts.remove(1);
        level.absorb(idle);
        assert_eq!(level.sequences, before.sequences);
        assert!(level.take_dirty_nbt().is_none());
        level.absorb(parts.remove(0));
        assert!(level.take_dirty_nbt().is_some());
        let next = level
            .get("minecraft:x", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        let expected = resumed
            .get("minecraft:x", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        assert_eq!(next, expected);
        assert!(level.ids().contains(&"minecraft:y".to_owned()));
        let _ = drawn;
    }

    /// The first region carries on the sequences' own draws; the others draw differently from each other.
    #[test]
    fn regions_draw_apart_and_the_first_carries_on() {
        let mut sequences = RandomSequences::default();
        sequences.get("minecraft:x", 42);
        let mut own = sequences.clone();
        let expected = own
            .get("minecraft:x", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        let mut parts = sequences.split(3);
        let draws: Vec<i32> = parts
            .iter_mut()
            .map(|p| p.get("minecraft:x", 42).next_int_bound(1_000_000).unwrap())
            .collect();
        assert_eq!(draws[0], expected);
        assert_ne!(draws[1], draws[0]);
        assert_ne!(draws[2], draws[1]);
        sequences.join(parts);
        let next = sequences
            .get("minecraft:x", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        let again = own
            .get("minecraft:x", 42)
            .next_int_bound(1_000_000)
            .unwrap();
        assert_eq!(next, again);
    }

    /// A sequence lent out before a split is still the world's after the
    /// first region joins back: it stays in the save, and returning it
    /// undrawn is not a change.
    #[test]
    fn join_keeps_a_lent_sequence() {
        let mut level = RandomSequences::default();
        let out = level.lend("minecraft:x", 42);
        let parts = level.split(2);
        level.join(parts);
        assert!(level.lent.contains_key("minecraft:x"));
        assert!(
            level
                .to_nbt()
                .get("sequences")
                .is_some_and(|s| s.get("minecraft:x").is_some())
        );
        level.give_back("minecraft:x".to_owned(), out);
        assert!(level.take_dirty_nbt().is_none());
        assert!(level.ids().contains(&"minecraft:x".to_owned()));
    }

    /// A sequence lent out before a split is mixed per region like a
    /// resident one: reclaiming it in a later region must not replay
    /// the first region's stream, while the first region carries on
    /// with the lent stream as it left.
    #[test]
    fn split_mixes_lent_sequences_per_region() {
        let mut level = RandomSequences::default();
        let _out = level.lend("minecraft:x", 42);
        let mut expected = RandomSequences::default();
        let first_draw = expected.get("minecraft:x", 42).next_long();
        let mut parts = level.split(3);
        let draws: Vec<i64> = parts
            .iter_mut()
            .map(|p| p.get("minecraft:x", 42).next_long())
            .collect();
        assert_eq!(draws[0], first_draw);
        assert_ne!(draws[1], draws[0]);
        assert_ne!(draws[2], draws[0]);
        assert_ne!(draws[2], draws[1]);
    }

    /// Lent sequences count as the world's for `ids`/`clear`, `get`
    /// reclaims the lent stream instead of forking it, and a reset drops
    /// the lent record so the save cannot resurrect the old stream.
    #[test]
    fn lent_sequences_stay_the_worlds() {
        let mut level = RandomSequences::default();
        let expected = level.get("minecraft:x", 42).next_long();
        let mut other = RandomSequences::default();
        let _ = other.lend("minecraft:x", 42);
        assert_eq!(other.ids(), vec!["minecraft:x".to_owned()]);
        assert_eq!(other.get("minecraft:x", 42).next_long(), expected);
        let _ = other.lend("minecraft:x", 42);
        other.reset("minecraft:x", 42);
        assert!(other.lent.is_empty());
        assert_eq!(other.clear(), 1);
        assert!(other.ids().is_empty());
    }

    /// `/random` surface: inclusive draws advance the named stream,
    /// reset restarts it, `reset *` with a salt reseeds defaults.
    #[test]
    fn random_command_draws_and_resets() {
        let mut a = RandomSequences::default();
        let draws: Vec<i32> = (0..4)
            .map(|_| a.next_inclusive("minecraft:x", 42, 1, 6).unwrap())
            .collect();
        assert!(draws.iter().all(|v| (1..=6).contains(v)));
        a.reset("minecraft:x", 42);
        assert_eq!(a.next_inclusive("minecraft:x", 42, 1, 6).unwrap(), draws[0]);
        assert_eq!(a.reset_all(Some((7, false, false))), 1);
        let mut b = RandomSequences::default();
        b.set_defaults(7, false, false);
        assert_eq!(
            a.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap(),
            b.next_inclusive("minecraft:y", 999, 1, 1_000_000).unwrap()
        );
        // An over-wide or inverted range errors without creating
        // the sequence; an equal-bounds range still draws.
        let mut wide = RandomSequences::default();
        assert!(wide
            .next_inclusive("minecraft:wide", 42, i32::MIN, i32::MAX)
            .is_err());
        assert!(wide.next_inclusive("minecraft:inverted", 42, 6, 1).is_err());
        assert!(wide.ids().is_empty());
        assert_eq!(wide.next_inclusive("minecraft:fixed", 42, 6, 6).unwrap(), 6);
        assert_eq!(wide.ids(), vec!["minecraft:fixed".to_owned()]);
    }

    /// A draw on an existing sequence reuses the watched id's
    /// allocation (no per-draw `String` allocs), even switching to a
    /// shorter id, and streams/dirty marking are unchanged.
    #[test]
    fn get_reuses_watched_id_allocation() {
        let mut a = RandomSequences::default();
        let x1 = a.get("minecraft:longer_id", 42).next_long();
        let ptr = a.watched.as_ref().unwrap().0.as_ptr();
        let y1 = a.get("minecraft:y", 42).next_long();
        assert_eq!(a.watched.as_ref().unwrap().0.as_ptr(), ptr);
        let x2 = a.get("minecraft:longer_id", 42).next_long();
        let mut b = RandomSequences::default();
        assert_eq!(b.get("minecraft:longer_id", 42).next_long(), x1);
        assert_eq!(b.get("minecraft:y", 42).next_long(), y1);
        assert_eq!(b.get("minecraft:longer_id", 42).next_long(), x2);
        assert!(a.take_dirty_nbt().is_some());
    }

    /// Switching draws take the allocation-free resident path
    /// (`contains_key` + `get_mut`; a lone conditional-return
    /// `get_mut` before the miss insert is E0499 on stable):
    /// round-robin over many existing sequences must match each
    /// sequence drawn alone, a miss still reclaims a lent stream
    /// (not a fresh fork), and a truly absent id is still created.
    #[test]
    fn switching_get_hit_miss_and_lent_reclaim_are_exact() {
        const IDS: [&str; 8] = [
            "minecraft:a", "minecraft:b", "minecraft:c", "minecraft:d",
            "minecraft:e", "minecraft:f", "minecraft:g", "minecraft:h",
        ];
        let mut interleaved = RandomSequences::default();
        // Create every sequence first, so the rounds below are all
        // resident hits on the switching path, never creations.
        for id in IDS {
            interleaved.get(id, 42);
        }
        let mut per_id: Vec<Vec<i64>> = vec![Vec::new(); IDS.len()];
        for _ in 0..3 {
            for (slot, id) in IDS.iter().enumerate() {
                per_id[slot].push(interleaved.get(id, 42).next_long());
            }
        }
        for (slot, id) in IDS.iter().enumerate() {
            let mut solo = RandomSequences::default();
            let solo_draws: Vec<i64> =
                (0..3).map(|_| solo.get(id, 42).next_long()).collect();
            assert_eq!(per_id[slot], solo_draws, "{id}");
        }
        assert!(interleaved.take_dirty_nbt().is_some());

        // Miss with a lent record: reclaim that stream as the
        // lent record left it, even after drawing another
        // sequence. The record is the state the copy lent out
        // in, so the reclaim draw repeats the lent copy's first
        // draw (its later draws are its own until `give_back`).
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        let mut out = level.lend("minecraft:x", 42);
        let lent_draw = out.next_long();
        level.get("minecraft:other", 42).next_long();
        let reclaimed = level.get("minecraft:x", 42).next_long();
        assert_eq!(reclaimed, lent_draw);
        assert!(!level.lent.contains_key("minecraft:x"));

        // Miss with nothing lent: created from the defaults.
        let mut fresh = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:new", 42).next_long(),
            fresh.get("minecraft:new", 42).next_long()
        );
    }

    /// Re-lending a sequence already out returns that same stream, not a
    /// fresh fork; reset/clear/defaults mark the data dirty so the save
    /// (and a landing region) cannot resurrect the old state.
    #[test]
    fn relend_same_stream_and_resets_are_dirty() {
        let mut level = RandomSequences::default();
        let expected = level.get("minecraft:x", 42).next_long();
        let mut other = RandomSequences::default();
        let _first = other.lend("minecraft:x", 42);
        let mut second = other.lend("minecraft:x", 42);
        assert_eq!(second.next_long(), expected);
        other.give_back("minecraft:x".to_owned(), second);
        assert!(other.take_dirty_nbt().is_some());
        assert!(other.take_dirty_nbt().is_none());
        other.reset("minecraft:x", 42);
        assert!(other.take_dirty_nbt().is_some());
        other.set_defaults(7, false, false);
        assert!(other.take_dirty_nbt().is_some());
        assert_eq!(other.clear(), 1);
        assert!(other.take_dirty_nbt().is_some());
    }

    /// `random_sequences.dat` round-trip: defaults and the advanced
    /// stream survive `to_nbt`/`from_nbt`, so the next draw after a
    /// restart continues where the saved stream left off.
    #[test]
    fn nbt_round_trip_continues_the_stream() {
        let mut level = RandomSequences::default();
        level.reset_all(Some((7, true, false)));
        let _ = level.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap();
        let saved = level.take_dirty_nbt().expect("draw marks dirty");
        let mut loaded = RandomSequences::from_nbt(&saved);
        assert_eq!(loaded.ids(), vec!["minecraft:x".to_owned()]);
        assert_eq!(
            loaded.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap(),
            level.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap()
        );
        // Defaults came back too: a new sequence ignores its id.
        assert_eq!(
            loaded.next_inclusive("minecraft:y", 42, 1, 1_000_000).unwrap(),
            level.next_inclusive("minecraft:z", 42, 1, 1_000_000).unwrap()
        );
    }

    /// A region that ran `/random reset *` (clear + new defaults) lands
    /// as a deletion, not an extend: the parent's streams do not
    /// resurrect and the explicit defaults replace the split-mixed salt.
    #[test]
    fn absorb_lands_a_region_reset_all() {
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        level.get("minecraft:y", 42).next_long();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        assert_eq!(region.reset_all(Some((7, false, false))), 2);
        region.get("minecraft:z", 42).next_long();
        level.absorb(region);
        assert_eq!(level.ids(), vec!["minecraft:z".to_owned()]);
        // Defaults landed: a new sequence ignores id and world seed.
        let mut expected = RandomSequences::default();
        expected.set_defaults(7, false, false);
        assert_eq!(
            level.get("minecraft:w", 999).next_long(),
            expected.get("minecraft:other", 1).next_long()
        );
    }

    /// A region that only lent a stream out still lands it, and a stale
    /// lent copy returned after `get` reclaimed (or a reset replaced)
    /// the live stream does not overwrite it.
    #[test]
    fn absorb_lands_lent_and_stale_give_back_loses() {
        let mut level = RandomSequences::default();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        let out = region.lend("minecraft:x", 42);
        level.absorb(region);
        assert!(level.lent.contains_key("minecraft:x"));
        level.give_back("minecraft:x".to_owned(), out);
        assert_eq!(level.ids(), vec!["minecraft:x".to_owned()]);

        let mut other = RandomSequences::default();
        let stale = other.lend("minecraft:x", 42);
        let live = other.get("minecraft:x", 42).next_long();
        other.give_back("minecraft:x".to_owned(), stale);
        let mut expected = RandomSequences::default();
        assert_eq!(expected.get("minecraft:x", 42).next_long(), live);
        assert_eq!(
            other.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
        // Reset while lent out: the returned pre-reset copy loses too.
        let stale = other.lend("minecraft:x", 42);
        other.reset("minecraft:x", 42);
        other.give_back("minecraft:x".to_owned(), stale);
        let mut fresh = RandomSequences::default();
        assert_eq!(
            other.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
    }

    /// A region that drew nothing must not move the parent's streams
    /// to its split-mixed forks just because a new lent stream lands,
    /// and a stream it only created (no draw) still lands instead of
    /// being dropped and recreated under the parent's salt.
    #[test]
    fn absorb_of_a_non_drawing_region_keeps_parent_streams() {
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        let mut expected = level.clone();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        let out = region.lend("minecraft:y", 42);
        level.absorb(region);
        // The new lent stream landed; the parent's x did not move.
        assert!(level.lent.contains_key("minecraft:y"));
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
        level.give_back("minecraft:y".to_owned(), out);
        assert!(level.ids().contains(&"minecraft:y".to_owned()));

        // Created-but-undrawn resident stream: lands, parent intact.
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        let mut expected = level.clone();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        region.get("minecraft:z", 42);
        let mut region_expected = region.clone();
        level.absorb(region);
        assert!(level.ids().contains(&"minecraft:z".to_owned()));
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.get("minecraft:z", 42).next_long(),
            region_expected.get("minecraft:z", 42).next_long()
        );
    }

    /// A region that drew only one id lands only that id: its
    /// split-mixed fork of an undrawn id (even one it merely `get`s)
    /// must not move the parent's stream, and a parent draw made
    /// after the split survives the region landing for another id.
    /// An id drawn in the region and then lent out lands as the lent
    /// record, so its draw and its `give_back` are not lost.
    #[test]
    fn absorb_lands_only_drawn_ids() {
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        level.get("minecraft:y", 42).next_long();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        region.get("minecraft:x", 42); // touched, not drawn
        region.get("minecraft:y", 42).next_long();
        let mut region_expected = region.clone();
        // The parent draws x after the split; that draw must survive.
        level.get("minecraft:x", 42).next_long();
        let mut parent_expected = level.clone();
        level.absorb(region);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            parent_expected.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.get("minecraft:y", 42).next_long(),
            region_expected.get("minecraft:y", 42).next_long()
        );

        // Drawn in the region, then lent out before landing.
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        region.get("minecraft:x", 42).next_long();
        let mut expected = region.clone();
        let out = region.lend("minecraft:x", 42);
        level.absorb(region);
        assert!(level.lent.contains_key("minecraft:x"));
        level.give_back("minecraft:x".to_owned(), out);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
    }

    /// `ids` merges resident and lent ids sorted, deduplicated.
    #[test]
    fn ids_merge_resident_and_lent_sorted() {
        let mut level = RandomSequences::default();
        level.get("minecraft:d", 42);
        level.get("minecraft:b", 42);
        let _ = level.lend("minecraft:c", 42);
        let _ = level.lend("minecraft:a", 42);
        // Overlap (resident xor lent is the invariant; ids must
        // still deduplicate if a record ever sits in both).
        let dup = level.sequences["minecraft:b"].clone();
        level.lent.insert("minecraft:b".to_owned(), dup);
        assert_eq!(
            level.ids(),
            vec![
                "minecraft:a".to_owned(),
                "minecraft:b".to_owned(),
                "minecraft:c".to_owned(),
                "minecraft:d".to_owned()
            ]
        );
    }

    /// Snapshot text (the live save path) round-trips defaults, lent
    /// streams and awkward ids; malformed text is rejected whole.
    #[test]
    fn snapshot_text_round_trip() {
        let mut level = RandomSequences::default();
        level.reset_all(Some((7, true, false)));
        let _ = level.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap();
        let _lent = level.lend("odd id/%", 42);
        // The empty id (a loot table's `random_sequence: ""`) must
        // round-trip too, not sink the whole snapshot restore.
        let _ = level.next_inclusive("", 42, 1, 1_000_000).unwrap();
        let mut loaded =
            RandomSequences::from_snapshot_text(&level.to_snapshot_text()).unwrap();
        assert_eq!(loaded.ids(), level.ids());
        assert_eq!(
            loaded.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap(),
            level.next_inclusive("minecraft:x", 42, 1, 1_000_000).unwrap()
        );
        assert_eq!(
            loaded.next_inclusive("new", 42, 1, 1_000_000).unwrap(),
            level.next_inclusive("other", 42, 1, 1_000_000).unwrap()
        );
        assert_eq!(
            loaded.next_inclusive("", 42, 1, 1_000_000).unwrap(),
            level.next_inclusive("", 42, 1, 1_000_000).unwrap()
        );
        // A BOM, blank line and indented comment before the header
        // (a hand edit) restore the same state, not fresh defaults.
        let edited = format!("\u{feff}\n  # note\n{}", level.to_snapshot_text());
        assert_eq!(
            RandomSequences::from_snapshot_text(&edited).unwrap().ids(),
            level.ids()
        );
        assert!(RandomSequences::from_snapshot_text("7 1\n").is_none());
        assert!(RandomSequences::from_snapshot_text("7 1 0\nx 1\n").is_none());
        assert!(RandomSequences::from_snapshot_text("7 1 0\nx 1 2\nx 3 4\n").is_none());
    }

    /// Switching sequences on every draw keeps each stream
    /// independent and in order; `reset`/`reset_with` replace a
    /// resident stream, drop a lent one and insert an absent one;
    /// and the snapshot escape/unescape fast paths are byte-exact:
    /// a safe id passes through, an unsafe tail escapes, a
    /// duplicate id under another escaping still rejects the
    /// whole restore.
    #[test]
    fn switching_draws_reset_and_snapshot_escape_fast_paths_are_exact() {
        let mut interleaved = RandomSequences::default();
        let mut pairs = Vec::new();
        for _ in 0..3 {
            pairs.push((
                interleaved.get("minecraft:x", 42).next_long(),
                interleaved.get("minecraft:y", 42).next_long(),
            ));
        }
        let mut only_x = RandomSequences::default();
        let mut only_y = RandomSequences::default();
        for (x, y) in pairs {
            assert_eq!(x, only_x.get("minecraft:x", 42).next_long());
            assert_eq!(y, only_y.get("minecraft:y", 42).next_long());
        }
        assert!(interleaved.take_dirty_nbt().is_some());

        // Resident reset restarts the stream; a lent sequence is
        // dropped by `reset_with`; an absent id is inserted.
        interleaved.reset("minecraft:x", 42);
        let mut fresh = RandomSequences::default();
        assert_eq!(
            interleaved.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
        let _out = interleaved.lend("minecraft:y", 42);
        interleaved.reset_with("minecraft:y", 42, 7, false, false);
        assert!(!interleaved.lent.contains_key("minecraft:y"));
        let mut seeded = RandomSequences::default();
        seeded.set_defaults(7, false, false);
        assert_eq!(
            interleaved.get("minecraft:y", 999).next_long(),
            seeded.get("minecraft:other", 1).next_long()
        );
        interleaved.reset("minecraft:z", 42);
        assert!(interleaved.ids().contains(&"minecraft:z".to_owned()));

        let mut escaped = String::new();
        escape_id_into(&mut escaped, "minecraft:plain_id-1.2/x");
        assert_eq!(escaped, "minecraft:plain_id-1.2/x");
        escaped.clear();
        escape_id_into(&mut escaped, "minecraft:a b%c");
        assert_eq!(escaped, "minecraft:a%20b%25c");
        assert_eq!(
            unescape_id("minecraft:plain").as_deref(),
            Some("minecraft:plain")
        );
        assert_eq!(
            unescape_id("minecraft:a%20b%25c").as_deref(),
            Some("minecraft:a b%c")
        );
        assert_eq!(unescape_id("%"), Some(String::new()));
        assert!(unescape_id("%2").is_none());
        assert!(unescape_id("%zz").is_none());
        // `%61` is `a`: the duplicate rejects the whole text, while
        // distinct ids restore through the same `entry` path.
        assert!(RandomSequences::from_snapshot_text("0 1 1\na 1 2\n%61 3 4\n").is_none());
        let loaded = RandomSequences::from_snapshot_text("0 1 1\na 1 2\nb 3 4\n").unwrap();
        assert_eq!(loaded.ids(), vec!["a".to_owned(), "b".to_owned()]);
    }

    /// The save merge (`for_each_all_sequence`, a linear merge
    /// into the caller's sink, no throwaway `Vec`) is sorted with
    /// resident winning overlap, snapshot lines keep that order,
    /// escaping is byte-exact, and `get` on an existing sequence
    /// watches its pre-draw state.
    #[test]
    fn save_merge_escape_and_watched_state_are_exact() {
        let mut level = RandomSequences::default();
        level.get("minecraft:b", 42).next_long();
        let resident_b = level.sequences["minecraft:b"].clone();
        level.get("minecraft:d", 42);
        let _ = level.lend("minecraft:c", 42);
        let _ = level.lend("minecraft:a", 42);
        // Overlap: resident b must win over a lent record for b.
        let other = level.sequences["minecraft:d"].clone();
        level.lent.insert("minecraft:b".to_owned(), other);
        let mut all: Vec<(&str, &XoroshiroRandom)> = Vec::new();
        level.for_each_all_sequence(|id, r| all.push((id, r)));
        let ids: Vec<&str> = all.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            ["minecraft:a", "minecraft:b", "minecraft:c", "minecraft:d"]
        );
        assert_eq!(all[1].1, &resident_b);
        let text = level.to_snapshot_text();
        let line_ids: Vec<&str> = text
            .lines()
            .skip(2)
            .map(|l| l.split_whitespace().next().unwrap())
            .collect();
        assert_eq!(line_ids, ids);

        let mut escaped = String::new();
        escape_id_into(&mut escaped, "");
        assert_eq!(escaped, "%");
        escaped.clear();
        escape_id_into(&mut escaped, "odd id/%\u{e9}");
        assert_eq!(escaped, "odd%20id/%25%C3%A9");

        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42);
        assert_eq!(
            level.watched.as_ref().unwrap().1,
            level.sequences["minecraft:x"]
        );
        level.get("minecraft:x", 42).next_long();
        let after_draw = level.sequences["minecraft:x"].clone();
        level.get("minecraft:x", 42);
        assert_eq!(level.watched.as_ref().unwrap().1, after_draw);
        assert!(level.take_dirty_nbt().is_some());
    }

    /// `/random reset *` while a sequence is lent out: returning the
    /// pre-clear copy must not resurrect it; the next draw recreates
    /// the stream from the defaults.
    #[test]
    fn clear_then_stale_give_back_loses() {
        let mut level = RandomSequences::default();
        let stale = level.lend("minecraft:x", 42);
        assert_eq!(level.clear(), 1);
        level.give_back("minecraft:x".to_owned(), stale);
        assert!(level.ids().is_empty());
        let mut fresh = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
    }

    /// Resident draws skip the `retired` search (only `get`'s miss
    /// path can meet a retired id): after a clear, recreating one
    /// id supersedes only its mark, repeat and switching draws on
    /// resident ids keep the other id's mark intact and stay
    /// stream-exact, its stale lent copy still loses, and its own
    /// next draw recreates it fresh and clears the mark.
    #[test]
    fn resident_get_skips_retired_and_keeps_other_marks() {
        let mut level = RandomSequences::default();
        let stale_y = level.lend("minecraft:y", 42);
        level.get("minecraft:x", 42).next_long();
        assert_eq!(level.clear(), 2);
        // Miss: x is recreated fresh, only x's mark is superseded.
        let mut fresh = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.retired,
            BTreeSet::from(["minecraft:y".to_owned()])
        );
        // Switching (via z) then repeat resident draws on x.
        level.get("minecraft:z", 42).next_long();
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.retired,
            BTreeSet::from(["minecraft:y".to_owned()])
        );
        // y's stale copy still loses; y's own draw recreates it.
        level.give_back("minecraft:y".to_owned(), stale_y);
        assert!(!level.ids().contains(&"minecraft:y".to_owned()));
        let mut fresh_y = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:y", 42).next_long(),
            fresh_y.get("minecraft:y", 42).next_long()
        );
        assert!(level.retired.is_empty());
    }

    /// Returning the same stale lent copy twice after a clear must
    /// not resurrect it on the second return: the first return must
    /// not consume the retired mark that makes the copy stale.
    #[test]
    fn stale_give_back_twice_after_clear_still_loses() {
        let mut level = RandomSequences::default();
        let stale = level.lend("minecraft:x", 42);
        assert_eq!(level.clear(), 1);
        level.give_back("minecraft:x".to_owned(), stale.clone());
        assert!(level.ids().is_empty());
        level.give_back("minecraft:x".to_owned(), stale);
        assert!(level.ids().is_empty());
        // The next draw still recreates it fresh from the defaults.
        let mut fresh = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            fresh.get("minecraft:x", 42).next_long()
        );
    }

    /// A stale lent copy returned after a clear and a fresh `lend` of
    /// the same id must not claim the fresh lent record: the cleared
    /// stream stays cleared and the live copy's draws land.
    #[test]
    fn stale_give_back_cannot_claim_a_fresh_lend() {
        let mut level = RandomSequences::default();
        let mut stale = level.lend("minecraft:x", 42);
        stale.next_long();
        assert_eq!(level.clear(), 1);
        let mut fresh = level.lend("minecraft:x", 42);
        let mut expected = RandomSequences::default();
        assert_eq!(
            fresh.next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
        level.give_back("minecraft:x".to_owned(), stale);
        // The fresh lent record survived the stale return.
        assert!(level.lent.contains_key("minecraft:x"));
        level.give_back("minecraft:x".to_owned(), fresh);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
    }

    /// Landing a region keeps resident xor lent per id: a landed
    /// resident stream supersedes the parent's lent record (whose
    /// stale copy then loses), and a region's lent record does not
    /// land beside a resident stream.
    #[test]
    fn absorb_keeps_resident_xor_lent() {
        let mut level = RandomSequences::default();
        let stale = level.lend("minecraft:x", 42);
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        region.get("minecraft:x", 42).next_long();
        let mut expected = region.clone();
        level.absorb(region);
        assert!(!level.lent.contains_key("minecraft:x"));
        level.give_back("minecraft:x".to_owned(), stale);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );

        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        let mut expected = level.clone();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        let region_lent = region.lend("minecraft:x", 42);
        region.get("minecraft:z", 42).next_long();
        level.absorb(region);
        assert!(!level.lent.contains_key("minecraft:x"));
        level.give_back("minecraft:x".to_owned(), region_lent);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            expected.get("minecraft:x", 42).next_long()
        );
    }

    /// A region's `/random reset *` landing through `absorb` retires
    /// parent-only ids too: a stream lent from the parent after the
    /// split (unknown to the region) must not resurrect when its
    /// stale copy is given back after the clear lands.
    #[test]
    fn absorb_clear_retires_parent_only_lent() {
        let mut level = RandomSequences::default();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        let stale = level.lend("minecraft:new", 42);
        assert_eq!(region.reset_all(None), 0);
        level.absorb(region);
        assert!(level.ids().is_empty());
        level.give_back("minecraft:new".to_owned(), stale);
        assert!(level.ids().is_empty());
        // The next draw recreates it fresh from the defaults.
        let mut fresh = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:new", 42).next_long(),
            fresh.get("minecraft:new", 42).next_long()
        );
    }

    /// A save between a region's change and its landing must not make
    /// it look idle: `take_dirty_nbt` clears `dirty`, but the region's
    /// `/random reset *` (and its draws) still land through `absorb`,
    /// so cleared streams do not resurrect in the parent.
    #[test]
    fn absorb_lands_a_region_saved_since_its_reset() {
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        assert_eq!(region.reset_all(Some((7, false, false))), 1);
        region.get("minecraft:z", 42).next_long();
        // The region is saved before it comes home.
        assert!(region.take_dirty_nbt().is_some());
        level.absorb(region);
        assert_eq!(level.ids(), vec!["minecraft:z".to_owned()]);
        // Defaults landed too: a new sequence ignores id and seed.
        let mut expected = RandomSequences::default();
        expected.set_defaults(7, false, false);
        assert_eq!(
            level.get("minecraft:w", 999).next_long(),
            expected.get("minecraft:other", 1).next_long()
        );
    }

    /// `clear` counts a resident/lent overlap once and retires
    /// every deleted id (its keys now move into `retired` instead
    /// of being cloned through `ids()`), so a stale lent copy
    /// still loses and the next draw recreates the stream fresh;
    /// and escape/unescape copy safe runs whole, byte-exact for a
    /// long safe tail after an unsafe byte and for runs between
    /// escapes.
    #[test]
    fn clear_overlap_and_escape_tail_runs_are_exact() {
        let mut level = RandomSequences::default();
        level.get("minecraft:b", 42).next_long();
        level.get("minecraft:d", 42);
        let stale = level.lend("minecraft:a", 42);
        let _ = level.lend("minecraft:c", 42);
        // Overlap (resident xor lent is the invariant; `clear`
        // must still count b once, as the old `ids()` merge did).
        let dup = level.sequences["minecraft:b"].clone();
        level.lent.insert("minecraft:b".to_owned(), dup);
        assert_eq!(level.clear(), 4);
        assert!(level.ids().is_empty());
        assert!(level.lent.is_empty() && level.lent_tokens.is_empty());
        level.give_back("minecraft:a".to_owned(), stale);
        assert!(level.ids().is_empty());
        let mut fresh = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:a", 42).next_long(),
            fresh.get("minecraft:a", 42).next_long()
        );
        // Clearing again counts only what is resident now.
        assert_eq!(level.clear(), 1);
        assert_eq!(level.clear(), 0);

        let mut escaped = String::new();
        escape_id_into(&mut escaped, "x y:minecraft:long_safe_tail-1.2/z");
        assert_eq!(escaped, "x%20y:minecraft:long_safe_tail-1.2/z");
        assert_eq!(
            unescape_id(&escaped).as_deref(),
            Some("x y:minecraft:long_safe_tail-1.2/z")
        );
        assert_eq!(unescape_id("%41bc%44ef").as_deref(), Some("AbcDef"));
        assert_eq!(
            unescape_id("minecraft:a%20b%25c").as_deref(),
            Some("minecraft:a b%c")
        );
    }

    #[test]
    fn sequences_are_deterministic_and_resettable() {
        let mut a = RandomSequences::default();
        let first: Vec<i32> = (0..4)
            .map(|_| a.get("minecraft:x", 42).next_int_bound(100).unwrap())
            .collect();
        let mut b = RandomSequences::default();
        let again: Vec<i32> = (0..4)
            .map(|_| b.get("minecraft:x", 42).next_int_bound(100).unwrap())
            .collect();
        assert_eq!(first, again);
        // Another id or seed gives another stream.
        let other = RandomSequences::default()
            .get("minecraft:y", 42)
            .next_long();
        let same = RandomSequences::default()
            .get("minecraft:x", 42)
            .next_long();
        assert_ne!(other, same);
        // Reset restarts it.
        a.reset("minecraft:x", 42);
        assert_eq!(
            a.get("minecraft:x", 42).next_int_bound(100).unwrap(),
            first[0]
        );
        // Defaults change what new sequences start from.
        a.set_defaults(7, false, false);
        a.reset("minecraft:x", 42);
        let v = a.get("minecraft:x", 1).next_long();
        let mut c = RandomSequences::default();
        c.set_defaults(7, false, false);
        assert_eq!(c.get("minecraft:z", 999).next_long(), v);
        assert_eq!(a.clear(), 1);
    }

    /// A region that drew, was saved (so `dirty` is clear and only
    /// `unlanded` remembers), then split: its first subregion is
    /// the region as it stands, so landing that subregion through
    /// `absorb` still lands the draw instead of looking idle and
    /// repeating it -- while an id only the level drew after the
    /// split is not overwritten by the subregion's stale fork.
    /// And the snapshot buffer is sized from the id lengths, so a
    /// save with many sequences does not reallocate midway.
    #[test]
    fn split_first_region_keeps_epoch_and_snapshot_is_presized() {
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        level.get("minecraft:y", 42).next_long();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        region.get("minecraft:x", 42).next_long();
        let mut region_expected = region.clone();
        // Saved before it comes home: only `unlanded` remains.
        assert!(region.take_dirty_nbt().is_some());
        let mut sub = region.split(2);
        let first = sub.remove(0);
        // The level draws y after the split; that draw survives.
        level.get("minecraft:y", 42).next_long();
        let mut level_expected = level.clone();
        level.absorb(first);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            region_expected.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.get("minecraft:y", 42).next_long(),
            level_expected.get("minecraft:y", 42).next_long()
        );

        let mut many = RandomSequences::default();
        for n in 0..64 {
            many.get(&format!("minecraft:sequence_{n}"), 42).next_long();
        }
        let text = many.to_snapshot_text();
        assert!(text.capacity() >= text.len());
        assert!(
            text.capacity() - text.len() <= 72 + 64 * 8,
            "capacity {} len {}",
            text.capacity(),
            text.len()
        );
        assert_eq!(
            RandomSequences::from_snapshot_text(&text).unwrap().ids(),
            many.ids()
        );
    }

    /// Settling the previously watched sequence is skipped only
    /// when it cannot change anything (`dirty` and `unlanded`
    /// already set, no epoch record): switching draws stay
    /// stream-exact in that steady state, a save clearing `dirty`
    /// (or a lone `dirty` with `unlanded` clear) still gets the
    /// settle's marking, and inside a split epoch the settle
    /// still records every drawn id so both land on `absorb`
    /// even though the flags were already set.
    #[test]
    fn settle_skip_only_when_it_cannot_change_anything() {
        // Steady state, no epoch: interleaved draws match solo.
        let mut level = RandomSequences::default();
        let mut pairs = Vec::new();
        for _ in 0..3 {
            pairs.push((
                level.get("minecraft:x", 42).next_long(),
                level.get("minecraft:y", 42).next_long(),
            ));
        }
        assert!(level.dirty && level.unlanded && level.epoch_drawn.is_none());
        let mut only_x = RandomSequences::default();
        let mut only_y = RandomSequences::default();
        for (x, y) in pairs {
            assert_eq!(x, only_x.get("minecraft:x", 42).next_long());
            assert_eq!(y, only_y.get("minecraft:y", 42).next_long());
        }
        // A save clears `dirty`; the next switching draw must
        // settle the moved watched stream and mark it again.
        assert!(level.take_dirty_nbt().is_some());
        assert!(!level.dirty && level.unlanded);
        level.get("minecraft:y", 42).next_long();
        level.get("minecraft:x", 42);
        assert!(level.dirty);
        assert!(level.take_dirty_nbt().is_some());

        // `dirty` alone does not skip: settle still sets
        // `unlanded` for the moved watched stream.
        let mut lone = RandomSequences::default();
        lone.dirty = true;
        lone.get("minecraft:x", 42).next_long();
        lone.get("minecraft:y", 42);
        assert!(lone.unlanded);

        // Inside an epoch the settle records ids even with both
        // flags set: x drawn, then y (settles x, flags set),
        // then x again (settles y) -- both must land.
        let mut level = RandomSequences::default();
        level.get("minecraft:x", 42).next_long();
        level.get("minecraft:y", 42).next_long();
        let mut parts = level.split(2);
        let mut region = parts.remove(1);
        region.get("minecraft:x", 42).next_long();
        region.get("minecraft:y", 42).next_long();
        region.get("minecraft:x", 42).next_long();
        assert!(region.dirty && region.unlanded);
        let mut region_expected = region.clone();
        level.absorb(region);
        assert_eq!(
            level.get("minecraft:x", 42).next_long(),
            region_expected.get("minecraft:x", 42).next_long()
        );
        assert_eq!(
            level.get("minecraft:y", 42).next_long(),
            region_expected.get("minecraft:y", 42).next_long()
        );
    }

    /// Resident `reset` skips the guaranteed-miss
    /// `retired`/`lent`/`lent_tokens` removals (a resident id is
    /// never retired or lent): other ids' retired marks and lent
    /// records survive it untouched, the resident stream restarts,
    /// and resetting an absent retired id still supersedes its
    /// mark and inserts the fresh stream.
    #[test]
    fn resident_reset_skips_retired_and_lent_removals() {
        let mut level = RandomSequences::default();
        let stale_y = level.lend("minecraft:y", 42);
        level.get("minecraft:x", 42).next_long();
        assert_eq!(level.clear(), 2);
        // Recreate x (only x's mark is superseded); y stays retired.
        let mut fresh = RandomSequences::default();
        let first_x = fresh.get("minecraft:x", 42).next_long();
        assert_eq!(level.get("minecraft:x", 42).next_long(), first_x);
        assert_eq!(
            level.retired,
            BTreeSet::from(["minecraft:y".to_owned()])
        );
        let out_z = level.lend("minecraft:z", 42);
        // Resident reset of x: y's mark and z's lent record stay.
        level.reset("minecraft:x", 42);
        assert_eq!(
            level.retired,
            BTreeSet::from(["minecraft:y".to_owned()])
        );
        assert!(level.lent.contains_key("minecraft:z"));
        assert!(level.lent_tokens.contains_key("minecraft:z"));
        assert_eq!(level.get("minecraft:x", 42).next_long(), first_x);
        // y's stale copy still loses; z's live copy still lands.
        level.give_back("minecraft:y".to_owned(), stale_y);
        assert!(!level.ids().contains(&"minecraft:y".to_owned()));
        level.give_back("minecraft:z".to_owned(), out_z);
        assert!(level.ids().contains(&"minecraft:z".to_owned()));
        // Absent reset of the retired id supersedes its mark.
        level.reset("minecraft:y", 42);
        assert!(level.retired.is_empty());
        let mut fresh_y = RandomSequences::default();
        assert_eq!(
            level.get("minecraft:y", 42).next_long(),
            fresh_y.get("minecraft:y", 42).next_long()
        );
    }
}

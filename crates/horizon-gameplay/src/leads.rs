//! Resolution of the holder written into an entity's saved leash.
//!
//! Bedrock status: live in the production entity save. The sole
//! production caller (grep of `src/`+`crates/`: the only call
//! outside this file's tests) is `src/server.rs`
//! `entity_records`, which runs [`saved_leash`] for every
//! non-dead mob and stores the result in the record's
//! `leashed_by_uuid`. Production inputs are narrower than the
//! signature: the holder is only `Player` (any `leashed_by` id
//! not found in the mob index) or `Mob` (resolved to its
//! `velors:persist=` identity), `pending` is only
//! `Pending::Uuid` parsed from a live `velors:leash=` tag, the
//! recorded leash player comes from the live-player identity
//! table, and `level_player_uuid` is always `None`. The
//! `Boat`/`Knot` holder arms, `Pending::Knot`, and the
//! level/host fallback are therefore test/vendored-only
//! branches with no production caller/input yet — not live
//! Bedrock behavior. The same correlation makes the
//! pending-only recorded-player rescue unreachable in
//! production: `leash_player` is derived from the same
//! `leashed_by` that would make `holder` `Some`, so a
//! pending-only save always arrives with both recorded and
//! level slots `None` and merely preserves the pending
//! identity (a nil pending identity becomes the host
//! sentinel placeholder, so the live leash is not dropped);
//! those rescue arms are test-only too.
//! Output effect is likewise UUID-only today: the caller
//! extracts just the compound `UUID`
//! IntArray (hex-encoded into `leashed_by_uuid`, persisted and
//! restored as `velors:leash=`), so a knot IntArray tag would
//! be discarded by that extraction even if one were returned.
//! Caller contract: `pending` is passed only while the leash
//! is live (a holder, or the `velors:leashed` tag) — detach
//! clears that tag but leaves the restored
//! `velors:leash=`/`velors:leash-name=` tags, and feeding those
//! back would resurrect the detached holder. (Separately,
//! `velors:leashed`/`velors:leash=` makes a mob persist-worthy
//! for minting a `velors:persist=` id; the resolver itself
//! runs regardless of worthiness.) The former local duplicate
//! (`mob_ai::saved_leash`) is deleted — grep finds it only in
//! comments — so this module is the single owner of
//! saved-holder resolution. [`saved_leash`] is this module's
//! sole `pub` item (the constants and helper are private) and
//! must stay `pub`: its caller is in the root crate, so
//! demoting it would break compilation. There is no unused
//! `pub` surface left to demote.
use horizon_client::mobs::leash::{Holder, Pending};
use horizon_core::nbt::{Compound, JavaString, Tag};

/// Placeholder written when a player holder's UUID is unknown; it
/// is not a specific identity and must never outrank a real UUID
/// on a later save.
const HOST_SENTINEL: [i32; 4] = [0, 0, 0, 1];

/// The nil UUID: never a real identity in any slot, and never
/// written. A pending-only nil is a corrupt identity on a live
/// leash (the pending tag itself proves the leash is live), so
/// it resolves exactly like a pending sentinel — recorded
/// leash player, then level/host player, then the sentinel
/// placeholder — instead of dropping the leash. Production
/// code encodes this in the `unknown` check inside
/// [`saved_leash`]; the named constant is kept for the tests.
#[cfg(test)]
const NIL_UUID: [i32; 4] = [0, 0, 0, 0];

/// The saved UUID compound, exactly the shape `leash::to_nbt`
/// writes for a non-knot holder (and `leash::pending_from_nbt`
/// reads back): one `UUID` IntArray. Built by inserting the
/// single entry into an empty `Compound` instead of
/// `Compound::from`/`Tag::compound`: both of those route
/// through `BTreeMap`'s `FromIterator`, which first collects
/// the entries into a fresh `Vec`, sorts it, and bulk-builds
/// the tree — an extra allocation plus sort machinery for a
/// map that will only ever hold this one entry, while the
/// insert allocates just the root leaf. That construction is
/// the expensive part of saving a leashed mob (the
/// production caller runs this resolution for every
/// non-dead mob and extracts just the UUID words); the
/// equivalence test below pins this shape
/// against `leash::to_nbt` so the two cannot drift apart
/// silently. The key's UTF-16 units are likewise written
/// directly: `JavaString::from("UUID")` rescans the constant
/// for ASCII and extends a fresh vector unit by unit on every
/// save, while the owned key only needs its one allocation
/// filled with the four known units (the test below pins them
/// against `JavaString::from("UUID")`).
///
/// `#[inline]` for the same reason [`saved_leash`] carries it:
/// that function is inlined at its sole cross-crate caller,
/// which runs it for every non-dead mob on save, and without
/// the hint here the inlined body still stops at a call back
/// into this crate for every leashed mob instead of inlining
/// end to end. The regression test below pins the exact tag
/// shape this helper must keep producing.
#[inline]
fn saved_uuid(uuid: [i32; 4]) -> Option<Tag> {
    let mut compound = Compound::new();
    compound.insert(
        JavaString(vec![b'U' as u16, b'U' as u16, b'I' as u16, b'D' as u16]),
        Tag::IntArray(uuid.to_vec()),
    );
    Some(Tag::Compound(compound))
}

/// The saved knot tag, exactly the bare IntArray
/// `leash::to_nbt` writes for a knot holder, built directly
/// instead of through that cross-crate call (which re-matches
/// the holder only to reach this same construction; without
/// LTO it cannot inline into this crate). No production
/// caller passes a knot holder or pending knot today (see
/// the module header), so this removes a call only on the
/// vendored/test arms and any future knot wiring — it is
/// not a production-path saving. The equivalence test below
/// pins this shape against `leash::to_nbt` so the two cannot
/// drift apart silently. `#[inline]` like [`saved_uuid`], so
/// the `#[inline]` [`saved_leash`] body can inline end to end
/// at its cross-crate caller on the knot arms too instead of
/// stopping at a call back into this crate.
#[inline]
fn saved_knot(p: [i32; 3]) -> Option<Tag> {
    Some(Tag::IntArray(p.to_vec()))
}

/// Prefer the live holder and keep an unresolved holder intact across saves.
/// Look up a runtime id only when an attached entity needs its saved UUID.
///
/// A live player holder resolves by specificity: the recorded leash
/// player, then a still-pending saved UUID (that specific identity
/// must survive the save, not be overwritten by a guess), then the
/// level/host player, and only then the host sentinel `[0, 0, 0, 1]`.
/// A sentinel or nil UUID in the recorded, pending, or level slot
/// counts as unknown, so a placeholder (or a corrupt nil) written
/// by an earlier save cannot block resolution to the real host
/// once one is known, and a nil level player falls through to the
/// sentinel instead of being written. An entity holder whose
/// looked-up UUID is nil or the sentinel likewise falls back to a
/// real pending UUID or a pending knot position (an entity holder
/// with id 0, which is no entity, is unresolved the same way and
/// is never looked up), so an unresolved
/// entity lookup does not drop a leash that a pending-only save
/// would have kept; a known recorded or level player never
/// rescues it either — unlike the pending-only arms below, where
/// the recorded identity outranks pending in every form, a live
/// entity holder proves any player identity is stale, and
/// writing it would convert the entity leash into a player leash
/// on restore, so a real pending UUID distinct from both known
/// players is kept over it (one equal to either is proven to be
/// that stale player identity and is dropped; a looked-up entity
/// UUID equal to either known player is likewise that player
/// identity, not this entity holder's, so the lookup counts as
/// unresolved and falls back the same way instead of writing the
/// known player UUID for a live entity holder), a pending
/// knot position is kept, and a sentinel/nil/absent pending is
/// dropped, exactly as if no player were known; but a pending
/// sentinel is a placeholder for an unknown *player* holder, so
/// it can never describe a live
/// mob/boat holder — writing it back would convert the entity
/// leash into a phantom unknown-player leash on restore, and it
/// is dropped like a pending nil (or nothing pending) rather
/// than written as a bogus identity. (With no live holder a
/// pending sentinel — a placeholder for an unknown player holder,
/// not an identity — is likewise upgraded to a known recorded or
/// level player instead of outranking that real UUID, and is
/// written back intact only when neither is known, so the leash
/// itself is not dropped; a pending nil is a corrupt identity
/// on a live leash and resolves the same way — recorded, then
/// level/host, then the sentinel placeholder — so the leash
/// survives with an upgradeable placeholder instead of being
/// dropped, exactly as an unknown live player holder writes
/// the sentinel. A real pending UUID likewise yields to a
/// known recorded leash player — the recorded identity outranks
/// the pending one exactly as in the live-player arm, so a stale
/// pending holder cannot resurrect over the recorded holder —
/// but still outranks the level/host guess, which is less
/// specific than the pending identity. A pending knot likewise
/// yields only to a known recorded leash player — recorded
/// outranks pending whatever its form, exactly as a live
/// player holder outranks a pending knot — while the
/// level/host guess and a sentinel/nil recorded slot leave
/// the knot position intact.)
///
/// `#[inline]` because the sole production caller is in the
/// root crate and runs this for every non-dead mob on save:
/// without it the unleashed fast path below cannot inline
/// across the crate boundary (absent LTO), so every mob pays
/// a call to learn it writes nothing. It is only a hint —
/// the resolution above is unchanged, and the regression
/// test below pins the arm order it must preserve.
#[inline]
pub fn saved_leash(
    holder: Option<Holder>,
    pending: Option<Pending>,
    leash_player: Option<[i32; 4]>,
    level_player_uuid: Option<[i32; 4]>,
    mob_uuid: impl FnOnce(u32) -> [i32; 4],
) -> Option<Tag> {
    // Fast path: the production caller runs this for every
    // non-dead mob, and an unleashed mob (no live holder, no
    // pending leash) writes nothing regardless of the recorded
    // or level identity — return before the resolution matches
    // below instead of falling through all of them to `None`.
    if holder.is_none() && pending.is_none() {
        return None;
    }
    // The sentinel `[0, 0, 0, 1]` and the nil UUID `[0, 0, 0, 0]`
    // share a zero prefix and differ only in the last word, so
    // one check replaces two full array comparisons. The first
    // word gates the rest: a real UUID's first word is nonzero
    // with overwhelming probability, so the common per-slot
    // check on every leashed mob's save is that one comparison
    // instead of loading and OR-ing all three prefix words
    // before any test can fail. Only a zero first word (the
    // placeholder/corrupt cases) pays for the remaining prefix,
    // tested with a single bitwise OR — zero exactly when both
    // words are zero, since a negative word sets the sign bit
    // and cannot cancel out — plus the last-word test. The
    // exhaustive test below pins it to exactly nil-or-sentinel.
    fn unknown(u: &[i32; 4]) -> bool {
        u[0] == 0 && (u[1] | u[2]) == 0 && matches!(u[3], 0 | 1)
    }
    let known = |u: Option<[i32; 4]>| u.filter(|u| !unknown(u));
    // Single dispatch on the holder, returning the saved tag
    // directly: `pending` is only inspected inside the arm that
    // needs it (a known recorded player, a successful entity
    // lookup, and a live knot holder never look at it), and the
    // pending-only arm matches `pending` once instead of first
    // extracting a UUID and then re-matching for a knot. The
    // production caller runs this for every non-dead mob on
    // save, so the common leashed-by-a-known-player path is one
    // match and one filter before the tag is built.
    match holder {
        Some(Holder::Player) => {
            let uuid = known(leash_player)
                .or_else(|| match pending {
                    Some(Pending::Uuid(u)) => known(Some(u)),
                    _ => None,
                })
                .or_else(|| known(level_player_uuid))
                .unwrap_or(HOST_SENTINEL);
            saved_uuid(uuid)
        }
        // A pending sentinel describes an unknown player holder,
        // never this live entity holder, so an unresolved lookup
        // falls back only to a real pending UUID (or the pending
        // knot below), not to the sentinel. Id 0 is no entity
        // (runtime ids start at 1; the production caller maps an
        // unrepresentable holder id to 0), so it is unresolved
        // without a lookup — looking it up could resolve to an
        // unrelated entity and attach the leash to it.
        Some(Holder::Mob(id) | Holder::Boat(id)) => {
            // A looked-up or pending UUID equal to a known
            // recorded/level player is proven to be that stale
            // player identity, not this entity holder, so it is
            // dropped like the recorded/level identity itself —
            // writing it would convert the live entity leash
            // into a player leash on restore. A UUID distinct
            // from both known players may still be this holder's.
            // The vetting compares the recorded/level slots
            // directly, without filtering them through `known`
            // first: every candidate compared against is a real
            // UUID (a looked-up identity that passed `known`, or
            // a pending UUID that passed `!unknown`), and a
            // sentinel, nil, or absent slot can never equal a
            // real UUID, so filtering it to `None` first cannot
            // change either comparison — it only paid an
            // `unknown` check per slot on every entity-holder
            // save (the production mob-holder path included,
            // where both slots arrive `None`). Equality with a
            // real candidate likewise proves the slot held that
            // known player, so no known-player case is lost.
            // A successful lookup is authoritative, so the
            // pending fallback is only inspected when the lookup
            // is unresolved or proven to be a known player, and
            // it is inspected exactly once. Both of those cases
            // share the one fallback match below (the guard on
            // the looked-up arm routes a proven-player lookup
            // into it alongside an unresolved one) instead of
            // carrying a duplicated copy per case in this
            // `#[inline]` body, which is inlined into the
            // per-mob save loop at the cross-crate caller. An
            // unresolved entity holder with a pending knot keeps
            // the knot position rather than dropping the leash;
            // a sentinel/nil/absent pending, or one proven to be
            // a known player above, writes nothing.
            // The lookup is vetted directly instead of wrapping
            // it in `Some(..)` for the `known` filter closure,
            // and the player slots are compared by reference
            // (`Option<&[i32; 4]>` against `Some(&uuid)`, which
            // dereferences for equality) instead of copying the
            // 16-byte candidate into a fresh `Option` temporary
            // for each slot comparison in this `#[inline]` body.
            // Both are exactly the previous checks: a nil or
            // sentinel lookup is unresolved, and a candidate
            // equal to either slot is that known player. The
            // regression test below pins the single-slot and
            // placeholder-slot combinations.
            let looked_up = if id == 0 {
                None
            } else {
                let uuid = mob_uuid(id);
                if unknown(&uuid) {
                    None
                } else {
                    Some(uuid)
                }
            };
            match looked_up {
                Some(uuid)
                    if leash_player.as_ref() != Some(&uuid)
                        && level_player_uuid.as_ref() != Some(&uuid) =>
                {
                    saved_uuid(uuid)
                }
                // One `Uuid` arm with the vetting as an `if`
                // instead of a match guard: a guard failure
                // re-enters the match decision tree (re-testing
                // the pending discriminant against the knot and
                // absent arms), while the `if` form dispatches
                // on `pending` exactly once. The regression
                // test below pins the fallback results.
                _ => match pending {
                    Some(Pending::Uuid(u)) => {
                        if !unknown(&u)
                            && leash_player.as_ref() != Some(&u)
                            && level_player_uuid.as_ref() != Some(&u)
                        {
                            saved_uuid(u)
                        } else {
                            None
                        }
                    }
                    Some(Pending::Knot(p)) => saved_knot(p),
                    None => None,
                },
            }
        }
        // A live knot holder writes its own position: no recorded,
        // pending, or level identity is resolved for it, and the
        // runtime lookup is never called.
        Some(Holder::Knot(p)) => saved_knot(p),
        // Pending-only: a pending
        // sentinel is a placeholder for an unknown player holder,
        // so a known recorded/level player outranks it exactly as
        // in the live-player arm; keep it intact only when neither
        // is known. A real pending UUID also yields to a known
        // recorded leash player (recorded outranks pending, as in
        // the live-player arm) but not to the level/host guess.
        // A pending nil is a corrupt identity on a live leash
        // (pending is only passed while the leash is live), so it
        // resolves exactly like the sentinel placeholder —
        // recorded, then level/host, then the sentinel itself —
        // instead of dropping a live leash whose only fault is a
        // corrupt identity, matching the live-player arm where an
        // unknown holder writes the sentinel rather than nothing.
        // A pending knot likewise still yields to a known
        // recorded leash player (recorded outranks pending in
        // every form); with no pending at all there is no live
        // leash to rescue (already returned by the fast path).
        None => match pending {
            // One `Uuid` arm instead of a nil/sentinel guard
            // arm plus a real-identity arm: the guard form
            // re-enters the match decision tree on guard
            // failure and carries `known(leash_player)` in
            // both arms, while this form dispatches on
            // `pending` once, evaluates the recorded slot
            // once, and only pays the `unknown` check (exactly
            // nil-or-sentinel, first-word gate above)
            // when no recorded player already outranks the
            // pending identity whatever its form. The
            // regression test below pins the resolution.
            Some(Pending::Uuid(u)) => saved_uuid(match known(leash_player) {
                Some(uuid) => uuid,
                None if unknown(&u) => {
                    known(level_player_uuid).unwrap_or(HOST_SENTINEL)
                }
                None => u,
            }),
            Some(Pending::Knot(p)) => match known(leash_player) {
                Some(uuid) => saved_uuid(uuid),
                None => saved_knot(p),
            },
            None => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uuid_tag(u: [i32; 4]) -> Option<Tag> {
        Some(Tag::compound([("UUID", Tag::IntArray(u.to_vec()))]))
    }
    fn no_lookup(_: u32) -> [i32; 4] {
        panic!("runtime lookup must stay lazy")
    }

    #[test]
    fn player_holder_prefers_recorded_then_pending_then_level_then_sentinel() {
        let pending = Some(Pending::Uuid([7, 7, 7, 7]));
        // Recorded leash player wins over everything.
        assert_eq!(
            saved_leash(Some(Holder::Player), pending, Some([1, 2, 3, 4]), Some([5; 4]), no_lookup),
            uuid_tag([1, 2, 3, 4])
        );
        // Regression: an unresolved saved UUID is kept intact instead
        // of being overwritten by the level/host player or sentinel.
        assert_eq!(
            saved_leash(Some(Holder::Player), pending, None, Some([5; 4]), no_lookup),
            uuid_tag([7, 7, 7, 7])
        );
        assert_eq!(
            saved_leash(Some(Holder::Player), None, None, Some([5; 4]), no_lookup),
            uuid_tag([5; 4])
        );
        assert_eq!(
            saved_leash(Some(Holder::Player), None, None, None, no_lookup),
            uuid_tag([0, 0, 0, 1])
        );
    }

    #[test]
    fn sentinel_placeholder_never_outranks_a_real_uuid() {
        // Regression: a sentinel pending from an earlier save must
        // not block resolution to the now-known level/host player.
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Uuid(HOST_SENTINEL)),
                None,
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([5; 4])
        );
        // A sentinel recorded leash player likewise yields to a
        // real pending identity.
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Uuid([7, 7, 7, 7])),
                Some(HOST_SENTINEL),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([7, 7, 7, 7])
        );
        // With nothing real known the sentinel is still written,
        // and a pending-only sentinel survives intact (leash kept).
        assert_eq!(
            saved_leash(Some(Holder::Player), Some(Pending::Uuid(HOST_SENTINEL)), None, None, no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(HOST_SENTINEL)), None, None, no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        // Regression: a pending-only sentinel is a placeholder for
        // an unknown player holder, so it must not outrank a real
        // UUID known on a later save — the recorded leash player
        // first, then the level/host player, exactly as in the
        // live-player arm. A sentinel/nil in those slots is still
        // unknown and leaves the placeholder intact.
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(HOST_SENTINEL)), Some([1, 2, 3, 4]), Some([5; 4]), no_lookup),
            uuid_tag([1, 2, 3, 4])
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(HOST_SENTINEL)), None, Some([5; 4]), no_lookup),
            uuid_tag([5; 4])
        );
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid(HOST_SENTINEL)),
                Some(NIL_UUID),
                Some(HOST_SENTINEL),
                no_lookup
            ),
            uuid_tag(HOST_SENTINEL)
        );
    }

    #[test]
    fn nil_uuid_never_outranks_or_is_written() {
        // Nil recorded yields to a real pending identity; nil
        // pending yields to the level player.
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Uuid([7, 7, 7, 7])),
                Some(NIL_UUID),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([7, 7, 7, 7])
        );
        assert_eq!(
            saved_leash(Some(Holder::Player), Some(Pending::Uuid(NIL_UUID)), None, Some([5; 4]), no_lookup),
            uuid_tag([5; 4])
        );
        // Nil (or sentinel) level player falls through to the
        // sentinel instead of being written as-is.
        assert_eq!(
            saved_leash(Some(Holder::Player), None, None, Some(NIL_UUID), no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        assert_eq!(
            saved_leash(Some(Holder::Player), None, Some(NIL_UUID), Some(HOST_SENTINEL), no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        // Regression: pending is only passed while the leash is
        // live, so a corrupt nil pending identity must not drop
        // the leash. It resolves exactly like a pending sentinel
        // placeholder — recorded leash player first, then the
        // level/host player, then the sentinel itself — matching
        // the live-player arm, where an unknown holder (nil
        // pending included) writes the sentinel rather than
        // dropping the leash. The nil itself is never written.
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(NIL_UUID)), Some([1, 2, 3, 4]), Some([5; 4]), no_lookup),
            uuid_tag([1, 2, 3, 4])
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(NIL_UUID)), None, Some([5; 4]), no_lookup),
            uuid_tag([5; 4])
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(NIL_UUID)), Some(HOST_SENTINEL), Some([5; 4]), no_lookup),
            uuid_tag([5; 4])
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(NIL_UUID)), Some(NIL_UUID), None, no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(NIL_UUID)), None, None, no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        // Entity lookup returning nil/sentinel falls back to a
        // real pending UUID, else writes nothing bogus.
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), Some(Pending::Uuid([9; 4])), None, None, |_| NIL_UUID),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(Some(Holder::Boat(3)), None, None, None, |_| HOST_SENTINEL),
            None
        );
        assert_eq!(saved_leash(Some(Holder::Mob(42)), Some(Pending::Uuid(NIL_UUID)), None, None, |_| NIL_UUID), None);
    }

    #[test]
    fn unresolved_entity_holder_drops_pending_sentinel_but_keeps_knot() {
        // Regression: a pending sentinel is a placeholder for an
        // unknown player holder; writing it back for a live
        // mob/boat holder whose lookup was nil/sentinel converted
        // the entity leash into a phantom unknown-player leash on
        // restore. It is dropped, unlike pending-only (no live
        // holder), where the sentinel may describe the holder.
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), Some(Pending::Uuid(HOST_SENTINEL)), None, None, |_| NIL_UUID),
            None
        );
        assert_eq!(
            saved_leash(Some(Holder::Boat(3)), Some(Pending::Uuid(HOST_SENTINEL)), None, None, |_| HOST_SENTINEL),
            None
        );
        // Same for a pending knot position; a real lookup still
        // wins over the knot.
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), Some(Pending::Knot([1, 64, 2])), None, None, |_| NIL_UUID),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), Some(Pending::Knot([1, 64, 2])), None, None, |_| [9; 4]),
            uuid_tag([9; 4])
        );
        // Regression pin: a known recorded/level player never
        // rescues an unresolved entity holder. Pending-only, the
        // recorded identity outranks pending in every form (see
        // below), but a live mob/boat holder proves any player
        // identity is stale — writing it would convert the
        // entity leash into a player leash on restore. So a real
        // pending UUID is kept over the recorded player, a
        // pending knot position is kept, and a
        // sentinel/nil/absent pending is dropped, exactly as if
        // no player were known.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| HOST_SENTINEL
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        for pending in [Some(Pending::Uuid(HOST_SENTINEL)), Some(Pending::Uuid(NIL_UUID)), None] {
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), pending, Some([3; 4]), Some([5; 4]), |_| NIL_UUID),
                None
            );
            assert_eq!(
                saved_leash(Some(Holder::Boat(3)), pending, Some([3; 4]), Some([5; 4]), |_| {
                    HOST_SENTINEL
                }),
                None
            );
        }
    }

    #[test]
    fn unresolved_entity_holder_drops_pending_equal_to_a_known_player() {
        // Regression: a real pending UUID is kept for an
        // unresolved mob/boat holder only because it may be that
        // holder's own identity. When it equals the known
        // recorded or level player it is proven to be that stale
        // player identity, and writing it would convert the live
        // entity leash into a player leash on restore.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([3; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid([5; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| HOST_SENTINEL
            ),
            None
        );
        // A pending UUID distinct from both known players may
        // still be the entity holder's and is kept.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            uuid_tag([9; 4])
        );
    }

    #[test]
    fn entity_lookup_equal_to_a_known_player_is_unresolved() {
        // Regression: the pending-equal-to-player drop above was
        // not applied to the entity lookup itself, so a lookup
        // returning the known recorded/level player UUID wrote
        // that player identity for a live mob/boat holder,
        // converting the entity leash into a player leash on
        // restore. Such a lookup is unresolved and falls back
        // exactly like a nil lookup: a distinct pending UUID or
        // a pending knot is kept, otherwise nothing is written.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [3; 4]
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [5; 4]
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), None, Some([3; 4]), Some([5; 4]), |_| [3; 4]),
            None
        );
        // A lookup distinct from both known players is still
        // this holder's identity and wins over pending.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([7; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [9; 4]
            ),
            uuid_tag([9; 4])
        );
    }

    #[test]
    fn entity_holder_looks_up_its_uuid_and_knot_writes_position() {
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), None, None, None, |id| [id as i32, 0, 0, 0]),
            uuid_tag([42, 0, 0, 0])
        );
        assert_eq!(
            saved_leash(Some(Holder::Boat(3)), Some(Pending::Uuid([9; 4])), None, None, |id| {
                [0, id as i32, 0, 0]
            }),
            uuid_tag([0, 3, 0, 0])
        );
        assert_eq!(
            saved_leash(Some(Holder::Knot([10, 64, -5])), Some(Pending::Uuid([9; 4])), None, None, no_lookup),
            Some(Tag::IntArray(vec![10, 64, -5]))
        );
    }

    #[test]
    fn pending_only_holder_survives_and_absent_holder_writes_nothing() {
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid([1, 2, 3, 4])), None, None, no_lookup),
            uuid_tag([1, 2, 3, 4])
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Knot([1, 2, 3])), None, None, no_lookup),
            Some(Tag::IntArray(vec![1, 2, 3]))
        );
        assert_eq!(saved_leash(None, None, Some([1; 4]), Some([2; 4]), no_lookup), None);
        // Regression: a real pending UUID must not outrank a known
        // recorded leash player — recorded beats pending exactly
        // as in the live-player arm, so a stale pending holder
        // cannot resurrect over the recorded holder. The pending
        // identity still beats the level/host guess, and a
        // sentinel/nil recorded slot leaves it intact.
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid([7, 7, 7, 7])),
                Some([1, 2, 3, 4]),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([1, 2, 3, 4])
        );
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid([7, 7, 7, 7])), None, Some([5; 4]), no_lookup),
            uuid_tag([7, 7, 7, 7])
        );
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid([7, 7, 7, 7])),
                Some(HOST_SENTINEL),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([7, 7, 7, 7])
        );
    }

    #[test]
    fn live_holder_outranks_a_pending_knot_and_knot_holder_writes_its_position() {
        // A pending knot is stale once a live holder exists: the
        // player arm resolves its UUID (sentinel when unknown) and
        // never writes the knot position instead.
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([3; 4])
        );
        assert_eq!(
            saved_leash(Some(Holder::Player), Some(Pending::Knot([1, 64, 2])), None, None, no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        // A live knot holder writes its own position regardless of
        // what was pending (knot, real/sentinel/nil UUID, or
        // nothing) and of the known recorded/level players below:
        // neither a real pending identity nor a recorded player
        // converts the knot leash into a UUID leash.
        for pending in [
            Some(Pending::Knot([9, 9, 9])),
            Some(Pending::Uuid([9; 4])),
            Some(Pending::Uuid(HOST_SENTINEL)),
            Some(Pending::Uuid(NIL_UUID)),
            None,
        ] {
            assert_eq!(
                saved_leash(Some(Holder::Knot([10, 64, -5])), pending, Some([3; 4]), Some([5; 4]), no_lookup),
                Some(Tag::IntArray(vec![10, 64, -5]))
            );
        }
        // Regression: a pending-only knot must not outrank a
        // known recorded leash player — recorded beats pending
        // in every form (real/sentinel/nil UUID above, knot
        // here), exactly as a live player holder beats a
        // pending knot. The level/host guess and a sentinel/nil
        // recorded slot still leave the knot position intact.
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([3; 4])
        );
        for recorded in [None, Some(HOST_SENTINEL), Some(NIL_UUID)] {
            assert_eq!(
                saved_leash(
                    None,
                    Some(Pending::Knot([1, 64, 2])),
                    recorded,
                    Some([5; 4]),
                    no_lookup
                ),
                Some(Tag::IntArray(vec![1, 64, 2]))
            );
        }
        // An unresolved boat holder keeps a pending knot exactly
        // like an unresolved mob holder does.
        assert_eq!(
            saved_leash(Some(Holder::Boat(3)), Some(Pending::Knot([1, 64, 2])), None, None, |_| NIL_UUID),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
    }

    #[test]
    fn entity_holder_id_zero_is_unresolved_and_never_looked_up() {
        // Regression: id 0 is no entity (runtime ids start at 1;
        // the production caller maps an unrepresentable holder id
        // to 0). Looking it up could resolve to an unrelated
        // entity and attach the leash to it, so it falls back to
        // pending exactly like a nil lookup, without calling the
        // lookup at all.
        assert_eq!(
            saved_leash(Some(Holder::Mob(0)), Some(Pending::Uuid([9; 4])), None, None, no_lookup),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(Some(Holder::Boat(0)), Some(Pending::Knot([1, 64, 2])), None, None, no_lookup),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(saved_leash(Some(Holder::Mob(0)), None, Some([3; 4]), Some([5; 4]), no_lookup), None);
        assert_eq!(
            saved_leash(Some(Holder::Boat(0)), Some(Pending::Uuid(HOST_SENTINEL)), None, None, no_lookup),
            None
        );
    }

    #[test]
    fn unleashed_fast_path_and_successful_lookup_skip_fallbacks() {
        // The unleashed fast path writes nothing whatever the
        // recorded/level slots hold (real, sentinel, or nil)
        // and never looks a runtime id up: with no live holder
        // and no pending leash there is nothing to rescue.
        for recorded in [None, Some([3; 4]), Some(HOST_SENTINEL), Some(NIL_UUID)] {
            for level in [None, Some([5; 4]), Some(HOST_SENTINEL), Some(NIL_UUID)] {
                assert_eq!(saved_leash(None, None, recorded, level, no_lookup), None);
            }
        }
        // A successful entity lookup wins without needing the
        // pending fallback: a sentinel/nil pending placeholder
        // (dropped only when the lookup is unresolved) does not
        // disturb a real looked-up identity, even with known
        // recorded/level players distinct from it.
        for pending in [Some(Pending::Uuid(HOST_SENTINEL)), Some(Pending::Uuid(NIL_UUID))] {
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), pending, Some([3; 4]), Some([5; 4]), |_| [9; 4]),
                uuid_tag([9; 4])
            );
            assert_eq!(
                saved_leash(Some(Holder::Boat(3)), pending, Some([3; 4]), Some([5; 4]), |_| [9; 4]),
                uuid_tag([9; 4])
            );
        }
    }

    #[test]
    fn entity_holder_id_zero_still_drops_pending_equal_to_a_known_player() {
        // Regression pin: id 0 bypasses the lookup, but the
        // pending fallback must still pass the known-player
        // filter — a pending UUID equal to the recorded or
        // level player is that stale player identity, not this
        // unresolved entity holder's, and writing it would
        // convert the entity leash into a player leash on
        // restore. A pending UUID distinct from both known
        // players is still kept, without any lookup.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(0)),
                Some(Pending::Uuid([3; 4])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(0)),
                Some(Pending::Uuid([5; 4])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(0)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([9; 4])
        );
    }

    #[test]
    fn single_dispatch_arms_keep_the_resolution_order() {
        // Regression pin for the single-dispatch restructure
        // (pending is now inspected only inside the arm that
        // needs it): a known recorded player wins over a
        // pending sentinel/nil placeholder without a lookup,
        // exactly as it already won over a real pending UUID
        // and a pending knot.
        for pending in [
            Some(Pending::Uuid(HOST_SENTINEL)),
            Some(Pending::Uuid(NIL_UUID)),
        ] {
            assert_eq!(
                saved_leash(
                    Some(Holder::Player),
                    pending,
                    Some([1, 2, 3, 4]),
                    Some([5; 4]),
                    no_lookup
                ),
                uuid_tag([1, 2, 3, 4])
            );
        }
        // A live player holder with only a corrupt nil pending
        // and no recorded/level identity writes the sentinel
        // placeholder, never the nil and never nothing.
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Uuid(NIL_UUID)),
                None,
                None,
                no_lookup
            ),
            uuid_tag(HOST_SENTINEL)
        );
        // Pending-only, a nil recorded slot is unknown, so a
        // real pending UUID still beats the level/host guess.
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid([7, 7, 7, 7])),
                Some(NIL_UUID),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([7, 7, 7, 7])
        );
        // A successful entity lookup distinct from both known
        // players wins over a pending knot; an unresolved
        // id-0 boat holder keeps the pending knot even with a
        // known recorded player, without any lookup.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [9; 4]
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(0)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
    }

    #[test]
    fn uuids_near_the_sentinel_and_nil_are_real_identities() {
        // Regression pin for the short-circuit unknown check in
        // `known` (zero prefix plus last word 0 or 1): an
        // identity that merely resembles the sentinel/nil — a
        // last word of 2 or -1, or a nonzero word anywhere in
        // the prefix — is real and must be written, not treated
        // as unknown and replaced by the level player or the
        // sentinel placeholder.
        for real in [[0, 0, 0, 2], [0, 0, 0, -1], [0, 0, 1, 1], [0, 1, 0, 0], [1, 0, 0, 1]] {
            assert_eq!(
                saved_leash(Some(Holder::Player), None, Some(real), Some([5; 4]), no_lookup),
                uuid_tag(real)
            );
            assert_eq!(
                saved_leash(None, Some(Pending::Uuid(real)), None, Some([5; 4]), no_lookup),
                uuid_tag(real)
            );
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), None, None, None, |_| real),
                uuid_tag(real)
            );
        }
        // The exact sentinel/nil recorded slots are still
        // unknown and yield to the level player.
        for placeholder in [HOST_SENTINEL, NIL_UUID] {
            assert_eq!(
                saved_leash(Some(Holder::Player), None, Some(placeholder), Some([5; 4]), no_lookup),
                uuid_tag([5; 4])
            );
        }
    }

    #[test]
    fn near_sentinel_identities_are_vetted_like_any_real_uuid() {
        // Regression pin for routing the pending-only
        // nil/sentinel guard through `unknown` and for matching
        // `pending` once in the entity arm: the exact
        // placeholders still yield to the level player
        // pending-only, while a near-sentinel real pending
        // identity still beats the level guess.
        for placeholder in [HOST_SENTINEL, NIL_UUID] {
            assert_eq!(
                saved_leash(None, Some(Pending::Uuid(placeholder)), None, Some([5; 4]), no_lookup),
                uuid_tag([5; 4])
            );
        }
        for real in [[0, 0, 0, 2], [0, 0, 1, 0]] {
            assert_eq!(
                saved_leash(None, Some(Pending::Uuid(real)), None, Some([5; 4]), no_lookup),
                uuid_tag(real)
            );
        }
        // An unresolved entity holder keeps a near-sentinel
        // pending UUID distinct from both known players: it
        // may be this holder's own identity, not a placeholder.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([0, 0, 0, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            uuid_tag([0, 0, 0, 2])
        );
        // But a near-sentinel recorded/level player is a real
        // known player, so a pending UUID equal to it is that
        // stale player identity and is dropped for a live
        // entity holder, exactly like any other known player.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([0, 0, 0, 2])),
                Some([0, 0, 0, 2]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid([0, 0, 1, 1])),
                Some([3; 4]),
                Some([0, 0, 1, 1]),
                |_| HOST_SENTINEL
            ),
            None
        );
        // Likewise a lookup returning a near-sentinel known
        // player is unresolved, not this entity holder, and
        // falls back to a distinct pending UUID or knot.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some([0, 0, 0, 2]),
                None,
                |_| [0, 0, 0, 2]
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Knot([1, 64, 2])),
                None,
                Some([0, 0, 0, -1]),
                |_| [0, 0, 0, -1]
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
    }

    #[test]
    fn saved_uuid_tag_matches_leash_to_nbt_shape() {
        // Regression pin for building the saved UUID compound
        // by inserting its single entry into an empty
        // `Compound` instead of `Compound::from`/`Tag::compound`
        // (whose `FromIterator` collect+sort+bulk-build is the
        // expensive part of saving a leashed mob): every arm
        // that writes a UUID must produce exactly the tag `leash::to_nbt` writes
        // for that holder — one `UUID` IntArray, words verbatim,
        // negative and sentinel words included — so the fast
        // construction cannot drift from the shape
        // `pending_from_nbt` reads back.
        for uuid in [[1, 2, 3, 4], [-1, i32::MIN, 0, i32::MAX], HOST_SENTINEL] {
            assert_eq!(
                saved_leash(Some(Holder::Player), None, Some(uuid), None, no_lookup),
                horizon_client::mobs::leash::to_nbt(Holder::Player, Some(uuid))
            );
        }
        let looked_up = [-1, i32::MIN, 0, i32::MAX];
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), None, None, None, |_| looked_up),
            horizon_client::mobs::leash::to_nbt(Holder::Mob(42), Some(looked_up))
        );
        let pending = [-5, 6, -7, 8];
        let tag = saved_leash(None, Some(Pending::Uuid(pending)), None, None, no_lookup);
        assert_eq!(
            tag,
            horizon_client::mobs::leash::to_nbt(Holder::Player, Some(pending))
        );
        // The compound holds exactly the one `UUID` entry the
        // production caller extracts.
        match &tag {
            Some(Tag::Compound(map)) => {
                assert_eq!(map.len(), 1);
                assert_eq!(
                    tag.as_ref().unwrap().get("UUID"),
                    Some(&Tag::IntArray(pending.to_vec()))
                );
                // Regression pin for writing the key's UTF-16
                // units directly instead of
                // `JavaString::from("UUID")` on every save: the
                // sole key is exactly that string, unit for
                // unit, so a typo in the literal units cannot
                // silently rename the entry the caller (and
                // `pending_from_nbt`) looks up as `UUID`.
                let key = map.keys().next().unwrap();
                assert_eq!(key.0, [b'U' as u16, b'U' as u16, b'I' as u16, b'D' as u16]);
                assert_eq!(*key, JavaString::from("UUID"));
            }
            other => panic!("expected a UUID compound, got {other:?}"),
        }
    }

    #[test]
    fn inline_hint_preserves_the_resolution_order() {
        // Regression pin for marking `saved_leash` `#[inline]`
        // for its cross-crate per-mob caller: the hint must not
        // change any arm's resolution. These combinations were
        // not pinned above — in particular a live player holder
        // whose pending leash is a knot still falls through a
        // sentinel/nil recorded slot to the level player (the
        // pending knot is stale, never written), and only to
        // the sentinel when the level slot is unknown too.
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Knot([1, 64, 2])),
                Some(HOST_SENTINEL),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([5; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Knot([1, 64, 2])),
                Some(NIL_UUID),
                Some(NIL_UUID),
                no_lookup
            ),
            uuid_tag(HOST_SENTINEL)
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Player),
                Some(Pending::Uuid(HOST_SENTINEL)),
                Some(HOST_SENTINEL),
                Some(NIL_UUID),
                no_lookup
            ),
            uuid_tag(HOST_SENTINEL)
        );
        // The unleashed fast path the hint exists for still
        // writes nothing and never looks a runtime id up.
        assert_eq!(saved_leash(None, None, Some([3; 4]), Some([5; 4]), no_lookup), None);
        // A mob lookup equal to the recorded player is that
        // stale player identity, so the pending knot is kept
        // exactly as for a boat lookup equal to the level
        // player above; a lookup distinct from both known
        // players with nothing pending is written as-is.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [3; 4]
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), None, Some([3; 4]), Some([5; 4]), |_| [9; 4]),
            uuid_tag([9; 4])
        );
        // An id-0 boat holder keeps a pending UUID distinct
        // from both known players without any lookup, exactly
        // as an id-0 mob holder does above.
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(0)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([9; 4])
        );
    }

    #[test]
    fn saved_knot_tag_matches_leash_to_nbt_shape() {
        // Regression pin for building the knot tag directly
        // instead of through the cross-crate `leash::to_nbt`
        // call: every arm that writes a knot position — live
        // knot holder, unresolved entity holder keeping a
        // pending knot, and pending-only knot — must produce
        // exactly the tag `leash::to_nbt` writes for that
        // holder, a bare IntArray with the words verbatim
        // (negative and extreme words included), so the
        // direct construction cannot drift from the shape
        // `pending_from_nbt` reads back as a knot.
        for p in [[1, 64, 2], [-10, 64, -5], [i32::MIN, 0, i32::MAX]] {
            let expected = horizon_client::mobs::leash::to_nbt(Holder::Knot(p), None);
            assert_eq!(expected, Some(Tag::IntArray(p.to_vec())));
            assert_eq!(
                saved_leash(Some(Holder::Knot(p)), None, None, None, no_lookup),
                expected
            );
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), Some(Pending::Knot(p)), None, None, |_| {
                    NIL_UUID
                }),
                expected
            );
            assert_eq!(
                saved_leash(None, Some(Pending::Knot(p)), None, None, no_lookup),
                expected
            );
        }
    }

    #[test]
    fn inline_helpers_keep_the_saved_tag_shapes() {
        // Regression pin for marking `saved_uuid`/`saved_knot`
        // `#[inline]` so the `#[inline]` `saved_leash` can inline
        // end to end at its cross-crate per-mob caller: the
        // helpers themselves must keep producing exactly the
        // tags `leash::to_nbt` writes — one `UUID` IntArray
        // compound, or the bare knot IntArray — words verbatim,
        // negative/extreme/sentinel words included.
        for uuid in [[1, 2, 3, 4], [-1, i32::MIN, 0, i32::MAX], HOST_SENTINEL] {
            assert_eq!(
                saved_uuid(uuid),
                horizon_client::mobs::leash::to_nbt(Holder::Player, Some(uuid))
            );
            assert_eq!(saved_uuid(uuid), uuid_tag(uuid));
        }
        for p in [[1, 64, 2], [-10, 64, -5], [i32::MIN, 0, i32::MAX]] {
            assert_eq!(
                saved_knot(p),
                horizon_client::mobs::leash::to_nbt(Holder::Knot(p), None)
            );
            assert_eq!(saved_knot(p), Some(Tag::IntArray(p.to_vec())));
        }
        // Arms reaching the helpers through the known-player
        // vetting, in combinations not pinned together above: a
        // lookup equal to the level player falls back to a
        // pending UUID equal to the recorded player, and both
        // are stale player identities, so nothing is written; a
        // lookup distinct from both known players wins even
        // though the pending UUID equals the recorded player.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([3; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [5; 4]
            ),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid([3; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [9; 4]
            ),
            uuid_tag([9; 4])
        );
        // The pending-only corrupt-nil arm still writes the
        // sentinel through `saved_uuid`, and an unresolved id-0
        // mob holder still keeps its pending knot through
        // `saved_knot` even with known recorded/level players,
        // without any lookup.
        assert_eq!(
            saved_leash(None, Some(Pending::Uuid(NIL_UUID)), None, None, no_lookup),
            uuid_tag(HOST_SENTINEL)
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(0)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
    }

    #[test]
    fn deferred_known_player_vetting_keeps_unresolved_entity_fallbacks() {
        // Regression pin for vetting entity-holder candidates
        // only where a real UUID needs it: an unresolved lookup
        // (or id 0) with a pending knot, a sentinel/nil pending
        // placeholder, or nothing pending must keep the knot or
        // write nothing exactly as before, whatever the
        // recorded/level slots hold — including sentinel/nil
        // slots.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Knot([1, 64, 2])),
                Some(HOST_SENTINEL),
                Some(NIL_UUID),
                |_| NIL_UUID
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(0)),
                Some(Pending::Knot([1, 64, 2])),
                Some(NIL_UUID),
                Some(HOST_SENTINEL),
                no_lookup
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        assert_eq!(
            saved_leash(Some(Holder::Mob(42)), None, Some(NIL_UUID), Some(HOST_SENTINEL), |_| {
                HOST_SENTINEL
            }),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid(NIL_UUID)),
                Some(HOST_SENTINEL),
                None,
                |_| NIL_UUID
            ),
            None
        );
        // A lookup proven to be a known player still falls back
        // through the vetting: a sentinel/nil pending
        // placeholder writes nothing (never the known player),
        // while a pending UUID distinct from both known players
        // is kept even when the lookup matched the level player.
        for pending in [Some(Pending::Uuid(HOST_SENTINEL)), Some(Pending::Uuid(NIL_UUID))] {
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), pending, Some([3; 4]), Some([5; 4]), |_| [3; 4]),
                None
            );
        }
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [5; 4]
            ),
            uuid_tag([9; 4])
        );
        // And an unresolved lookup with a real pending UUID is
        // still vetted against both slots on that path: equal
        // to either known player is dropped, a near-sentinel
        // distinct from both is kept.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([0, 0, 0, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            uuid_tag([0, 0, 0, 2])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid([5; 4])),
                Some(HOST_SENTINEL),
                Some([5; 4]),
                |_| NIL_UUID
            ),
            None
        );
    }

    #[test]
    fn direct_slot_comparison_vets_entity_candidates_like_known_filtering() {
        // Regression pin for comparing the recorded/level slots
        // directly against a real candidate UUID instead of
        // filtering them through `known` first: a sentinel, nil,
        // or absent slot can never equal a real UUID, so it must
        // not block a real lookup or a real pending fallback —
        // in either slot order — exactly as the filtered
        // comparison behaved.
        for (recorded, level) in [
            (Some(HOST_SENTINEL), Some(NIL_UUID)),
            (Some(NIL_UUID), Some(HOST_SENTINEL)),
            (None, Some(HOST_SENTINEL)),
            (Some(NIL_UUID), None),
        ] {
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), None, recorded, level, |_| [9; 4]),
                uuid_tag([9; 4])
            );
            assert_eq!(
                saved_leash(
                    Some(Holder::Boat(3)),
                    Some(Pending::Uuid([9; 4])),
                    recorded,
                    level,
                    |_| NIL_UUID
                ),
                uuid_tag([9; 4])
            );
        }
        // Equality with the real candidate still proves the
        // slot held that known player even when the other slot
        // is a placeholder: a lookup equal to the one real slot
        // falls back to a distinct pending UUID, and a pending
        // UUID equal to the one real slot is dropped.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some(HOST_SENTINEL),
                Some([5; 4]),
                |_| [5; 4]
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some(NIL_UUID),
                |_| [3; 4]
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([3; 4])),
                Some([3; 4]),
                Some(HOST_SENTINEL),
                |_| NIL_UUID
            ),
            None
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(0)),
                Some(Pending::Uuid([5; 4])),
                Some(NIL_UUID),
                Some([5; 4]),
                no_lookup
            ),
            None
        );
        // A near-sentinel candidate is real, so placeholder
        // slots do not block it and a slot holding it exactly
        // still vets it out.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                None,
                Some(HOST_SENTINEL),
                Some(NIL_UUID),
                |_| [0, 0, 0, 2]
            ),
            uuid_tag([0, 0, 0, 2])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([0, 0, 0, 2])),
                Some(HOST_SENTINEL),
                Some([0, 0, 0, 2]),
                |_| NIL_UUID
            ),
            None
        );
    }

    #[test]
    fn unified_entity_fallback_is_identical_for_every_unresolved_lookup_kind() {
        // Regression pin for sharing one pending-fallback match
        // between an unresolved entity lookup and a lookup
        // proven to be a known player (previously a duplicated
        // copy per case in the `#[inline]` body): every way a
        // lookup can fail to identify the live mob/boat holder
        // — nil, sentinel, equal to the recorded player, equal
        // to the level player, and id 0 (never looked up) —
        // must resolve the pending leash identically, for every
        // pending form.
        for pending in [
            Some(Pending::Uuid([9; 4])),
            Some(Pending::Uuid([3; 4])),
            Some(Pending::Uuid([5; 4])),
            Some(Pending::Knot([1, 64, 2])),
            Some(Pending::Uuid(HOST_SENTINEL)),
            Some(Pending::Uuid(NIL_UUID)),
            None,
        ] {
            let expected = saved_leash(
                Some(Holder::Mob(42)),
                pending,
                Some([3; 4]),
                Some([5; 4]),
                |_| NIL_UUID,
            );
            for lookup in [HOST_SENTINEL, [3; 4], [5; 4]] {
                assert_eq!(
                    saved_leash(
                        Some(Holder::Mob(42)),
                        pending,
                        Some([3; 4]),
                        Some([5; 4]),
                        |_| lookup
                    ),
                    expected
                );
                assert_eq!(
                    saved_leash(
                        Some(Holder::Boat(3)),
                        pending,
                        Some([3; 4]),
                        Some([5; 4]),
                        |_| lookup
                    ),
                    expected
                );
            }
            assert_eq!(
                saved_leash(Some(Holder::Mob(0)), pending, Some([3; 4]), Some([5; 4]), no_lookup),
                expected
            );
            assert_eq!(
                saved_leash(Some(Holder::Boat(0)), pending, Some([3; 4]), Some([5; 4]), no_lookup),
                expected
            );
        }
        // Anchor the shared result itself so the equivalence
        // above cannot drift together: a distinct pending UUID
        // and a pending knot are kept, a pending UUID equal to
        // either known player and a sentinel/nil/absent pending
        // write nothing, even when the lookup matched a known
        // player.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [5; 4]
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Boat(3)),
                Some(Pending::Knot([1, 64, 2])),
                Some([3; 4]),
                Some([5; 4]),
                |_| [3; 4]
            ),
            Some(Tag::IntArray(vec![1, 64, 2]))
        );
        for pending in [
            Some(Pending::Uuid([3; 4])),
            Some(Pending::Uuid([5; 4])),
            Some(Pending::Uuid(HOST_SENTINEL)),
            Some(Pending::Uuid(NIL_UUID)),
            None,
        ] {
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), pending, Some([3; 4]), Some([5; 4]), |_| [3; 4]),
                None
            );
        }
    }

    #[test]
    fn single_uuid_arm_dispatch_keeps_pending_only_and_entity_fallback() {
        // Regression pin for dispatching on `pending` once in
        // the pending-only and unresolved-entity arms (one
        // `Uuid` arm with the vetting inside, instead of a
        // guard arm plus a fallthrough arm): the recorded
        // slot is evaluated once pending-only, so a known
        // recorded player — near-sentinel included — outranks
        // a sentinel/nil pending placeholder, while a
        // placeholder recorded slot leaves a real (or
        // near-sentinel) pending identity ahead of the level
        // guess, and a placeholder pending with only a
        // near-sentinel level player resolves to that player.
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid(HOST_SENTINEL)),
                Some([0, 0, 0, 2]),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([0, 0, 0, 2])
        );
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid([0, 0, 0, 2])),
                Some(HOST_SENTINEL),
                Some([5; 4]),
                no_lookup
            ),
            uuid_tag([0, 0, 0, 2])
        );
        assert_eq!(
            saved_leash(
                None,
                Some(Pending::Uuid(NIL_UUID)),
                Some(NIL_UUID),
                Some([0, 0, 0, -1]),
                no_lookup
            ),
            uuid_tag([0, 0, 0, -1])
        );
        // The entity fallback's in-arm vetting likewise keeps
        // a real pending UUID when both player slots are
        // placeholders, and still drops a sentinel pending
        // for an id-0 holder even with known players, without
        // any lookup.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Uuid([9; 4])),
                Some(HOST_SENTINEL),
                Some(NIL_UUID),
                |_| NIL_UUID
            ),
            uuid_tag([9; 4])
        );
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(0)),
                Some(Pending::Uuid(HOST_SENTINEL)),
                Some([3; 4]),
                Some([5; 4]),
                no_lookup
            ),
            None
        );
    }

    #[test]
    fn unknown_first_word_gate_is_exactly_nil_or_sentinel_exhaustively() {
        // Regression pin for gating `unknown` on the first word
        // (`u[0] == 0 && (u[1] | u[2]) == 0`) instead of OR-ing
        // all three prefix words before any test can fail: over
        // every combination of 0/1/2/-1 and the extreme words
        // in each position (including a negative or extreme
        // prefix word, whose sign bit must keep the gate/OR
        // nonzero, and an extreme last word, which is a real
        // identity), exactly the nil UUID and the host sentinel
        // count as unknown. Checked through two slots that
        // route through `unknown`: a pending-only UUID (unknown
        // yields to the level player, real is kept) and a live
        // player holder's recorded slot (unknown yields to the
        // level player, real wins).
        for a in [0, 1, 2, -1, i32::MIN, i32::MAX] {
            for b in [0, 1, 2, -1, i32::MIN, i32::MAX] {
                for c in [0, 1, 2, -1, i32::MIN, i32::MAX] {
                    for d in [0, 1, 2, -1, i32::MIN, i32::MAX] {
                        let u = [a, b, c, d];
                        let expected = if u == NIL_UUID || u == HOST_SENTINEL {
                            [5; 4]
                        } else {
                            u
                        };
                        assert_eq!(
                            saved_leash(
                                None,
                                Some(Pending::Uuid(u)),
                                None,
                                Some([5; 4]),
                                no_lookup
                            ),
                            uuid_tag(expected)
                        );
                        assert_eq!(
                            saved_leash(
                                Some(Holder::Player),
                                None,
                                Some(u),
                                Some([5; 4]),
                                no_lookup
                            ),
                            uuid_tag(expected)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn reference_vetting_and_direct_lookup_check_keep_entity_resolution() {
        // Regression pin for vetting entity candidates by
        // reference (`Option<&[i32; 4]>` against `Some(&uuid)`)
        // instead of copying the candidate into an `Option`
        // temporary per slot, and for checking the lookup
        // against `unknown` directly instead of through
        // `known(Some(..))`: equality with either single known
        // player slot (or both holding the same player) still
        // proves the candidate is that stale player identity,
        // for the lookup and for the pending fallback alike.
        for (recorded, level) in [
            (Some([9; 4]), None),
            (None, Some([9; 4])),
            (Some([9; 4]), Some([9; 4])),
        ] {
            assert_eq!(
                saved_leash(
                    Some(Holder::Mob(42)),
                    Some(Pending::Uuid([7; 4])),
                    recorded,
                    level,
                    |_| [9; 4]
                ),
                uuid_tag([7; 4])
            );
            assert_eq!(
                saved_leash(
                    Some(Holder::Boat(3)),
                    Some(Pending::Uuid([9; 4])),
                    recorded,
                    level,
                    |_| NIL_UUID
                ),
                None
            );
        }
        // An absent or placeholder slot can never equal a real
        // candidate, so it blocks neither a real lookup nor a
        // real pending fallback, in either slot position.
        for (recorded, level) in [
            (None, None),
            (Some(HOST_SENTINEL), None),
            (None, Some(NIL_UUID)),
        ] {
            assert_eq!(
                saved_leash(Some(Holder::Mob(42)), None, recorded, level, |_| [9; 4]),
                uuid_tag([9; 4])
            );
            assert_eq!(
                saved_leash(
                    Some(Holder::Boat(3)),
                    Some(Pending::Uuid([9; 4])),
                    recorded,
                    level,
                    |_| HOST_SENTINEL
                ),
                uuid_tag([9; 4])
            );
        }
        // The direct `unknown` check on the lookup keeps a
        // nil/sentinel lookup unresolved (pending knot kept,
        // known players do not rescue it) while a
        // near-sentinel lookup is a real identity and wins
        // over the pending knot.
        for lookup in [NIL_UUID, HOST_SENTINEL] {
            assert_eq!(
                saved_leash(
                    Some(Holder::Mob(42)),
                    Some(Pending::Knot([1, 64, 2])),
                    Some([3; 4]),
                    Some([5; 4]),
                    |_| lookup
                ),
                Some(Tag::IntArray(vec![1, 64, 2]))
            );
        }
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(42)),
                Some(Pending::Knot([1, 64, 2])),
                None,
                None,
                |_| [0, 0, 0, 2]
            ),
            uuid_tag([0, 0, 0, 2])
        );
        // Id 0 still never looks up, and its pending fallback
        // is still vetted against a single known player slot.
        assert_eq!(
            saved_leash(
                Some(Holder::Mob(0)),
                Some(Pending::Uuid([9; 4])),
                None,
                Some([9; 4]),
                no_lookup
            ),
            None
        );
    }
}
